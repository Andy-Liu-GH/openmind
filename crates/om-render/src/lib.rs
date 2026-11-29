//! 画布渲染：wgpu 管线、字形图集、离屏导出与窗口表面绘制。
//!
//! 同一套管线支持两种输出目标：
//! - 离屏纹理 + 像素回读（smoke、PNG 导出）
//! - 窗口表面（交互外壳）
//!
//! 缩放/平移只改视图矩阵，不改布局坐标。

use cosmic_text::CacheKey;
use om_core::{Document, NodeShape, TopicId};
use om_layout::{Layout, LayoutConfig, Rect};
use om_text::{RasterGlyph, TextEngine};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc;
use std::time::Instant;
use wgpu::util::DeviceExt;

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
    /// 圆角半径；下划线形状里表示线条厚度
    radius: f32,
    /// 形状编号，与着色器分支一一对应
    shape: f32,
    _padding: [f32; 2],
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

/// 画布主题（M04-07/09/10）：背景、节点底色、文字、连线颜色一次切换。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub canvas: [f32; 4],
    pub root_fill: [f32; 4],
    pub node_fill: [f32; 4],
    pub text: [f32; 4],
    pub root_text: [f32; 4],
    pub edge: [f32; 4],
}

impl Default for Theme {
    fn default() -> Self {
        Self::THEMES[0].1
    }
}

impl Theme {
    /// 内置主题（M04-07 要求 ≥8 套）：5 套浅色 + 3 套深色。
    /// 色值是按 sRGB 设计后换算出的线性分量，个别数值会撞上 clippy 的常量近似检查。
    #[allow(clippy::approx_constant)]
    pub const THEMES: [(&'static str, Theme); 8] = [
        (
            // 默认主题：色值取自外壳调色板（sRGB → linear 后写入，
            // 画布 #F3F6F1、根节点 #3D7A57、正文 #22302A、连线 #96B09E）
            "海盐",
            Theme {
                canvas: [0.8963, 0.9216, 0.8796, 1.0],
                root_fill: [0.0467, 0.1946, 0.0953, 1.0],
                node_fill: [1.0, 1.0, 1.0, 1.0],
                text: [0.0160, 0.0296, 0.0232, 1.0],
                root_text: [1.0, 1.0, 1.0, 1.0],
                edge: [0.3050, 0.4342, 0.3419, 1.0],
            },
        ),
        (
            "暖沙",
            Theme {
                canvas: [0.98, 0.96, 0.90, 1.0],
                root_fill: [0.52, 0.35, 0.18, 1.0],
                node_fill: [1.0, 0.99, 0.96, 1.0],
                text: [0.22, 0.17, 0.12, 1.0],
                root_text: [1.0, 0.98, 0.94, 1.0],
                edge: [0.62, 0.50, 0.36, 1.0],
            },
        ),
        (
            "薄荷",
            Theme {
                canvas: [0.94, 0.98, 0.94, 1.0],
                root_fill: [0.16, 0.48, 0.35, 1.0],
                node_fill: [1.0, 1.0, 1.0, 1.0],
                text: [0.10, 0.20, 0.15, 1.0],
                root_text: [1.0, 1.0, 1.0, 1.0],
                edge: [0.42, 0.62, 0.52, 1.0],
            },
        ),
        (
            "樱花",
            Theme {
                canvas: [0.99, 0.95, 0.96, 1.0],
                root_fill: [0.62, 0.30, 0.42, 1.0],
                node_fill: [1.0, 1.0, 1.0, 1.0],
                text: [0.26, 0.14, 0.19, 1.0],
                root_text: [1.0, 1.0, 1.0, 1.0],
                edge: [0.72, 0.52, 0.60, 1.0],
            },
        ),
        (
            "靛蓝",
            Theme {
                canvas: [0.94, 0.96, 0.99, 1.0],
                root_fill: [0.24, 0.32, 0.62, 1.0],
                node_fill: [1.0, 1.0, 1.0, 1.0],
                text: [0.12, 0.15, 0.26, 1.0],
                root_text: [1.0, 1.0, 1.0, 1.0],
                edge: [0.48, 0.55, 0.75, 1.0],
            },
        ),
        (
            "深空",
            Theme {
                canvas: [0.10, 0.12, 0.14, 1.0],
                root_fill: [0.20, 0.55, 0.65, 1.0],
                node_fill: [0.17, 0.20, 0.23, 1.0],
                text: [0.90, 0.93, 0.95, 1.0],
                root_text: [1.0, 1.0, 1.0, 1.0],
                edge: [0.42, 0.52, 0.58, 1.0],
            },
        ),
        (
            "午夜蓝",
            Theme {
                canvas: [0.08, 0.10, 0.18, 1.0],
                root_fill: [0.20, 0.40, 0.75, 1.0],
                node_fill: [0.14, 0.17, 0.27, 1.0],
                text: [0.88, 0.91, 0.97, 1.0],
                root_text: [1.0, 1.0, 1.0, 1.0],
                edge: [0.40, 0.48, 0.64, 1.0],
            },
        ),
        (
            "石墨",
            Theme {
                canvas: [0.13, 0.13, 0.13, 1.0],
                root_fill: [0.35, 0.35, 0.35, 1.0],
                node_fill: [0.20, 0.20, 0.20, 1.0],
                text: [0.92, 0.92, 0.92, 1.0],
                root_text: [1.0, 1.0, 1.0, 1.0],
                edge: [0.50, 0.50, 0.50, 1.0],
            },
        ),
    ];
}

#[derive(Clone)]
pub struct RenderOptions {
    pub layout: LayoutConfig,
    pub selected: Option<TopicId>,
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
    pub glyph_instance_count: usize,
    /// 本帧绘制的内嵌图片张数（M13-04），压测与冒烟用它确认图片路径确实跑到。
    pub image_instance_count: usize,
    pub atlas_glyph_count: usize,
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

    /// 离屏渲染并回读像素，用于 smoke 与 PNG 导出。
    pub fn render(
        &mut self,
        document: &Document,
        layout: &Layout,
        text: &mut TextEngine,
        options: RenderOptions,
    ) -> Result<RenderOutput, String> {
        let total_start = Instant::now();
        self.ensure_pipelines(OFFSCREEN_FORMAT)?;
        let view = options.view.unwrap_or_else(|| {
            ViewState::fit(layout.bounds, [options.width as f32, options.height as f32])
        });
        let width = options.width;
        let height = options.height;
        let clear = clear_color(options.transparent, options.theme.canvas);
        let prepared = self.prepare(document, layout, text, options, view)?;

        let target = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: OFFSCREEN_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let row_bytes = width * 4;
        let padded_row_bytes = (row_bytes + 255) & !255;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: (padded_row_bytes * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("canvas"),
            });
        self.record(
            &mut encoder,
            &target_view,
            &prepared,
            OFFSCREEN_FORMAT,
            clear,
        )?;
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row_bytes),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        let gpu_start = Instant::now();
        let (sender, receiver) = mpsc::channel();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        let _ = self.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        receiver
            .recv()
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
        let gpu_wait_ms = gpu_start.elapsed().as_secs_f64() * 1000.0;

        let mapped = readback
            .slice(..)
            .get_mapped_range()
            .map_err(|error| error.to_string())?;
        let mut rgba = Vec::with_capacity((row_bytes * height) as usize);
        for row in mapped.chunks_exact(padded_row_bytes as usize) {
            rgba.extend_from_slice(&row[..row_bytes as usize]);
        }
        drop(mapped);
        readback.unmap();

        let mut stats = prepared.stats;
        stats.gpu_wait_ms = gpu_wait_ms;
        stats.total_ms = total_start.elapsed().as_secs_f64() * 1000.0;
        Ok(RenderOutput {
            width,
            height,
            rgba,
            stats,
        })
    }

    /// 按 `scale` 倍率导出整图：放大布局坐标后分块渲染，再拼成完整像素缓冲。
    ///
    /// 单块受 `max_texture_dimension_2d` 限制，因此 2x/3x 大图不会超过纹理上限。
    pub fn render_scaled(
        &mut self,
        document: &Document,
        layout: &Layout,
        text: &mut TextEngine,
        options: RenderOptions,
        scale: f32,
    ) -> Result<RenderOutput, String> {
        let scale = if scale > 0.0 { scale } else { 1.0 };
        let total_start = Instant::now();
        let full_width = (options.width as f32 * scale).round().max(1.0) as u32;
        let full_height = (options.height as f32 * scale).round().max(1.0) as u32;
        let scaled_layout = scale_layout(layout, scale);
        let base_view = options.view.unwrap_or_else(|| {
            ViewState::fit(
                scaled_layout.bounds,
                [full_width as f32, full_height as f32],
            )
        });
        let tile_limit = self
            .device
            .limits()
            .max_texture_dimension_2d
            .clamp(1, MAX_EXPORT_TILE);
        let mut rgba = vec![0u8; full_width as usize * full_height as usize * 4];
        let mut stats: Option<RenderStats> = None;

        let mut top = 0u32;
        // 布局与视口都已按 scale 放大，相机倍率沿用 base_view.zoom（世界坐标已是放大后的）
        let tile_zoom = base_view.zoom;
        let full_center = [full_width as f32 * 0.5, full_height as f32 * 0.5];
        while top < full_height {
            let tile_height = tile_limit.min(full_height - top);
            let mut left = 0u32;
            while left < full_width {
                let tile_width = tile_limit.min(full_width - left);
                let center = [
                    base_view.center[0]
                        + (left as f32 + tile_width as f32 * 0.5 - full_center[0]) / tile_zoom,
                    base_view.center[1]
                        + (top as f32 + tile_height as f32 * 0.5 - full_center[1]) / tile_zoom,
                ];
                let tile = self.render(
                    document,
                    &scaled_layout,
                    text,
                    RenderOptions {
                        width: tile_width,
                        height: tile_height,
                        view: Some(ViewState::new(tile_zoom, center)),
                        scale,
                        ..options.clone()
                    },
                )?;
                for row in 0..tile_height as usize {
                    let destination =
                        ((top as usize + row) * full_width as usize + left as usize) * 4;
                    let source = row * tile_width as usize * 4;
                    let length = tile_width as usize * 4;
                    rgba[destination..destination + length]
                        .copy_from_slice(&tile.rgba[source..source + length]);
                }
                stats.get_or_insert(tile.stats);
                left += tile_width;
            }
            top += tile_height;
        }

        let mut stats = stats.ok_or_else(|| "empty export".to_owned())?;
        stats.width = full_width;
        stats.height = full_height;
        stats.total_ms = total_start.elapsed().as_secs_f64() * 1000.0;
        Ok(RenderOutput {
            width: full_width,
            height: full_height,
            rgba,
            stats,
        })
    }

    /// 直接画到窗口表面；不做回读，不做 GPU 等待。
    pub fn draw(
        &mut self,
        target: SurfaceTarget<'_>,
        document: &Document,
        layout: &Layout,
        text: &mut TextEngine,
        options: RenderOptions,
        view: ViewState,
    ) -> Result<RenderStats, String> {
        let total_start = Instant::now();
        self.ensure_pipelines(target.format)?;
        let clear = clear_color(options.transparent, options.theme.canvas);
        let prepared = self.prepare(document, layout, text, options, view)?;
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("window frame"),
            });
        self.record(&mut encoder, target.view, &prepared, target.format, clear)?;
        self.queue.submit(Some(encoder.finish()));
        let mut stats = prepared.stats;
        stats.total_ms = total_start.elapsed().as_secs_f64() * 1000.0;
        Ok(stats)
    }

    fn prepare(
        &mut self,
        document: &Document,
        layout: &Layout,
        text: &mut TextEngine,
        options: RenderOptions,
        view: ViewState,
    ) -> Result<Prepared, String> {
        let build_start = Instant::now();
        let scale = if options.scale > 0.0 {
            options.scale
        } else {
            1.0
        };
        let viewport = [options.width as f32, options.height as f32];
        let camera = view_to_camera(view, viewport);
        let visible_world = view.visible_world(viewport);

        // 第 2 层：外框与概要底，先于连线绘制
        let mut back_nodes = Vec::new();
        let mut back_glyphs = Vec::new();
        for boundary in &layout.boundaries {
            if !boundary.rect.intersects(visible_world) {
                continue;
            }
            push_rounded_rect(
                &mut back_nodes,
                boundary.rect,
                [0.36, 0.55, 0.78, 0.10],
                10.0 * scale,
            );
            push_outline(
                &mut back_nodes,
                boundary.rect,
                1.5 * scale,
                [0.36, 0.55, 0.78, 0.45],
            );
            if let Some(element) = document.boundary(boundary.id) {
                if !element.title.trim().is_empty() {
                    push_text_glyphs(
                        &mut self.atlas,
                        text,
                        &element.title,
                        [boundary.rect.x + 8.0 * scale, boundary.rect.y + 3.0 * scale],
                        options.layout.max_text_width,
                        scale,
                        [0.18, 0.34, 0.56, 1.0],
                        false,
                        &mut back_glyphs,
                    );
                }
            }
        }
        for summary in &layout.summaries {
            if !summary.rect.intersects(visible_world) {
                continue;
            }
            let mut summary_fill = options.theme.node_fill;
            summary_fill[3] = 0.92;
            push_rounded_rect(&mut back_nodes, summary.rect, summary_fill, 8.0 * scale);
            let mut summary_edge = options.theme.edge;
            summary_edge[3] = 0.70;
            push_outline(&mut back_nodes, summary.rect, 1.5 * scale, summary_edge);
            let heading = document
                .summary(summary.id)
                .map(|element| element.title.trim().to_owned())
                .unwrap_or_default();
            if !heading.is_empty() {
                push_text_glyphs(
                    &mut self.atlas,
                    text,
                    &heading,
                    [summary.rect.center_x(), summary.rect.center_y()],
                    options.layout.max_text_width,
                    scale,
                    [0.16, 0.36, 0.45, 1.0],
                    true,
                    &mut back_glyphs,
                );
            }
        }
        let visible = layout
            .nodes
            .values()
            .filter(|node| node.rect.intersects(visible_world))
            .collect::<Vec<_>>();

        let mut nodes = Vec::with_capacity(visible.len());
        let mut glyph_instances = Vec::new();
        glyph_instances.extend(back_glyphs);
        // 图片按纹理分组累积，最后统一建缓冲与绑定组（M13-04）
        let mut image_instances: std::collections::BTreeMap<u64, Vec<GlyphInstance>> =
            std::collections::BTreeMap::new();
        for node in &visible {
            let topic = document.topic(node.id).expect("layout topic exists");
            let is_root = node.id == document.root();
            let is_selected = options.selected == Some(node.id);
            let is_highlighted = options.highlight == Some(node.id);
            let shape = shape_code(topic.shape);
            let theme = options.theme;
            let custom_fill = topic.style.fill.as_deref().and_then(parse_hex_color);
            let fill = if is_highlighted {
                [0.72, 0.92, 0.76, 1.0]
            } else if is_selected {
                [1.0, 0.80, 0.32, 1.0]
            } else if shape == shape_code(NodeShape::Underline) {
                // 下划线没有底色，只画一条线
                theme.edge
            } else if let Some(color) = custom_fill {
                color
            } else if is_root {
                theme.root_fill
            } else {
                theme.node_fill
            };
            let radius = match topic.shape {
                NodeShape::Rect | NodeShape::Ellipse | NodeShape::Capsule | NodeShape::Diamond => {
                    0.0
                }
                NodeShape::RoundedRect => 9.0 * scale,
                NodeShape::Underline => 3.0 * scale,
            };
            nodes.push(NodeInstance {
                rect: [node.rect.x, node.rect.y, node.rect.width, node.rect.height],
                color: fill,
                radius,
                shape,
                _padding: [0.0; 2],
            });

            // 自定义字号（M04-03）：布局已按同一倍率放大节点
            let font_scale = topic.style.font_scale.unwrap_or(1.0).clamp(0.5, 3.0);
            let text_layout = text.layout_scaled(
                &topic.title,
                options.layout.max_text_width * scale * font_scale,
                scale * font_scale,
            );
            // 标签在标题下方单独一行（M06-05），布局层为它预留了高度
            let label_text = topic.labels.join(" · ");
            let label_height = if label_text.is_empty() {
                0.0
            } else {
                text.layout_scaled(&label_text, options.layout.max_text_width * scale, scale)
                    .size
                    .height
            };
            let text_x = node.rect.x + options.layout.horizontal_padding * scale;
            // 公式与图片（M13-03/04）跟标题一起竖排成内容块，标签固定在节点底部
            let formula_text = topic
                .formula
                .as_deref()
                .map(om_core::formula_display)
                .filter(|value| !value.is_empty());
            let formula_layout = formula_text.as_ref().map(|value| {
                text.layout_scaled(value, options.layout.max_text_width * scale, scale)
            });
            let image_size = topic
                .image
                .as_ref()
                .and_then(|asset| {
                    asset.display_size(om_layout::IMAGE_MAX_WIDTH, om_layout::IMAGE_MAX_HEIGHT)
                })
                .map(|[width, height]| [width * scale, height * scale]);
            let formula_height = formula_layout
                .as_ref()
                .map(|layout| layout.size.height + om_layout::FORMULA_GAP * scale)
                .unwrap_or(0.0);
            let image_height = image_size
                .map(|size| size[1] + om_layout::IMAGE_GAP * scale)
                .unwrap_or(0.0);
            let block_height = text_layout.size.height + formula_height + image_height;
            let block_top = node.rect.y + (node.rect.height - label_height - block_height) * 0.5;
            // 下划线形状没有深色底，根节点文字也不能再画白色
            let base_color =
                if let Some(custom) = topic.style.text.as_deref().and_then(parse_hex_color) {
                    custom
                } else if is_root && !is_selected && shape != shape_code(NodeShape::Underline) {
                    theme.root_text
                } else {
                    theme.text
                };
            let glyphs = text.rasterize(&text_layout);
            self.atlas.insert_glyphs(&glyphs);
            for glyph in &glyphs {
                if glyph.width == 0 || glyph.height == 0 {
                    continue;
                }
                let Some(uv) = self.atlas.uv((glyph.generation, glyph.cache_key)) else {
                    continue;
                };
                let run = run_at(&topic.runs, glyph.start);
                let color = run
                    .and_then(|run| run.color.as_deref())
                    .and_then(parse_hex_color)
                    .unwrap_or(base_color);
                let rect = [
                    text_x + glyph.x as f32,
                    block_top + glyph.y as f32,
                    glyph.width as f32,
                    glyph.height as f32,
                ];
                glyph_instances.push(GlyphInstance { rect, uv, color });
                // 加粗用横向重描一次模拟，不改排版宽度（M13-02）
                if run.is_some_and(|run| run.bold) {
                    glyph_instances.push(GlyphInstance {
                        rect: [rect[0] + 0.7 * scale, rect[1], rect[2], rect[3]],
                        uv,
                        color,
                    });
                }
            }
            if let Some(layout) = formula_layout {
                let top = block_top + text_layout.size.height + om_layout::FORMULA_GAP * scale;
                // 淡色底框把公式行与标题分开
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: text_x - 4.0 * scale,
                        y: top - 2.0 * scale,
                        width: layout.size.width + 8.0 * scale,
                        height: layout.size.height + 4.0 * scale,
                    },
                    [0.90, 0.92, 0.95, 0.95],
                    4.0 * scale,
                );
                let formula_glyphs = text.rasterize(&layout);
                self.atlas.insert_glyphs(&formula_glyphs);
                for glyph in &formula_glyphs {
                    if glyph.width == 0 || glyph.height == 0 {
                        continue;
                    }
                    let Some(uv) = self.atlas.uv((glyph.generation, glyph.cache_key)) else {
                        continue;
                    };
                    glyph_instances.push(GlyphInstance {
                        rect: [
                            text_x + glyph.x as f32,
                            top + glyph.y as f32,
                            glyph.width as f32,
                            glyph.height as f32,
                        ],
                        uv,
                        color: [0.22, 0.30, 0.42, 1.0],
                    });
                }
            }
            if let (Some(asset), Some(size)) = (topic.image.as_ref(), image_size) {
                let key = image_key(&asset.data);
                if self.ensure_image(key, asset).is_ok() {
                    let top = block_top
                        + text_layout.size.height
                        + formula_height
                        + om_layout::IMAGE_GAP * scale;
                    // 图片留白边，避免和节点边框粘在一起
                    push_rounded_rect(
                        &mut nodes,
                        Rect {
                            x: text_x - 2.0 * scale,
                            y: top - 2.0 * scale,
                            width: size[0] + 4.0 * scale,
                            height: size[1] + 4.0 * scale,
                        },
                        [1.0, 1.0, 1.0, 0.85],
                        3.0 * scale,
                    );
                    image_instances.entry(key).or_default().push(GlyphInstance {
                        rect: [text_x, top, size[0], size[1]],
                        uv: [0.0, 0.0, 1.0, 1.0],
                        color: [1.0, 1.0, 1.0, 1.0],
                    });
                }
            }

            if !label_text.is_empty() {
                push_text_glyphs(
                    &mut self.atlas,
                    text,
                    &label_text,
                    [
                        node.rect.center_x(),
                        node.rect.bottom()
                            - options.layout.vertical_padding * scale
                            - label_height * 0.5,
                    ],
                    options.layout.max_text_width,
                    scale,
                    [0.35, 0.45, 0.55, 1.0],
                    true,
                    &mut glyph_instances,
                );
            }

            // 标记/备注/超链接图标贴在节点右侧预留区（M06-04/03/06）
            let mut cursor = node.rect.right() - options.layout.horizontal_padding * scale;
            if topic.hyperlink.is_some() {
                let slot = om_layout::LINK_ICON_SLOT * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: cursor - slot + 3.0 * scale,
                        y: node.rect.y + options.layout.vertical_padding * scale,
                        width: 6.0 * scale,
                        height: 6.0 * scale,
                    },
                    [0.20, 0.45, 0.80, 1.0],
                    2.0 * scale,
                );
                cursor -= slot;
            }
            if !topic.notes.is_empty() {
                let slot = om_layout::NOTE_ICON_SLOT * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: cursor - slot + 3.0 * scale,
                        y: node.rect.y + options.layout.vertical_padding * scale,
                        width: 7.0 * scale,
                        height: 7.0 * scale,
                    },
                    [0.45, 0.45, 0.45, 1.0],
                    1.0 * scale,
                );
                cursor -= slot;
            }
            for marker in topic.markers.iter().rev() {
                let slot = om_layout::MARKER_SLOT * scale;
                let size = 9.0 * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: cursor - slot * 0.5 - size * 0.5,
                        y: node.rect.y + (node.rect.height - size) * 0.5,
                        width: size,
                        height: size,
                    },
                    marker_color(marker),
                    size * 0.5,
                );
                cursor -= slot;
            }
            // 附件回形针（M13-04）
            if !topic.attachments.is_empty() {
                let slot = om_layout::ATTACH_SLOT * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: cursor - slot + 2.0 * scale,
                        y: node.rect.y + options.layout.vertical_padding * scale,
                        width: 8.0 * scale,
                        height: 4.0 * scale,
                    },
                    [0.55, 0.40, 0.24, 1.0],
                    2.0 * scale,
                );
                cursor -= slot;
            }
            // 图标库（M13-01）：每个图标一个圆底加符号，未知键画灰点兜底
            for icon in topic.icons.iter().rev() {
                let slot = om_layout::ICON_SLOT * scale;
                let center_x = cursor - slot * 0.5;
                let center_y = node.rect.y + node.rect.height * 0.5;
                let radius = 7.5 * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: center_x - radius,
                        y: center_y - radius,
                        width: radius * 2.0,
                        height: radius * 2.0,
                    },
                    [0.94, 0.95, 0.93, 1.0],
                    radius,
                );
                match om_core::icon_glyph(icon) {
                    Some(symbol) => {
                        push_text_glyphs(
                            &mut self.atlas,
                            text,
                            symbol,
                            [center_x, center_y],
                            slot,
                            scale * 0.72,
                            icon_color(icon),
                            true,
                            &mut glyph_instances,
                        );
                    }
                    None => push_rounded_rect(
                        &mut nodes,
                        Rect {
                            x: center_x - 3.0 * scale,
                            y: center_y - 3.0 * scale,
                            width: 6.0 * scale,
                            height: 6.0 * scale,
                        },
                        [0.55, 0.58, 0.60, 1.0],
                        3.0 * scale,
                    ),
                }
                cursor -= slot;
            }
        }

        // 折叠徽标：贴在节点右边缘，只有有子节点的节点才画，点击可收起/展开
        for node in &visible {
            let Some(badge) = layout.collapse_badge(document, node.id) else {
                continue;
            };
            let collapsed = document.topic(node.id).is_some_and(|topic| topic.collapsed);
            // 徽标尺寸由布局层固定，导出放大时以中心为基准同步放大
            let center_x = badge.x + badge.width * 0.5;
            let center_y = badge.y + badge.height * 0.5;
            let badge_width = badge.width * scale;
            let badge_height = badge.height * scale;
            nodes.push(NodeInstance {
                rect: [
                    center_x - badge_width * 0.5,
                    center_y - badge_height * 0.5,
                    badge_width,
                    badge_height,
                ],
                color: if collapsed {
                    [0.16, 0.36, 0.78, 1.0]
                } else {
                    [0.62, 0.72, 0.76, 1.0]
                },
                radius: badge_width * 0.5,
                shape: shape_code(NodeShape::RoundedRect),
                _padding: [0.0; 2],
            });
        }

        if let Some(preedit) = options.preedit.as_ref() {
            if !preedit.text.is_empty() {
                let preedit_layout =
                    text.layout_scaled(&preedit.text, options.layout.max_text_width * scale, scale);
                let glyphs = text.rasterize(&preedit_layout);
                self.atlas.insert_glyphs(&glyphs);
                for glyph in &glyphs {
                    if glyph.width == 0 || glyph.height == 0 {
                        continue;
                    }
                    let Some(uv) = self.atlas.uv((glyph.generation, glyph.cache_key)) else {
                        continue;
                    };
                    glyph_instances.push(GlyphInstance {
                        rect: [
                            preedit.world_anchor[0] + glyph.x as f32,
                            preedit.world_anchor[1] + glyph.y as f32,
                            glyph.width as f32,
                            glyph.height as f32,
                        ],
                        uv,
                        color: [0.16, 0.36, 0.78, 1.0],
                    });
                }
            }
        }

        if let Some(region) = options.selection_box {
            nodes.push(NodeInstance {
                rect: [region.x, region.y, region.width, region.height],
                color: [0.16, 0.36, 0.78, 0.16],
                radius: 0.0,
                shape: shape_code(NodeShape::Rect),
                _padding: [0.0; 2],
            });
        }

        let mut edges = Vec::new();
        for edge in &layout.edges {
            let start = edge.start;
            let geometry = edge.geometry();
            // 端点包围盒完全在视口外就跳过：纵向长文档里绝大多数连线都不可见，
            // 不裁剪会把几十万条线段都塞进 GPU（2 万节点压测里是主要耗时来源）
            let (mut min_x, mut max_x) = (start[0], start[0]);
            let (mut min_y, mut max_y) = (start[1], start[1]);
            let mut grow = |point: [f32; 2]| {
                min_x = min_x.min(point[0]);
                max_x = max_x.max(point[0]);
                min_y = min_y.min(point[1]);
                max_y = max_y.max(point[1]);
            };
            match &geometry {
                om_layout::EdgeGeometry::Cubic {
                    control_1,
                    control_2,
                    end,
                } => {
                    grow(*control_1);
                    grow(*control_2);
                    grow(*end);
                }
                om_layout::EdgeGeometry::Polyline(points) => {
                    for point in points {
                        grow(*point);
                    }
                }
            }
            if max_x < visible_world.x
                || min_x > visible_world.right()
                || max_y < visible_world.y
                || min_y > visible_world.bottom()
            {
                continue;
            }
            match geometry {
                om_layout::EdgeGeometry::Cubic {
                    control_1,
                    control_2,
                    end,
                } => {
                    let mut previous = start;
                    for step in 1..=16 {
                        let t = step as f32 / 16.0;
                        let next = cubic(start, control_1, control_2, end, t);
                        push_segment(&mut edges, previous, next, 2.0 * scale, options.theme.edge);
                        previous = next;
                    }
                }
                om_layout::EdgeGeometry::Polyline(points) => {
                    let mut previous = start;
                    for next in points {
                        push_segment(&mut edges, previous, next, 2.0 * scale, options.theme.edge);
                        previous = next;
                    }
                }
            }
        }
        if let Some(spine) = layout.spine {
            push_segment(
                &mut edges,
                spine.start,
                spine.end,
                2.0 * scale,
                options.theme.edge,
            );
        }
        // 概要引线与联系线：几何全部来自布局 PostProcess
        for summary in &layout.summaries {
            for stem in &summary.stems {
                push_segment(
                    &mut edges,
                    stem[0],
                    stem[1],
                    2.0 * scale,
                    options.theme.edge,
                );
            }
        }
        for relationship in &layout.relationships {
            let mut previous = relationship.start;
            for step in 1..=20 {
                let t = step as f32 / 20.0;
                let next = cubic(
                    relationship.start,
                    relationship.control_1,
                    relationship.control_2,
                    relationship.end,
                    t,
                );
                push_segment(
                    &mut edges,
                    previous,
                    next,
                    2.0 * scale,
                    [0.80, 0.48, 0.24, 1.0],
                );
                previous = next;
            }
            if let Some(element) = document.relationship(relationship.id) {
                if !element.label.trim().is_empty() {
                    push_text_glyphs(
                        &mut self.atlas,
                        text,
                        &element.label,
                        relationship.label_anchor,
                        options.layout.max_text_width,
                        scale,
                        [0.62, 0.34, 0.14, 1.0],
                        true,
                        &mut glyph_instances,
                    );
                }
            }
        }

        // 先上传本帧新增的字形，再建图集绑定与实例缓冲
        self.atlas.flush(&self.device, &self.queue)?;
        let atlas_bind = self.atlas.bind_group(&self.device, &self.texture_layout)?;

        let camera_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("camera"),
                contents: bytemuck::bytes_of(&camera),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let camera_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &self.camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let node_buffer = storage_buffer(
            &self.device,
            &self.queue,
            "nodes",
            bytemuck::cast_slice(&nodes),
        );
        let back_node_buffer = storage_buffer(
            &self.device,
            &self.queue,
            "backdrop nodes",
            bytemuck::cast_slice(&back_nodes),
        );
        let glyph_buffer = storage_buffer(
            &self.device,
            &self.queue,
            "glyphs",
            bytemuck::cast_slice(&glyph_instances),
        );
        let edge_buffer = vertex_buffer(&self.device, &self.queue, bytemuck::cast_slice(&edges));
        let node_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nodes"),
            layout: &self.instance_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: node_buffer.as_entire_binding(),
            }],
        });
        let back_node_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop nodes"),
            layout: &self.instance_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: back_node_buffer.as_entire_binding(),
            }],
        });
        let glyph_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyphs"),
            layout: &self.instance_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: glyph_buffer.as_entire_binding(),
            }],
        });

        // 图片：每张纹理一批实例，纹理绑定取自缓存
        let mut image_batches = Vec::with_capacity(image_instances.len());
        for (key, instances) in &image_instances {
            let Some(texture) = self.images.get(key) else {
                continue;
            };
            let buffer = storage_buffer(
                &self.device,
                &self.queue,
                "images",
                bytemuck::cast_slice(instances),
            );
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("image instances"),
                layout: &self.instance_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            image_batches.push(ImageBatch {
                bind,
                count: instances.len() as u32,
                texture: texture.bind.clone(),
            });
        }

        Ok(Prepared {
            camera_bind,
            node_bind,
            back_node_bind,
            glyph_bind,
            atlas_bind,
            edge_buffer,
            image_batches,
            node_count: nodes.len() as u32,
            back_node_count: back_nodes.len() as u32,
            glyph_count: glyph_instances.len() as u32,
            edge_vertex_count: edges.len() as u32,
            stats: RenderStats {
                adapter: self.adapter.clone(),
                backend: self.backend.clone(),
                width: options.width,
                height: options.height,
                world_node_count: layout.nodes.len(),
                visible_node_count: visible.len(),
                edge_vertex_count: edges.len(),
                glyph_instance_count: glyph_instances.len(),
                image_instance_count: image_instances.values().map(Vec::len).sum(),
                atlas_glyph_count: self.atlas.entry_count(),
                font_generation: text.generation(),
                camera_scale: view.zoom,
                build_ms: build_start.elapsed().as_secs_f64() * 1000.0,
                gpu_wait_ms: 0.0,
                total_ms: 0.0,
            },
            _keep_alive: vec![node_buffer, back_node_buffer, glyph_buffer],
        })
    }

    fn record(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        prepared: &Prepared,
        format: wgpu::TextureFormat,
        clear: wgpu::Color,
    ) -> Result<(), String> {
        let pipelines = self
            .pipelines
            .get(&format)
            .ok_or_else(|| format!("no pipeline prepared for {format:?}"))?;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mind map"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        if prepared.back_node_count > 0 {
            pass.set_pipeline(&pipelines.node);
            pass.set_bind_group(0, &prepared.camera_bind, &[]);
            pass.set_bind_group(1, &prepared.back_node_bind, &[]);
            pass.draw(0..6, 0..prepared.back_node_count);
        }
        if prepared.edge_vertex_count > 0 {
            pass.set_pipeline(&pipelines.edge);
            pass.set_bind_group(0, &prepared.camera_bind, &[]);
            pass.set_vertex_buffer(0, prepared.edge_buffer.slice(..));
            pass.draw(0..prepared.edge_vertex_count, 0..1);
        }
        if prepared.node_count > 0 {
            pass.set_pipeline(&pipelines.node);
            pass.set_bind_group(0, &prepared.camera_bind, &[]);
            pass.set_bind_group(1, &prepared.node_bind, &[]);
            pass.draw(0..6, 0..prepared.node_count);
        }
        // 图片画在节点底色之上、字形之下（M13-04）
        if !prepared.image_batches.is_empty() {
            pass.set_pipeline(&pipelines.image);
            pass.set_bind_group(0, &prepared.camera_bind, &[]);
            for batch in &prepared.image_batches {
                if batch.count == 0 {
                    continue;
                }
                pass.set_bind_group(1, &batch.texture, &[]);
                pass.set_bind_group(2, &batch.bind, &[]);
                pass.draw(0..6, 0..batch.count);
            }
        }
        if prepared.glyph_count > 0 {
            pass.set_pipeline(&pipelines.glyph);
            pass.set_bind_group(0, &prepared.camera_bind, &[]);
            pass.set_bind_group(1, &prepared.atlas_bind, &[]);
            pass.set_bind_group(2, &prepared.glyph_bind, &[]);
            pass.draw(0..6, 0..prepared.glyph_count);
        }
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

/// 把布局坐标整体放大；字号、内边距、线宽、徽标等衍生尺寸在 `prepare` 里按 `scale` 处理。
fn scale_layout(layout: &Layout, scale: f32) -> Layout {
    let scale_rect = |rect: Rect| Rect {
        x: rect.x * scale,
        y: rect.y * scale,
        width: rect.width * scale,
        height: rect.height * scale,
    };
    Layout {
        nodes: layout
            .nodes
            .iter()
            .map(|(id, node)| {
                (
                    *id,
                    om_layout::LayoutNode {
                        id: node.id,
                        rect: scale_rect(node.rect),
                        subtree_bounds: scale_rect(node.subtree_bounds),
                        children_layout: node.children_layout,
                        shape: node.shape,
                    },
                )
            })
            .collect(),
        edges: layout
            .edges
            .iter()
            .map(|edge| om_layout::LayoutEdge {
                from: edge.from,
                to: edge.to,
                start: [edge.start[0] * scale, edge.start[1] * scale],
                end: [edge.end[0] * scale, edge.end[1] * scale],
                routing: edge.routing,
            })
            .collect(),
        bounds: scale_rect(layout.bounds),
        kind: layout.kind,
        spine: layout.spine.map(|spine| om_layout::Spine {
            start: [spine.start[0] * scale, spine.start[1] * scale],
            end: [spine.end[0] * scale, spine.end[1] * scale],
        }),
        boundaries: layout
            .boundaries
            .iter()
            .map(|boundary| om_layout::LayoutBoundary {
                id: boundary.id,
                topic: boundary.topic,
                rect: scale_rect(boundary.rect),
            })
            .collect(),
        relationships: layout
            .relationships
            .iter()
            .map(|relationship| om_layout::LayoutRelationship {
                id: relationship.id,
                from: relationship.from,
                to: relationship.to,
                start: [relationship.start[0] * scale, relationship.start[1] * scale],
                end: [relationship.end[0] * scale, relationship.end[1] * scale],
                control_1: [
                    relationship.control_1[0] * scale,
                    relationship.control_1[1] * scale,
                ],
                control_2: [
                    relationship.control_2[0] * scale,
                    relationship.control_2[1] * scale,
                ],
                label_anchor: [
                    relationship.label_anchor[0] * scale,
                    relationship.label_anchor[1] * scale,
                ],
            })
            .collect(),
        summaries: layout
            .summaries
            .iter()
            .map(|summary| om_layout::LayoutSummary {
                id: summary.id,
                parent: summary.parent,
                children: summary.children.clone(),
                rect: scale_rect(summary.rect),
                stems: summary
                    .stems
                    .iter()
                    .map(|stem| {
                        [
                            [stem[0][0] * scale, stem[0][1] * scale],
                            [stem[1][0] * scale, stem[1][1] * scale],
                        ]
                    })
                    .collect(),
            })
            .collect(),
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

/// CPU 侧字形图集：只上传本帧新增区域，窗口连续绘制时后续帧几乎零上传。
struct GlyphAtlas {
    pixels: Vec<u8>,
    entries: HashMap<(u64, CacheKey), AtlasRegion>,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    dirty: Option<DirtyRect>,
    gpu: Option<AtlasGpu>,
}

struct AtlasRegion {
    uv: [f32; 4],
}

#[derive(Clone, Copy)]
struct DirtyRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

impl DirtyRect {
    fn merge(self, x: u32, y: u32, width: u32, height: u32) -> Self {
        let left = self.x.min(x);
        let top = self.y.min(y);
        let right = (self.x + self.width).max(x + width);
        let bottom = (self.y + self.height).max(y + height);
        Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }
}

struct AtlasGpu {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    sampler: wgpu::Sampler,
    bind_group: Option<wgpu::BindGroup>,
}

impl GlyphAtlas {
    fn new() -> Self {
        Self {
            pixels: vec![0; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize],
            entries: HashMap::new(),
            cursor_x: 1,
            cursor_y: 1,
            row_height: 0,
            dirty: None,
            gpu: None,
        }
    }

    fn entry_count(&self) -> usize {
        self.entries.len()
    }

    fn uv(&self, key: (u64, CacheKey)) -> Option<[f32; 4]> {
        self.entries.get(&key).map(|region| region.uv)
    }

    fn insert_glyphs(&mut self, glyphs: &[RasterGlyph]) {
        for glyph in glyphs {
            self.insert(glyph);
        }
    }

    fn insert(&mut self, glyph: &RasterGlyph) {
        let key = (glyph.generation, glyph.cache_key);
        if self.entries.contains_key(&key) {
            return;
        }
        if glyph.width == 0 || glyph.height == 0 {
            return;
        }
        if self.cursor_x + glyph.width + 1 > ATLAS_SIZE {
            self.cursor_x = 1;
            self.cursor_y += self.row_height + 1;
            self.row_height = 0;
        }
        if self.cursor_y + glyph.height + 1 > ATLAS_SIZE {
            // 图集耗尽：直接丢弃该字形，避免整帧失败
            return;
        }
        let x = self.cursor_x;
        let y = self.cursor_y;
        for row in 0..glyph.height {
            for column in 0..glyph.width {
                let source = (row * glyph.width + column) as usize;
                let target = (((y + row) * ATLAS_SIZE + x + column) * 4) as usize;
                self.pixels[target] = 255;
                self.pixels[target + 1] = 255;
                self.pixels[target + 2] = 255;
                self.pixels[target + 3] = glyph.alpha[source];
            }
        }
        self.cursor_x += glyph.width + 1;
        self.row_height = self.row_height.max(glyph.height);
        self.entries.insert(
            key,
            AtlasRegion {
                uv: [
                    x as f32 / ATLAS_SIZE as f32,
                    y as f32 / ATLAS_SIZE as f32,
                    glyph.width as f32 / ATLAS_SIZE as f32,
                    glyph.height as f32 / ATLAS_SIZE as f32,
                ],
            },
        );
        self.dirty = Some(match self.dirty {
            None => DirtyRect {
                x,
                y,
                width: glyph.width,
                height: glyph.height,
            },
            Some(rect) => rect.merge(x, y, glyph.width, glyph.height),
        });
    }

    fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        if self.gpu.is_none() {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("glyph atlas"),
                size: wgpu::Extent3d {
                    width: ATLAS_SIZE,
                    height: ATLAS_SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("glyph sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            self.gpu = Some(AtlasGpu {
                texture,
                view,
                sampler,
                bind_group: None,
            });
        }

        let Some(dirty) = self.dirty.take() else {
            return Ok(());
        };
        let gpu = self.gpu.as_ref().expect("atlas gpu exists");
        let row_bytes = dirty.width as usize * 4;
        let mut region = Vec::with_capacity(row_bytes * dirty.height as usize);
        for row in 0..dirty.height {
            let start = (((dirty.y + row) * ATLAS_SIZE + dirty.x) * 4) as usize;
            region.extend_from_slice(&self.pixels[start..start + row_bytes]);
        }
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &gpu.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: dirty.x,
                    y: dirty.y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &region,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(dirty.width * 4),
                rows_per_image: Some(dirty.height),
            },
            wgpu::Extent3d {
                width: dirty.width,
                height: dirty.height,
                depth_or_array_layers: 1,
            },
        );
        Ok(())
    }

    fn bind_group(
        &mut self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
    ) -> Result<wgpu::BindGroup, String> {
        let gpu = self
            .gpu
            .as_mut()
            .ok_or_else(|| "atlas not uploaded".to_owned())?;
        if let Some(bind_group) = gpu.bind_group.as_ref() {
            return Ok(bind_group.clone());
        }
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyph atlas"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&gpu.view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&gpu.sampler),
                },
            ],
        });
        gpu.bind_group = Some(bind_group.clone());
        Ok(bind_group)
    }
}

fn storage_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    bytes: &[u8],
) -> wgpu::Buffer {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: bytes.len().max(4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    if !bytes.is_empty() {
        queue.write_buffer(&buffer, 0, bytes);
    }
    buffer
}

fn vertex_buffer(device: &wgpu::Device, queue: &wgpu::Queue, bytes: &[u8]) -> wgpu::Buffer {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("edges"),
        size: bytes.len().max(4) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    if !bytes.is_empty() {
        queue.write_buffer(&buffer, 0, bytes);
    }
    buffer
}

fn cubic(start: [f32; 2], c1: [f32; 2], c2: [f32; 2], end: [f32; 2], t: f32) -> [f32; 2] {
    let u = 1.0 - t;
    let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    [
        start[0] * weights[0] + c1[0] * weights[1] + c2[0] * weights[2] + end[0] * weights[3],
        start[1] * weights[0] + c1[1] * weights[1] + c2[1] * weights[2] + end[1] * weights[3],
    ]
}

fn push_segment(
    output: &mut Vec<EdgeVertex>,
    start: [f32; 2],
    end: [f32; 2],
    width: f32,
    color: [f32; 4],
) {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let length = (dx * dx + dy * dy).sqrt().max(0.0001);
    let nx = -dy / length * width * 0.5;
    let ny = dx / length * width * 0.5;
    let points = [
        [start[0] + nx, start[1] + ny],
        [start[0] - nx, start[1] - ny],
        [end[0] + nx, end[1] + ny],
        [end[0] - nx, end[1] - ny],
    ];
    for position in [
        points[0], points[1], points[2], points[2], points[1], points[3],
    ] {
        output.push(EdgeVertex { position, color });
    }
}

/// 解析 `#RRGGBB`；格式不对时返回 None，节点退回主题色。
/// 文档里写的是 sRGB 色值，渲染管线按线性空间混合，这里直接换算成线性分量，
/// 否则用户选的颜色会被整体提亮（`#ffcc00` 会显示成偏白的浅黄）。
fn parse_hex_color(value: &str) -> Option<[f32; 4]> {
    let value = value.trim().trim_start_matches('#');
    if value.len() != 6 {
        return None;
    }
    let red = u8::from_str_radix(&value[0..2], 16).ok()?;
    let green = u8::from_str_radix(&value[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&value[4..6], 16).ok()?;
    Some([
        srgb_to_linear(red as f32 / 255.0),
        srgb_to_linear(green as f32 / 255.0),
        srgb_to_linear(blue as f32 / 255.0),
        1.0,
    ])
}

/// sRGB 分量（0..=1）→ 线性分量，供顶点色/清屏色使用。
pub fn srgb_to_linear(component: f32) -> f32 {
    if component <= 0.04045 {
        component / 12.92
    } else {
        ((component + 0.055) / 1.055).powf(2.4)
    }
}

/// 标记颜色（M06-04）：键名由 om-core 的 MARKER_PRESETS 定义，未知键用灰色兜底。
fn marker_color(marker: &str) -> [f32; 4] {
    match marker {
        "priority-1" => [0.85, 0.22, 0.22, 1.0],
        "priority-2" => [0.95, 0.60, 0.12, 1.0],
        "priority-3" => [0.90, 0.80, 0.20, 1.0],
        "progress-0" => [0.60, 0.65, 0.70, 1.0],
        "progress-50" => [0.30, 0.60, 0.85, 1.0],
        "progress-100" => [0.25, 0.70, 0.40, 1.0],
        "flag" => [0.60, 0.35, 0.80, 1.0],
        "star" => [0.95, 0.70, 0.15, 1.0],
        _ => [0.50, 0.50, 0.50, 1.0],
    }
}

fn push_rounded_rect(output: &mut Vec<NodeInstance>, rect: Rect, color: [f32; 4], radius: f32) {
    output.push(NodeInstance {
        rect: [rect.x, rect.y, rect.width, rect.height],
        color,
        radius,
        shape: shape_code(NodeShape::RoundedRect),
        _padding: [0.0; 2],
    });
}

/// 用四条细矩形拼出外框/概要底描边；节点管线没有描边参数。
fn push_outline(output: &mut Vec<NodeInstance>, rect: Rect, thickness: f32, color: [f32; 4]) {
    let bars = [
        Rect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: thickness,
        },
        Rect {
            x: rect.x,
            y: rect.bottom() - thickness,
            width: rect.width,
            height: thickness,
        },
        Rect {
            x: rect.x,
            y: rect.y,
            width: thickness,
            height: rect.height,
        },
        Rect {
            x: rect.right() - thickness,
            y: rect.y,
            width: thickness,
            height: rect.height,
        },
    ];
    for bar in bars {
        output.push(NodeInstance {
            rect: [bar.x, bar.y, bar.width, bar.height],
            color,
            radius: 0.0,
            shape: shape_code(NodeShape::Rect),
            _padding: [0.0; 2],
        });
    }
}

/// 把一段文字取成字形实例；`centered` 时锚点是文字中心，否则是左上角。
#[allow(clippy::too_many_arguments)]
fn push_text_glyphs(
    atlas: &mut GlyphAtlas,
    text: &mut TextEngine,
    value: &str,
    anchor: [f32; 2],
    max_width: f32,
    scale: f32,
    color: [f32; 4],
    centered: bool,
    output: &mut Vec<GlyphInstance>,
) {
    let layout = text.layout_scaled(value, max_width * scale, scale);
    let x = if centered {
        anchor[0] - layout.size.width * 0.5
    } else {
        anchor[0]
    };
    let y = if centered {
        anchor[1] - layout.size.height * 0.5
    } else {
        anchor[1]
    };
    let glyphs = text.rasterize(&layout);
    atlas.insert_glyphs(&glyphs);
    for glyph in &glyphs {
        if glyph.width == 0 || glyph.height == 0 {
            continue;
        }
        let Some(uv) = atlas.uv((glyph.generation, glyph.cache_key)) else {
            continue;
        };
        output.push(GlyphInstance {
            rect: [
                x + glyph.x as f32,
                y + glyph.y as f32,
                glyph.width as f32,
                glyph.height as f32,
            ],
            uv,
            color,
        });
    }
}

/// 图片内容哈希：同一张图被多个节点引用时只上传一次纹理（M13-04）。
fn image_key(data: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}

/// 取富文本 run 在某个字节偏移上的样式；区间不重叠，线性查找足够。
fn run_at(runs: &[om_core::TextRun], offset: usize) -> Option<&om_core::TextRun> {
    runs.iter().find(|run| run.covers(offset))
}

/// 图标颜色：按预设键给固定配色，未知键用灰色。
fn icon_color(key: &str) -> [f32; 4] {
    match key {
        "star" | "pin" => [0.95, 0.68, 0.12, 1.0],
        "check" => [0.18, 0.62, 0.32, 1.0],
        "cross" | "warn" => [0.80, 0.24, 0.20, 1.0],
        "heart" => [0.85, 0.25, 0.42, 1.0],
        "idea" | "flag" => [0.24, 0.45, 0.80, 1.0],
        "clock" | "sun" => [0.90, 0.55, 0.10, 1.0],
        "mail" => [0.30, 0.42, 0.62, 1.0],
        _ => [0.42, 0.46, 0.50, 1.0],
    }
}

fn create_node_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    camera: &wgpu::BindGroupLayout,
    instances: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("node shader"),
        source: wgpu::ShaderSource::Wgsl(NODE_WGSL.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("node pipeline"),
        bind_group_layouts: &[Some(camera), Some(instances)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("nodes"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_image_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    camera: &wgpu::BindGroupLayout,
    instances: &wgpu::BindGroupLayout,
    texture: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("image shader"),
        source: wgpu::ShaderSource::Wgsl(IMAGE_WGSL.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("image pipeline"),
        bind_group_layouts: &[Some(camera), Some(texture), Some(instances)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("images"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_glyph_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    camera: &wgpu::BindGroupLayout,
    instances: &wgpu::BindGroupLayout,
    texture: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("glyph shader"),
        source: wgpu::ShaderSource::Wgsl(GLYPH_WGSL.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("glyph pipeline"),
        bind_group_layouts: &[Some(camera), Some(texture), Some(instances)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("glyphs"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn create_edge_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    camera: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("edge shader"),
        source: wgpu::ShaderSource::Wgsl(EDGE_WGSL.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("edge pipeline"),
        bind_group_layouts: &[Some(camera)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("edges"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<EdgeVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x2,
                    },
                    wgpu::VertexAttribute {
                        offset: 8,
                        shader_location: 1,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                ],
            })],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

const NODE_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
struct Instance { rect: vec4<f32>, color: vec4<f32>, radius: f32, shape: f32, p0: f32, p1: f32 };
@group(1) @binding(0) var<storage, read> instances: array<Instance>;
struct VertexOutput {
  @builtin(position) position: vec4<f32>,
  @location(0) local: vec2<f32>,
  @location(1) size: vec2<f32>,
  @location(2) color: vec4<f32>,
  @location(3) radius: f32,
  @location(4) shape: f32,
};
fn to_clip(point: vec2<f32>) -> vec2<f32> {
  let scaled = (point - cam.offset) * cam.scale;
  let normalized = scaled / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(normalized.x, -normalized.y);
}
@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> VertexOutput {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0)
  );
  let corner = corners[vertex];
  let instance = instances[index];
  var output: VertexOutput;
  output.position = vec4<f32>(to_clip(instance.rect.xy + corner * instance.rect.zw), 0.0, 1.0);
  output.local = corner;
  output.size = instance.rect.zw * cam.scale;
  output.color = instance.color;
  output.radius = instance.radius * cam.scale.x;
  output.shape = instance.shape;
  return output;
}
fn sd_box(point: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
  let r = min(radius, min(half_size.x, half_size.y));
  let q = abs(point) - (half_size - vec2<f32>(r));
  return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
  let half_size = input.size * 0.5;
  let point = (input.local - vec2<f32>(0.5)) * input.size;
  let shape = u32(input.shape + 0.5);
  var distance: f32;
  if (shape == 2u) {
    // 椭圆：归一化后到单位圆的距离，再按短半轴换回像素
    let normalized = point / max(half_size, vec2<f32>(1.0));
    distance = (length(normalized) - 1.0) * min(half_size.x, half_size.y);
  } else if (shape == 4u) {
    // 菱形：|x|/a + |y|/b = 1，按到斜边的距离做抗锯齿
    let a = max(half_size.x, 1.0);
    let b = max(half_size.y, 1.0);
    distance = (abs(point.x) * b + abs(point.y) * a - a * b) / sqrt(a * a + b * b);
  } else if (shape == 5u) {
    // 下划线：只保留底部一条线，radius 当线宽
    let thickness = max(input.radius, 1.0);
    let bar_center = vec2<f32>(0.0, half_size.y - thickness * 0.5);
    let q = abs(point - bar_center) - vec2<f32>(half_size.x, thickness * 0.5);
    distance = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0);
  } else if (shape == 3u) {
    // 胶囊：圆角半径取短半轴
    distance = sd_box(point, half_size, min(half_size.x, half_size.y));
  } else {
    distance = sd_box(point, half_size, input.radius);
  }
  let alpha = 1.0 - smoothstep(-1.0, 1.0, distance);
  return vec4<f32>(input.color.rgb, input.color.a * alpha);
}
"#;

const GLYPH_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;
struct Instance { rect: vec4<f32>, uv: vec4<f32>, color: vec4<f32> };
@group(2) @binding(0) var<storage, read> instances: array<Instance>;
struct VertexOutput {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};
fn to_clip(point: vec2<f32>) -> vec2<f32> {
  let scaled = (point - cam.offset) * cam.scale;
  let normalized = scaled / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(normalized.x, -normalized.y);
}
@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> VertexOutput {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0)
  );
  let corner = corners[vertex];
  let instance = instances[index];
  var output: VertexOutput;
  output.position = vec4<f32>(to_clip(instance.rect.xy + corner * instance.rect.zw), 0.0, 1.0);
  output.uv = instance.uv.xy + corner * instance.uv.zw;
  output.color = instance.color;
  return output;
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
  let coverage = textureSample(atlas, atlas_sampler, input.uv).a;
  return vec4<f32>(input.color.rgb, input.color.a * coverage);
}
"#;

const IMAGE_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var picture_sampler: sampler;
struct Instance { rect: vec4<f32>, uv: vec4<f32>, color: vec4<f32> };
@group(2) @binding(0) var<storage, read> instances: array<Instance>;
struct VertexOutput {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};
fn to_clip(point: vec2<f32>) -> vec2<f32> {
  let scaled = (point - cam.offset) * cam.scale;
  let normalized = scaled / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(normalized.x, -normalized.y);
}
@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> VertexOutput {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0)
  );
  let corner = corners[vertex];
  let instance = instances[index];
  var output: VertexOutput;
  output.position = vec4<f32>(to_clip(instance.rect.xy + corner * instance.rect.zw), 0.0, 1.0);
  output.uv = instance.uv.xy + corner * instance.uv.zw;
  output.color = instance.color;
  return output;
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
  let sample = textureSample(picture, picture_sampler, input.uv);
  return vec4<f32>(sample.rgb, sample.a * input.color.a);
}
"#;

const EDGE_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
struct VertexInput { @location(0) position: vec2<f32>, @location(1) color: vec4<f32> };
struct VertexOutput { @builtin(position) position: vec4<f32>, @location(0) color: vec4<f32> };
fn to_clip(point: vec2<f32>) -> vec2<f32> {
  let scaled = (point - cam.offset) * cam.scale;
  let normalized = scaled / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(normalized.x, -normalized.y);
}
@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
  var output: VertexOutput;
  output.position = vec4<f32>(to_clip(input.position), 0.0, 1.0);
  output.color = input.color;
  return output;
}
@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> { return input.color; }
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use om_layout::Rect;

    #[test]
    fn fit_centers_bounds_without_exceeding_100_percent() {
        let bounds = Rect {
            x: 0.0,
            y: 0.0,
            width: 400.0,
            height: 200.0,
        };
        let view = ViewState::fit(bounds, [1400.0, 900.0]);
        assert_eq!(view.zoom, 1.0);
        assert_eq!(view.center, [200.0, 100.0]);

        let big = Rect {
            x: 0.0,
            y: 0.0,
            width: 2800.0,
            height: 1800.0,
        };
        let view = ViewState::fit(big, [1400.0, 900.0]);
        assert!(view.zoom < 1.0);
        assert!(view.zoom > 0.4);
    }

    #[test]
    fn zoom_keeps_world_anchor_at_same_screen_position() {
        let viewport = [1200.0, 800.0];
        let mut view = ViewState::new(1.0, [100.0, 100.0]);
        let anchor_screen = [420.0, 260.0];
        let anchor_world = view.screen_to_world(anchor_screen, viewport);

        view.zoom_at(1.75, anchor_world);
        let after = view.world_to_screen(anchor_world, viewport);
        assert!((after[0] - anchor_screen[0]).abs() < 0.01);
        assert!((after[1] - anchor_screen[1]).abs() < 0.01);
        assert!((view.zoom - 1.75).abs() < 0.0001);
    }

    #[test]
    fn zoom_is_clamped_to_supported_range() {
        let mut view = ViewState::new(1.0, [0.0, 0.0]);
        for _ in 0..100 {
            view.zoom_at(2.0, [0.0, 0.0]);
        }
        assert_eq!(view.zoom, MAX_ZOOM);
        for _ in 0..200 {
            view.zoom_at(0.5, [0.0, 0.0]);
        }
        assert_eq!(view.zoom, MIN_ZOOM);
    }

    #[test]
    fn pan_moves_content_with_pointer() {
        let viewport = [1000.0, 600.0];
        let mut view = ViewState::new(2.0, [0.0, 0.0]);
        let world = view.screen_to_world([500.0, 300.0], viewport);
        view.pan_by_screen([50.0, -20.0]);
        let after = view.world_to_screen(world, viewport);
        assert!((after[0] - 550.0).abs() < 0.01);
        assert!((after[1] - 280.0).abs() < 0.01);
    }

    #[test]
    fn hex_colors_and_themes_are_parsed() {
        assert_eq!(parse_hex_color("#ffffff"), Some([1.0, 1.0, 1.0, 1.0]));
        assert!(parse_hex_color("ff").is_none());
        assert!(parse_hex_color("#gggggg").is_none());
        assert_eq!(Theme::THEMES.len(), 8);
        // 深色主题画布明显比浅色暗
        let dark = Theme::THEMES[5].1;
        assert!(dark.canvas[0] < Theme::default().canvas[0]);
    }

    #[test]
    fn visible_world_matches_viewport_extent() {
        let viewport = [1000.0, 500.0];
        let view = ViewState::new(2.0, [10.0, 20.0]);
        let world = view.visible_world(viewport);
        assert!((world.width - 500.0).abs() < 0.01);
        assert!((world.height - 250.0).abs() < 0.01);
        assert!((world.x - (10.0 - 250.0)).abs() < 0.01);
        assert!((world.y - (20.0 - 125.0)).abs() < 0.01);
    }

    #[test]
    fn stitched_export_matches_single_pass_render() {
        let mut editor = om_core::DocumentEditor::new("根");
        let root = editor.document().root();
        for index in 0..6 {
            editor
                .insert_topic(root, format!("分支 {index}"))
                .expect("插入分支");
        }
        let mut text = TextEngine::new_embedded();
        let layout =
            om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
        let Ok(mut renderer) = Renderer::new() else {
            return;
        };
        let center = [
            layout.bounds.x + layout.bounds.width * 0.5,
            layout.bounds.y + layout.bounds.height * 0.5,
        ];
        let view = ViewState::new(1.0, center);
        // 宽度 2400 会跨过 2048 的瓦片边界，与一次性渲染逐像素比对
        let options = RenderOptions {
            layout: LayoutConfig::default(),
            selected: None,
            width: 2400,
            height: 600,
            view: Some(view),
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: false,
            scale: 1.0,
            theme: Theme::default(),
        };
        let single = renderer
            .render(editor.document(), &layout, &mut text, options.clone())
            .expect("单次渲染");
        let stitched = renderer
            .render_scaled(editor.document(), &layout, &mut text, options, 1.0)
            .expect("分块渲染");
        assert_eq!((stitched.width, stitched.height), (2400, 600));
        let mut worst = 0i32;
        for (left, right) in single.rgba.iter().zip(stitched.rgba.iter()) {
            worst = worst.max((*left as i32 - *right as i32).abs());
        }
        assert!(worst <= 2, "拼接与单次渲染最大差值 {worst}");
    }

    #[test]
    fn scaled_export_stitches_tiles_into_full_size_image() {
        let mut editor = om_core::DocumentEditor::new("根");
        let root = editor.document().root();
        for index in 0..6 {
            editor
                .insert_topic(root, format!("分支 {index}"))
                .expect("插入分支");
        }
        let mut text = TextEngine::new_embedded();
        let layout =
            om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
        // 没有 GPU 的环境直接跳过，不把渲染能力差异变成测试失败
        let Ok(mut renderer) = Renderer::new() else {
            return;
        };
        // 放大到 2.5 倍并居中到内容，让内容跨过 2048 的瓦片边界，验证拼接确实发生
        let center = [
            layout.bounds.x + layout.bounds.width * 0.5,
            layout.bounds.y + layout.bounds.height * 0.5,
        ];
        let output = renderer
            .render_scaled(
                editor.document(),
                &layout,
                &mut text,
                RenderOptions {
                    layout: LayoutConfig::default(),
                    selected: None,
                    width: 800,
                    height: 300,
                    view: Some(ViewState::new(2.5, center)),
                    preedit: None,
                    highlight: None,
                    selection_box: None,
                    transparent: false,
                    scale: 3.0,
                    theme: Theme::default(),
                },
                3.0,
            )
            .expect("分块导出");
        assert_eq!((output.width, output.height), (2400, 900));
        assert!(output.non_background_pixel_ratio() > 0.001);
        // 背景色直接取左上角像素，避免把主题画布色写死在断言里
        let background = [output.rgba[0], output.rgba[1], output.rgba[2]];
        // 第二块瓦片（x >= 2048）必须有内容像素，说明确实拼接了多块
        let right_tile = output
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(index, pixel)| {
                *index % output.width as usize >= 2048
                    && (pixel[0] as i32 - background[0] as i32).abs()
                        + (pixel[1] as i32 - background[1] as i32).abs()
                        + (pixel[2] as i32 - background[2] as i32).abs()
                        > 12
            })
            .count();
        assert!(right_tile > 100, "right_tile={right_tile}");
    }
}
