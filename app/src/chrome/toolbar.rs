//! 工具条：图标绘制、按钮、分隔与玻璃胶囊底框。

use super::*;

pub(crate) fn hairline_bottom(ui: &mut egui::Ui) {
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0, crate::ui_theme::border_strong()),
    );
}
/// 工具条按钮：自带悬停底色，宽度随文字自适应。
#[derive(Clone, Copy)]
pub(crate) enum ToolIcon {
    New,
    Open,
    Save,
    Child,
    Sibling,
    Rename,
    Delete,
    Undo,
    Redo,
    Collapse,
    Fit,
    ZoomIn,
    ZoomOut,
    /// 节点信息（备注/标记/标签/链接）
    Meta,
    /// 任务属性（优先级/进度/起止）
    Task,
    /// 局部文字样式（加粗/变色）
    RichText,
    /// 公式
    Formula,
    /// 样式面板开关
    Style,
    /// 格式刷（复制节点样式）
    Format,
}
/// 工具栏按钮：只画简洁线条图标，动作含义交给悬停提示。
pub(crate) fn tool_button(ui: &mut egui::Ui, icon: ToolIcon, hint: &str) -> bool {
    tool_button_state(ui, icon, hint, false)
}
/// 带开关状态的工具按钮：`active` 时蓝底蓝图标，用来表示格式刷正拿在手上。
pub(crate) fn tool_button_state(
    ui: &mut egui::Ui,
    icon: ToolIcon,
    hint: &str,
    active: bool,
) -> bool {
    let desired = egui::vec2(32.0, 30.0);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
    let clicked = response.clicked();
    let hovered = response.hovered();
    if active {
        let radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
        ui.painter()
            .rect_filled(rect, radius, crate::ui_theme::active_bg());
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.0, crate::ui_theme::accent()),
            egui::StrokeKind::Inside,
        );
    }
    if hovered {
        // 玻璃胶囊：外圈淡蓝发光 + 浅蓝底 + 1px 白高光
        let radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
        ui.painter()
            .rect_filled(rect.expand(1.0), radius, crate::ui_theme::hover_glow());
        ui.painter()
            .rect_filled(rect, radius, crate::ui_theme::hover_bg());
        ui.painter().rect_stroke(
            rect,
            radius,
            egui::Stroke::new(1.0, crate::ui_theme::highlight()),
            egui::StrokeKind::Inside,
        );
    }
    let color = if active || clicked {
        crate::ui_theme::accent_dark()
    } else {
        crate::ui_theme::text()
    };
    draw_tool_icon(ui.painter(), rect.shrink(5.0), icon, color);
    if hovered {
        show_tool_hint(ui, rect, hint);
    }
    clicked
}
/// 按钮悬停提示：主窗口是事件驱动重绘，egui 自带的 hover 提示等不到延迟后的那一帧，
/// 这里在悬停当帧直接把提示条画在按钮下方，立刻可见。
pub(crate) fn show_tool_hint(ui: &egui::Ui, anchor: egui::Rect, hint: &str) {
    let position = egui::pos2(anchor.left(), anchor.bottom() + 5.0);
    egui::Area::new(egui::Id::unique(("tool-hint", hint)))
        .order(egui::Order::Tooltip)
        .fixed_pos(position)
        .interactable(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style().as_ref()).show(ui, |ui| {
                ui.set_max_width(320.0);
                ui.label(egui::RichText::new(hint).size(12.0));
            });
        });
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(120));
}
/// 工具条里的分组竖线。
pub(crate) fn tool_separator(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(13.0, 26.0), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(5.0),
        egui::Stroke::new(1.0, crate::ui_theme::border_strong()),
    );
}
/// 工具栏右侧的状态胶囊：白底、细描边、全圆角，把零散数字收成一组。
pub(crate) fn pill_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(crate::ui_theme::surface())
        .stroke(egui::Stroke::new(1.0, crate::ui_theme::border()))
        .corner_radius(egui::CornerRadius::same(crate::ui_theme::RADIUS_PILL))
        .inner_margin(egui::Margin::symmetric(10, 1))
}
/// 工具条：把菜单里最常用的动作做成一眼可见的按钮，右侧是节点数与缩放。
pub(crate) fn tool_bar(
    ui: &mut egui::Ui,
    node_count: usize,
    zoom_percent: i32,
    format_armed: bool,
) -> Vec<MenuAction> {
    let mut actions = Vec::new();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 1.0;
        if tool_button(ui, ToolIcon::New, t("新建文件（Ctrl+N）")) {
            actions.push(MenuAction::File(FileCommand::New));
        }
        if tool_button(ui, ToolIcon::Open, t("打开 .omd 文档（Ctrl+O）")) {
            actions.push(MenuAction::File(FileCommand::Open));
        }
        if tool_button(ui, ToolIcon::Save, t("保存当前文档（Ctrl+S）")) {
            actions.push(MenuAction::File(FileCommand::Save));
        }
        tool_separator(ui);
        if tool_button(ui, ToolIcon::Child, t("为选中节点新建子节点（Tab）")) {
            actions.push(MenuAction::Key(Key::Tab));
        }
        if tool_button(
            ui,
            ToolIcon::Sibling,
            t("在选中节点后新建同级节点（Enter）"),
        ) {
            actions.push(MenuAction::Key(Key::Enter));
        }
        if tool_button(ui, ToolIcon::Rename, t("就地编辑节点标题（F2 / 双击）")) {
            actions.push(MenuAction::Edit);
        }
        if tool_button(ui, ToolIcon::Delete, t("删除选中节点（Delete）")) {
            actions.push(MenuAction::Key(Key::Delete));
        }
        tool_separator(ui);
        if tool_button(ui, ToolIcon::Undo, t("撤销上一步（Ctrl+Z）")) {
            actions.push(MenuAction::Key(Key::Undo));
        }
        if tool_button(ui, ToolIcon::Redo, t("重做（Ctrl+Y）")) {
            actions.push(MenuAction::Key(Key::Redo));
        }
        tool_separator(ui);
        if tool_button(ui, ToolIcon::Collapse, t("折叠/展开选中节点（空格）")) {
            actions.push(MenuAction::Key(Key::ToggleCollapse));
        }
        if tool_button(ui, ToolIcon::Fit, t("整图缩放到窗口")) {
            actions.push(MenuAction::Fit);
        }
        tool_separator(ui);
        // 节点属性：原来藏在「编辑 → 节点属性」里，现在直接摆在工具条上
        if tool_button(ui, ToolIcon::Meta, t("节点信息：备注 / 标记 / 标签 / 链接")) {
            actions.push(MenuAction::EditNodeMeta);
        }
        if tool_button(ui, ToolIcon::Task, t("任务属性：优先级 / 进度 / 起止日期")) {
            actions.push(MenuAction::OpenTaskEditor);
        }
        if tool_button(ui, ToolIcon::RichText, t("局部文字样式：加粗 / 变色")) {
            actions.push(MenuAction::OpenRichText);
        }
        if tool_button(ui, ToolIcon::Formula, t("插入公式")) {
            actions.push(MenuAction::OpenFormula);
        }
        tool_separator(ui);
        let shift = ui.input(|input| input.modifiers.shift);
        if tool_button_state(
            ui,
            ToolIcon::Format,
            if format_armed {
                t("格式刷已就绪：点节点套用样式，Esc 或再按一次结束")
            } else {
                t("格式刷：复制选中节点的样式，再刷给其他节点；按住 Shift 只刷文字（Ctrl+Shift+F）")
            },
            format_armed,
        ) {
            actions.push(if shift {
                MenuAction::CopyFormatText
            } else {
                MenuAction::CopyFormat
            });
        }
        // 面板开关：工具条上唯一一个"切换界面结构"的按钮，和菜单/快捷键等价
        if tool_button(
            ui,
            ToolIcon::Style,
            t("样式面板：节点 / 连线 / 背景三页（Ctrl+Shift+I）"),
        ) {
            actions.push(MenuAction::OpenAppearance);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // 节点数做成状态胶囊，和右侧缩放控件成套
            pill_frame().show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("{node_count} 个节点"))
                        .size(crate::ui_theme::FONT_SMALL)
                        .color(crate::ui_theme::muted()),
                );
            });
            ui.add_space(8.0);
            pill_frame().show(ui, |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if tool_button(ui, ToolIcon::ZoomIn, t("放大（滚轮 / Ctrl+=）")) {
                        actions.push(MenuAction::ZoomIn);
                    }
                    ui.label(
                        egui::RichText::new(format!("{zoom_percent}%"))
                            .size(crate::ui_theme::FONT_SMALL)
                            .color(crate::ui_theme::muted()),
                    );
                    if tool_button(ui, ToolIcon::ZoomOut, t("缩小（滚轮 / Ctrl+-）")) {
                        actions.push(MenuAction::ZoomOut);
                    }
                });
            });
        });
    });
    actions
}

#[cfg(test)]
mod tests;
