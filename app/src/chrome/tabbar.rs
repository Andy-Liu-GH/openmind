//! 标签条：标签宽度裁剪与激活态绘制。

use super::*;

pub(crate) fn tab_bar(ui: &mut egui::Ui, labels: &[TabLabel], active: usize) -> Vec<TabAction> {
    let mut actions = Vec::new();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (index, label) in labels.iter().enumerate() {
            let is_active = index == active;
            let title = if label.dirty {
                format!("{} ●", label.name)
            } else {
                label.name.clone()
            };
            let title = fit_tab_title(ui, &title, TAB_MAX_TEXT);
            let galley = ui.painter().layout_no_wrap(
                title,
                egui::FontId::proportional(12.5),
                crate::ui_theme::text(),
            );
            let close_width = 18.0;
            let desired = egui::vec2(
                (galley.size().x + 16.0 + 8.0 + close_width).max(TAB_MIN_WIDTH),
                TAB_HEIGHT - 5.0,
            );
            let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
            let fill = if is_active {
                crate::ui_theme::surface()
            } else if response.hovered() {
                crate::ui_theme::hover_bg()
            } else {
                egui::Color32::TRANSPARENT
            };
            if fill != egui::Color32::TRANSPARENT {
                ui.painter().rect(
                    rect,
                    crate::ui_theme::RADIUS_BUTTON as f32,
                    fill,
                    if is_active {
                        egui::Stroke::new(1.0, crate::ui_theme::border())
                    } else {
                        egui::Stroke::NONE
                    },
                    egui::StrokeKind::Inside,
                );
                if is_active {
                    // 选中的标签带一点贴顶反光，和白底一起把「当前页」浮起来
                    ui.painter().hline(
                        egui::Rangef::new(rect.left() + 8.0, rect.right() - 8.0),
                        rect.top() + 1.0,
                        egui::Stroke::new(1.0, crate::ui_theme::highlight()),
                    );
                }
            }
            if is_active {
                ui.painter().hline(
                    egui::Rangef::new(rect.left() + 8.0, rect.right() - 8.0),
                    rect.bottom() - 1.0,
                    egui::Stroke::new(2.0, crate::ui_theme::accent()),
                );
            }
            let text_color = if is_active {
                crate::ui_theme::text()
            } else {
                crate::ui_theme::muted()
            };
            ui.painter().galley(
                egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y * 0.5),
                galley,
                text_color,
            );
            // 关闭按钮：只在悬停时显形，避免一排 × 抢视线
            let close_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - close_width * 0.5 - 2.0, rect.center().y),
                egui::vec2(close_width, close_width),
            );
            let hot = response.hover_pos().is_some_and(|p| close_rect.contains(p));
            if hot || is_active {
                ui.painter().text(
                    close_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "×",
                    egui::FontId::proportional(12.0),
                    if hot {
                        crate::ui_theme::accent_dark()
                    } else {
                        crate::ui_theme::muted()
                    },
                );
            }
            if response.clicked() {
                let on_close = response
                    .interact_pointer_pos()
                    .is_some_and(|position| close_rect.contains(position));
                if on_close {
                    actions.push(TabAction::Close(index));
                } else {
                    actions.push(TabAction::Activate(index));
                }
            }
            response.on_hover_text(&label.name);
        }
        if plus_button(ui, t("新建文件（Ctrl+N）")) {
            actions.push(TabAction::New);
        }
    });
    actions
}
/// 标签条末尾的新建按钮：一个圆形加号，和标签同高、悬停浮淡蓝底。
fn plus_button(ui: &mut egui::Ui, hint: &str) -> bool {
    let size = TAB_HEIGHT - 8.0;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::click());
    let radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, radius, crate::ui_theme::hover_bg());
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.0, crate::ui_theme::border()),
            egui::StrokeKind::Inside,
        );
        show_tool_hint(ui, rect, hint);
    }
    let color = if response.hovered() {
        crate::ui_theme::accent_dark()
    } else {
        crate::ui_theme::muted()
    };
    let arm = 4.5;
    let thickness = 1.4;
    ui.painter().line_segment(
        [
            egui::pos2(rect.center().x - arm, rect.center().y),
            egui::pos2(rect.center().x + arm, rect.center().y),
        ],
        egui::Stroke::new(thickness, color),
    );
    ui.painter().line_segment(
        [
            egui::pos2(rect.center().x, rect.center().y - arm),
            egui::pos2(rect.center().x, rect.center().y + arm),
        ],
        egui::Stroke::new(thickness, color),
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.clicked()
}
pub(crate) const TAB_MIN_WIDTH: f32 = 92.0;
pub(crate) const TAB_MAX_TEXT: f32 = 168.0;
/// 标签标题过长时按字符截断并补省略号（宽度预算按 12.5px 字号估算）。
pub(crate) fn fit_tab_title(ui: &mut egui::Ui, text: &str, budget: f32) -> String {
    let font = egui::FontId::proportional(12.5);
    let color = crate::ui_theme::text();
    if ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), color)
        .size()
        .x
        <= budget
    {
        return text.to_owned();
    }
    let mut result = String::new();
    for ch in text.chars() {
        let candidate = format!("{result}{ch}");
        let width = ui
            .painter()
            .layout_no_wrap(candidate.clone(), font.clone(), color)
            .size()
            .x;
        if width > budget - 14.0 {
            break;
        }
        result = candidate;
    }
    result.push('…');
    result
}

#[cfg(test)]
mod tests;
