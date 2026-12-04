//! 信息类独立弹窗：关于、诊断日志、版本历史、导出 PNG 选项。
//!
//! 每一块都自成一体，只吃调用方算好的只读输入，回传给调用方一个结果（是否点了关闭、是否要应用/取消、要执行哪些动作），不直接改 `Shell` 字段。数据视图（表格/任务/甘特）在 `data_panels`，编辑与设置在 `settings_panels`。

use super::*;

/// 关于窗口：返回是否点了关闭。
pub(crate) fn panel_about(ctx: &egui::Context) -> bool {
    let mut close = false;
    egui::Window::new(t("关于 OpenMind"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(
                egui::RichText::new(format!("OpenMind {}", env!("CARGO_PKG_VERSION"))).strong(),
            );
            ui.label(t("Rust + wgpu 桌面思维导图"));
            ui.add_space(6.0);
            ui.label(t("Tab 子节点 · Enter 同级 · F2 重命名 · 空格折叠"));
            ui.label(t("Ctrl+N/O/S · Ctrl+W 关文件 · Ctrl+Tab 换文件"));
            ui.label(t("左键框选 · 中键拖拽平移 · 滚轮缩放 · F5 演示"));
            ui.label(t("双击空白插入自由主题，拖动自由主题可自由定位"));
            ui.add_space(6.0);
            ui.label(t("许可证：MIT OR Apache-2.0"));
            ui.label(t("内置字体：Noto Sans SC（SIL Open Font License 1.1）"));
            ui.weak(t("插件/依赖许可详见安装目录 licenses 文件夹"));
            ui.add_space(6.0);
            if crate::ui_theme::secondary_button(ui, t("关闭")) {
                close = true;
            }
        });
    close
}

/// 诊断日志：返回是否点了关闭。
pub(crate) fn panel_diagnostics(ctx: &egui::Context, text: &str, header: &str) -> bool {
    let mut close = false;
    egui::Window::new(t("诊断日志"))
        .collapsible(false)
        .resizable(true)
        .default_width(720.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            // 首行报环境：版本、图形后端与适配器，报问题时就靠这行对齐现场
            ui.strong(header);
            let path = om_platform::logging::log_path();
            ui.weak(format!("{}：{}", t("日志文件"), path.display()));
            if crate::ui_theme::secondary_button(ui, t("复制路径")) {
                ui.ctx().copy_text(path.display().to_string());
            }
            ui.separator();
            if text.trim().is_empty() {
                ui.weak(t("暂无日志：本次运行还没有写入记录。"));
            } else {
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(egui::RichText::new(text).monospace().size(11.0))
                                .wrap(),
                        );
                    });
            }
            ui.add_space(6.0);
            if crate::ui_theme::secondary_button(ui, t("关闭")) {
                close = true;
            }
        });
    close
}

/// 版本历史：回滚请求直接推回菜单动作队列，窗口可拖动关闭。
pub(crate) fn panel_version_history(
    ctx: &egui::Context,
    open: &mut bool,
    app: &MindMapApp,
    actions: &mut Vec<MenuAction>,
) {
    let snapshots = app.history_list().unwrap_or_default();
    egui::Window::new(t("版本历史"))
        .open(open)
        .collapsible(false)
        .resizable(true)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.weak(t(
                "回滚会用所选历史版本替换当前文档（保留当前保存路径，需再保存）。",
            ));
            if snapshots.is_empty() {
                ui.weak(t("暂无历史版本。手动保存后会自动记录快照。"));
            } else {
                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        for info in snapshots {
                            ui.horizontal(|ui| {
                                ui.label(snapshot_line(
                                    format_unix_ms(info.saved_at_unix_ms),
                                    info.topic_count,
                                ));
                                if ui.small_button(t("回滚")).clicked() {
                                    actions.push(MenuAction::RollbackHistory(info.path));
                                }
                            });
                        }
                    });
            }
        });
}

/// 导出 PNG 选项：返回（立即导出，取消）。
pub(crate) fn panel_png_options(
    ctx: &egui::Context,
    scale: &mut f32,
    transparent: &mut bool,
) -> (bool, bool) {
    let mut export = false;
    let mut cancel = false;
    egui::Window::new(t("导出 PNG"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(t("清晰度"));
            ui.horizontal(|ui| {
                for (value, label) in [(1.0f32, "1×"), (2.0, "2×"), (3.0, "3×")] {
                    if ui
                        .selectable_label((*scale - value).abs() < 0.01, label)
                        .clicked()
                    {
                        *scale = value;
                    }
                }
            });
            ui.checkbox(transparent, t("透明背景"));
            ui.weak(t("透明背景适合贴到 PPT 或深色底图上"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::ui_theme::primary_button(ui, t("导出…")) {
                    export = true;
                }
                if crate::ui_theme::secondary_button(ui, t("取消")) {
                    cancel = true;
                }
            });
        });
    (export, cancel)
}
