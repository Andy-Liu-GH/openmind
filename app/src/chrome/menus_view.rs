//! 视图与辅助菜单：样式、视图、布局、帮助四个分组。

use super::*;

/// 样式菜单：只留样式面板与主题文件，节点形状/图标/配色/字号都在样式面板里。
pub(crate) fn menu_style(ui: &mut egui::Ui, _ctx: &MenuContext, actions: &mut Vec<MenuAction>) {
    menu_bar_menu(ui, t("样式"), |ui| {
        menu_panel(ui);
        if menu_item(ui, t("样式面板…（画布上可拖动）"), None) {
            actions.push(MenuAction::OpenAppearance);
            ui.close();
        }
        menu_section(ui, t("文档"));
        if menu_item(ui, t("导出主题…"), None) {
            actions.push(MenuAction::ExportTheme);
            ui.close();
        }
        if menu_item(ui, t("导入主题…"), None) {
            actions.push(MenuAction::ImportTheme);
            ui.close();
        }
    });
}

/// 视图菜单：缩放、适应、显示开关、语言、自由主题整理与放映。
pub(crate) fn menu_view(ui: &mut egui::Ui, ctx: &MenuContext, actions: &mut Vec<MenuAction>) {
    menu_bar_menu(ui, t("视图"), |ui| {
        menu_panel(ui);
        if menu_item(ui, t("放大"), None) {
            actions.push(MenuAction::ZoomIn);
            ui.close();
        }
        if menu_item(ui, t("缩小"), None) {
            actions.push(MenuAction::ZoomOut);
            ui.close();
        }
        if menu_item(ui, t("适应窗口"), None) {
            actions.push(MenuAction::Fit);
            ui.close();
        }
        if menu_item(ui, t("居中选中节点"), None) {
            actions.push(MenuAction::CenterSelected);
            ui.close();
        }
        ui.separator();
        if menu_check_item(ui, "显示大纲", ctx.toggles.outline) {
            actions.push(MenuAction::ToggleOutline);
            ui.close();
        }
        if menu_check_item(ui, "显示小地图", ctx.toggles.minimap) {
            actions.push(MenuAction::ToggleMinimap);
            ui.close();
        }
        if menu_check_item(ui, "辅助视图（筛选/聚焦/统计）", ctx.toggles.view_panel) {
            actions.push(MenuAction::ToggleViewPanel);
            ui.close();
        }
        if menu_check_item(ui, t("树形表格视图"), ctx.toggles.table_view) {
            actions.push(MenuAction::ToggleTableView);
            ui.close();
        }
        if menu_check_item(ui, t("甘特视图"), ctx.toggles.gantt_view) {
            actions.push(MenuAction::ToggleGantt);
            ui.close();
        }
        if menu_check_item(ui, t("日历视图"), ctx.toggles.calendar_open) {
            actions.push(MenuAction::ToggleCalendar);
            ui.close();
        }
        if menu_check_item(ui, "深色外壳", crate::ui_theme::dark()) {
            actions.push(MenuAction::ToggleDarkShell);
            ui.close();
        }
        // 只影响"之后新建的文档"：已有文档的画布由它自己的样式决定，不被外壳改写
        if menu_check_item(
            ui,
            "新文档画布跟随外壳",
            crate::panel_prefs::canvas_follows_shell(),
        ) {
            actions.push(MenuAction::ToggleCanvasFollow);
            ui.close();
        }
        if menu_check_item(ui, "专注模式（Zen）", ctx.toggles.zen) {
            actions.push(MenuAction::ToggleZen);
            ui.close();
        }
        ui.separator();

        ui.menu_button(t("语言"), |ui| {
            menu_panel(ui);
            for language in [Language::Zh, Language::En] {
                if menu_check_item(ui, language.label(), ctx.toggles.language == language) {
                    actions.push(MenuAction::SetLanguage(language));
                    ui.close();
                }
            }
        });
        if menu_item(ui, t("整理自由主题（网格）"), None) {
            actions.push(MenuAction::TidyFloating);
            ui.close();
        }
        ui.separator();
        if menu_item(ui, t("开始演示"), Some("F5")) {
            actions.push(MenuAction::StartPresentation);
            ui.close();
        }
        ui.menu_button(t("主题"), |ui| {
            menu_panel(ui);
            for (index, (label, _)) in om_render::Theme::THEMES.iter().enumerate() {
                if menu_check_item(ui, t(label), index == ctx.toggles.theme) {
                    actions.push(MenuAction::SetTheme(index));
                    ui.close();
                }
            }
        });
    });
}

/// 布局菜单：整图版式与"应用到选中分支"。
pub(crate) fn menu_layout(ui: &mut egui::Ui, ctx: &MenuContext, actions: &mut Vec<MenuAction>) {
    menu_bar_menu(ui, t("布局"), |ui| {
        menu_panel(ui);
        for kind in LayoutKind::ALL {
            if menu_check_item(ui, t(kind.label()), kind == ctx.layout_kind) {
                actions.push(MenuAction::Layout(kind));
                ui.close();
            }
        }
        ui.separator();
        ui.menu_button(t("应用到选中分支"), |ui| {
            menu_panel(ui);
            if menu_check_item(ui, "继承整图布局", ctx.branch_layout.is_none()) {
                actions.push(MenuAction::BranchLayout(None));
                ui.close();
            }
            ui.separator();
            for kind in LayoutKind::ALL {
                if menu_check_item(ui, t(kind.label()), ctx.branch_layout == Some(kind)) {
                    actions.push(MenuAction::BranchLayout(Some(kind)));
                    ui.close();
                }
            }
        });
    });
}

/// 帮助菜单：诊断日志与关于。
pub(crate) fn menu_help(ui: &mut egui::Ui, _ctx: &MenuContext, actions: &mut Vec<MenuAction>) {
    menu_bar_menu(ui, t("帮助"), |ui| {
        menu_panel(ui);
        if menu_item(ui, t("诊断日志"), None) {
            actions.push(MenuAction::Diagnostics);
            ui.close();
        }
        ui.separator();
        if menu_item(ui, t("关于 OpenMind"), None) {
            actions.push(MenuAction::About);
            ui.close();
        }
    });
}
