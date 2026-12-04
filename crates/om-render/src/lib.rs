//! 画布渲染：wgpu 管线、字形图集、离屏导出与窗口表面绘制。
//!
//! 同一套管线支持两种输出目标：
//! - 离屏纹理 + 像素回读（smoke、PNG 导出）
//! - 窗口表面（交互外壳）
//!
//! 缩放/平移只改视图矩阵，不改布局坐标。

use om_core::{Document, NodeShape, TopicId};
use om_layout::{Layout, LayoutConfig, Rect};
use om_text::TextEngine;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc;
use std::time::Instant;
use wgpu::util::DeviceExt;

mod atlas;
mod pipelines;
mod prepare;
mod record;
mod scale;
mod scene;
mod shaders;
mod surface;
mod theme;

use atlas::*;
use pipelines::*;
use scale::*;
use scene::*;
use shaders::*;
pub use theme::*;

const ATLAS_SIZE: u32 = 2048;
/// 导出瓦片上限：2x/3x 大图必须拆块渲染，不能整张塞进一张纹理。
const MAX_EXPORT_TILE: u32 = 2048;
const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct CameraUniform {
    scale: [f32; 2],
    offset: [f32; 2],
    viewport: [f32; 2],
    _padding: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct NodeInstance {
    rect: [f32; 4],
    color: [f32; 4],
    /// 渐变终点色（批9）；`gradient` 为 0 时忽略。
    color2: [f32; 4],
    /// 圆角半径；下划线形状里表示线条厚度
    radius: f32,
    /// 形状编号，与着色器分支一一对应
    shape: f32,
    /// 1 = 自上而下线性渐变，0 = 纯色
    gradient: f32,
    _padding: f32,
}

/// 形状编号：与 NODE_WGSL 里的分支保持一致。
fn shape_code(shape: NodeShape) -> f32 {
    match shape {
        NodeShape::Rect => 0.0,
        NodeShape::RoundedRect => 1.0,
        NodeShape::Ellipse => 2.0,
        NodeShape::Capsule => 3.0,
        NodeShape::Diamond => 4.0,
        NodeShape::Underline => 5.0,
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlyphInstance {
    rect: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct EdgeVertex {
    position: [f32; 2],
    color: [f32; 4],
}

pub use om_layout::{ViewState, MAX_ZOOM, MIN_ZOOM};

fn view_to_camera(view: ViewState, viewport: [f32; 2]) -> CameraUniform {
    CameraUniform {
        scale: [view.zoom, view.zoom],
        offset: [
            view.center[0] - viewport[0] / (2.0 * view.zoom),
            view.center[1] - viewport[1] / (2.0 * view.zoom),
        ],
        viewport,
        _padding: [0.0; 2],
    }
}

#[derive(Clone)]
pub struct RenderOptions {
    pub layout: LayoutConfig,
    pub selected: Option<TopicId>,
    /// 多选里的其余节点：和 `selected` 一起画选中环，让用户一眼看清选了哪几个
    pub extra_selected: Vec<TopicId>,
    pub width: u32,
    pub height: u32,
    /// 缺省时自动适配整张图
    pub view: Option<ViewState>,
    /// 输入法组字串，绘制在光标位置而不写进文档
    pub preedit: Option<Preedit>,
    /// 拖拽落点高亮的目标节点
    pub highlight: Option<TopicId>,
    /// 框选矩形（世界坐标）
    pub selection_box: Option<om_layout::Rect>,
    /// 导出时清成透明背景（窗口绘制保持纸色）
    pub transparent: bool,
    /// 导出倍率：字号、内边距、线宽、圆角按此放大；布局坐标需由调用方同步放大
    pub scale: f32,
    /// 画布主题（M04-07/09/10）
    pub theme: Theme,
}

/// 未上屏的输入法组字内容。cosmic-text 没有 preedit 概念，因此由渲染层单独画。
#[derive(Clone, Debug)]
pub struct Preedit {
    pub text: String,
    pub world_anchor: [f32; 2],
}

#[derive(Debug, Serialize)]
pub struct RenderStats {
    pub adapter: String,
    pub backend: String,
    pub width: u32,
    pub height: u32,
    pub world_node_count: usize,
    pub visible_node_count: usize,
    pub edge_vertex_count: usize,
    /// 节点图标的描边顶点数（画在节点之上那一段），用来确认矢量图标真的出图。
    pub icon_vertex_count: usize,
    pub glyph_instance_count: usize,
    /// 本帧绘制的内嵌图片张数（M13-04），压测与冒烟用它确认图片路径确实跑到。
    pub image_instance_count: usize,
    pub atlas_glyph_count: usize,
    /// 图集写满后整图重建的次数：正常应为 0，非 0 说明字形太多、当帧会缺字
    pub atlas_resets: u32,
    pub font_generation: u64,
    pub camera_scale: f32,
    pub build_ms: f64,
    pub gpu_wait_ms: f64,
    pub total_ms: f64,
}

pub struct RenderOutput {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub stats: RenderStats,
}

impl RenderOutput {
    pub fn save_png(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let image: image::RgbaImage =
            image::ImageBuffer::from_raw(self.width, self.height, self.rgba.clone())
                .ok_or_else(|| "invalid RGBA output size".to_owned())?;
        image.save(path).map_err(|error| error.to_string())
    }

    pub fn non_background_pixel_ratio(&self) -> f64 {
        let mut changed = 0usize;
        for pixel in self.rgba.as_chunks::<4>().0 {
            if pixel[0] < 240 || pixel[1] < 240 || pixel[2] < 235 {
                changed += 1;
            }
        }
        changed as f64 / (self.width * self.height) as f64
    }
}

/// 窗口表面目标：把「画到哪」与「什么格式」绑在一起，避免参数表过长。
pub struct SurfaceTarget<'a> {
    pub view: &'a wgpu::TextureView,
    pub format: wgpu::TextureFormat,
}

struct Pipelines {
    node: wgpu::RenderPipeline,
    glyph: wgpu::RenderPipeline,
    edge: wgpu::RenderPipeline,
    /// 内嵌图片（M13-04）：RGBA 采样，颜色由实例给（白色即原色）。
    image: wgpu::RenderPipeline,
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    camera_layout: wgpu::BindGroupLayout,
    instance_layout: wgpu::BindGroupLayout,
    texture_layout: wgpu::BindGroupLayout,
    pipelines: HashMap<wgpu::TextureFormat, Pipelines>,
    atlas: GlyphAtlas,
    /// 图片纹理缓存：按 base64 内容哈希复用，节点重复引用同一张图只上传一次。
    images: HashMap<u64, ImageTexture>,
    adapter: String,
    backend: String,
}

impl Renderer {
    /// 离屏自建 device（smoke / 导出）。
    pub fn new() -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: Default::default(),
            backend_options: Default::default(),
            display: Default::default(),
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|error| format!("request_adapter failed: {error}"))?;
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("om-render"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        }))
        .map_err(|error| format!("request_device failed: {error}"))?;
        let mut renderer = Self::from_device(device, queue)?;
        renderer.adapter = info.name.clone();
        renderer.backend = format!("{:?}", info.backend);
        Ok(renderer)
    }

    /// 复用外部已经为窗口表面准备的 device/queue。
    pub fn from_device(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, String> {
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("camera"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let instance_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("instances"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("glyph atlas"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        Ok(Self {
            device,
            queue,
            camera_layout,
            instance_layout,
            texture_layout,
            pipelines: HashMap::new(),
            atlas: GlyphAtlas::new(),
            images: HashMap::new(),
            adapter: "external-device".to_owned(),
            backend: "unknown".to_owned(),
        })
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter
    }

    pub fn backend_name(&self) -> &str {
        &self.backend
    }

    fn ensure_pipelines(&mut self, format: wgpu::TextureFormat) -> Result<(), String> {
        if self.pipelines.contains_key(&format) {
            return Ok(());
        }
        let pipelines = Pipelines {
            node: create_node_pipeline(
                &self.device,
                format,
                &self.camera_layout,
                &self.instance_layout,
            ),
            glyph: create_glyph_pipeline(
                &self.device,
                format,
                &self.camera_layout,
                &self.instance_layout,
                &self.texture_layout,
            ),
            edge: create_edge_pipeline(&self.device, format, &self.camera_layout),
            image: create_image_pipeline(
                &self.device,
                format,
                &self.camera_layout,
                &self.instance_layout,
                &self.texture_layout,
            ),
        };
        self.pipelines.insert(format, pipelines);
        Ok(())
    }

    /// 确保图片纹理已上传（M13-04）；按内容哈希复用，解码失败只跳过这张图。
    fn ensure_image(&mut self, key: u64, asset: &om_core::BinaryAsset) -> Result<(), String> {
        if self.images.contains_key(&key) {
            return Ok(());
        }
        let bytes = asset.decode()?;
        let decoded = image::load_from_memory(&bytes)
            .map_err(|error| format!("图片解码失败: {error}"))?
            .to_rgba8();
        let (width, height) = decoded.dimensions();
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("node image"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &decoded,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image texture"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        self.images.insert(key, ImageTexture { bind });
        Ok(())
    }
}

/// 画布底色：导出可切成全透明，窗口始终用纸色。
fn clear_color(transparent: bool, canvas: [f32; 4]) -> wgpu::Color {
    if transparent {
        wgpu::Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }
    } else {
        wgpu::Color {
            r: canvas[0] as f64,
            g: canvas[1] as f64,
            b: canvas[2] as f64,
            a: 1.0,
        }
    }
}

struct Prepared {
    camera_bind: wgpu::BindGroup,
    node_bind: wgpu::BindGroup,
    /// 外框/概要底等背景实例，画在连线之前（方案 3.4 第 2 层）
    back_node_bind: wgpu::BindGroup,
    glyph_bind: wgpu::BindGroup,
    atlas_bind: wgpu::BindGroup,
    edge_buffer: wgpu::Buffer,
    /// 节点内嵌图片（M13-04）：每张纹理一批，按纹理顺序各自绑定后绘制。
    image_batches: Vec<ImageBatch>,
    node_count: u32,
    back_node_count: u32,
    glyph_count: u32,
    edge_vertex_count: u32,
    /// 节点图标描边在同一个顶点缓冲里的起点与顶点数（画在节点之上）。
    icon_vertex_first: u32,
    icon_vertex_count: u32,
    stats: RenderStats,
    _keep_alive: Vec<wgpu::Buffer>,
}

/// 同一张图片纹理的所有可见实例，合成一次 draw call。
struct ImageBatch {
    /// 实例缓冲的绑定组（缓冲由绑定组持有，不需要单独保留句柄）。
    bind: wgpu::BindGroup,
    /// 该纹理自己的采样绑定（与实例绑定分开，record 时分别设到 group 1/2）。
    texture: wgpu::BindGroup,
    count: u32,
}

/// 已上传到显存的图片纹理绑定组。
struct ImageTexture {
    bind: wgpu::BindGroup,
}

#[cfg(test)]
mod tests;
