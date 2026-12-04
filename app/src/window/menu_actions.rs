//! 菜单动作的落实体：`apply_menu_actions` 只留一行的 `match` 分派，细节都在这里。

use super::*;
use om_core::ElementId;
use om_layout::LayoutKind;

impl Shell {
    /// 把自由主题按 160 像素网格归位，然后重建布局。
    pub(crate) fn menu_tidy_floating(&mut self) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.tidy_floating_topics(160.0) {
                eprintln!("整理自由主题失败: {error}");
            }
        }
        self.rebuild_layout();
    }

    /// 切换全局布局骨架；与当前版式相同时直接返回，不做重建。
    pub(crate) fn menu_set_layout(&mut self, kind: LayoutKind) {
        if let Some(state) = self.state.as_mut() {
            if state.app.layout_kind() == kind {
                return;
            }
            state.app.set_layout_kind(kind);
        }
        self.rebuild_layout();
        self.fit_all();
    }

    /// 给选中的每个分支单独设定布局骨架。
    pub(crate) fn menu_set_branch_layout(&mut self, layout: Option<LayoutKind>) {
        let ids = self
            .state
            .as_ref()
            .map(|state| state.app.selection())
            .unwrap_or_default();
        if let Some(state) = self.state.as_mut() {
            for id in ids {
                if let Err(error) = state.app.set_branch_layout(id, layout) {
                    eprintln!("设置分支布局失败: {error}");
                }
            }
        }
        self.rebuild_layout();
        self.fit_all();
    }

    /// 删除单个联系线/外框/概要元素。
    pub(crate) fn menu_delete_element(&mut self, target: ElementTarget) {
        let deleted = self
            .state
            .as_mut()
            .map(|state| state.app.delete_element(target))
            .transpose();
        match deleted {
            Ok(Some(())) => {
                self.rebuild_layout();
                self.request_redraw();
            }
            Ok(None) => {}
            Err(error) => eprintln!("删除元素失败: {error}"),
        }
    }

    /// 删除与选中节点关联的全部元素。
    pub(crate) fn menu_remove_elements(&mut self) {
        let removed = self
            .state
            .as_mut()
            .map(|state| state.app.remove_elements_for_selection())
            .transpose();
        match removed {
            Ok(Some(count)) if count > 0 => {
                self.rebuild_layout();
                self.request_redraw();
            }
            Ok(_) => {}
            Err(error) => eprintln!("删除元素失败: {error}"),
        }
    }

    /// 提交元素文字编辑。
    pub(crate) fn menu_set_element_label(&mut self, target: ElementTarget, text: String) {
        let changed = self
            .state
            .as_mut()
            .map(|state| state.app.set_element_label(target, text))
            .transpose();
        match changed {
            Ok(Some(())) => {
                self.rebuild_layout();
                self.request_redraw();
            }
            Ok(None) => {}
            Err(error) => eprintln!("修改元素文字失败: {error}"),
        }
    }

    /// 提交节点信息（备注/标记/标签/超链接）编辑。
    pub(crate) fn menu_set_node_meta(&mut self, id: TopicId, meta: crate::NodeMeta) {
        let changed = self
            .state
            .as_mut()
            .map(|state| state.app.set_node_meta(id, meta))
            .transpose();
        match changed {
            Ok(Some(())) => {
                self.rebuild_layout();
                self.request_redraw();
            }
            Ok(None) => {}
            Err(error) => eprintln!("保存节点信息失败: {error}"),
        }
    }

    /// 表格里点标题：选中该节点并重排。
    pub(crate) fn menu_select_from_table(&mut self, id: TopicId) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.select(id) {
                eprintln!("表格选中失败: {error}");
            }
        }
        self.rebuild_layout();
        self.request_redraw();
    }

    /// 表格里折叠/展开某一行。
    pub(crate) fn menu_toggle_table_row(&mut self, id: TopicId) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.toggle_collapsed(id) {
                eprintln!("折叠失败: {error}");
            }
        }
        self.rebuild_layout();
        self.request_redraw();
    }

    /// 甘特里点任务条：选中该节点。
    pub(crate) fn menu_select_from_gantt(&mut self, id: TopicId) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.select(id) {
                eprintln!("甘特选中失败: {error}");
            }
        }
        self.request_redraw();
    }

    /// 以选中节点的任务属性打开任务弹窗。
    pub(crate) fn menu_open_task_editor(&mut self) {
        if let Some(state) = self.state.as_ref() {
            let id = state.app.selected();
            let attrs = state.app.task_attrs(id);
            // 候选：整棵树里除自己以外的节点，标题带上层级缩进便于区分重名
            let dep_options: Vec<(TopicId, String)> = state
                .app
                .tree_rows()
                .iter()
                .filter(|row| row.id != id)
                .map(|row| {
                    let indent = "　".repeat(row.depth.min(4));
                    (row.id, format!("{indent}{}", row.title))
                })
                .collect();
            self.task_editor = Some(TaskEditor {
                id,
                priority: attrs.priority,
                progress: attrs.progress,
                start: attrs.start.unwrap_or_default(),
                due: attrs.due.unwrap_or_default(),
                milestone: attrs.milestone,
                deps: attrs.deps,
                dep_options,
            });
        }
        self.request_redraw();
    }

    /// 提交任务属性。
    pub(crate) fn menu_set_task_attrs(&mut self, id: TopicId, attrs: crate::TaskAttrs) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.set_task_attrs(id, attrs) {
                eprintln!("保存任务属性失败: {error}");
            }
        }
        self.request_redraw();
    }

    /// 改某条联系线自己的样式。
    pub(crate) fn menu_set_relationship_style(
        &mut self,
        id: ElementId,
        style: om_core::RelationshipStyle,
    ) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.set_relationship_style(id, style) {
                eprintln!("设置联系线样式失败: {error}");
            }
        }
        self.request_redraw();
    }

    /// 按标记/标签筛选视图。
    pub(crate) fn menu_set_filter(&mut self, marker: Option<String>, label: Option<String>) {
        if self.state.is_some() {
            if let Some(state) = self.state.as_mut() {
                state.app.set_filter(marker, label);
            }
            self.rebuild_layout();
            self.request_redraw();
        }
    }

    /// 聚焦选中分支。
    pub(crate) fn menu_focus_selection(&mut self) {
        if self.state.is_some() {
            let id = self.state.as_ref().map(|state| state.app.selected());
            if let Some(state) = self.state.as_mut() {
                if let Some(id) = id {
                    if let Err(error) = state.app.set_focus(Some(id)) {
                        eprintln!("聚焦失败: {error}");
                    }
                }
            }
            self.rebuild_layout();
            self.request_redraw();
        }
    }

    /// 退出聚焦。
    pub(crate) fn menu_clear_focus(&mut self) {
        if self.state.is_some() {
            if let Some(state) = self.state.as_mut() {
                let _ = state.app.set_focus(None);
            }
            self.rebuild_layout();
            self.request_redraw();
        }
    }

    /// 设置选中节点填充色。
    pub(crate) fn menu_set_fill(&mut self, fill: Option<String>) {
        if self.state.is_some() {
            if let Some(state) = self.state.as_mut() {
                if let Err(error) = state.app.set_fill_for_selection(fill) {
                    eprintln!("设置填充色失败: {error}");
                }
            }
            self.request_redraw();
        }
    }

    /// 设置选中节点渐变。
    pub(crate) fn menu_set_gradient(&mut self, gradient: Option<String>) {
        if self.state.is_some() {
            if let Some(state) = self.state.as_mut() {
                if let Err(error) = state.app.set_gradient_for_selection(gradient) {
                    eprintln!("设置渐变失败: {error}");
                }
            }
            self.request_redraw();
        }
    }

    /// 设置选中节点文字色。
    pub(crate) fn menu_set_text_color(&mut self, text: Option<String>) {
        if self.state.is_some() {
            if let Some(state) = self.state.as_mut() {
                if let Err(error) = state.app.set_text_color_for_selection(text) {
                    eprintln!("设置文字色失败: {error}");
                }
            }
            self.request_redraw();
        }
    }

    /// 设置选中节点字号倍率。
    pub(crate) fn menu_set_font_scale(&mut self, scale: Option<f32>) {
        if self.state.is_some() {
            if let Some(state) = self.state.as_mut() {
                if let Err(error) = state.app.set_font_scale_for_selection(scale) {
                    eprintln!("设置字号失败: {error}");
                }
            }
            self.rebuild_layout();
            self.request_redraw();
        }
    }

    /// 提交标题与富文本区间（局部文字样式）。
    pub(crate) fn menu_set_rich_text(&mut self, id: TopicId, title: String, runs: Vec<TextRun>) {
        let result = self
            .state
            .as_mut()
            .map(|state| state.app.set_title_with_runs(id, title, runs))
            .transpose();
        match result {
            Ok(Some(())) => {
                self.rebuild_layout();
                self.update_ime_area();
                self.request_redraw();
            }
            Ok(None) => {}
            Err(error) => eprintln!("应用局部文字样式失败: {error}"),
        }
    }

    /// 清空选中节点的图标。
    pub(crate) fn menu_clear_icons(&mut self) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.set_icons_for_selection(Vec::new()) {
                eprintln!("清除节点图标失败: {error}");
            }
        }
        self.rebuild_layout();
        self.request_redraw();
    }

    /// 提交节点公式源码。
    pub(crate) fn menu_set_formula(&mut self, source: Option<String>) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.set_formula_for_selection(source) {
                eprintln!("设置公式失败: {error}");
            }
        }
        self.rebuild_layout();
        self.request_redraw();
    }

    /// 移除选中节点的图片。
    pub(crate) fn menu_remove_image(&mut self) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.set_image_for_selection(None) {
                eprintln!("移除图片失败: {error}");
            }
        }
        self.rebuild_layout();
        self.request_redraw();
    }

    /// 清空选中节点的附件。
    pub(crate) fn menu_clear_attachments(&mut self) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.clear_attachments() {
                eprintln!("清空附件失败: {error}");
            }
        }
        self.request_redraw();
    }
}
