//! 输入路由：指针按下/移动/松开、搜索面板、徽标切换与 winit 键位映射。

use super::*;

impl Shell {
    /// 当前主题。
    pub(crate) fn theme(&self) -> om_render::Theme {
        om_render::Theme::THEMES[self.theme_index.min(om_render::Theme::THEMES.len() - 1)].1
    }

    /// 拖入文件（M05-07）：原生文档直接打开，外部格式走导入，不支持的类型忽略。
    pub(crate) fn open_dropped(&mut self, path: PathBuf) {
        match dropped_kind(&path) {
            Some(DroppedKind::Document) => self.open_path(path),
            Some(DroppedKind::Import) => self.import_path(path),
            None => eprintln!("不支持的文件类型: {}", path.display()),
        }
    }

    /// 左键按下：先判折叠徽标，再判节点，最后是空白（框选或平移）。
    /// 把自由主题及其后代在布局里整体平移，用于拖拽过程的即时反馈。
    pub(crate) fn shift_floating_layout(&mut self, root: TopicId, delta: [f32; 2]) {
        if delta == [0.0, 0.0] {
            return;
        }
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let ids = {
            let document = state.app.documents().document();
            let mut ids = vec![root];
            let mut cursor = 0;
            while cursor < ids.len() {
                if let Some(topic) = document.topic(ids[cursor]) {
                    ids.extend(topic.children.iter().copied());
                }
                cursor += 1;
            }
            ids
        };
        // 拖动反馈每帧都跑，用集合判断免得「节点 × 连线」退化成平方
        let id_set: std::collections::BTreeSet<TopicId> = ids.iter().copied().collect();
        for id in &ids {
            if let Some(node) = state.layout.nodes.get_mut(id) {
                node.rect.x += delta[0];
                node.rect.y += delta[1];
                node.subtree_bounds.x += delta[0];
                node.subtree_bounds.y += delta[1];
            }
        }
        for edge in &mut state.layout.edges {
            if id_set.contains(&edge.from) {
                edge.start = [edge.start[0] + delta[0], edge.start[1] + delta[1]];
            }
            if id_set.contains(&edge.to) {
                edge.end = [edge.end[0] + delta[0], edge.end[1] + delta[1]];
            }
        }
        let bounds = state
            .layout
            .nodes
            .values()
            .map(|node| node.rect)
            .reduce(Rect::union)
            .unwrap_or_default();
        state.layout.bounds = bounds;
    }

    /// 在指定世界坐标新建自由主题并立即进入编辑（双击空白 / 编辑菜单）。
    pub(crate) fn insert_floating_at(&mut self, world: [f32; 2]) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let Err(error) = state.app.insert_floating(world) {
            eprintln!("插入自由主题失败: {error}");
            return;
        }
        state.app.begin_edit();
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    /// 点击折叠徽标：选中该节点并切换收起状态。
    pub(crate) fn toggle_badge(&mut self, topic: TopicId) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let Err(error) = state.app.select(topic) {
            eprintln!("选中失败: {error}");
            return;
        }
        if let Err(error) = state.app.toggle_collapsed_selection() {
            eprintln!("折叠切换失败: {error}");
            return;
        }
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    pub(crate) fn map_key(&self, event: &winit::event::KeyEvent) -> Option<Key> {
        let editing = self
            .state
            .as_ref()
            .is_some_and(|state| state.app.is_editing());
        let key = map_logical_key(
            &event.logical_key,
            self.modifiers.control_key(),
            self.modifiers.shift_key(),
        )?;
        // 用户改派过默认键位后，原键位不再触发对应动作
        if let Some(action) = shortcut_action_for_key(key.clone()) {
            let spec = key_spec(event, self.modifiers)?;
            if self.shortcuts.binding(action).as_deref() != Some(spec.as_str()) {
                return None;
            }
        }
        // 编辑态下空格是文本，不是折叠开关
        match key {
            Key::ToggleCollapse if editing => None,
            other => Some(other),
        }
    }
}
