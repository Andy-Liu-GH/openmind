//! 编辑与设置类独立弹窗：快捷键设置、局部文字样式、节点公式、元素文字/联系线样式、节点信息、外观设置、密码对话框。
//!
//! 与 `panels.rs` 同样的约定：只吃调用方算好的输入，回传给调用方结果或动作，不直接改 `Shell` 字段。

use super::*;

/// 快捷键设置：返回窗口是否仍然开着，录音请求与恢复默认写回调用方的局部变量。
pub(crate) fn panel_shortcuts(
    ctx: &egui::Context,
    still_open: bool,
    shortcuts: &Shortcuts,
    recording: Option<ShortcutAction>,
    start_recording: &mut Option<ShortcutAction>,
    actions: &mut Vec<MenuAction>,
) -> bool {
    let mut open = still_open;
    let mut close_clicked = false;
    egui::Window::new(t("快捷键设置"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.weak(t(
                "点「修改」后直接按新组合键；Esc 取消。同一按键只归属一个动作。",
            ));
            egui::Grid::new("shortcut-grid")
                .striped(true)
                .num_columns(3)
                .min_col_width(80.0)
                .show(ui, |ui| {
                    for action in ShortcutAction::ALL {
                        ui.label(t(action.label()));
                        let binding = shortcuts
                            .binding(action)
                            .unwrap_or_else(|| t("（未绑定）").to_owned());
                        ui.label(egui::RichText::new(binding).monospace());
                        ui.horizontal(|ui| {
                            let recording = recording == Some(action);
                            let label = if recording {
                                t("按下新键…")
                            } else {
                                t("修改")
                            };
                            if ui.small_button(label).clicked() {
                                *start_recording = Some(action);
                            }
                            if ui
                                .add_enabled(
                                    !shortcuts.is_default(action),
                                    egui::Button::new(t("恢复默认")).small(),
                                )
                                .clicked()
                            {
                                actions.push(MenuAction::ResetShortcut(action));
                            }
                        });
                        ui.end_row();
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(t("全部恢复默认")).clicked() {
                    actions.push(MenuAction::ResetAllShortcuts);
                }
                if crate::ui_theme::secondary_button(ui, t("关闭")) {
                    close_clicked = true;
                }
            });
        });
    open && !close_clicked
}

/// 局部文字样式：返回（应用，取消）。
pub(crate) fn panel_rich_text(ctx: &egui::Context, editor: &mut RichTextEditor) -> (bool, bool) {
    let mut apply = false;
    let mut cancel = false;
    egui::Window::new(t("局部文字样式"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(t("在标题里选中一段文字；不选则应用到整条标题"));
            let output = egui::TextEdit::singleline(&mut editor.title)
                .desired_width(380.0)
                .id_salt("rich-text-title")
                .show(ui);
            if let Some(range) = output.cursor_range {
                let (primary, secondary) = (range.primary.index.0, range.secondary.index.0);
                editor.start = primary.min(secondary);
                editor.end = primary.max(secondary);
            }
            let chars = editor.title.chars().count();
            let hint = if editor.start == editor.end {
                rich_no_selection_hint(chars)
            } else {
                rich_selection_hint(editor.start + 1, editor.end, chars)
            };
            ui.weak(hint);
            ui.add_space(6.0);
            ui.checkbox(&mut editor.bold, t("加粗"));
            ui.horizontal_wrapped(|ui| {
                ui.label(t("颜色："));
                let presets: [(&str, Option<&str>); 7] = [
                    ("跟随主题", None),
                    (t("深灰"), Some("#1a262e")),
                    (t("红"), Some("#c0392b")),
                    (t("蓝"), Some("#1f4e9c")),
                    (t("绿"), Some("#1e7a46")),
                    (t("橙"), Some("#b5651d")),
                    (t("紫"), Some("#6b3fa0")),
                ];
                for (label, value) in presets {
                    let active = editor.color.as_deref() == value;
                    if ui.selectable_label(active, label).clicked() {
                        editor.color = value.map(str::to_owned);
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::ui_theme::primary_button(ui, t("应用")) {
                    apply = true;
                }
                if crate::ui_theme::secondary_button(ui, t("取消")) {
                    cancel = true;
                }
            });
        });
    (apply, cancel)
}

/// 节点公式：返回（应用，取消）；LaTeX 子集实时预览。
pub(crate) fn panel_formula(ctx: &egui::Context, editor: &mut FormulaEditor) -> (bool, bool) {
    let mut apply = false;
    let mut cancel = false;
    egui::Window::new(t("节点公式"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(t(
                "LaTeX 子集：\\frac{a}{b}、\\alpha、x^2、\\sum 等会转成 Unicode 近似排版",
            ));
            ui.add(
                egui::TextEdit::singleline(&mut editor.source)
                    .desired_width(380.0)
                    .hint_text("例如 \\frac{a}{b} + \\alpha^2"),
            );
            ui.add_space(6.0);
            let preview = om_core::formula_display(editor.source.trim());
            if preview.trim().is_empty() {
                ui.weak(t("预览：（空，留空保存表示移除公式）"));
            } else {
                ui.label(format!("{}: {preview}", t("预览")));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::ui_theme::primary_button(ui, t("应用")) {
                    apply = true;
                }
                if crate::ui_theme::secondary_button(ui, t("取消")) {
                    cancel = true;
                }
            });
        });
    (apply, cancel)
}

/// 元素文字与联系线样式：返回（应用，取消）。
pub(crate) fn panel_element_editor(
    ctx: &egui::Context,
    editor: &mut ElementEditor,
) -> (bool, bool) {
    let mut apply = false;
    let mut cancel = false;
    egui::Window::new(edit_text_title(&editor.heading))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(t("文字（留空表示不显示）"));
            ui.add(egui::TextEdit::singleline(&mut editor.text).desired_width(260.0));
            if matches!(editor.target, ElementTarget::Relationship(_)) {
                ui.add_space(8.0);
                ui.separator();
                ui.label(t("线条样式（跟随默认时留空）"));
                ui.horizontal(|ui| {
                    let colors: [(&str, Option<&str>); 6] = [
                        (t("默认橙"), None),
                        (t("蓝"), Some("#3d7ea6")),
                        (t("绿"), Some("#2f8a63")),
                        (t("紫"), Some("#7b5ea7")),
                        (t("红"), Some("#b4453a")),
                        (t("灰"), Some("#7b8794")),
                    ];
                    for (label, value) in colors {
                        let active = editor.style_color.as_deref() == value;
                        if ui.selectable_label(active, label).clicked() {
                            editor.style_color = value.map(str::to_owned);
                        }
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(t("线型"));
                    if ui
                        .selectable_label(editor.style_dash.is_none(), t("默认"))
                        .clicked()
                    {
                        editor.style_dash = None;
                    }
                    for dash in om_core::EdgeDash::ALL {
                        if ui
                            .selectable_label(editor.style_dash == Some(dash), t(dash.label()))
                            .clicked()
                        {
                            editor.style_dash = Some(dash);
                        }
                    }
                });
                ui.add(egui::Slider::new(&mut editor.style_width, 0.5..=8.0).text(t("线宽")));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if crate::ui_theme::primary_button(ui, t("应用")) {
                    apply = true;
                }
                if crate::ui_theme::secondary_button(ui, t("取消")) {
                    cancel = true;
                }
            });
        });
    (apply, cancel)
}

/// 节点信息（备注/标签/标记/链接/演说备注）：返回（应用，取消）。
pub(crate) fn panel_node_meta(ctx: &egui::Context, editor: &mut NodeMetaEditor) -> (bool, bool) {
    let mut apply = false;
    let mut cancel = false;
    egui::Window::new(t("节点信息"))
        .collapsible(false)
        .resizable(true)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(t("备注（Markdown，留空表示无）"));
            ui.checkbox(&mut editor.preview_notes, t("预览 Markdown"));
            if editor.preview_notes {
                egui::ScrollArea::vertical()
                    .id_salt("notes-preview")
                    .max_height(180.0)
                    .show(ui, |ui| {
                        markdown_preview(ui, &editor.notes);
                    });
            } else {
                ui.add(
                    egui::TextEdit::multiline(&mut editor.notes)
                        .desired_rows(4)
                        .desired_width(320.0),
                );
            }
            ui.add_space(6.0);
            ui.label(t("标签（用逗号分隔，可填多个）"));
            ui.add(egui::TextEdit::singleline(&mut editor.labels).desired_width(320.0));
            ui.add_space(6.0);
            ui.label(t("标记（可多选）"));
            ui.horizontal_wrapped(|ui| {
                for (key, label) in om_core::MARKER_PRESETS {
                    let mut checked = editor.markers.iter().any(|item| item == key);
                    if ui.checkbox(&mut checked, label).changed() {
                        if checked {
                            editor.markers.push(key.to_owned());
                        } else {
                            editor.markers.retain(|item| item != key);
                        }
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(t("超链接（URL 或本地路径，留空表示无）"));
            ui.add(egui::TextEdit::singleline(&mut editor.hyperlink).desired_width(320.0));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(t("检查清单（每行一条，`[x]` 表示已完成）"));
                if let Some((done, total)) = checklist_progress(&editor.checklist) {
                    ui.weak(format!("{} {done} / {total}", t("已完成")));
                }
            });
            ui.add(
                egui::TextEdit::multiline(&mut editor.checklist)
                    .desired_rows(3)
                    .desired_width(320.0),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(t("表格（每行一条，列间用制表符或 `|` 分隔，首行为表头）"));
                let table = om_core::Table::parse_tsv(&editor.table);
                if !table.is_empty() {
                    ui.weak(format!(
                        "{} {} × {}",
                        t("表格尺寸"),
                        table.rows.len(),
                        table.cols()
                    ));
                }
            });
            ui.add(
                egui::TextEdit::multiline(&mut editor.table)
                    .desired_rows(4)
                    .desired_width(320.0),
            );
            ui.add_space(6.0);
            ui.label(t("演说备注（演示模式下显示，留空表示无）"));
            ui.add(
                egui::TextEdit::multiline(&mut editor.speaker_notes)
                    .desired_rows(3)
                    .desired_width(320.0),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::ui_theme::primary_button(ui, t("应用")) {
                    apply = true;
                }
                if crate::ui_theme::secondary_button(ui, t("取消")) {
                    cancel = true;
                }
            });
        });
    (apply, cancel)
}

/// 外观设置面板的返回值：窗口是否仍开着、编辑中的草稿、以及要发出去的动作。
pub(crate) struct AppearanceOutcome {
    pub(crate) open: bool,
    pub(crate) draft: om_core::DocumentStyle,
    pub(crate) actions: Vec<MenuAction>,
}

/// 清单编辑框的实时完成度：返回（已完成条数, 总条数），空清单返回 None。
/// 与 `CheckItem::parse_lines` 同一套判据：`[x]` / `☑` 开头算完成，空行不计。
fn checklist_progress(text: &str) -> Option<(usize, usize)> {
    let mut total = 0;
    let mut done = 0;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        total += 1;
        let lower = trimmed.to_lowercase();
        if lower.starts_with("[x]") || trimmed.starts_with('☑') {
            done += 1;
        }
    }
    (total > 0).then_some((done, total))
}

#[cfg(test)]
mod tests {
    use super::checklist_progress;

    #[test]
    fn checklist_progress_counts_done_and_skips_blank_lines() {
        assert_eq!(checklist_progress(""), None);
        assert_eq!(checklist_progress("  \n\t\n"), None);
        assert_eq!(
            checklist_progress("需求\n[x] 方案\n☑ 排期\n\n[X] 验收"),
            Some((3, 4))
        );
    }
}
