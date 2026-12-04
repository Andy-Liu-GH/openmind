//! 绘制通道：重绘请求、表面取帧、把布局与相机交给渲染器。

use super::*;

impl Shell {
    pub(crate) fn request_redraw(&self) {
        if let Some(state) = self.state.as_ref() {
            state.window.request_redraw();
        }
    }

    pub(crate) fn redraw(&mut self) {
        self.poll_deferred_layout();
        let Some(frame) = self.acquire_frame() else {
            return;
        };
        let target = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.draw_map(&target);
        let (outline_actions, tab_actions, menu_actions) = self.draw_egui(&target);
        self.apply_pinch_zoom();
        if let Some(state) = self.state.as_ref() {
            state.queue.present(frame);
        }
        self.apply_tab_actions(tab_actions);
        self.apply_menu_actions(menu_actions);
        self.apply_outline_actions(outline_actions);
        self.update_title();
    }

    /// 取当前帧；表面状态异常时就地重配并安排下一帧。
    pub(crate) fn acquire_frame(&mut self) -> Option<wgpu::SurfaceTexture> {
        let state = self.state.as_mut()?;
        match state.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                state.surface.configure(&state.device, &state.config);
                Some(frame)
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => None,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                state.surface.configure(&state.device, &state.config);
                state.window.request_redraw();
                None
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                eprintln!("表面取帧触发校验错误");
                None
            }
        }
    }

    pub(crate) fn draw_map(&mut self, target: &wgpu::TextureView) {
        let theme = self.theme();
        let Some(state) = self.state.as_mut() else {
            return;
        };

        let viewport = [state.config.width as f32, state.config.height as f32];
        let cursor_world = self.view.screen_to_world(self.cursor, viewport);
        // 拖拽时高亮光标下的合法落点目标，框选时画出橡皮筋矩形
        let (highlight, selection_box) = match &self.pointer {
            Pointer::Drag {
                topic, moved: true, ..
            } => {
                let legal = state
                    .layout
                    .resolve_drop(state.app.document(), *topic, cursor_world)
                    .is_some();
                (
                    if legal {
                        state.layout.hit_test(cursor_world)
                    } else {
                        None
                    },
                    None,
                )
            }
            Pointer::Marquee {
                start_world,
                current_world,
            } => (None, Some(Rect::from_points(*start_world, *current_world))),
            // 搜索命中：没有拖拽/框选手势时高亮当前结果
            _ => (self.search_highlight, None),
        };

        let preedit = if self.preedit.is_empty() {
            None
        } else {
            let anchor = state
                .layout
                .node(state.app.selected())
                .map(|node| [node.rect.x, node.rect.bottom() + 6.0])
                .unwrap_or([0.0, 0.0]);
            Some(Preedit {
                text: self.preedit.clone(),
                world_anchor: anchor,
            })
        };

        // 选中集合：主选中 + 框选/加选来的其余节点，渲染层统一画选中环
        let primary = state.app.selected();
        let extra_selected: Vec<_> = state
            .app
            .selection()
            .into_iter()
            .filter(|id| *id != primary)
            .collect();
        let options = RenderOptions {
            layout: LayoutConfig::default(),
            selected: Some(primary),
            extra_selected,
            width: state.config.width,
            height: state.config.height,
            view: Some(self.view),
            preedit,
            highlight,
            selection_box,
            transparent: false,
            scale: 1.0,
            theme,
        };
        let (document, text) = state.app.document_and_text();
        if let Err(error) = state.renderer.draw(
            om_render::SurfaceTarget {
                view: target,
                format: state.config.format,
            },
            document,
            &state.layout,
            text,
            options,
            self.view,
        ) {
            eprintln!("绘制失败: {error}");
        }
    }
}
