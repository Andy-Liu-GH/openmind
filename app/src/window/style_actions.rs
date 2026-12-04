//! 文档级样式、主题文件与元素增删的动作实现：外观预览/提交/取消、主题导入导出、联系线-外框-概要、形状与版本历史。

use super::*;

impl Shell {
    pub(crate) fn menu_preview_document_style(&mut self, style: Box<om_core::DocumentStyle>) {
        if let Some(state) = self.state.as_mut() {
            if self.appearance_origin.is_none() {
                self.appearance_origin = Some(state.app.document_style().clone());
            }
            state.app.preview_document_style(*style);
        }
        self.request_redraw();
    }

    /// 外观提交：把这一段预览合并成一条撤销。
    pub(crate) fn menu_commit_document_style(&mut self) {
        if let Some(state) = self.state.as_mut() {
            if let Some(origin) = self.appearance_origin.take() {
                state.app.commit_document_style_since(origin);
            }
        }
        persist_recent_colors();
        self.request_redraw();
    }

    /// 给选中节点的子节点自动编号。
    pub(crate) fn menu_auto_number(&mut self) {
        let selected = self
            .state
            .as_ref()
            .map(|state| state.app.selected())
            .unwrap_or_else(|| TopicId(1));
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.auto_number_children(selected) {
                eprintln!("自动编号失败: {error}");
            }
        }
        self.rebuild_layout();
    }

    /// 美化选中节点标题。
    pub(crate) fn menu_beautify_selection(&mut self) {
        if let Some(state) = self.state.as_mut() {
            match state.app.beautify_selection() {
                Ok(changed) => println!("已美化 {changed} 个节点标题"),
                Err(error) => eprintln!("美化失败: {error}"),
            }
        }
        self.rebuild_layout();
    }

    /// 合并选中节点。
    pub(crate) fn menu_merge_selection(&mut self) {
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.merge_selection() {
                eprintln!("合并节点失败: {error}");
            }
        }
        self.rebuild_layout();
    }

    /// 把选中节点拆成一行一子。
    pub(crate) fn menu_split_topic(&mut self) {
        let selected = self
            .state
            .as_ref()
            .map(|state| state.app.selected())
            .unwrap_or_else(|| TopicId(1));
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.split_topic(selected) {
                eprintln!("拆分节点失败: {error}");
            }
        }
        self.rebuild_layout();
    }

    /// 在视口中心插入一个自由主题。
    pub(crate) fn menu_insert_floating(&mut self) {
        if let Some(viewport) = self.viewport() {
            let world = self
                .view
                .screen_to_world([viewport[0] * 0.5, viewport[1] * 0.5], viewport);
            self.insert_floating_at(world);
        }
    }

    /// 打开版本历史面板。
    pub(crate) fn menu_open_history(&mut self) {
        self.history_open = true;
        self.request_redraw();
    }

    /// 切换某个节点图标：已选则移除，未选则追加，然后重建布局。
    pub(crate) fn menu_toggle_icon(&mut self, key: String) {
        if self.state.is_some() {
            let mut icons = self
                .state
                .as_ref()
                .map(|state| state.app.selected_icons())
                .unwrap_or_default();
            if let Some(position) = icons.iter().position(|icon| icon == &key) {
                icons.remove(position);
            } else {
                icons.push(key);
            }
            if let Some(state) = self.state.as_mut() {
                if let Err(error) = state.app.set_icons_for_selection(icons) {
                    eprintln!("设置节点图标失败: {error}");
                }
            }
            self.rebuild_layout();
            self.request_redraw();
        }
    }

    /// 导入 `.omtheme`：成功后重建布局，失败只记日志。
    pub(crate) fn menu_import_theme(&mut self) {
        let filters = [FileFilter::new(t("OpenMind 主题 (*.omtheme)"), "*.omtheme")];
        if let Some(path) = dialogs::open_file("导入主题", &filters) {
            let result = self
                .state
                .as_mut()
                .ok_or_else(|| "文档未加载".to_owned())
                .and_then(|state| state.app.import_theme(&path).map_err(|e| e.to_string()));
            match result {
                Ok(()) => {
                    println!("已导入主题 {}", path.display());
                    self.rebuild_layout();
                }
                Err(error) => eprintln!("导入主题失败: {error}"),
            }
        }
    }

    /// 把当前外观导出成 `.omtheme`。
    pub(crate) fn menu_export_theme(&mut self) {
        let suggested = documents_directory().join("外观主题.omtheme");
        let filters = [FileFilter::new(t("OpenMind 主题 (*.omtheme)"), "*.omtheme")];
        if let Some(path) = dialogs::save_file("导出主题", &suggested, &filters) {
            let result = self
                .state
                .as_ref()
                .ok_or_else(|| "文档未加载".to_owned())
                .and_then(|state| state.app.export_theme(&path).map_err(|e| e.to_string()));
            match result {
                Ok(()) => println!("已导出主题 {}", path.display()),
                Err(error) => eprintln!("导出主题失败: {error}"),
            }
        }
    }

    /// 取消外观编辑：没提交过就擦掉预览，提交过则按一次正常修改恢复。
    pub(crate) fn menu_cancel_document_style(&mut self, snapshot: Box<om_core::DocumentStyle>) {
        if let Some(state) = self.state.as_mut() {
            match self.appearance_origin.take() {
                // 还没提交过：擦掉预览，不留下撤销记录
                Some(_) => state.app.preview_document_style(*snapshot),
                // 已经有提交：按一次正常修改恢复外观
                None => {
                    if let Err(error) = state.app.set_document_style(*snapshot) {
                        eprintln!("恢复外观样式失败: {error}");
                    }
                }
            }
        }
        persist_recent_colors();
        self.request_redraw();
    }

    /// 为选中节点建概要，成功后直接开元素编辑。
    pub(crate) fn menu_add_summary(&mut self) {
        let created = self
            .state
            .as_mut()
            .map(|state| state.app.add_summary_for_selection())
            .transpose()
            .map(|inner| inner.flatten());
        match created {
            Ok(Some(id)) => {
                self.rebuild_layout();
                self.open_element_editor(ElementTarget::Summary(id));
            }
            Ok(None) => eprintln!("概要需要至少选中同一父节点下的两个节点"),
            Err(error) => eprintln!("创建概要失败: {error}"),
        }
    }

    /// 为选中节点建外框，成功后直接开元素编辑。
    pub(crate) fn menu_add_boundary(&mut self) {
        let created = self
            .state
            .as_mut()
            .map(|state| state.app.add_boundary_for_selection())
            .transpose()
            .map(|inner| inner.flatten());
        match created {
            Ok(Some(id)) => {
                self.rebuild_layout();
                self.open_element_editor(ElementTarget::Boundary(id));
            }
            Ok(None) => eprintln!("外框需要先选中节点"),
            Err(error) => eprintln!("创建外框失败: {error}"),
        }
    }

    /// 为选中的两个节点建联系线，成功后直接开元素编辑。
    pub(crate) fn menu_add_relationship(&mut self) {
        let created = self
            .state
            .as_mut()
            .map(|state| state.app.add_relationship_for_selection())
            .transpose()
            .map(|inner| inner.flatten());
        match created {
            Ok(Some(id)) => {
                self.rebuild_layout();
                self.open_element_editor(ElementTarget::Relationship(id));
            }
            Ok(None) => eprintln!("联系线需要至少选中两个节点"),
            Err(error) => eprintln!("创建联系线失败: {error}"),
        }
    }

    /// 改选中节点的形状：改了就重建布局并刷新 IME 区。
    pub(crate) fn menu_set_shape(&mut self, shape: NodeShape) {
        let changed = self
            .state
            .as_mut()
            .map(|state| state.app.set_shape_of_selection(shape))
            .transpose();
        match changed {
            Ok(Some(())) => {
                self.rebuild_layout();
                self.update_ime_area();
                self.request_redraw();
            }
            Ok(None) => {}
            Err(error) => eprintln!("设置节点形状失败: {error}"),
        }
    }
}
