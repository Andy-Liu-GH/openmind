//! 全局界面配色与排版（egui 外壳，不含画布渲染）。
//!
//! 只做视觉统一：颜色、字号、圆角、间距、悬停反馈。
//! 交互逻辑（鼠标/键盘路由）不在这里，避免改到输入行为。

use egui::{vec2, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};

pub const CANVAS_BG: Color32 = Color32::from_rgb(243, 246, 241);
pub const CHROME_BG: Color32 = Color32::from_rgb(247, 249, 245);
pub const BAR_BG: Color32 = Color32::from_rgb(238, 242, 236);
pub const SURFACE: Color32 = Color32::from_rgb(255, 255, 255);
pub const BORDER: Color32 = Color32::from_rgb(219, 229, 216);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(204, 218, 201);
pub const TEXT: Color32 = Color32::from_rgb(34, 48, 42);
pub const MUTED: Color32 = Color32::from_rgb(124, 139, 129);
pub const ACCENT: Color32 = Color32::from_rgb(61, 122, 87);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(43, 94, 66);
pub const ACCENT_SOFT: Color32 = Color32::from_rgb(227, 239, 231);
pub const ACCENT_FAINT: Color32 = Color32::from_rgb(238, 245, 240);

/// 外壳统一字号：正文、按钮、菜单同尺寸，快捷键说明小一号。
pub const FONT_BODY: f32 = 13.0;
pub const FONT_SMALL: f32 = 11.0;
pub const FONT_TITLE: f32 = 15.0;

/// 统一 egui 视觉风格：浅色纸面 + 森林绿强调色。
pub fn apply(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Light);
    let mut style = (*ctx.style_of(egui::Theme::Light)).clone();
    // 窗口按事件重绘，没有持续帧循环；保留动画会让菜单/弹窗停在半透明的首帧。
    style.animation_time = 0.0;

    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(FONT_TITLE, FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new(FONT_BODY, FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            FontId::new(FONT_BODY, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(FONT_SMALL, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(12.0, FontFamily::Monospace),
        ),
    ]
    .into();

    style.spacing.item_spacing = vec2(8.0, 6.0);
    style.spacing.button_padding = vec2(9.0, 4.0);
    style.spacing.interact_size = vec2(40.0, 26.0);
    style.spacing.menu_margin = Margin::symmetric(6, 6);
    style.spacing.menu_width = 236.0;

    let mut visuals = egui::Visuals::light();
    visuals.dark_mode = false;
    visuals.panel_fill = CHROME_BG;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(38),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(30),
    };
    visuals.faint_bg_color = Color32::from_rgb(244, 247, 242);
    visuals.extreme_bg_color = SURFACE;
    visuals.text_edit_bg_color = Some(SURFACE);
    visuals.code_bg_color = Color32::from_rgb(240, 245, 238);
    visuals.hyperlink_color = ACCENT;
    visuals.weak_text_color = Some(MUTED);
    visuals.selection.bg_fill = ACCENT_SOFT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);

    let corner = CornerRadius::same(6);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = SURFACE;
    widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
    widgets.noninteractive.corner_radius = corner;
    widgets.inactive.bg_fill = SURFACE;
    // 默认没有底色，按钮与菜单项与背景齐平，只在悬停时浮出。
    widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    widgets.inactive.bg_stroke = Stroke::NONE;
    widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT);
    widgets.inactive.corner_radius = corner;
    widgets.inactive.expansion = 0.0;
    widgets.hovered.bg_fill = Color32::from_rgb(233, 240, 232);
    widgets.hovered.weak_bg_fill = Color32::from_rgb(233, 240, 232);
    widgets.hovered.bg_stroke = Stroke::NONE;
    widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT);
    widgets.hovered.corner_radius = corner;
    widgets.hovered.expansion = 0.0;
    widgets.active.bg_fill = ACCENT_SOFT;
    widgets.active.weak_bg_fill = ACCENT_SOFT;
    widgets.active.bg_stroke = Stroke::NONE;
    widgets.active.fg_stroke = Stroke::new(1.0, ACCENT_DARK);
    widgets.active.corner_radius = corner;
    widgets.active.expansion = 0.0;
    widgets.open.bg_fill = ACCENT_SOFT;
    widgets.open.weak_bg_fill = ACCENT_SOFT;
    widgets.open.bg_stroke = Stroke::NONE;
    widgets.open.fg_stroke = Stroke::new(1.0, ACCENT_DARK);
    widgets.open.corner_radius = corner;
    widgets.open.expansion = 0.0;

    style.visuals = visuals;
    ctx.all_styles_mut(move |target| {
        *target = style.clone();
    });
}

/// 主操作按钮（应用/确定/新建等）：实心强调色。
pub fn primary_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).strong())
            .fill(ACCENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(6))
            .min_size(vec2(72.0, 26.0)),
    )
    .clicked()
}

/// 次操作按钮（取消/关闭）：描边、无底色。
pub fn secondary_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add(
        egui::Button::new(egui::RichText::new(text).color(TEXT))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, BORDER_STRONG))
            .corner_radius(CornerRadius::same(6))
            .min_size(vec2(72.0, 26.0)),
    )
    .clicked()
}

/// 对话框统一内容宽度，避免每个弹窗宽窄不一。
pub const DIALOG_WIDTH: f32 = 380.0;
