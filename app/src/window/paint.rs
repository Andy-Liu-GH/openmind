//! 每帧收尾：把 egui 的绘制清单、纹理增删与实际 GPU 提交落到目标纹理，再把重绘请求还给窗口。

use super::*;

/// 把 egui 本帧的输出提交到 `target`，返回 egui 请求的重绘间隔。
pub(crate) fn paint_overlay(
    target: &wgpu::TextureView,
    state: &mut WindowState,
    ctx: &egui::Context,
    mut full_output: egui::FullOutput,
) -> std::time::Duration {
    state
        .egui_winit
        .handle_platform_output(&state.window, full_output.platform_output);
    // egui 每帧会给出"下次该重绘的时刻"：动画、弹层淡入、菜单悬停高亮都靠它。
    // 事件驱动窗口如果不接这个请求，菜单弹出后就没有后续帧，看起来像"点了不弹"。
    let repaint_delay = full_output
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map_or(std::time::Duration::MAX, |output| output.repaint_delay);
    let paint_jobs = ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
    let screen = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [state.config.width, state.config.height],
        pixels_per_point: full_output.pixels_per_point,
    };
    for (id, deltas) in &full_output.textures_delta.set {
        for delta in deltas {
            state
                .egui_renderer
                .update_texture(&state.device, &state.queue, *id, delta);
        }
    }
    let mut encoder = state
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("egui pass"),
        });
    let commands = state.egui_renderer.update_buffers(
        &state.device,
        &state.queue,
        &mut encoder,
        &paint_jobs,
        &screen,
    );
    {
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("egui overlay"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    // 地图已经画进同一张纹理，侧栏只做叠加
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let mut pass = pass.forget_lifetime();
        state.egui_renderer.render(&mut pass, &paint_jobs, &screen);
    }
    state.queue.submit(
        commands
            .into_iter()
            .chain(std::iter::once(encoder.finish())),
    );
    for id in &full_output.textures_delta.free {
        state.egui_renderer.free_texture(id);
    }
    // 已全部应用；不清空的话 debug 构建会在 TexturesDelta 析构时 panic
    full_output.textures_delta.clear();
    repaint_delay
}

/// 零延迟立刻重绘，有限延迟记成截止时刻（`about_to_wait` 的 `WaitUntil` 接住），`MAX` 表示不排帧。
pub(crate) fn schedule_repaint(delay: std::time::Duration, window: &Window) -> Option<Instant> {
    if delay.is_zero() {
        window.request_redraw();
        None
    } else if delay == std::time::Duration::MAX {
        None
    } else {
        Some(Instant::now() + delay)
    }
}
