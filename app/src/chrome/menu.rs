//! 菜单：下拉项与勾选项、菜单栏结构、文件级命令映射。

use super::*;

pub(crate) struct MenuToggles {
    pub(crate) outline: bool,
    pub(crate) minimap: bool,
    pub(crate) view_panel: bool,
    pub(crate) table_view: bool,
    pub(crate) gantt_view: bool,
    pub(crate) calendar_open: bool,
    pub(crate) zen: bool,

    /// 当前界面语言（批10）
    pub(crate) language: Language,
    pub(crate) theme: usize,
}
/// 菜单项统一宽度：左标签 + 右对齐快捷键，勾选项在文字前留出固定栏位。
pub(crate) const MENU_ROW_WIDTH: f32 = 252.0;
/// 菜单行悬停：浅蓝底 + 左侧 2.5px 强调竖条。
/// 白底上单靠半透明墨色太弱，蓝染底加竖条才能一眼看出鼠标停在哪一行。
fn paint_menu_hover(ui: &egui::Ui, rect: egui::Rect) {
    let body = rect.shrink2(egui::vec2(4.0, 1.0));
    ui.painter()
        .rect_filled(body, 6.0, crate::ui_theme::menu_hover_bg());
    let strip = egui::Rect::from_min_size(
        egui::pos2(body.left() + 3.0, body.top() + 3.0),
        egui::vec2(2.5, body.height() - 6.0),
    );
    ui.painter().rect_filled(
        strip,
        egui::CornerRadius::same(2),
        crate::ui_theme::menu_hover_edge(),
    );
}

/// 一行菜单项：悬停浮出底色，勾选标记与快捷键列对齐。
pub(crate) fn menu_row(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: Option<&str>,
    checked: Option<bool>,
    enabled: bool,
) -> bool {
    menu_row_width(ui, MENU_ROW_WIDTH, label, shortcut, checked, enabled)
}

/// 指定行宽的菜单项。整行都是可点区域，不必把鼠标压在文字上。
pub(crate) fn menu_row_width(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    shortcut: Option<&str>,
    checked: Option<bool>,
    enabled: bool,
) -> bool {
    let height = 24.0;
    let desired = egui::vec2(width, height);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
    let enabled = enabled && ui.is_enabled();
    let clicked = enabled && response.clicked();
    let hovered = enabled && response.hovered();
    if hovered {
        paint_menu_hover(ui, rect);
    }
    let text_x = rect.left() + 26.0;
    if checked == Some(true) {
        ui.painter().text(
            egui::pos2(rect.left() + 12.0, rect.center().y),
            egui::Align2::CENTER_CENTER,
            "✓",
            egui::FontId::proportional(12.0),
            crate::ui_theme::accent(),
        );
    }
    let text_color = if !enabled {
        crate::ui_theme::muted()
    } else if hovered {
        crate::ui_theme::menu_hover_text()
    } else {
        crate::ui_theme::text()
    };
    let allowed = egui::Rect::from_min_max(
        egui::pos2(text_x, rect.top()),
        egui::pos2(rect.right() - 6.0, rect.bottom()),
    );
    let galley = ui.painter().layout(
        label.to_owned(),
        egui::FontId::proportional(13.0),
        text_color,
        allowed.width(),
    );
    ui.painter().with_clip_rect(allowed).galley(
        egui::pos2(text_x, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    if let Some(shortcut) = shortcut {
        ui.painter().text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            shortcut,
            egui::FontId::proportional(10.5),
            crate::ui_theme::muted(),
        );
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    clicked
}
pub(crate) fn menu_item(ui: &mut egui::Ui, label: &str, shortcut: Option<&str>) -> bool {
    menu_row(ui, label, shortcut, None, true)
}
/// 子菜单锚点：整行可点的菜单行，右侧画一个展开箭头；调用方拿返回的 `Response`
/// 去开 `egui::Popup::menu`，保证点行尾空白也能展开。
pub(crate) fn submenu_row(ui: &mut egui::Ui, width: f32, label: &str) -> egui::Response {
    let desired = egui::vec2(width, 24.0);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
    let hovered = response.hovered() && ui.is_enabled();
    if hovered {
        paint_menu_hover(ui, rect);
    }
    let label_color = if hovered {
        crate::ui_theme::menu_hover_text()
    } else {
        crate::ui_theme::text()
    };
    let allowed = egui::Rect::from_min_max(
        egui::pos2(rect.left() + 26.0, rect.top()),
        egui::pos2(rect.right() - 20.0, rect.bottom()),
    );
    let galley = ui.painter().layout(
        label.to_owned(),
        egui::FontId::proportional(13.0),
        label_color,
        allowed.width(),
    );
    ui.painter().with_clip_rect(allowed).galley(
        egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y * 0.5),
        galley,
        label_color,
    );
    ui.painter().text(
        egui::pos2(rect.right() - 10.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        "▸",
        egui::FontId::proportional(11.0),
        crate::ui_theme::muted(),
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
pub(crate) fn menu_check_item(ui: &mut egui::Ui, label: &str, checked: bool) -> bool {
    menu_row(ui, label, None, Some(checked), true)
}
/// 读日志末尾若干行：「诊断日志」面板只展示最近的，不把 2 MB 全塞进界面。
#[cfg(test)]
mod tests;

pub(crate) fn log_tail(max_lines: usize) -> String {
    let Ok(text) = std::fs::read_to_string(om_platform::logging::log_path()) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}
/// 菜单分组标题：一行小号弱色文字，代替满屏分隔线，长菜单也能一眼分段。
pub(crate) fn menu_section(ui: &mut egui::Ui, label: &str) {
    ui.add_space(4.0);
    ui.label(
        egui::RichText::new(label)
            .size(crate::ui_theme::FONT_SMALL)
            .color(crate::ui_theme::muted()),
    );
    ui.separator();
    ui.add_space(1.0);
}
/// 菜单栏顶层入口：自绘的文字按钮 + 菜单弹层。
///
/// 不用 `ui.menu_button` 的原因：那个按钮的底由 egui 内建 `Button` 画，
/// 顶栏与下拉行会呈现两种悬停质感。这里整行自己画（悬停底色 + 底部强调条），
/// 弹出层仍走 `Popup::menu`，与下拉项同源。
pub(crate) fn menu_bar_menu(ui: &mut egui::Ui, label: &str, content: impl FnOnce(&mut egui::Ui)) {
    let font = egui::FontId::proportional(13.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font, crate::ui_theme::text());
    let pad = egui::vec2(11.0, 5.0);
    let (rect, response) = ui.allocate_exact_size(galley.size() + pad * 2.0, egui::Sense::click());
    let popup_id = egui::Popup::default_response_id(&response);
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    // 已经有一个菜单展开时，鼠标滑到别的顶层菜单就直接换过去，不必再点一次；
    // 当前菜单已展开则交给 Popup 的点击逻辑处理，点它仍然可以收起。
    if !open && response.hovered() && egui::Popup::is_any_open(ui.ctx()) {
        egui::Popup::open_id(ui.ctx(), popup_id);
    }
    let open = egui::Popup::is_id_open(ui.ctx(), popup_id);
    let active = response.hovered() || open;
    if active {
        ui.painter()
            .rect_filled(rect, 6.0, crate::ui_theme::menu_hover_bg());
        let strip = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 3.0, rect.bottom() - 5.0),
            egui::vec2(rect.width() - 6.0, 2.0),
        );
        ui.painter().rect_filled(
            strip,
            egui::CornerRadius::same(1),
            crate::ui_theme::menu_hover_edge(),
        );
    }
    let color = if active {
        crate::ui_theme::menu_hover_text()
    } else {
        crate::ui_theme::text()
    };
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    egui::Popup::menu(&response).show(content);
}

/// 子菜单统一留白与宽度，滚轮菜单不会一格宽一格窄。
pub(crate) fn menu_panel(ui: &mut egui::Ui) {
    ui.set_min_width(MENU_ROW_WIDTH + 8.0);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.add_space(2.0);
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn menu_bar(
    ui: &mut egui::Ui,
    toggles: MenuToggles,
    layout_kind: LayoutKind,
    branch_layout: Option<LayoutKind>,
    elements: &[ElementEntry],
    has_image: bool,
    attachment_count: usize,
    export_scope: crate::ExportScope,
) -> Vec<MenuAction> {
    let ctx = MenuContext {
        toggles,
        layout_kind,
        branch_layout,
        elements,
        has_image,
        attachment_count,
        export_scope,
    };
    let mut actions = Vec::new();
    egui::MenuBar::new().ui(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
        // 品牌字标：菜单最左侧的视觉锚点，纯装饰、不参与交互
        ui.label(
            egui::RichText::new("OpenMind")
                .size(13.5)
                .strong()
                .color(crate::ui_theme::text()),
        );
        ui.add_space(2.0);
        ui.separator();
        ui.add_space(2.0);
        menu_file(ui, &ctx, &mut actions);
        menu_edit(ui, &ctx, &mut actions);
        menu_insert(ui, &ctx, &mut actions);
        menu_style(ui, &ctx, &mut actions);
        menu_view(ui, &ctx, &mut actions);
        menu_layout(ui, &ctx, &mut actions);
        menu_help(ui, &ctx, &mut actions);
    });
    actions
}

/// 文件级操作不经过文档键位路由：它们需要路径与对话框。 #[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FileCommand {
    New,
    Open,
    Import,
    Save,
    SaveAs,
    SaveEncrypted,
    ExportMarkdown,
    ExportOpml,
    ExportFreeMind,
    ExportXMind,
    ExportWord,
    ExportExcel,
    ExportHtml,
    ExportPptx,
    ExportPng,
    ExportSharePng,
    ExportPdf,
    ExportPdfA4,
    ExportSvg,
    ExportSlides,
}
pub(crate) fn map_file_command(logical: &WinitKey, shift: bool) -> Option<FileCommand> {
    let WinitKey::Character(character) = logical else {
        return None;
    };
    match character.to_lowercase().as_str() {
        "n" => Some(FileCommand::New),
        "o" => Some(FileCommand::Open),
        "s" if shift => Some(FileCommand::SaveAs),
        "s" => Some(FileCommand::Save),
        _ => None,
    }
}
