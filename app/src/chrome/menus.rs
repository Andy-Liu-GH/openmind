//! 文件与编辑菜单：把点击转成 `MenuAction`，样式/视图/布局/帮助在 `menus_view`。

use super::*;

/// 菜单栏回显所需的只读状态，逐项传给各分组。
pub(crate) struct MenuContext<'a> {
    pub(crate) toggles: MenuToggles,
    pub(crate) layout_kind: LayoutKind,
    pub(crate) branch_layout: Option<LayoutKind>,
    pub(crate) elements: &'a [ElementEntry],
    pub(crate) has_image: bool,
    pub(crate) attachment_count: usize,
    pub(crate) export_scope: crate::ExportScope,
}

/// 文件菜单：标签、打开/保存、加密、历史、导入、按范围导出与主题。
pub(crate) fn menu_file(ui: &mut egui::Ui, ctx: &MenuContext, actions: &mut Vec<MenuAction>) {
    menu_bar_menu(ui, t("文件"), |ui| {
        menu_panel(ui);
        if menu_item(ui, t("新建文件"), Some("Ctrl+N")) {
            actions.push(MenuAction::File(FileCommand::New));
            ui.close();
        }
        ui.menu_button(t("从模板新建"), |ui| {
            menu_panel(ui);
            for kind in TemplateKind::ALL {
                if menu_item(ui, t(kind.label()), None) {
                    actions.push(MenuAction::NewFromTemplate(kind));
                    ui.close();
                }
            }
        });
        if menu_item(ui, t("关闭文件"), Some("Ctrl+W")) {
            actions.push(MenuAction::CloseTab);
            ui.close();
        }
        if menu_item(ui, t("打开…"), Some("Ctrl+O")) {
            actions.push(MenuAction::File(FileCommand::Open));
            ui.close();
        }
        if menu_item(ui, t("导入…"), None) {
            actions.push(MenuAction::File(FileCommand::Import));
            ui.close();
        }
        if menu_item(ui, t("并排对照…"), None) {
            actions.push(MenuAction::OpenCompare);
            ui.close();
        }
        if menu_item(ui, t("关闭并排对照"), None) {
            actions.push(MenuAction::CloseCompare);
            ui.close();
        }
        if menu_item(ui, t("导出对照差异…"), None) {
            actions.push(MenuAction::ExportCompareDiff);
            ui.close();
        }
        if menu_item(ui, t("导出对照差异（Word）…"), None) {
            actions.push(MenuAction::ExportCompareDiffWord);
            ui.close();
        }
        if menu_item(ui, t("导出对照差异（HTML）…"), None) {
            actions.push(MenuAction::ExportCompareDiffHtml);
            ui.close();
        }
        if menu_item(ui, t("导出对照差异（Excel）…"), None) {
            actions.push(MenuAction::ExportCompareDiffExcel);
            ui.close();
        }
        ui.separator();
        if menu_item(ui, t("保存"), Some("Ctrl+S")) {
            actions.push(MenuAction::File(FileCommand::Save));
            ui.close();
        }
        if menu_item(ui, t("另存为…"), Some("Ctrl+Shift+S")) {
            actions.push(MenuAction::File(FileCommand::SaveAs));
            ui.close();
        }
        if menu_item(ui, t("加密另存为…"), None) {
            actions.push(MenuAction::File(FileCommand::SaveEncrypted));
            ui.close();
        }
        if menu_item(ui, t("版本历史…"), None) {
            actions.push(MenuAction::OpenHistory);
            ui.close();
        }
        ui.separator();
        // 十三个导出格式收进一个子菜单，避免主菜单被导出项淹没
        ui.menu_button(t("导出"), |ui| {
            menu_panel(ui);
            for (label, command) in [
                ("导出 Markdown…", FileCommand::ExportMarkdown),
                ("导出 OPML…", FileCommand::ExportOpml),
                ("导出 FreeMind…", FileCommand::ExportFreeMind),
                ("导出 XMind…", FileCommand::ExportXMind),
                ("导出 Word 文档…", FileCommand::ExportWord),
                ("导出 Excel 表格…", FileCommand::ExportExcel),
                ("导出交互式网页…", FileCommand::ExportHtml),
                ("导出 PPTX 演示文稿…", FileCommand::ExportPptx),
                ("导出 PNG 图片（2×）…", FileCommand::ExportPng),
                ("导出分享长图（透明底 3×）…", FileCommand::ExportSharePng),
                ("导出 PDF…", FileCommand::ExportPdf),
                ("导出分页 PDF（A4，长图打印）…", FileCommand::ExportPdfA4),
                ("导出幻灯片 PDF（一节点一页）…", FileCommand::ExportSlides),
                ("导出 SVG 矢量图…", FileCommand::ExportSvg),
            ] {
                if menu_item(ui, t(label), None) {
                    actions.push(MenuAction::File(command));
                    ui.close();
                }
            }
            ui.separator();
            ui.menu_button(t("导出范围"), |ui| {
                menu_panel(ui);
                for scope in [
                    crate::ExportScope::Whole,
                    crate::ExportScope::Branch,
                    crate::ExportScope::Selection,
                ] {
                    if menu_check_item(ui, t(scope.label()), scope == ctx.export_scope) {
                        actions.push(MenuAction::SetExportScope(scope));
                        ui.close();
                    }
                }
            });
        });
        ui.separator();
        if menu_item(ui, t("关联 .omd 文件（双击打开）"), None) {
            actions.push(MenuAction::RegisterAssociation);
            ui.close();
        }
        if menu_item(ui, t("退出"), None) {
            actions.push(MenuAction::Quit);
            ui.close();
        }
    });
}

/// 编辑菜单：选区编辑、图片与附件、联系线/外框/概要、局部文字样式、节点形状与配色。
pub(crate) fn menu_edit(ui: &mut egui::Ui, _ctx: &MenuContext, actions: &mut Vec<MenuAction>) {
    menu_bar_menu(ui, t("编辑"), |ui| {
        menu_panel(ui);
        menu_section(ui, t("剪贴板与历史"));
        for (label, key, hint) in [
            ("撤销", Key::Undo, "Ctrl+Z"),
            ("重做", Key::Redo, "Ctrl+Y"),
            ("复制", Key::Copy, "Ctrl+C"),
            ("粘贴", Key::Paste, "Ctrl+V"),
            ("全选", Key::SelectAll, "Ctrl+A"),
            ("删除", Key::Delete, "Delete"),
        ] {
            if menu_item(ui, label, Some(hint)) {
                actions.push(MenuAction::Key(key));
                ui.close();
            }
        }
        menu_section(ui, t("节点内容"));
        if menu_item(ui, t("自动编号子节点"), None) {
            actions.push(MenuAction::AutoNumber);
            ui.close();
        }
        if menu_item(ui, t("整理标题空格与标点"), None) {
            actions.push(MenuAction::BeautifySelection);
            ui.close();
        }
        if menu_item(ui, t("格式刷：复制选中节点样式"), Some("Ctrl+Shift+F")) {
            actions.push(MenuAction::CopyFormat);
            ui.close();
        }
        if menu_item(ui, t("格式刷：只刷文字色与字号"), None) {
            actions.push(MenuAction::CopyFormatText);
            ui.close();
        }
        if menu_item(ui, t("合并选中节点"), None) {
            actions.push(MenuAction::MergeSelection);
            ui.close();
        }
        if menu_item(ui, t("拆分选中节点（按换行）"), None) {
            actions.push(MenuAction::SplitTopic);
            ui.close();
        }

        menu_section(ui, t("查找与设置"));
        if menu_item(ui, t("搜索…"), Some("Ctrl+F")) {
            actions.push(MenuAction::Search);
            ui.close();
        }
        if menu_item(ui, t("快捷键设置…"), None) {
            actions.push(MenuAction::OpenShortcuts);
            ui.close();
        }
    });
}

/// 插入菜单：自由主题、图片、附件、联系线/外框/概要这类「往图里加东西」的动作。
pub(crate) fn menu_insert(ui: &mut egui::Ui, ctx: &MenuContext, actions: &mut Vec<MenuAction>) {
    menu_bar_menu(ui, t("插入"), |ui| {
        menu_panel(ui);
        if menu_item(ui, t("插入自由主题（空白双击）"), None) {
            actions.push(MenuAction::InsertFloating);
            ui.close();
        }
        if menu_item(ui, t("复制所选分支为图片"), None) {
            actions.push(MenuAction::CopySelectionImage);
            ui.close();
        }
        menu_section(ui, t("图片与附件"));
        ui.menu_button(t("图片"), |ui| {
            menu_panel(ui);
            if menu_item(ui, t("插入图片…"), None) {
                actions.push(MenuAction::InsertImage);
                ui.close();
            }
            let remove_label = if ctx.has_image {
                "移除图片"
            } else {
                "移除图片（当前无图片）"
            };
            if menu_row(ui, remove_label, None, None, ctx.has_image) {
                actions.push(MenuAction::RemoveImage);
                ui.close();
            }
        });
        ui.menu_button(t("附件"), |ui| {
            menu_panel(ui);
            if menu_item(ui, t("添加附件…"), None) {
                actions.push(MenuAction::AddAttachment);
                ui.close();
            }
            let save_label = format!("导出全部附件…（{} 个）", ctx.attachment_count);
            if menu_row(ui, &save_label, None, None, ctx.attachment_count > 0) {
                actions.push(MenuAction::SaveAttachments);
                ui.close();
            }
            if menu_row(ui, "清空附件", None, None, ctx.attachment_count > 0) {
                actions.push(MenuAction::ClearAttachments);
                ui.close();
            }
        });
        menu_section(ui, t("元素"));
        ui.menu_button(t("联系线 / 外框 / 概要"), |ui| {
            menu_panel(ui);
            if menu_item(ui, t("联系线（连接选中节点）"), None) {
                actions.push(MenuAction::AddRelationship);
                ui.close();
            }
            if menu_item(ui, t("外框（包裹选中节点及子树）"), None) {
                actions.push(MenuAction::AddBoundary);
                ui.close();
            }
            if menu_item(ui, t("到期提醒（逾期 / 七天内）"), None) {
                actions.push(MenuAction::ToggleReminders);
                ui.close();
            }
            if menu_item(ui, t("书签（Ctrl+B 切换）"), None) {
                actions.push(MenuAction::ToggleBookmark);
                ui.close();
            }
            if menu_item(ui, t("书签列表…"), None) {
                actions.push(MenuAction::ToggleBookmarkList);
                ui.close();
            }
            if menu_item(ui, t("概要（汇总选中兄弟节点）"), None) {
                actions.push(MenuAction::AddSummary);
                ui.close();
            }
            if menu_item(ui, t("删除选中节点上的元素"), None) {
                actions.push(MenuAction::RemoveElements);
                ui.close();
            }
            if !ctx.elements.is_empty() {
                ui.separator();
                ui.menu_button(t("编辑文字"), |ui| {
                    menu_panel(ui);
                    for entry in ctx.elements {
                        if menu_item(ui, &entry.label, None) {
                            actions.push(MenuAction::EditElement(entry.target));
                            ui.close();
                        }
                    }
                });
                ui.menu_button(t("删除元素"), |ui| {
                    menu_panel(ui);
                    for entry in ctx.elements {
                        if menu_item(ui, &entry.label, None) {
                            actions.push(MenuAction::DeleteElement(entry.target));
                            ui.close();
                        }
                    }
                });
            }
        });
    });
}
