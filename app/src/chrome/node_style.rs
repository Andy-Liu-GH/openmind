//! 样式面板的「节点」页：上半是选中节点的即时样式，下半是全文默认节点样式。
//!
//! 分工原则：样式面板按对象分三页（节点 / 连线 / 背景），不再另开一个属性面板；
//! 选区级改动走 `MenuAction` 立即生效并进撤销栈，文档级改动走草稿预览 + 完成时合并。

use super::*;
use crate::appearance::hex_to_color32;

/// 「节点」页需要的只读状态：选区概况 + 当前节点的样式快照。
pub(crate) struct NodeStyleState<'a> {
    pub(crate) selection_count: usize,
    pub(crate) title: Option<&'a str>,
    pub(crate) shape: NodeShape,
    pub(crate) style: &'a om_core::TopicStyle,
    pub(crate) icons: &'a [String],
    pub(crate) has_image: bool,
    pub(crate) attachment_count: usize,
}

/// 选区级样式：内容分「选区 / 形状 / 配色 / 文字 / 渐变 / 图标 / 更多」七节，
/// 每节一行小标题 + 一条细分隔线，控件全部右对齐成列。
pub(crate) fn node_tab(ui: &mut egui::Ui, state: &NodeStyleState) -> Vec<MenuAction> {
    let mut actions = Vec::new();
    ui.spacing_mut().item_spacing = egui::vec2(4.0, 6.0);
    selection_card(ui, state);
    section(ui, t("形状"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for candidate in NodeShape::ALL {
            if shape_button(ui, candidate, candidate == state.shape) {
                actions.push(MenuAction::Shape(candidate));
            }
        }
    });
    section(ui, t("配色"));
    labeled_row(ui, t("填充"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (label, value) in FILL_PRESETS {
                let active = state.style.fill.as_deref() == value;
                if color_chip(ui, value.map(hex_to_color32), active, t(label)) {
                    actions.push(MenuAction::SetFill(value.map(str::to_owned)));
                }
            }
        });
    });
    labeled_row(ui, t("文字色"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (label, value) in TEXT_PRESETS {
                let active = state.style.text.as_deref() == value;
                if color_chip(ui, value.map(hex_to_color32), active, t(label)) {
                    actions.push(MenuAction::SetTextColor(value.map(str::to_owned)));
                }
            }
        });
    });
    section(ui, t("文字"));
    labeled_row(ui, t("字号"), |ui| {
        font_stepper(ui, state.style.font_scale.unwrap_or(1.0), &mut actions);
    });
    section(ui, t("渐变"));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (label, value) in GRADIENT_PRESETS {
            let active = state.style.gradient.as_deref() == value;
            if color_chip(ui, value.map(hex_to_color32), active, t(label)) {
                actions.push(MenuAction::SetGradient(value.map(str::to_owned)));
            }
        }
    });
    section(ui, t("图标"));
    icon_grid(ui, state.icons, &mut actions);
    section(ui, t("更多"));
    let gap = 6.0;
    let col = ((ui.available_width() - gap) * 0.5).max(90.0);
    egui::Grid::new("node-style-more")
        .num_columns(2)
        .spacing([gap, gap])
        .min_col_width(col)
        .max_col_width(col)
        .show(ui, |ui| {
            let items = [
                (
                    t("备注"),
                    t("备注 / 标记 / 标签 / 链接"),
                    MenuAction::EditNodeMeta,
                ),
                (
                    t("任务"),
                    t("优先级 / 进度 / 起止日期"),
                    MenuAction::OpenTaskEditor,
                ),
                (t("富文本"), t("局部加粗 / 变色"), MenuAction::OpenRichText),
                (t("公式"), t("插入公式"), MenuAction::OpenFormula),
            ];
            for (index, (label, hint, action)) in items.into_iter().enumerate() {
                if action_block(ui, label, hint, col) {
                    actions.push(action);
                }
                if index % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    ui.add_space(2.0);
    ui.label(
        egui::RichText::new(if state.has_image {
            t("当前节点已插入图片")
        } else {
            t("图片与附件在「插入」菜单里添加")
        })
        .size(crate::ui_theme::FONT_SMALL)
        .color(crate::ui_theme::muted()),
    );
    if state.attachment_count > 0 {
        ui.label(
            egui::RichText::new(format!("附件 {} 个", state.attachment_count))
                .size(crate::ui_theme::FONT_SMALL)
                .color(crate::ui_theme::muted()),
        );
    }
    actions
}

/// 顶部选区卡片：左侧一条强调色竖条，有选区时白底描边，没选区时退成浅灰提示。
fn selection_card(ui: &mut egui::Ui, state: &NodeStyleState) {
    let has_selection = state.selection_count > 0;
    egui::Frame::new()
        .fill(if has_selection {
            crate::ui_theme::surface()
        } else {
            crate::ui_theme::bar_bg()
        })
        .stroke(if has_selection {
            egui::Stroke::new(1.0, crate::ui_theme::border())
        } else {
            egui::Stroke::NONE
        })
        .corner_radius(egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (bar, _) = ui.allocate_exact_size(egui::vec2(3.0, 30.0), egui::Sense::hover());
                ui.painter().rect_filled(
                    bar,
                    egui::CornerRadius::same(2),
                    if has_selection {
                        crate::ui_theme::accent()
                    } else {
                        crate::ui_theme::border_strong()
                    },
                );
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    if !has_selection {
                        ui.label(
                            egui::RichText::new(t("未选中节点"))
                                .size(13.0)
                                .strong()
                                .color(crate::ui_theme::text()),
                        );
                        ui.label(
                            egui::RichText::new(t("选中节点后，这里的改动会立刻生效"))
                                .size(crate::ui_theme::FONT_SMALL)
                                .color(crate::ui_theme::muted()),
                        );
                        return;
                    }
                    let title = state.title.unwrap_or_default();
                    ui.label(
                        egui::RichText::new(if title.is_empty() {
                            t("（无标题节点）")
                        } else {
                            title
                        })
                        .size(13.0)
                        .strong()
                        .color(crate::ui_theme::text()),
                    );
                    let detail = if state.selection_count > 1 {
                        format!("{} 个节点同时选中", state.selection_count)
                    } else {
                        t("已选中 1 个节点").to_owned()
                    };
                    ui.label(
                        egui::RichText::new(detail)
                            .size(crate::ui_theme::FONT_SMALL)
                            .color(crate::ui_theme::muted()),
                    );
                });
            });
        });
}

/// 小节标题：左侧小字名称，右侧一条到边的细线，线在行内垂直居中不与文字打架。
fn section(ui: &mut egui::Ui, label: &str) {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            egui::RichText::new(label)
                .size(crate::ui_theme::FONT_SMALL)
                .color(crate::ui_theme::muted()),
        );
        let remaining = ui.available_width();
        if remaining > 8.0 {
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(remaining, 12.0), egui::Sense::hover());
            ui.painter().hline(
                rect.x_range(),
                rect.center().y,
                egui::Stroke::new(1.0, crate::ui_theme::border()),
            );
        }
    });
}

/// 左标签 + 右控件的行：标签固定 52 宽，控件占满剩余宽度。
fn labeled_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        ui.set_min_height(24.0);
        ui.allocate_ui(egui::vec2(52.0, 24.0), |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(label)
                        .size(crate::ui_theme::FONT_SMALL)
                        .color(crate::ui_theme::text()),
                );
            });
        });
        add(ui);
    });
}

/// 字号步进：一条三段式控件（减一档 / 当前百分比 / 加一档），
/// 点中间段直接回到默认，比原来「A− / A+ / 归零」三个小胶囊更稳。
fn font_stepper(ui: &mut egui::Ui, current: f32, actions: &mut Vec<MenuAction>) {
    let width = 128.0;
    let height = 26.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, egui::CornerRadius::same(7), crate::ui_theme::bar_bg());
    let side = 32.0;
    let left = egui::Rect::from_min_size(rect.min, egui::vec2(side, height));
    let right = egui::Rect::from_min_size(
        egui::pos2(rect.right() - side, rect.top()),
        egui::vec2(side, height),
    );
    let middle = egui::Rect::from_min_max(
        egui::pos2(left.right(), rect.top()),
        egui::pos2(right.left(), rect.bottom()),
    );
    let decrease = ui.interact(
        left,
        ui.scope_id().with("font-step-decrease"),
        egui::Sense::click(),
    );
    let increase = ui.interact(
        right,
        ui.scope_id().with("font-step-increase"),
        egui::Sense::click(),
    );
    let reset = ui.interact(
        middle,
        ui.scope_id().with("font-step-reset"),
        egui::Sense::click(),
    );
    for (cell, response) in [(left, &decrease), (middle, &reset), (right, &increase)] {
        if response.hovered() {
            painter.rect_filled(
                cell.shrink2(egui::vec2(1.0, 1.0)),
                egui::CornerRadius::same(6),
                crate::ui_theme::hover_bg(),
            );
        }
    }
    let ink = crate::ui_theme::text();
    let stroke = egui::Stroke::new(1.6, ink);
    let center_y = rect.center().y;
    // 减：一条横线
    painter.line_segment(
        [
            egui::pos2(left.center().x - 5.0, center_y),
            egui::pos2(left.center().x + 5.0, center_y),
        ],
        stroke,
    );
    // 加：横竖各一条
    painter.line_segment(
        [
            egui::pos2(right.center().x - 5.0, center_y),
            egui::pos2(right.center().x + 5.0, center_y),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(right.center().x, center_y - 5.0),
            egui::pos2(right.center().x, center_y + 5.0),
        ],
        stroke,
    );
    painter.text(
        middle.center(),
        egui::Align2::CENTER_CENTER,
        format!("{:.0}%", current * 100.0),
        egui::FontId::proportional(12.0),
        ink,
    );
    if decrease
        .on_hover_text(t("字号减小一档"))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        let index = FONT_SCALES
            .iter()
            .position(|scale| *scale >= current - 0.01)
            .unwrap_or(0);
        let next = FONT_SCALES[index.saturating_sub(1)];
        if (next - current).abs() > 0.001 {
            actions.push(MenuAction::SetFontScale(Some(next)));
        }
    }
    if increase
        .on_hover_text(t("字号增大一档"))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        let index = FONT_SCALES
            .iter()
            .position(|scale| *scale > current + 0.01)
            .unwrap_or(FONT_SCALES.len() - 1);
        let next = FONT_SCALES[index];
        if (next - current).abs() > 0.001 {
            actions.push(MenuAction::SetFontScale(Some(next)));
        }
    }
    if reset
        .on_hover_text(t("点这里恢复默认字号"))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        actions.push(MenuAction::SetFontScale(None));
    }
}

/// 网格块按钮：白底描边、悬停淡蓝，两列铺满面板，比一排小胶囊好点。
fn action_block(ui: &mut egui::Ui, label: &str, hint: &str, width: f32) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
    let radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
    let painter = ui.painter().clone();
    let hovered = response.hovered();
    painter.rect_filled(
        rect,
        radius,
        if hovered {
            crate::ui_theme::accent_faint()
        } else {
            crate::ui_theme::surface()
        },
    );
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(
            1.0,
            if hovered {
                crate::ui_theme::accent_soft()
            } else {
                crate::ui_theme::border()
            },
        ),
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(12.5),
        if hovered {
            crate::ui_theme::accent_dark()
        } else {
            crate::ui_theme::text()
        },
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint)
        .clicked()
}

/// 图标格：20 个图标排成 5 列，点一个即切换，选中的图标带蓝环。
pub(crate) fn icon_grid(ui: &mut egui::Ui, icons: &[String], actions: &mut Vec<MenuAction>) {
    const COLUMNS: usize = 5;
    let cell = 30.0;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
        let width = cell * COLUMNS as f32 + 3.0 * (COLUMNS - 1) as f32;
        ui.set_max_width(width);
        for glyph in om_core::ICON_PRESETS.iter() {
            let active = icons.iter().any(|icon| icon == glyph.key);
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(cell, cell), egui::Sense::click());
            let radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
            let background = if active {
                crate::ui_theme::accent_faint()
            } else if response.hovered() {
                crate::ui_theme::hover_bg()
            } else {
                crate::ui_theme::surface()
            };
            ui.painter().rect_filled(rect, radius, background);
            let stroke = if active {
                egui::Stroke::new(1.0, crate::ui_theme::accent())
            } else {
                egui::Stroke::new(1.0, crate::ui_theme::border())
            };
            ui.painter()
                .rect_stroke(rect, radius, stroke, egui::StrokeKind::Inside);
            paint_icon(
                ui,
                rect.center(),
                9.0,
                glyph.prims(),
                if active {
                    crate::ui_theme::accent_dark()
                } else {
                    crate::ui_theme::muted()
                },
            );
            if response.hovered() {
                show_tool_hint(ui, rect, glyph.label);
            }
            if response.clicked() {
                actions.push(MenuAction::ToggleIcon(glyph.key.to_owned()));
            }
            let _ = response.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
    });
    if !icons.is_empty() && pill_button(ui, t("清除全部图标"), t("把当前节点的图标全部去掉"))
    {
        actions.push(MenuAction::ClearIcons);
    }
}

#[cfg(test)]
mod tests;
