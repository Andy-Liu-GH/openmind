//! 命令录制：把 `prepare` 产出的缓冲与绑定组编码成一次渲染通道（节点、图片、字形、连线四条）。

use super::*;

impl Renderer {
    pub(crate) fn record(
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
        // 节点图标笔画：同一条连线缓冲的尾段，重画一次盖在节点底色之上
        if prepared.icon_vertex_count > 0 {
            pass.set_pipeline(&pipelines.edge);
            pass.set_bind_group(0, &prepared.camera_bind, &[]);
            pass.set_vertex_buffer(0, prepared.edge_buffer.slice(..));
            pass.draw(
                prepared.icon_vertex_first..prepared.icon_vertex_first + prepared.icon_vertex_count,
                0..1,
            );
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
