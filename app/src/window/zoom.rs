//! 视图适配与缩放：适应窗口、居中、捏合与滚轮缩放。

use super::*;

impl Shell {
    /// 按当前侧栏/菜单栏/右侧面板占用重新适配整张图。
    pub(crate) fn fit_all(&mut self) {
        let outline_points = self.outline_points();
        let appearance_points = self.appearance_points();
        let Some((bounds, viewport, scale)) = self.state.as_ref().map(|state| {
            (
                state.layout.bounds,
                [state.config.width as f32, state.config.height as f32],
                state.window.scale_factor(),
            )
        }) else {
            return;
        };
        self.view = fit_view(bounds, viewport, scale, outline_points, appearance_points);

        self.request_redraw();
    }

    /// 把视口中心移到某个节点（大纲点击后跟随）。
    pub(crate) fn center_on(&mut self, topic: TopicId) {
        let Some((center, scale)) = self.state.as_ref().and_then(|state| {
            state.layout.node(topic).map(|node| {
                (
                    [
                        node.rect.x + node.rect.width * 0.5,
                        node.rect.y + node.rect.height * 0.5,
                    ],
                    state.window.scale_factor(),
                )
            })
        }) else {
            return;
        };
        // 侧栏与菜单栏盖住左上角，把节点视觉中心往右下挪，避免贴边
        let chrome = self.chrome_pixels(scale);
        let offset = [
            chrome[0] * 0.5 / self.view.zoom,
            chrome[1] * 0.5 / self.view.zoom,
        ];
        self.view.center = [center[0] - offset[0], center[1] - offset[1]];
    }

    /// 触控板/触屏双指捏合缩放（批7）：以光标为锚点，与滚轮缩放共用一套逻辑。
    pub(crate) fn apply_pinch_zoom(&mut self) {
        if self.presentation.is_some() {
            return;
        }
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let zoom_delta = state.egui_ctx.input(|input| input.zoom_delta());
        if (zoom_delta - 1.0).abs() <= 1e-3 {
            return;
        }
        if let Some(position) = state.egui_ctx.input(|input| input.pointer.hover_pos()) {
            self.cursor = [position.x, position.y];
        }
        self.zoom_at_cursor(zoom_delta);
    }

    pub(crate) fn zoom_at_cursor(&mut self, factor: f32) {
        let Some(viewport) = self.viewport() else {
            return;
        };
        let anchor = self.view.screen_to_world(self.cursor, viewport);
        self.view.zoom_at(factor, anchor);
        self.request_redraw();
    }
}
