//! G3：egui 辅助层 + 自绘画布混层（离屏版）
//!
//! 一个 device、一张 render target、两段 pass：
//!   1. 自绘画布：5000 个节点实例，单次 draw（storage buffer + instance_index）
//!   2. egui 层：Load 叠加在画布之上
//!
//! 要回答：egui 层带来的额外成本是多少；两层能否稳定共用一个 device 和同一帧提交。
//!
//! 说明：本 demo 不走窗口（本机会话无法开窗），因此不覆盖"输入路由"与"重绘调度"，
//! 这两项需要在有桌面的环境里人工验证。

use egui_wgpu::{Renderer, RendererOptions, ScreenDescriptor};
use poc_common::stats;
use std::time::Instant;
use wgpu::util::DeviceExt;

const NODES: usize = 5000;
const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Cam {
    scale: [f32; 2],
    offset: [f32; 2],
    viewport: [f32; 2],
    _pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Inst {
    rect: [f32; 4],
    color: [f32; 4],
}

const WGSL: &str = r#"
struct Cam { scale: vec2<f32>, offset: vec2<f32>, viewport: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> cam: Cam;
struct Inst { rect: vec4<f32>, color: vec4<f32> };
@group(1) @binding(0) var<storage, read> insts: array<Inst>;
struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) color: vec4<f32> };

fn to_clip(p: vec2<f32>) -> vec2<f32> {
  let s = (p - cam.offset) * cam.scale;
  let n = s / cam.viewport * 2.0 - vec2<f32>(1.0, 1.0);
  return vec2<f32>(n.x, -n.y);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(0.0,0.0), vec2<f32>(1.0,0.0), vec2<f32>(0.0,1.0),
    vec2<f32>(0.0,1.0), vec2<f32>(1.0,0.0), vec2<f32>(1.0,1.0));
  let c = corners[vi];
  let inst = insts[ii];
  let world = inst.rect.xy + c * inst.rect.zw;
  var o: VsOut;
  o.pos = vec4<f32>(to_clip(world), 0.0, 1.0);
  o.color = inst.color;
  return o;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> { return in.color; }
"#;

fn main() {
    println!("== G3 egui 辅助层 + 自绘画布混层（离屏 {}x{}） ==", WIDTH, HEIGHT);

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
    .expect("adapter");
    println!("适配器: {} ({:?})", adapter.get_info().name, adapter.get_info().backend);

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("g3"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        ..Default::default()
    }))
    .expect("device");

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
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    // ---- 画布管线 ----
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("canvas"),
        source: wgpu::ShaderSource::Wgsl(WGSL.into()),
    });
    let cam_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("cam"),
        size: std::mem::size_of::<Cam>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let cam_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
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
    let inst_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: None,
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
    let cam_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &cam_layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: cam_buf.as_entire_binding() }],
    });

    let cols = (NODES as f32).sqrt().ceil() as usize;
    let mut insts = Vec::with_capacity(NODES);
    for i in 0..NODES {
        let c = i % cols;
        let r = i / cols;
        let s = 0.5 + ((i % 4) as f32) * 0.1;
        insts.push(Inst {
            rect: [c as f32 * 130.0, r as f32 * 44.0, 110.0, 30.0],
            color: [s, 0.6, 0.8, 1.0],
        });
    }
    let inst_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("insts"),
        contents: bytemuck::cast_slice(&insts),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let node_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &inst_layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: inst_buf.as_entire_binding() }],
    });
    let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &[Some(&cam_layout), Some(&inst_layout)],
        immediate_size: 0,
    });
    let node_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("canvas_pipe"),
        layout: Some(&pl),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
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
    });

    let world_w = cols as f32 * 130.0;
    let world_h = (NODES as f32 / cols as f32) * 44.0 + 44.0;
    let scale = (WIDTH as f32 / world_w).min(HEIGHT as f32 / world_h);
    let cam = Cam {
        scale: [scale, scale],
        offset: [0.0, 0.0],
        viewport: [WIDTH as f32, HEIGHT as f32],
        _pad: [0.0; 2],
    };
    queue.write_buffer(&cam_buf, 0, bytemuck::bytes_of(&cam));

    // ---- egui 层 ----
    let mut egui_renderer = Renderer::new(
        &device,
        format,
        RendererOptions {
            ..Default::default()
        },
    );
    let ctx = egui::Context::default();

    let mut report = stats::Report::new();
    report.put("nodes", NODES as u64);

    for sidebar in [true, false] {
        let mut s = stats::Stats::new();
        let mut ui_s = stats::Stats::new();
        let frames = 200usize;

        for f in 0..frames {
            let t = Instant::now();

            let mut input = egui::RawInput::default();
            input.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(WIDTH as f32, HEIGHT as f32),
            ));

            let t_ui = Instant::now();
            let full = ctx.run_pass(input, |ctx: &egui::Context| {
                if sidebar {
                    egui::Window::new("属性面板")
                        .default_pos([980.0, 60.0])
                        .default_width(260.0)
                        .show(ctx, |ui| {
                            ui.heading("样式");
                            ui.separator();
                            let mut v = 0.5f32;
                            for i in 0..12 {
                                ui.label(format!("属性项 {i}"));
                                let _ = ui.add(egui::Slider::new(&mut v, 0.0..=1.0));
                            }
                            let _ = ui.button("应用");
                        });
                }
                egui::Window::new("菜单")
                    .default_pos([8.0, 8.0])
                    .title_bar(false)
                    .resizable(false)
                    .show(ctx, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("文件");
                            ui.label("编辑");
                            ui.label("视图");
                            ui.label("帮助");
                        });
                    });
            });
            let ppp = full.pixels_per_point;
            let jobs = ctx.tessellate(full.shapes, ppp);
            let desc = ScreenDescriptor {
                size_in_pixels: [WIDTH, HEIGHT],
                pixels_per_point: ppp,
            };
            let ui_ms = t_ui.elapsed().as_secs_f64() * 1000.0;

            let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
            for (id, deltas) in &full.textures_delta.set {
                for d in deltas {
                    egui_renderer.update_texture(&device, &queue, *id, d);
                }
            }
            egui_renderer.update_buffers(&device, &queue, &mut enc, &jobs, &desc);

            {
                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("canvas"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.98, g: 0.98, b: 0.96, a: 1.0 }),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&node_pipe);
                pass.set_bind_group(0, &cam_bind, &[]);
                pass.set_bind_group(1, &node_bind, &[]);
                pass.draw(0..6, 0..NODES as u32);
            }
            {
                let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("egui"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                let mut pass = pass.forget_lifetime();
                egui_renderer.render(&mut pass, &jobs, &desc);
            }
            queue.submit(Some(enc.finish()));
            let _ = device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });

            for id in &full.textures_delta.free {
                egui_renderer.free_texture(id);
            }

            if f >= 20 {
                s.push(t.elapsed().as_secs_f64() * 1000.0);
                ui_s.push(ui_ms);
            }
        }

        let label = if sidebar { "侧栏展开" } else { "侧栏关闭" };
        s.print(&format!("{label} 整帧"));
        ui_s.print(&format!("{label} 其中 egui 逻辑+布局"));
        report.put_stats(if sidebar { "with_sidebar" } else { "no_sidebar" }, &s);
        report.put_stats(if sidebar { "ui_with" } else { "ui_without" }, &ui_s);
    }

    report.put(
        "note",
        "离屏测量，不含窗口合成；输入路由与重绘调度需在有桌面环境人工验证",
    );
    report.finish("g3_layers");
}
