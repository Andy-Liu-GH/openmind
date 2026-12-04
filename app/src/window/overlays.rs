//! 浮层：演示 HUD、后台排版进度、辅助视图、搜索浮层与右键菜单。

use super::*;
use crate::AttachmentWeight;

/// 演示进度浮层（M09）：只留一行提示，不遮挡画布。
pub(crate) fn hud_presentation(
    ctx: &egui::Context,
    page: usize,
    total: usize,
    elapsed: Option<Duration>,
    next: Option<&str>,
    flags: Option<&str>,
) {
    ctx.request_repaint_after(Duration::from_secs(1));
    let mut hud = slide_status(page, total);
    if let Some(elapsed) = elapsed {
        hud.push_str("  ·  ");
        hud.push_str(&presentation_elapsed_text(elapsed));
    }
    egui::Area::new(egui::Id::unique("presentation-hud"))
        .anchor(egui::Align2::CENTER_TOP, [0.0, 12.0])
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.label(hud);
                if let Some(flags) = flags {
                    ui.add(
                        egui::Label::new(egui::RichText::new(flags).size(11.0).weak())
                            .selectable(false),
                    );
                }
                if let Some(next) = next {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(presentation_next_text(next))
                                .size(11.0)
                                .weak(),
                        )
                        .selectable(false),
                    );
                }
            });
        });
}

/// 激光笔：演示时跟随鼠标画一个红点，不做真实输入劫持。
pub(crate) fn hud_presentation_laser(ctx: &egui::Context) {
    let Some(position) = ctx.input(|input| input.pointer.latest_pos()) else {
        return;
    };
    ctx.request_repaint();
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("presentation-laser"),
    ));
    painter.circle_filled(
        position,
        13.0,
        egui::Color32::from_rgba_unmultiplied(230, 40, 40, 46),
    );
    painter.circle_filled(
        position,
        7.0,
        egui::Color32::from_rgba_unmultiplied(235, 45, 45, 140),
    );
    painter.circle_filled(position, 3.2, egui::Color32::from_rgb(255, 70, 70));
}

/// 演说备注（批8）：演示时贴在底部，不挡节点本体。
pub(crate) fn hud_presentation_notes(ctx: &egui::Context, notes: &str) {
    egui::Area::new(egui::Id::unique("presentation-notes"))
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -18.0])
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_max_width(640.0);
                ui.label(egui::RichText::new(notes).size(14.0));
            });
        });
}

/// 大文档后台排版：先显示进度条，排完由 poll 换成整图。
pub(crate) fn hud_deferred_layout(ctx: &egui::Context, topics: usize) {
    egui::Area::new(egui::Id::unique("deferred-layout-hud"))
        .anchor(egui::Align2::CENTER_TOP, [0.0, 12.0])
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.label(egui::RichText::new(format!("正在排版 {topics} 个节点…")).size(12.5));
            });
        });
    ctx.request_repaint_after(Duration::from_millis(30));
}

/// 辅助视图浮层：筛选、聚焦与文档统计；点击一律推回动作队列。
#[allow(clippy::too_many_arguments)]
pub(crate) fn panel_view(
    ctx: &egui::Context,
    screen: egui::Rect,
    filter_marker: Option<&str>,
    filter_label: Option<&str>,
    markers: &[String],
    labels: &[String],
    focus_active: bool,
    focus_title: &str,
    stats: crate::DocStats,
    actions: &mut Vec<MenuAction>,
) {
    egui::Area::new(egui::Id::unique("view-panel"))
        .fixed_pos(egui::pos2(screen.right() - 320.0, CHROME_HEIGHT + 10.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_min_width(300.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t("辅助视图")).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(t("关闭")).clicked() {
                            actions.push(MenuAction::ToggleViewPanel);
                        }
                    });
                });
                ui.separator();
                ui.label(t("按标记筛选（M10-03）"));
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(filter_marker.is_none(), t("全部"))
                        .clicked()
                    {
                        actions.push(MenuAction::SetFilter(None, filter_label.map(str::to_owned)));
                    }
                    for marker in markers {
                        if ui
                            .selectable_label(
                                filter_marker == Some(marker.as_str()),
                                marker_label(marker),
                            )
                            .clicked()
                        {
                            actions.push(MenuAction::SetFilter(
                                Some(marker.clone()),
                                filter_label.map(str::to_owned),
                            ));
                        }
                    }
                });
                ui.label(t("按标签筛选"));
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(filter_label.is_none(), t("全部"))
                        .clicked()
                    {
                        actions.push(MenuAction::SetFilter(
                            filter_marker.map(str::to_owned),
                            None,
                        ));
                    }
                    for label in labels {
                        if ui
                            .selectable_label(filter_label == Some(label.as_str()), label)
                            .clicked()
                        {
                            actions.push(MenuAction::SetFilter(
                                filter_marker.map(str::to_owned),
                                Some(label.clone()),
                            ));
                        }
                    }
                });
                ui.separator();
                ui.label(format!("{}: {focus_title}", t("聚焦")));
                ui.horizontal(|ui| {
                    if ui.button(t("聚焦选中分支")).clicked() {
                        actions.push(MenuAction::FocusSelection);
                    }
                    if focus_active && ui.button(t("退出聚焦")).clicked() {
                        actions.push(MenuAction::ClearFocus);
                    }
                });
                ui.separator();
                ui.label(stats_line(stats.nodes, stats.depth, stats.chars));
                if stats.checklists > 0 {
                    ui.weak(format!(
                        "{} {} · {} {}/{}",
                        t("清单节点"),
                        stats.checklists,
                        t("已完成"),
                        stats.checklist_done,
                        stats.checklist_items
                    ));
                }
                if stats.tables > 0 {
                    ui.weak(format!("{} {}", t("表格节点"), stats.tables));
                }
                if stats.attachments > 0 || stats.images > 0 {
                    let attachments = if stats.attachment_bytes > 0 {
                        format!(
                            "{} {}（{}）",
                            t("附件"),
                            stats.attachments,
                            human_bytes(stats.attachment_bytes)
                        )
                    } else {
                        format!("{} {}", t("附件"), stats.attachments)
                    };
                    ui.weak(format!("{} · {} {}", attachments, t("图片"), stats.images));
                    match stats.attachment_weight() {
                        AttachmentWeight::Normal => {}
                        AttachmentWeight::Heavy => {
                            ui.label(
                                egui::RichText::new(t("附件较大，保存与导出会变慢"))
                                    .small()
                                    .color(egui::Color32::from_rgb(0xB4, 0x7A, 0x12)),
                            );
                        }
                        AttachmentWeight::VeryHeavy => {
                            ui.label(
                                egui::RichText::new(t(
                                    "附件已超过 32 MB，保存与导出明显变慢，建议拆分文档",
                                ))
                                .small()
                                .color(egui::Color32::from_rgb(0xB4, 0x3A, 0x2A)),
                            );
                        }
                    }
                }
            });
        });
}

/// 搜索浮层：命中列表按缩进展示，点击跳转；第二行是替换框（批10）。
/// 搜索浮层里的替换框状态（批10）；打包成一个结构，避免面板函数参数过长。
pub(crate) struct ReplaceBox<'a> {
    pub text: &'a str,
    pub active: bool,
    pub note: &'a str,
}

pub(crate) fn panel_search(
    ctx: &egui::Context,
    screen: egui::Rect,
    query: &str,
    replace: ReplaceBox<'_>,
    hits: &[crate::SearchHit],
    index: usize,
    actions: &mut Vec<MenuAction>,
) {
    egui::Area::new(egui::Id::unique("search-panel"))
        .fixed_pos(egui::pos2(screen.center().x - 210.0, CHROME_HEIGHT + 10.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_min_width(420.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t("搜索")).strong());
                    let shown = if query.is_empty() {
                        t("输入关键字后按回车跳转").to_owned()
                    } else {
                        format!("{query}▌")
                    };
                    let color = if query.is_empty() {
                        crate::ui_theme::muted()
                    } else {
                        crate::ui_theme::text()
                    };
                    ui.label(egui::RichText::new(shown).monospace().color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(t("关闭")).clicked() {
                            actions.push(MenuAction::SearchClose);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.label(t("替换为"));
                    let shown = if replace.active {
                        format!("{}▌", replace.text)
                    } else if replace.text.is_empty() {
                        t("（空，Tab 切换输入焦点）").to_owned()
                    } else {
                        replace.text.to_owned()
                    };
                    let color = if replace.active {
                        crate::ui_theme::text()
                    } else {
                        crate::ui_theme::muted()
                    };
                    ui.label(egui::RichText::new(shown).monospace().color(color));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ready = !query.trim().is_empty();
                        if ui
                            .add_enabled(ready, egui::Button::new(t("替换全部")))
                            .clicked()
                        {
                            actions.push(MenuAction::SearchReplaceAll);
                        }
                    });
                });
                if !replace.note.is_empty() {
                    ui.weak(replace.note);
                }
                ui.separator();
                if query.trim().is_empty() {
                    ui.weak(t("Ctrl+F 打开 · Esc 关闭 · 匹配全部节点标题"));
                } else if hits.is_empty() {
                    ui.weak(t("没有匹配的节点"));
                } else {
                    ui.weak(search_results_hint(hits.len()));
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for (slot, hit) in hits.iter().enumerate() {
                                let indent = "　".repeat(hit.depth.saturating_sub(1).min(6));
                                let title = if hit.title.trim().is_empty() {
                                    t("（空标题）")
                                } else {
                                    hit.title.as_str()
                                };
                                let label = format!("{indent}{title}");
                                if ui.selectable_label(slot == index, label).clicked() {
                                    actions.push(MenuAction::SearchJump(hit.id));
                                }
                            }
                        });
                }
            });
        });
}

/// 右键菜单行宽：所有项共用同一行宽，整行命中。
pub(crate) const CONTEXT_ROW_WIDTH: f32 = 214.0;

/// 右键菜单：位置按物理像素撤回逻辑坐标，所有项都是菜单动作。
/// 每一项都是"整行可点"——鼠标落在行内任意位置都能选中，不必对准文字。
pub(crate) fn panel_context(
    ctx: &egui::Context,
    position: [f32; 2],
    selected_shape: NodeShape,
    actions: &mut Vec<MenuAction>,
) {
    let points_per_pixel = ctx.pixels_per_point();
    let anchor = egui::pos2(
        position[0] / points_per_pixel,
        position[1] / points_per_pixel,
    );
    egui::Area::new(egui::Id::unique("context-menu"))
        .fixed_pos(anchor)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(2.0);
                let row = CONTEXT_ROW_WIDTH;
                for (label, shortcut, action) in [
                    ("重命名", None, MenuAction::Edit),
                    ("新建子节点", Some("Tab"), MenuAction::Key(Key::Tab)),
                    ("新建同级", Some("Enter"), MenuAction::Key(Key::Enter)),
                    ("升一级", Some("Shift+Tab"), MenuAction::Key(Key::Outdent)),
                    ("折叠 / 展开", None, MenuAction::Key(Key::ToggleCollapse)),
                    ("删除", Some("Delete"), MenuAction::Key(Key::Delete)),
                    ("复制", Some("Ctrl+C"), MenuAction::Key(Key::Copy)),
                    ("粘贴", Some("Ctrl+V"), MenuAction::Key(Key::Paste)),
                    (
                        "格式刷（复制样式）",
                        Some("Ctrl+Shift+F"),
                        MenuAction::CopyFormat,
                    ),
                    (
                        "吸管取色（点画布采样）",
                        Some("Ctrl+Shift+C"),
                        MenuAction::Eyedropper,
                    ),
                ] {
                    if crate::chrome::menu_row_width(ui, row, t(label), shortcut, None, true) {
                        actions.push(action);
                    }
                }
                let shape_row = crate::chrome::submenu_row(ui, row, t("形状"));
                egui::Popup::menu(&shape_row).show(|ui| {
                    for shape in NodeShape::ALL {
                        let label = if shape == selected_shape {
                            format!("✓ {}", t(shape.label()))
                        } else {
                            format!("　{}", t(shape.label()))
                        };
                        if crate::chrome::menu_row_width(
                            ui,
                            CONTEXT_ROW_WIDTH,
                            &label,
                            None,
                            None,
                            true,
                        ) {
                            actions.push(MenuAction::Shape(shape));
                            ui.close();
                        }
                    }
                });
                if crate::chrome::menu_row_width(
                    ui,
                    row,
                    t("节点信息（备注/标记/标签/链接）…"),
                    None,
                    None,
                    true,
                ) {
                    actions.push(MenuAction::EditNodeMeta);
                    ui.close();
                }
                let element_row = crate::chrome::submenu_row(ui, row, t("高级元素"));
                egui::Popup::menu(&element_row).show(|ui| {
                    for (label, action) in [
                        ("联系线", MenuAction::AddRelationship),
                        ("外框", MenuAction::AddBoundary),
                        ("概要", MenuAction::AddSummary),
                        ("删除关联元素", MenuAction::RemoveElements),
                    ] {
                        if crate::chrome::menu_row_width(
                            ui,
                            CONTEXT_ROW_WIDTH,
                            t(label),
                            None,
                            None,
                            true,
                        ) {
                            actions.push(action);
                            ui.close();
                        }
                    }
                });
                ui.add_space(2.0);
            });
        });
}

/// 书签浮层（批10）：列出收藏节点，点击跳转，行尾可移除。
pub(crate) fn panel_bookmarks(
    ctx: &egui::Context,
    screen: egui::Rect,
    rows: &[(TopicId, String, usize)],
    actions: &mut Vec<MenuAction>,
) {
    egui::Area::new(egui::Id::unique("bookmark-panel"))
        .fixed_pos(egui::pos2(screen.right() - 320.0, CHROME_HEIGHT + 10.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_min_width(280.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t("书签")).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(t("关闭")).clicked() {
                            actions.push(MenuAction::ToggleBookmarkList);
                        }
                    });
                });
                ui.separator();
                if rows.is_empty() {
                    ui.weak(t("暂无书签，Ctrl+B 收藏当前节点"));
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for (id, title, depth) in rows {
                                ui.horizontal(|ui| {
                                    let indent = "　".repeat(depth.saturating_sub(1).min(6));
                                    let label = if title.trim().is_empty() {
                                        t("（空标题）").to_owned()
                                    } else {
                                        format!("{indent}{title}")
                                    };
                                    if ui.selectable_label(false, label).clicked() {
                                        actions.push(MenuAction::BookmarkJump(*id));
                                    }
                                });
                                ui.horizontal(|ui| {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui.small_button(t("移除")).clicked() {
                                                actions.push(MenuAction::BookmarkRemove(*id));
                                            }
                                        },
                                    );
                                });
                            }
                        });
                }
            });
        });
}
/// 到期提醒浮层（批10）：按截止日期列出逾期与七天内到期的任务。
pub(crate) fn panel_reminders(
    ctx: &egui::Context,
    screen: egui::Rect,
    rows: &[(TopicId, String, String, bool)],
    actions: &mut Vec<MenuAction>,
) {
    egui::Area::new(egui::Id::unique("reminder-panel"))
        .fixed_pos(egui::pos2(screen.center().x - 220.0, CHROME_HEIGHT + 10.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_min_width(420.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(t("到期提醒")).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button(t("关闭")).clicked() {
                            actions.push(MenuAction::ToggleReminders);
                        }
                    });
                });
                ui.separator();
                if rows.is_empty() {
                    ui.weak(t("没有逾期或临近截止的任务"));
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            for (id, title, due, overdue) in rows {
                                let date = &due[..due.len().min(10)];
                                let color = if *overdue {
                                    crate::ui_theme::error()
                                } else {
                                    crate::ui_theme::text()
                                };
                                let label = format!("{date}　{title}");
                                let text = if *overdue {
                                    format!("{label}　（{}）", t("已逾期"))
                                } else {
                                    label
                                };
                                if ui
                                    .selectable_label(false, egui::RichText::new(text).color(color))
                                    .clicked()
                                {
                                    actions.push(MenuAction::BookmarkJump(*id));
                                }
                            }
                        });
                }
            });
        });
}

/// 附件总占用：小文件用 B，正常显示一位小数的 KB / MB。
fn human_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}
