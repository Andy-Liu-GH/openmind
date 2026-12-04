//! 呈现模式：进入/退出放映、放映版式与逐页推进。

use super::*;

/// 自动放映间隔的三档循环：关 → 15 秒 → 30 秒 → 关。
pub(crate) fn next_auto_interval(current: Option<f32>) -> Option<f32> {
    match current {
        None => Some(15.0),
        Some(seconds) if seconds < 20.0 => Some(30.0),
        Some(_) => None,
    }
}

/// 镜头聚焦时当前页的取景框：节点本体向外留一圈呼吸位（横 35%、纵 55%，带像素下限），
/// 单节点时也不会把相机推到贴脸的极限缩放。
pub(crate) fn presentation_focus_bounds(rect: Rect) -> Rect {
    let pad_x = (rect.width * 0.35).max(120.0);
    let pad_y = (rect.height * 0.55).max(90.0);
    Rect {
        x: rect.x - pad_x,
        y: rect.y - pad_y,
        width: rect.width + pad_x * 2.0,
        height: rect.height + pad_y * 2.0,
    }
}

/// HUD 第二行的状态标签：自动放映 / 镜头聚焦 / 备注收起，全关时返回空串。
pub(crate) fn presentation_flags_text(
    auto_seconds: Option<f32>,
    focus: bool,
    notes: bool,
) -> String {
    let mut flags = Vec::new();
    if let Some(seconds) = auto_seconds {
        flags.push(format!("自动 {seconds:.0}s"));
    }
    if focus {
        flags.push("镜头聚焦".to_owned());
    }
    if !notes {
        flags.push("备注已收起".to_owned());
    }
    flags.join(" · ")
}

impl Shell {
    /// 进入演示模式（M09-01）：全屏、隐藏外壳、只显示根节点，之后逐步展开。
    pub(crate) fn start_presentation(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let order = state.app.presentation_order();
        if order.is_empty() {
            return;
        }
        self.presentation = Some(Presentation {
            order,
            index: 0,
            outline: self.outline_visible,
            minimap: self.minimap_visible,
            started: std::time::Instant::now(),
            auto_seconds: None,
            advance_at: std::time::Instant::now(),
            focus: false,
            notes: true,
            laser: false,
        });
        self.outline_visible = false;
        self.minimap_visible = false;
        self.search_open = false;
        self.view_panel_open = false;
        self.about_open = false;
        self.element_editor = None;
        self.node_meta_editor = None;
        if let Some(state) = self.state.as_ref() {
            state
                .window
                .set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        }
        self.apply_presentation_layout();
    }

    /// 按当前进度裁剪布局：只保留已展开的节点，并把视图适配到剩余内容。
    pub(crate) fn apply_presentation_layout(&mut self) {
        let Some(presentation) = self.presentation.as_ref() else {
            return;
        };
        let keep: std::collections::BTreeSet<TopicId> = presentation.order
            [..=presentation.index.min(presentation.order.len() - 1)]
            .iter()
            .copied()
            .collect();
        let focus = presentation.focus;
        let current = presentation.order[presentation.index.min(presentation.order.len() - 1)];
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.layout() {
            Ok(mut layout) => {
                layout.retain_topics(&keep);
                let viewport = [state.config.width as f32, state.config.height as f32];
                // 镜头聚焦：把相机压到当前页节点（带一圈呼吸留白），
                // 否则按惯例把已展开内容整体塞进一屏
                let bounds = if focus {
                    match layout.node(current) {
                        Some(node) => presentation_focus_bounds(node.rect),
                        None => layout.bounds,
                    }
                } else {
                    layout.bounds
                };
                self.view = fit_view(bounds, viewport, state.window.scale_factor(), 0.0, 0.0);
                state.layout = layout;
                state.window.request_redraw();
            }
            Err(error) => eprintln!("演示布局失败: {error}"),
        }
    }

    /// 键盘翻页（M09-02）；到头时停在原地。
    pub(crate) fn step_presentation(&mut self, forward: bool) {
        let Some(presentation) = self.presentation.as_mut() else {
            return;
        };
        if forward {
            if presentation.index + 1 >= presentation.order.len() {
                return;
            }
            presentation.index += 1;
        } else if presentation.index > 0 {
            presentation.index -= 1;
        } else {
            return;
        }
        self.reset_presentation_timer();
        self.apply_presentation_layout();
    }

    /// 手动翻页后重新计时，免得刚翻到新页就被自动放映带走。
    fn reset_presentation_timer(&mut self) {
        let seconds = self
            .presentation
            .as_ref()
            .and_then(|presentation| presentation.auto_seconds)
            .map(|seconds| seconds as f64);
        if let Some(presentation) = self.presentation.as_mut() {
            presentation.advance_at = match seconds {
                Some(seconds) => {
                    std::time::Instant::now() + std::time::Duration::from_secs_f64(seconds)
                }
                None => std::time::Instant::now(),
            };
        }
    }

    /// 自动放映（A）：开→15 秒→30 秒→关；到末页自动停下。
    pub(crate) fn toggle_presentation_auto(&mut self) {
        let Some(presentation) = self.presentation.as_mut() else {
            return;
        };
        presentation.auto_seconds = next_auto_interval(presentation.auto_seconds);
        self.reset_presentation_timer();
        self.request_redraw();
    }

    /// 镜头聚焦（Z）：只看当前页节点 / 看全部已展开内容。
    pub(crate) fn toggle_presentation_focus(&mut self) {
        let Some(presentation) = self.presentation.as_mut() else {
            return;
        };
        presentation.focus = !presentation.focus;
        self.apply_presentation_layout();
    }

    /// 备注窗（N）：底部演说备注显示 / 收起。
    pub(crate) fn toggle_presentation_notes(&mut self) {
        let Some(presentation) = self.presentation.as_mut() else {
            return;
        };
        presentation.notes = !presentation.notes;
        self.request_redraw();
    }

    /// 激光笔（L）：演示时用鼠标指针当激光点，再按一次收起。
    pub(crate) fn toggle_presentation_laser(&mut self) {
        let Some(presentation) = self.presentation.as_mut() else {
            return;
        };
        presentation.laser = !presentation.laser;
        self.request_redraw();
    }

    /// 每帧检查自动放映是否该翻页了；返回是否有动作，供主循环补一次重绘。
    pub(crate) fn tick_presentation(&mut self) {
        let Some(presentation) = self.presentation.as_ref() else {
            return;
        };
        let Some(_seconds) = presentation.auto_seconds else {
            return;
        };
        if std::time::Instant::now() < presentation.advance_at {
            // 浮层本身每秒请求一次重绘，这里只等下一次 tick
            return;
        }
        if presentation.index + 1 >= presentation.order.len() {
            // 到末页收工：停掉自动放映，免得空转
            if let Some(presentation) = self.presentation.as_mut() {
                presentation.auto_seconds = None;
            }
            self.request_redraw();
            return;
        }
        self.step_presentation(true);
    }

    /// 退出演示（Esc）：恢复外壳、全屏状态与完整布局。
    pub(crate) fn exit_presentation(&mut self) {
        let Some(presentation) = self.presentation.take() else {
            return;
        };
        let elapsed = presentation.started.elapsed();
        println!(
            "演示结束：{} 页，用时 {:02}:{:02}",
            presentation.order.len(),
            elapsed.as_secs() / 60,
            elapsed.as_secs() % 60
        );
        self.outline_visible = presentation.outline;
        self.minimap_visible = presentation.minimap;
        if let Some(state) = self.state.as_ref() {
            state.window.set_fullscreen(None);
        }
        self.rebuild_layout();
        self.request_redraw();
    }
}
