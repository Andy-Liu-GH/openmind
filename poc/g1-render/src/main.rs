//! G1：wgpu 画布渲染吞吐
//!
//! 用离屏 1080p 纹理跑真实的三类绘制（节点 SDF 圆角矩形、glyph 图集采样、连线三角带），
//! 全部节点都在视口内 —— 这是填充率最坏情况。
//!
//! 要回答：5000 节点能不能稳定 60FPS（≤16.6ms/帧），20000 节点能不能 30FPS。

use poc_common::{mem, seed, stats};
use std::time::Instant;
use wgpu::util::DeviceExt;

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Camera {
    scale: [f32; 2],
    offset: [f32; 2],
    viewport: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct NodeInst {
    rect: [f32; 4],
    color: [f32; 4],
    radius: f32,
    _p: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlyphInst {
    rect: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct EdgeVert {
    pos: [f32; 2],
    color: [f32; 4],
}

const NODE_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;

struct Inst { rect: vec4<f32>, color: vec4<f32>, radius: f32, p0: f32, p1: f32, p2: f32 };
@group(1) @binding(0) var<storage, read> insts: array<Inst>;

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) local: vec2<f32>,
  @location(1) size: vec2<f32>,
  @location(2) color: vec4<f32>,
  @location(3) radius: f32,
};

fn to_clip(p: vec2<f32>) -> vec2<f32> {
  let s = (p - cam.offset) * cam.scale;
  let n = s / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(n.x, -n.y);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0)
  );
  let c = corners[vi];
  let inst = insts[ii];
  let world = inst.rect.xy + c * inst.rect.zw;
  var o: VsOut;
  o.pos = vec4<f32>(to_clip(world), 0.0, 1.0);
  o.local = c;
  o.size = inst.rect.zw * cam.scale;
  o.color = inst.color;
  o.radius = inst.radius * cam.scale.x;
  return o;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let half = in.size * 0.5;
  let p = (in.local - vec2<f32>(0.5)) * in.size;
  let r = min(in.radius, min(half.x, half.y));
  let q = abs(p) - (half - vec2<f32>(r));
  let d = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
  let a = 1.0 - smoothstep(-1.0, 1.0, d);
  return vec4<f32>(in.color.rgb, in.color.a * a);
}
"#;

const GLYPH_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var atlas: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct Inst { rect: vec4<f32>, uv: vec4<f32>, color: vec4<f32> };
@group(2) @binding(0) var<storage, read> insts: array<Inst>;

struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
  @location(1) color: vec4<f32>,
};

fn to_clip(p: vec2<f32>) -> vec2<f32> {
  let s = (p - cam.offset) * cam.scale;
  let n = s / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(n.x, -n.y);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
    vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0)
  );
  let c = corners[vi];
  let inst = insts[ii];
  let world = inst.rect.xy + c * inst.rect.zw;
  var o: VsOut;
  o.pos = vec4<f32>(to_clip(world), 0.0, 1.0);
  o.uv = inst.uv.xy + c * inst.uv.zw;
  o.color = inst.color;
  return o;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  let t = textureSample(atlas, samp, in.uv);
  return vec4<f32>(in.color.rgb, in.color.a * t.a);
}
"#;

const EDGE_WGSL: &str = r#"
struct Camera { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;

struct VsIn {
  @location(0) pos: vec2<f32>,
  @location(1) color: vec4<f32>,
};
struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) color: vec4<f32>,
};

fn to_clip(p: vec2<f32>) -> vec2<f32> {
  let s = (p - cam.offset) * cam.scale;
  let n = s / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(n.x, -n.y);
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
  var o: VsOut;
  o.pos = vec4<f32>(to_clip(in.pos), 0.0, 1.0);
  o.color = in.color;
  return o;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
  return in.color;
}
"#;

fn main() {
    println!("== G1 wgpu 渲染吞吐 ==");
    println!("目标分辨率: {}x{}（离屏，无 vsync）", WIDTH, HEIGHT);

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
    }));

    let adapter = match adapter {
        Ok(a) => a,
        Err(e) => {
            println!("\n[G1 未通过] 拿不到 GPU 适配器: {e}");
            println!("这台机器可能是无 GPU 的虚拟环境，需要用 WARP/软件适配器另测。");
            let mut r = stats::Report::new();
            r.put("status", "NO_ADAPTER");
            r.put("error", format!("{e}"));
            r.finish("g1_render");
            return;
        }
    };

    let info = adapter.get_info();
    println!(
        "适配器: {}  backend={:?}  type={:?}  driver={} {}",
        info.name, info.backend, info.device_type, info.driver, info.driver_info
    );

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("g1"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }))
    .expect("request_device 失败");
    let device: wgpu::Device = device;

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d { width: WIDTH, height: HEIGHT, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());

    // 相机 uniform
    let cam_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("cam"),
        size: std::mem::size_of::<Camera>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let cam_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("cam_layout"),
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
    let cam_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("cam_bind"),
        layout: &cam_layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: cam_buf.as_entire_binding() }],
    });

    // glyph 图集：256x256，塞 256 个 16x16 的伪字形
    let atlas = build_atlas(&device, &queue);
    let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("samp"),
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    });
    let tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("tex_layout"),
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
    let tex_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tex_bind"),
        layout: &tex_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&atlas_view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
        ],
    });

    // 实例存储 buffer 的 layout（节点 / 字形各一个）
    let inst_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("inst_layout"),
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

    let blend = Some(wgpu::BlendState::ALPHA_BLENDING);

    // 节点管线
    let node_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("node"),
        source: wgpu::ShaderSource::Wgsl(NODE_WGSL.into()),
    });
    let node_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("node_pl"),
        bind_group_layouts: &[Some(&cam_layout), Some(&inst_layout)],
        immediate_size: 0,
    });
    let node_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("node_pipe"),
        layout: Some(&node_pl),
        vertex: wgpu::VertexState {
            module: &node_mod,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &node_mod,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    });

    // 字形管线
    let glyph_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("glyph"),
        source: wgpu::ShaderSource::Wgsl(GLYPH_WGSL.into()),
    });
    let glyph_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("glyph_pl"),
        bind_group_layouts: &[Some(&cam_layout), Some(&tex_layout), Some(&inst_layout)],
        immediate_size: 0,
    });
    let glyph_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("glyph_pipe"),
        layout: Some(&glyph_pl),
        vertex: wgpu::VertexState {
            module: &glyph_mod,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &glyph_mod,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    });

    // 连线管线
    let edge_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("edge"),
        source: wgpu::ShaderSource::Wgsl(EDGE_WGSL.into()),
    });
    let edge_pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("edge_pl"),
        bind_group_layouts: &[Some(&cam_layout)],
        immediate_size: 0,
    });
    let edge_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("edge_pipe"),
        layout: Some(&edge_pl),
        vertex: wgpu::VertexState {
            module: &edge_mod,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<EdgeVert>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[
                    wgpu::VertexAttribute { offset: 0, shader_location: 0, format: wgpu::VertexFormat::Float32x2 },
                    wgpu::VertexAttribute { offset: 8, shader_location: 1, format: wgpu::VertexFormat::Float32x4 },
                ],
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &edge_mod,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    });

    let mut report = stats::Report::new();
    report.put("adapter", info.name.clone());
    report.put("backend", format!("{:?}", info.backend));
    report.put("device_type", format!("{:?}", info.device_type));

    println!("\n-- 逐规模测帧时间（全部节点可见，最坏填充率） --");
    for &n in &[1000usize, 5000, 20000] {
        let (nodes_src, glyphs_src, cam, edge_verts) = build_scene(n);

        let node_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nodes"),
            size: (nodes_src.len() * std::mem::size_of::<NodeInst>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let glyph_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glyphs"),
            size: (glyphs_src.len() * std::mem::size_of::<GlyphInst>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // 连线是静态几何：布局不变就不重建，符合真实实现
        let edge_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("edges"),
            contents: bytemuck::cast_slice(&edge_verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let node_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("node_bind"),
            layout: &inst_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: node_buf.as_entire_binding() }],
        });
        let glyph_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyph_bind"),
            layout: &inst_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: glyph_buf.as_entire_binding() }],
        });

        queue.write_buffer(&cam_buf, 0, bytemuck::bytes_of(&cam));

        let mut total = stats::Stats::new();
        let mut build = stats::Stats::new();
        let mut gpu_only = stats::Stats::new();

        let frames = 120usize;
        for f in 0..frames {
            let t_frame = Instant::now();

            // 每帧重建 draw list（真实情况下会随选中/动画变化）
            let t_build = Instant::now();
            queue.write_buffer(&node_buf, 0, bytemuck::cast_slice(&nodes_src));
            queue.write_buffer(&glyph_buf, 0, bytemuck::cast_slice(&glyphs_src));
            let build_ms = t_build.elapsed().as_secs_f64() * 1000.0;

            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("canvas"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &target_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.98, g: 0.98, b: 0.97, a: 1.0 }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });

                // 1. 连线
                pass.set_pipeline(&edge_pipe);
                pass.set_bind_group(0, &cam_bind, &[]);
                pass.set_vertex_buffer(0, edge_buf.slice(..));
                pass.draw(0..edge_verts.len() as u32, 0..1);

                // 2. 节点
                pass.set_pipeline(&node_pipe);
                pass.set_bind_group(0, &cam_bind, &[]);
                pass.set_bind_group(1, &node_bind, &[]);
                pass.draw(0..6, 0..nodes_src.len() as u32);

                // 3. 字形
                pass.set_pipeline(&glyph_pipe);
                pass.set_bind_group(0, &cam_bind, &[]);
                pass.set_bind_group(1, &tex_bind, &[]);
                pass.set_bind_group(2, &glyph_bind, &[]);
                pass.draw(0..6, 0..glyphs_src.len() as u32);
            }
            queue.submit(Some(enc.finish()));

            let t_submit = Instant::now();
            let _ = device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
            let gpu_ms = t_submit.elapsed().as_secs_f64() * 1000.0;
            let total_ms = t_frame.elapsed().as_secs_f64() * 1000.0;

            if f >= 20 {
                total.push(total_ms);
                build.push(build_ms);
                gpu_only.push(gpu_ms);
            }
        }

        let sm = total.summary();
        println!(
            "  n={:<6} 节点实例={:<6} 字形实例={:<7} 连线顶点={:<8} \
             帧时间 p50={:>6.2}ms p95={:>6.2}ms  最大 {:>6.2}ms  → p50 {:.0} FPS",
            n,
            nodes_src.len(),
            glyphs_src.len(),
            edge_verts.len(),
            sm.p50,
            sm.p95,
            sm.max,
            1000.0 / sm.p50.max(0.001)
        );
        build.print("  其中 CPU write_buffer");
        gpu_only.print("  其中 GPU 完成等待");

        report.put(
            &format!("n{n}"),
            serde_json::json!({
                "nodes": nodes_src.len(),
                "glyphs": glyphs_src.len(),
                "edge_verts": edge_verts.len(),
                "frame_p50_ms": sm.p50,
                "frame_p95_ms": sm.p95,
                "frame_max_ms": sm.max,
                "fps_p50": 1000.0 / sm.p50.max(0.001),
                "cpu_upload_ms": build.avg_ms(),
                "gpu_wait_ms": gpu_only.avg_ms(),
            }),
        );
    }

    println!("\n进程工作集: {:.1} MB", mem::working_set_mb());
    report.put("mem_mb", mem::working_set_mb());
    report.finish("g1_render");
}

/// 造一帧的绘制数据：节点、字形、连线、相机
fn build_scene(n: usize) -> (Vec<NodeInst>, Vec<GlyphInst>, Camera, Vec<EdgeVert>) {
    let node_w = 120.0f32;
    let node_h = 32.0f32;
    let cell_w = 160.0f32;
    let cell_h = 48.0f32;
    let pos = seed::grid_positions(n, cell_w, cell_h, 1.6);

    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for &(x, y) in &pos {
        bounds[0] = bounds[0].min(x);
        bounds[1] = bounds[1].min(y);
        bounds[2] = bounds[2].max(x + cell_w);
        bounds[3] = bounds[3].max(y + cell_h);
    }
    let world_w = bounds[2] - bounds[0];
    let world_h = bounds[3] - bounds[1];
    let scale = (WIDTH as f32 / world_w).min(HEIGHT as f32 / world_h);

    let cam = Camera {
        scale: [scale, scale],
        offset: [bounds[0], bounds[1]],
        viewport: [WIDTH as f32, HEIGHT as f32],
        _pad: [0.0; 2],
    };

    let mut nodes = Vec::with_capacity(n);
    let mut glyphs = Vec::with_capacity(n * 10);
    let mut edges = Vec::with_capacity(n * 4 * 6);

    for (i, &(x, y)) in pos.iter().enumerate() {
        let nx = x + 8.0;
        let ny = y + 8.0;
        let shade = 0.55 + ((i % 5) as f32) * 0.08;
        nodes.push(NodeInst {
            rect: [nx, ny, node_w, node_h],
            color: [shade, 0.62, 0.78, 1.0],
            radius: 6.0,
            _p: [0.0; 3],
        });

        // 每节点 10 个字形（模拟 10 个字符的标题）
        let chars = 10usize;
        for g in 0..chars {
            let gw = 7.0f32;
            let gh = 12.0f32;
            let gx = nx + 8.0 + g as f32 * (gw + 1.0);
            let gy = ny + 10.0;
            let cell = ((i * 7 + g) % 256) as f32;
            let u = (cell % 16.0) / 16.0;
            let v = (cell / 16.0).floor() / 16.0;
            glyphs.push(GlyphInst {
                rect: [gx, gy, gw, gh],
                uv: [u, v, 1.0 / 16.0, 1.0 / 16.0],
                color: [0.12, 0.12, 0.14, 1.0],
            });
        }

        // 一条 4 段折线当连线，每段一个矩形（2 三角形）
        if i > 0 {
            let (px, py) = pos[(i - 1) / 4];
            let x0 = px + node_w;
            let y0 = py + node_h / 2.0;
            let x1 = nx;
            let y1 = ny + node_h / 2.0;
            let segs = 4;
            for s in 0..segs {
                let t0 = s as f32 / segs as f32;
                let t1 = (s + 1) as f32 / segs as f32;
                let ax = x0 + (x1 - x0) * t0;
                let ay = y0 + (y1 - y0) * t0;
                let bx = x0 + (x1 - x0) * t1;
                let by = y0 + (y1 - y0) * t1;
                push_segment(&mut edges, [ax, ay], [bx, by], 1.2, [0.4, 0.4, 0.45, 1.0]);
            }
        }
    }

    (nodes, glyphs, cam, edges)
}

fn push_segment(out: &mut Vec<EdgeVert>, a: [f32; 2], b: [f32; 2], w: f32, color: [f32; 4]) {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let len = (dx * dx + dy * dy).sqrt().max(0.0001);
    let nx = -dy / len * w * 0.5;
    let ny = dx / len * w * 0.5;
    let v0 = [a[0] + nx, a[1] + ny];
    let v1 = [a[0] - nx, a[1] - ny];
    let v2 = [b[0] + nx, b[1] + ny];
    let v3 = [b[0] - nx, b[1] - ny];
    for p in [v0, v1, v2, v2, v1, v3] {
        out.push(EdgeVert { pos: p, color });
    }
}

fn build_atlas(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::Texture {
    let size = 256u32;
    let mut data = vec![0u8; (size * size * 4) as usize];
    for cell in 0..256u32 {
        let cx = (cell % 16) * 16;
        let cy = (cell / 16) * 16;
        for y in 0..16u32 {
            for x in 0..16u32 {
                // 画一个略带笔画的方块，alpha 有软边，保证采样不是纯常数
                let ink = if (2..14).contains(&x) && (3..13).contains(&y) { 255 } else { 0 };
                let edge = 255 - ((x as i32 - 8).abs() + (y as i32 - 8).abs()) as u8 * 3;
                let a = ink.min(edge.max(0)).max(0);
                let idx = (((cy + y) * size + (cx + x)) * 4) as usize;
                data[idx] = 255;
                data[idx + 1] = 255;
                data[idx + 2] = 255;
                data[idx + 3] = a;
            }
        }
    }
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("atlas"),
        size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size * 4),
            rows_per_image: Some(size),
        },
        wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
    );
    tex
}
