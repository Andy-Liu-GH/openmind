//! 命令分发：快捷键、菜单、大纲与标签页动作，以及视图适配与缩放。

use super::*;

impl Shell {
    /// 落实菜单操作：文件命令、编辑按键与视图变换都复用既有入口。
    pub(crate) fn apply_menu_actions(&mut self, actions: Vec<MenuAction>) {
        for action in actions {
            match action {
                MenuAction::File(command) => self.run_file_command(command),
                MenuAction::Key(key) => self.apply_key(key),
                MenuAction::Edit => {
                    if let Some(state) = self.state.as_mut() {
                        state.app.begin_edit();
                    }
                    self.update_ime_area();
                    self.request_redraw();
                }
                MenuAction::ZoomIn => self.zoom_at_cursor(1.12),
                MenuAction::ZoomOut => self.zoom_at_cursor(1.0 / 1.12),
                MenuAction::Fit => self.fit_all(),
                MenuAction::CenterSelected => {
                    let selected = self
                        .state
                        .as_ref()
                        .map(|state| state.app.selected())
                        .unwrap_or_else(|| TopicId(1));
                    self.center_on(selected);
                    self.request_redraw();
                }
                MenuAction::ToggleOutline => {
                    self.outline_visible = !self.outline_visible;
                    self.fit_all();
                }
                MenuAction::ToggleMinimap => {
                    self.minimap_visible = !self.minimap_visible;
                    if !self.minimap_visible {
                        self.minimap_rect = None;
                    }
                    self.request_redraw();
                }
                MenuAction::ToggleZen => {
                    self.zen_mode = !self.zen_mode;
                    self.request_redraw();
                }
                MenuAction::ToggleCanvasFollow => {
                    crate::panel_prefs::set_canvas_follows_shell(
                        !crate::panel_prefs::canvas_follows_shell(),
                    );
                    self.request_redraw();
                }
                MenuAction::ToggleDarkShell => {
                    // 只换外壳色板：文档里的节点/连线外观仍由文档样式决定，
                    // 想要整张图也变暗，用「样式 → 预设 → 深色玻璃」。
                    crate::ui_theme::set_dark(!crate::ui_theme::dark());
                    if let Some(window) = self.state.as_ref() {
                        crate::ui_theme::apply(&window.egui_ctx);
                    }
                    self.request_redraw();
                }
                MenuAction::CopyFormat => self.menu_copy_format(FormatScope::All),
                MenuAction::CopyFormatText => self.menu_copy_format(FormatScope::Text),
                MenuAction::Eyedropper => {
                    self.eyedropper = true;
                    self.request_redraw();
                }
                MenuAction::NewFromTemplate(kind) => self.new_document_with(kind.build()),

                MenuAction::TidyFloating => self.menu_tidy_floating(),
                MenuAction::Layout(kind) => self.menu_set_layout(kind),
                MenuAction::BranchLayout(layout) => self.menu_set_branch_layout(layout),
                MenuAction::Shape(shape) => self.menu_set_shape(shape),
                MenuAction::AddRelationship => self.menu_add_relationship(),
                MenuAction::AddBoundary => self.menu_add_boundary(),
                MenuAction::AddSummary => self.menu_add_summary(),
                MenuAction::EditElement(target) => self.open_element_editor(target),
                MenuAction::DeleteElement(target) => self.menu_delete_element(target),
                MenuAction::RemoveElements => self.menu_remove_elements(),
                MenuAction::SetElementLabel(target, text) => {
                    self.menu_set_element_label(target, text)
                }
                MenuAction::EditNodeMeta => self.open_node_meta_editor(),
                MenuAction::SetNodeMeta(id, meta) => self.menu_set_node_meta(id, meta),
                MenuAction::ToggleViewPanel => {
                    self.view_panel_open = !self.view_panel_open;
                    self.request_redraw();
                }
                MenuAction::ToggleTableView => {
                    self.table_view_open = !self.table_view_open;
                    self.request_redraw();
                }
                MenuAction::SelectFromTable(id) => self.menu_select_from_table(id),
                MenuAction::ToggleTableRow(id) => self.menu_toggle_table_row(id),
                MenuAction::ToggleGantt => {
                    self.gantt_view_open = !self.gantt_view_open;
                    self.request_redraw();
                }
                MenuAction::SelectFromGantt(id) => self.menu_select_from_gantt(id),
                MenuAction::ToggleCalendar => {
                    self.calendar_open = !self.calendar_open;
                    if self.calendar_open {
                        // 打开时跳到"今天"所在月份，避免上次浏览过的月份把当前任务藏起来
                        self.calendar_view = crate::calendar::month_of(crate::today_iso_day());
                    }
                    self.request_redraw();
                }
                MenuAction::SelectFromCalendar(id) => self.menu_select_from_gantt(id),
                MenuAction::OpenTaskEditor => self.menu_open_task_editor(),
                MenuAction::SetTaskAttrs(id, attrs) => self.menu_set_task_attrs(id, attrs),
                MenuAction::RunPngExport => {
                    self.export_image(ImageExport::Png);
                }
                MenuAction::SetRelationshipStyle(id, style) => {
                    self.menu_set_relationship_style(id, style)
                }
                MenuAction::SetLanguage(language) => {
                    self.language = language;
                    crate::i18n::set_language(language);
                    crate::i18n::save_preference(language);
                    self.request_redraw();
                }
                MenuAction::SetFilter(marker, label) => self.menu_set_filter(marker, label),
                MenuAction::FocusSelection => self.menu_focus_selection(),
                MenuAction::ClearFocus => self.menu_clear_focus(),
                MenuAction::SetFill(fill) => self.menu_set_fill(fill),
                MenuAction::SetGradient(gradient) => self.menu_set_gradient(gradient),
                MenuAction::SetTextColor(text) => self.menu_set_text_color(text),
                MenuAction::SetFontScale(scale) => self.menu_set_font_scale(scale),
                MenuAction::SetTheme(index) => {
                    self.theme_index = index;
                    self.request_redraw();
                }
                MenuAction::OpenRichText => self.open_rich_text_editor(),
                MenuAction::SetRichText(id, title, runs) => {
                    self.menu_set_rich_text(id, title, runs)
                }
                MenuAction::ToggleIcon(key) => self.menu_toggle_icon(key),
                MenuAction::ClearIcons => self.menu_clear_icons(),
                MenuAction::OpenFormula => self.open_formula_editor(),
                MenuAction::SetFormula(source) => self.menu_set_formula(source),
                MenuAction::InsertImage => self.insert_image(),
                MenuAction::RemoveImage => self.menu_remove_image(),
                MenuAction::AddAttachment => self.add_attachment(),
                MenuAction::SaveAttachments => self.save_attachments(),
                MenuAction::ClearAttachments => self.menu_clear_attachments(),
                MenuAction::OpenShortcuts => {
                    self.shortcuts_open = true;
                    self.request_redraw();
                }
                MenuAction::ResetShortcut(action) => {
                    self.shortcuts.reset(action);
                    self.save_shortcuts();
                    self.request_redraw();
                }
                MenuAction::OpenAppearance => {
                    if let Some(state) = self.state.as_ref() {
                        self.appearance_draft = state.app.document_style().clone();
                        self.appearance_snapshot = self.appearance_draft.clone();
                    }
                    self.appearance_origin = None;
                    self.appearance_open = true;
                    self.request_redraw();
                }
                MenuAction::PreviewDocumentStyle(style) => self.menu_preview_document_style(style),
                MenuAction::CommitDocumentStyle => self.menu_commit_document_style(),
                MenuAction::CancelDocumentStyle(snapshot) => {
                    self.menu_cancel_document_style(snapshot)
                }
                MenuAction::ExportTheme => self.menu_export_theme(),
                MenuAction::ImportTheme => self.menu_import_theme(),
                MenuAction::ResetAllShortcuts => {
                    self.shortcuts.reset_all();
                    self.save_shortcuts();
                    self.request_redraw();
                }
                MenuAction::RegisterAssociation => match crate::register_document_association() {
                    Ok(()) => println!("已注册 .omd 文件关联（双击打开）"),
                    Err(error) => eprintln!("注册文件关联失败: {error}"),
                },
                MenuAction::SetExportScope(scope) => {
                    self.export_scope = scope;
                    self.request_redraw();
                }
                MenuAction::StartPresentation => self.start_presentation(),
                MenuAction::About => {
                    self.about_open = true;
                    self.request_redraw();
                }
                MenuAction::Diagnostics => {
                    self.diagnostics_text = log_tail(240);
                    self.diagnostics_open = true;
                    self.request_redraw();
                }
                MenuAction::Quit => {
                    self.quit_requested = true;
                }
                MenuAction::Search => self.toggle_search(),
                MenuAction::SearchJump(id) => self.jump_search_to(id),
                MenuAction::SearchClose => self.close_search(),
                MenuAction::SearchReplaceAll => self.replace_all_search(),
                MenuAction::ToggleBookmark => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.toggle_bookmark_selected() {
                            eprintln!("切换书签失败: {error}");
                        }
                    }
                    self.request_redraw();
                }
                MenuAction::ToggleReminders => {
                    self.refresh_reminders();
                    self.reminders_open = !self.reminders.is_empty() || !self.reminders_open;
                    self.request_redraw();
                }
                MenuAction::ToggleBookmarkList => {
                    self.bookmark_open = !self.bookmark_open;
                    self.request_redraw();
                }
                MenuAction::BookmarkJump(id) => self.jump_search_to(id),
                MenuAction::BookmarkRemove(id) => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.remove_bookmark(id) {
                            eprintln!("移除书签失败: {error}");
                        }
                    }
                    self.request_redraw();
                }
                MenuAction::CloseTab => self.close_active_tab(),
                MenuAction::InsertFloating => self.menu_insert_floating(),
                MenuAction::CopySelectionImage => self.copy_selection_image(),
                MenuAction::ConfirmPassword(action) => self.confirm_password(action),
                MenuAction::RollbackHistory(path) => self.rollback_history(path),
                MenuAction::OpenHistory => self.menu_open_history(),
                MenuAction::OpenCompare => self.menu_open_compare(),
                MenuAction::CloseCompare => {
                    self.compare = None;
                    self.request_redraw();
                }
                MenuAction::ExportCompareDiff => self.export_compare_diff(),
                MenuAction::ExportCompareDiffWord => self.export_compare_diff_word(),
                MenuAction::ExportCompareDiffHtml => self.export_compare_diff_html(),
                MenuAction::ExportCompareDiffExcel => self.export_compare_diff_excel(),
                MenuAction::AutoNumber => self.menu_auto_number(),
                MenuAction::BeautifySelection => self.menu_beautify_selection(),
                MenuAction::MergeSelection => self.menu_merge_selection(),
                MenuAction::SplitTopic => self.menu_split_topic(),
            }
        }
    }
}

impl Shell {
    /// 打开样式面板（Ctrl+Shift+I、工具条按钮共用）：先把当前文档样式读成草稿与快照。
    pub(crate) fn menu_open_appearance(&mut self) {
        if let Some(style) = self
            .state
            .as_ref()
            .map(|state| state.app.document_style().clone())
        {
            self.appearance_draft = style;
            self.appearance_snapshot = self.appearance_draft.clone();
        }
        self.appearance_origin = None;
        self.appearance_open = true;
        self.request_redraw();
    }
}

impl Shell {
    /// 格式刷：没拿刷子时取一份样式；已经拿着时再按一次就放下。
    ///
    /// - 选中多个节点：直接把主选中节点的样式刷到其余节点（一次撤销）；
    /// - 只选中一个：拿起刷子，之后点谁刷谁，Esc 或再按一次结束。
    pub(crate) fn menu_copy_format(&mut self, scope: FormatScope) {
        if self.format_brush.is_some() {
            self.format_brush = None;
            self.request_redraw();
            return;
        }
        self.format_scope = scope;
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let primary = state.app.selected();
        let others: Vec<TopicId> = state
            .app
            .selection()
            .iter()
            .copied()
            .filter(|id| *id != primary)
            .collect();
        let Some(brush) = state.app.format_brush_of(primary) else {
            return;
        };
        if others.is_empty() {
            self.format_brush = Some(brush);
        } else if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.paint_format(&others, &brush, scope) {
                eprintln!("格式刷失败: {error}");
            }
        }
        self.request_redraw();
    }

    /// 拿着刷子时点击节点：只套样式，不改选区，刷子留在手上可连续刷。
    pub(crate) fn paint_format_at(&mut self, topic: TopicId) {
        let Some(brush) = self.format_brush.clone() else {
            return;
        };
        let scope = self.format_scope;
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.paint_format(&[topic], &brush, scope) {
                eprintln!("格式刷失败: {error}");
            }
        }
        self.request_redraw();
    }
}
