//! 三种绘制目标：离屏一次性绘制（`render`）、按倍率拼瓦片的离屏绘制（`render_scaled`）、窗口表面绘制（`draw`）。

use super::*;

impl Renderer {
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
        let clear = clear_color(options.transparent, canvas_color(document, &options));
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
        let clear = clear_color(options.transparent, canvas_color(document, &options));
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
}
