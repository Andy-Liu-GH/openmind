//! 样式控件：形状、图标、配色、字号、渐变等预设常量，以及样式面板复用的小控件。
//!
//! 顶层样式工具条已取消，这些控件只在右侧样式面板里出现，避免同一组动作有两套入口。

use super::*;

/// 填充色预设：`None` 表示跟随主题。
pub(crate) const FILL_PRESETS: [(&str, Option<&str>); 6] = [
    ("跟随主题", None),
    ("白色", Some("#ffffff")),
    ("浅黄", Some("#fff3bf")),
    ("浅绿", Some("#d8f5d0")),
    ("浅蓝", Some("#d6e9ff")),
    ("浅粉", Some("#ffd9e6")),
];
/// 文字色预设。
pub(crate) const TEXT_PRESETS: [(&str, Option<&str>); 5] = [
    ("跟随主题", None),
    ("深灰", Some("#1a262e")),
    ("红色", Some("#c0392b")),
    ("蓝色", Some("#1f4e9c")),
    ("绿色", Some("#1e7a46")),
];
/// 渐变终点色预设。
pub(crate) const GRADIENT_PRESETS: [(&str, Option<&str>); 5] = [
    ("关闭（纯色）", None),
    ("浅青", Some("#d6f2ef")),
    ("浅蓝", Some("#cfe3ff")),
    ("浅紫", Some("#e6dcff")),
    ("浅橙", Some("#ffe3c9")),
];
/// 字号档位：比例值，样式面板上用 A− / A+ 逐步加减。
pub(crate) const FONT_SCALES: [f32; 4] = [0.85, 1.0, 1.25, 1.5];

/// 形状按钮：画一枚缩略图，选中时整体浮出浅蓝底。
pub(crate) fn shape_button(ui: &mut egui::Ui, shape: NodeShape, active: bool) -> bool {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(30.0, 26.0), egui::Sense::click());
    let radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
    if active {
        ui.painter()
            .rect_filled(rect, radius, crate::ui_theme::accent_faint());
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.5, crate::ui_theme::accent_soft()),
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, radius, crate::ui_theme::hover_bg());
    }
    let color = if active {
        crate::ui_theme::accent_dark()
    } else {
        crate::ui_theme::text()
    };
    draw_shape_thumb(ui.painter(), rect.shrink(7.0), shape, color);
    if response.hovered() {
        show_tool_hint(ui, rect, t(shape.label()));
    }
    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.clicked()
}

/// 形状缩略图：全部用基本图元画，不依赖字体与图标资源。
fn draw_shape_thumb(
    painter: &egui::Painter,
    rect: egui::Rect,
    shape: NodeShape,
    color: egui::Color32,
) {
    let stroke = egui::Stroke::new(1.4, color);
    let center = rect.center();
    match shape {
        NodeShape::Rect => {
            painter.rect_stroke(rect, 1.0, stroke, egui::StrokeKind::Inside);
        }
        NodeShape::RoundedRect => {
            painter.rect_stroke(rect, 4.0, stroke, egui::StrokeKind::Inside);
        }
        NodeShape::Ellipse => {
            painter.add(egui::Shape::ellipse_stroke(
                center,
                rect.size() * 0.5,
                stroke,
            ));
        }
        NodeShape::Capsule => {
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same((rect.height() * 0.5) as u8),
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        NodeShape::Diamond => {
            let points = vec![
                egui::pos2(center.x, rect.top()),
                egui::pos2(rect.right(), center.y),
                egui::pos2(center.x, rect.bottom()),
                egui::pos2(rect.left(), center.y),
            ];
            painter.add(egui::Shape::convex_polygon(
                points,
                egui::Color32::TRANSPARENT,
                stroke,
            ));
        }
        NodeShape::Underline => {
            painter.hline(rect.x_range(), rect.top(), stroke);
            painter.hline(
                rect.x_range(),
                rect.bottom() - 3.0,
                egui::Stroke::new(2.0, color),
            );
        }
    }
}

/// 颜色色块：26 见方的点击格，圆点 18 直径；`None` 画成带斜杠的空心圆（跟随主题）。
/// 选中态整个格子淡蓝底 + 圆点外一圈强调环，隔一臂距离也看得清选了哪个。
pub(crate) fn color_chip(
    ui: &mut egui::Ui,
    color: Option<egui::Color32>,
    active: bool,
    hint: &str,
) -> bool {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
    let cell_radius = egui::CornerRadius::same(7);
    let painter = ui.painter().clone();
    if active {
        painter.rect_filled(rect, cell_radius, crate::ui_theme::accent_faint());
    } else if response.hovered() {
        painter.rect_filled(rect, cell_radius, crate::ui_theme::hover_bg());
    }
    let center = rect.center();
    let dot = 9.0;
    match color {
        Some(color) => {
            painter.circle_filled(center, dot, color);
            painter.circle_stroke(
                center,
                dot,
                egui::Stroke::new(1.0, crate::ui_theme::border_strong()),
            );
        }
        None => {
            painter.circle_stroke(
                center,
                dot,
                egui::Stroke::new(1.2, crate::ui_theme::muted()),
            );
            painter.line_segment(
                [
                    egui::pos2(center.x - dot * 0.7, center.y + dot * 0.7),
                    egui::pos2(center.x + dot * 0.7, center.y - dot * 0.7),
                ],
                egui::Stroke::new(1.2, crate::ui_theme::muted()),
            );
        }
    }
    if active {
        painter.circle_stroke(
            center,
            dot + 2.0,
            egui::Stroke::new(2.0, crate::ui_theme::accent()),
        );
    }
    if response.hovered() {
        show_tool_hint(ui, rect, hint);
    }
    response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.clicked()
}

/// 把 `om_core::IconPrim` 画成 egui 笔画：画布端和这里共用一份几何，
/// 这样节点图标的形状不依赖字体字形。
pub(crate) fn paint_icon(
    ui: &egui::Ui,
    center: egui::Pos2,
    half: f32,
    prims: &[om_core::IconPrim],
    color: egui::Color32,
) {
    let painter = ui.painter();
    let map = |point: &(f32, f32)| egui::pos2(center.x + point.0 * half, center.y + point.1 * half);
    for prim in prims {
        match prim {
            om_core::IconPrim::Disc { center: c, radius } => {
                painter.circle_filled(
                    egui::pos2(center.x + c.0 * half, center.y + c.1 * half),
                    radius * half,
                    color,
                );
            }
            om_core::IconPrim::Box {
                center: c,
                half: extent,
                ..
            } => {
                let rect = egui::Rect::from_center_size(
                    egui::pos2(center.x + c.0 * half, center.y + c.1 * half),
                    egui::vec2(extent.0 * 2.0 * half, extent.1 * 2.0 * half),
                );
                painter.rect_filled(rect, 1.0, color);
            }
            om_core::IconPrim::Stroke { points, width } => {
                let stroke = egui::Stroke::new((width * half).max(1.0), color);
                for window in points.windows(2) {
                    painter.line_segment([map(&window[0]), map(&window[1])], stroke);
                }
            }
        }
    }
}

/// 小胶囊文字按钮：工具条上用来放「A-」「渐变」「样式面板」这类短动作。
pub(crate) fn pill_button(ui: &mut egui::Ui, label: &str, hint: &str) -> bool {
    pill_response(ui, label, hint).clicked()
}

fn pill_response(ui: &mut egui::Ui, label: &str, hint: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(12.0),
        crate::ui_theme::text(),
    );
    let size = egui::vec2(galley.size().x + 16.0, 24.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, radius, crate::ui_theme::hover_bg());
    }
    ui.painter().galley(
        egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        crate::ui_theme::text(),
    );
    if response.hovered() {
        show_tool_hint(ui, rect, hint);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

#[cfg(test)]
mod tests;
