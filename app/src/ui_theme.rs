//! 全局界面配色与排版（egui 外壳，不含画布渲染）。
//!
//! 只做视觉统一：颜色、字号、圆角、间距、悬停反馈。
//! 交互逻辑（鼠标/键盘路由）不在这里，避免改到输入行为。
//!
//! 浅色「液态玻璃」方向：近白蓝底 + 半透面板 + 高光描边 + 品牌蓝发光。
//! 画布默认样式同步在 `om_core::DocumentStyle::modern()`，保持外壳与画布一致。

use egui::{vec2, Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle};

// 外壳色板：浅色「液态玻璃」与深色「夜间玻璃」两套，字段一一对应。
//
// 令牌不再写成常量，而是走 `palette()` 取当前主题的一份色板：切主题只需换一份
// `Palette`，所有绘制点（菜单、工具条、侧栏、弹窗）同步变色。字段名保持浅色语义
// （`text` 就是"正文色"），深色板里再给出反色值。
#[derive(Clone, Copy)]
pub struct Palette {
    pub canvas_bg: Color32,
    pub chrome_bg: Color32,
    pub bar_bg: Color32,
    pub surface: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_dark: Color32,
    pub accent_soft: Color32,
    pub accent_faint: Color32,
    pub hover_bg: Color32,
    pub active_bg: Color32,
    pub menu_hover_bg: Color32,
    pub menu_hover_text: Color32,
    pub menu_hover_edge: Color32,
    pub highlight: Color32,
    pub hover_glow: Color32,
    pub error: Color32,
    pub map_line: Color32,
    pub map_node: Color32,
    pub faint_bg: Color32,
    pub code_bg: Color32,
    pub selection_bg: Color32,
    /// 凹槽底：滑块轨道、进度条槽、下拉背景。比面板底色明显深一档，
    /// 否则白底白槽，控件等于隐形（输入框除外，它靠描边而不是凹槽）。
    pub inset_bg: Color32,
}

/// 浅色：近白带蓝，与画布 #F6F8FB 无缝衔接。
pub const LIGHT: Palette = Palette {
    canvas_bg: Color32::from_rgb(246, 248, 251),
    chrome_bg: Color32::from_rgb(251, 252, 254),
    bar_bg: Color32::from_rgb(241, 244, 249),
    surface: Color32::from_rgb(255, 255, 255),
    border: Color32::from_rgb(225, 231, 239),
    border_strong: Color32::from_rgb(201, 211, 223),
    text: Color32::from_rgb(27, 36, 48),
    muted: Color32::from_rgb(107, 122, 141),
    accent: Color32::from_rgb(47, 107, 216),
    accent_dark: Color32::from_rgb(36, 86, 180),
    accent_soft: Color32::from_rgb(127, 166, 232),
    accent_faint: Color32::from_rgb(230, 238, 251),
    // 白底上 16 的透明度只剩 1.6% 一层雾，提到 34（约 13%）才够辨识
    hover_bg: Color32::from_rgba_premultiplied(15, 23, 42, 34),
    active_bg: Color32::from_rgba_premultiplied(15, 23, 42, 48),
    menu_hover_bg: Color32::from_rgb(211, 224, 247),
    menu_hover_text: Color32::from_rgb(30, 76, 165),
    menu_hover_edge: Color32::from_rgb(47, 107, 216),
    highlight: Color32::from_rgba_premultiplied(255, 255, 255, 150),
    hover_glow: Color32::from_rgb(227, 237, 251),
    error: Color32::from_rgb(196, 61, 61),
    map_line: Color32::from_rgb(160, 174, 192),
    map_node: Color32::from_rgb(91, 107, 128),
    faint_bg: Color32::from_rgb(243, 246, 250),
    code_bg: Color32::from_rgb(244, 247, 251),
    selection_bg: Color32::from_rgb(214, 228, 250),
    inset_bg: Color32::from_rgb(232, 237, 245),
};

/// 深色：近黑带蓝的玻璃层，强调色提亮到 #5B9BFF 以适应暗底。
pub const DARK: Palette = Palette {
    canvas_bg: Color32::from_rgb(14, 17, 23),
    chrome_bg: Color32::from_rgb(18, 22, 29),
    bar_bg: Color32::from_rgb(23, 28, 37),
    surface: Color32::from_rgb(26, 32, 42),
    border: Color32::from_rgb(38, 46, 58),
    border_strong: Color32::from_rgb(56, 68, 90),
    text: Color32::from_rgb(230, 237, 247),
    muted: Color32::from_rgb(151, 165, 186),
    accent: Color32::from_rgb(91, 155, 255),
    accent_dark: Color32::from_rgb(62, 123, 224),
    accent_soft: Color32::from_rgb(76, 127, 192),
    accent_faint: Color32::from_rgb(28, 39, 64),
    // 暗底上反过来用白色薄雾
    hover_bg: Color32::from_rgba_premultiplied(40, 40, 40, 40),
    active_bg: Color32::from_rgba_premultiplied(64, 64, 64, 64),
    menu_hover_bg: Color32::from_rgb(35, 50, 79),
    menu_hover_text: Color32::from_rgb(207, 224, 255),
    menu_hover_edge: Color32::from_rgb(91, 155, 255),
    highlight: Color32::from_rgba_premultiplied(60, 60, 60, 60),
    hover_glow: Color32::from_rgb(29, 42, 66),
    error: Color32::from_rgb(255, 123, 114),
    map_line: Color32::from_rgb(74, 86, 102),
    map_node: Color32::from_rgb(124, 140, 160),
    faint_bg: Color32::from_rgb(21, 26, 34),
    code_bg: Color32::from_rgb(22, 27, 35),
    selection_bg: Color32::from_rgb(38, 58, 92),
    inset_bg: Color32::from_rgb(14, 18, 25),
};

static DARK_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 当前是否深色外壳。
pub fn dark() -> bool {
    DARK_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

/// 切主题只改这一处开关，随后调用 `apply(ctx)` 让 egui 与自绘部分一起刷新。
pub fn set_dark(on: bool) {
    DARK_MODE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// 翻转全局开关的测试要串行，否则并发用例会读到对方刚设的主题。
#[cfg(test)]
pub(crate) fn theme_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn palette() -> Palette {
    palette_for(dark())
}

/// 指定主题取色板：`apply_mode` 与测试用得到，避免测试去翻全局开关。
fn palette_for(dark_theme: bool) -> Palette {
    if dark_theme {
        DARK
    } else {
        LIGHT
    }
}

pub fn canvas_bg() -> Color32 {
    palette().canvas_bg
}
pub fn chrome_bg() -> Color32 {
    palette().chrome_bg
}
pub fn bar_bg() -> Color32 {
    palette().bar_bg
}
pub fn surface() -> Color32 {
    palette().surface
}
pub fn border() -> Color32 {
    palette().border
}
pub fn border_strong() -> Color32 {
    palette().border_strong
}
pub fn text() -> Color32 {
    palette().text
}
pub fn muted() -> Color32 {
    palette().muted
}
pub fn accent() -> Color32 {
    palette().accent
}
pub fn accent_dark() -> Color32 {
    palette().accent_dark
}
pub fn accent_soft() -> Color32 {
    palette().accent_soft
}
pub fn accent_faint() -> Color32 {
    palette().accent_faint
}
pub fn hover_bg() -> Color32 {
    palette().hover_bg
}
pub fn active_bg() -> Color32 {
    palette().active_bg
}
pub fn menu_hover_bg() -> Color32 {
    palette().menu_hover_bg
}
pub fn menu_hover_text() -> Color32 {
    palette().menu_hover_text
}
pub fn menu_hover_edge() -> Color32 {
    palette().menu_hover_edge
}
pub fn highlight() -> Color32 {
    palette().highlight
}
pub fn hover_glow() -> Color32 {
    palette().hover_glow
}
pub fn error() -> Color32 {
    palette().error
}
pub fn map_line() -> Color32 {
    palette().map_line
}
pub fn map_node() -> Color32 {
    palette().map_node
}
pub fn faint_bg() -> Color32 {
    palette().faint_bg
}
pub fn code_bg() -> Color32 {
    palette().code_bg
}
pub fn selection_bg() -> Color32 {
    palette().selection_bg
}
pub fn inset_bg() -> Color32 {
    palette().inset_bg
}

/// 统一圆角：按钮 8、面板 12、胶囊取足够大的值。
pub const RADIUS_BUTTON: u8 = 8;
pub const RADIUS_PANEL: u8 = 12;
/// 停靠面板内容与上下边框之间的留白（左右另有 14 的内缩）。
pub const PANEL_INNER_PAD_Y: i8 = 10;
pub const RADIUS_PILL: u8 = 255;

/// 外壳统一字号：正文、按钮、菜单同尺寸，快捷键说明小一号。
pub const FONT_BODY: f32 = 13.5;
pub const FONT_SMALL: f32 = 11.5;
pub const FONT_TITLE: f32 = 16.0;

/// 统一 egui 视觉风格：当前主题色板 + 品牌蓝强调色。
pub fn apply(ctx: &egui::Context) {
    apply_mode(ctx, dark());
}

/// 按指定主题装好 egui 风格；`apply` 用当前全局开关调用它。
pub(crate) fn apply_mode(ctx: &egui::Context, dark_theme: bool) {
    let p = palette_for(dark_theme);
    let theme = if dark_theme {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(if dark_theme {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    });
    let mut style = (*ctx.style_of(theme)).clone();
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

    style.spacing.item_spacing = vec2(10.0, 7.0);
    style.spacing.button_padding = vec2(11.0, 5.0);
    style.spacing.interact_size = vec2(42.0, 27.0);
    style.spacing.menu_margin = Margin::symmetric(8, 8);
    style.spacing.menu_width = 250.0;
    // egui 默认的侧栏拖拽命中区只有 3px，压在 1px 分隔线上，看着像「一条线凭空能拖」；
    // 放宽到 6px，边缘才像一个正常的拖拽手柄（面板内缩 14，不会挡住内容控件）。
    style.interaction.resize_grab_radius_side = 6.0;

    let mut visuals = if dark_theme {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.dark_mode = dark_theme;
    visuals.panel_fill = p.chrome_bg;
    visuals.window_fill = p.surface;
    visuals.window_stroke = Stroke::new(1.0, p.border_strong);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_PANEL);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_shadow = Shadow {
        offset: [0, 10],
        blur: 28,
        spread: 0,
        color: Color32::from_black_alpha(if dark_theme { 80 } else { 46 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 5],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if dark_theme { 66 } else { 38 }),
    };
    visuals.faint_bg_color = p.faint_bg;
    // 凹槽（滑块轨道、进度条槽、下拉背景）用比面板深一档的灰，白底白槽等于隐形；
    // 输入框反过来走白底 + 描边，一眼能认出「这里可以打字」。
    visuals.extreme_bg_color = p.inset_bg;
    visuals.text_edit_bg_color = Some(p.surface);
    visuals.code_bg_color = p.code_bg;
    visuals.hyperlink_color = p.accent;
    visuals.weak_text_color = Some(p.muted);
    visuals.selection.bg_fill = p.selection_bg;
    visuals.selection.stroke = Stroke::new(1.0, p.accent_dark);
    visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
    // 滑块从起点到当前值填一段淡蓝：光有灰轨道，看不出「值是几」
    visuals.slider_trailing_fill = true;

    let corner = CornerRadius::same(RADIUS_BUTTON);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = p.surface;
    widgets.noninteractive.weak_bg_fill = Color32::TRANSPARENT;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    widgets.noninteractive.corner_radius = corner;
    // 滑块轨道与手柄用的是 inactive.bg_fill（按钮底走 weak_bg_fill，不受影响）
    widgets.inactive.bg_fill = p.inset_bg;
    // 默认没有底色，按钮与菜单项与背景齐平，只在悬停时浮出。
    widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    // 输入框、滑块手柄、勾选框都靠这条 1px 描边立起来：没有它，白底控件要凑近才看得见
    widgets.inactive.bg_stroke = Stroke::new(1.0, p.border_strong);
    widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
    widgets.inactive.corner_radius = corner;
    widgets.inactive.expansion = 0.0;
    // 悬停用菜单蓝染：菜单栏按钮靠这一层，底上必须一眼能看出停在哪一项
    widgets.hovered.bg_fill = p.menu_hover_bg;
    widgets.hovered.weak_bg_fill = p.menu_hover_bg;
    // 悬停时描边转强调蓝，聚焦（active）再深一档，操作对象始终有边界
    widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent_soft);
    widgets.hovered.fg_stroke = Stroke::new(1.0, p.menu_hover_text);
    widgets.hovered.corner_radius = corner;
    widgets.hovered.expansion = 0.0;
    widgets.active.bg_fill = p.active_bg;
    widgets.active.weak_bg_fill = p.active_bg;
    widgets.active.bg_stroke = Stroke::new(1.0, p.accent_dark);
    widgets.active.fg_stroke = Stroke::new(1.0, p.menu_hover_text);
    widgets.active.corner_radius = corner;
    widgets.active.expansion = 0.0;
    // 已展开的菜单保持蓝底 + 深蓝字，和悬停中的行同族，扫一眼就知道哪条路径开着
    widgets.open.bg_fill = p.menu_hover_bg;
    widgets.open.weak_bg_fill = p.menu_hover_bg;
    widgets.open.bg_stroke = Stroke::NONE;
    widgets.open.fg_stroke = Stroke::new(1.0, p.menu_hover_text);
    widgets.open.corner_radius = corner;
    widgets.open.expansion = 0.0;

    style.visuals = visuals;
    ctx.all_styles_mut(move |target| {
        *target = style.clone();
    });
}

/// 主操作按钮（应用/确定/新建等）：实心强调色，带一条贴顶高光。
pub fn primary_button(ui: &mut egui::Ui, label: &str) -> bool {
    // 白字压在亮蓝上够亮；深色主题的强调蓝更亮，白字会发糊，改用近黑字
    let ink = if dark() {
        Color32::from_rgb(12, 18, 28)
    } else {
        Color32::WHITE
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(ink).strong())
            .fill(accent())
            .stroke(Stroke::new(1.0, highlight()))
            .corner_radius(CornerRadius::same(RADIUS_BUTTON))
            .min_size(vec2(76.0, 28.0)),
    )
    .clicked()
}

/// 次操作按钮（取消/关闭）：描边、无底色。
pub fn secondary_button(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(text()))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, border_strong()))
            .corner_radius(CornerRadius::same(RADIUS_BUTTON))
            .min_size(vec2(76.0, 28.0)),
    )
    .clicked()
}

/// 对话框统一内容宽度，避免每个弹窗宽窄不一。
pub const DIALOG_WIDTH: f32 = 380.0;

#[cfg(test)]
mod tests;
