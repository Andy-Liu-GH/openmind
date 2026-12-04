//! 窗口外壳：winit 事件循环 + wgpu 表面 + 键盘/滚轮/IME 路由。
//!
//! 设计要点：
//! - 事件驱动重绘（`ControlFlow::Wait`），空闲不烧 CPU；
//! - 视图（缩放/平移）与布局解耦，只影响相机；
//! - 输入法组字串单独画成 preedit 覆盖层，不写进文档，提交时才落盘。

mod helpers;
mod setup;

use helpers::*;
use setup::*;

use crate::appearance::{choice_row, persist_recent_colors, style_color_row, style_slider_row};
use crate::chrome::*;
use crate::i18n::{t, Language};
use crate::minimap::show_minimap;
use crate::outline::{self, OutlineAction, OutlineState};
use crate::paths::*;
use crate::placement::*;
use crate::shortcuts::{ShortcutAction, Shortcuts};
use crate::{icon, ElementTarget, FormatBrush, FormatScope, Key, MindMapApp};
use egui::ViewportId;
use om_core::{BinaryAsset, NodeShape, TextRun, TopicId};
use om_io::{classify, Container, LoadedDocument, RecentList};
use om_layout::{Layout, LayoutConfig, Rect, ViewState};
use om_platform::single_instance::{Instance, InstanceGuard, ReadyHandle};
use om_platform::{dialogs, FileFilter};
use om_render::{Preedit, RenderOptions, Renderer};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

mod actions;
mod appearance_panels;
mod compare;
pub(crate) mod data_panels;
mod editors;
mod events;
mod export;
mod files;
mod input;
mod keys;
mod menu_actions;
mod outline_actions;
mod overlays;
mod paint;
mod panels;
mod pointer;
mod presentation;
mod render;
mod resume;
mod search;
mod settings_panels;
mod shell;
mod state;
mod style_actions;
mod tabs;
mod zoom;

use appearance_panels::*;
use data_panels::*;
use keys::ime_owns_key;
use overlays::*;
use panels::*;
use presentation::*;
use settings_panels::*;
pub use shell::run;
use shell::*;
pub(crate) use state::PasswordDialogAction;
use state::*;
const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);
/// 无保存路径的文档使用固定的自动保存键，启动时按它恢复。
pub(crate) const AUTOSAVE_KEY_UNTITLED: &str = "untitled";
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const MIN_WINDOW_SIZE: u32 = 64;
/// 顶部菜单栏高度（逻辑像素），相机居中时要把这块从可用区域里扣掉。
const MENU_HEIGHT: f32 = 36.0;
/// 菜单栏下方工具条高度（逻辑像素）。
const TOOLBAR_HEIGHT: f32 = 44.0;
/// 工具条下方标签条高度（逻辑像素）。
pub(crate) const TAB_HEIGHT: f32 = 32.0;
/// 外壳（菜单栏 + 工具条 + 标签条）合计占用的高度，画布居中和命中测试都按它扣。
const CHROME_HEIGHT: f32 = MENU_HEIGHT + TOOLBAR_HEIGHT + TAB_HEIGHT;
/// 窗口位置与大小记忆（逻辑上属于系统集成，不参与文档格式）。
const MIN_RESTORED_WIDTH: u32 = 640;
const MIN_RESTORED_HEIGHT: u32 = 480;
/// 指针移动超过这个屏幕像素才判定为拖拽，避免手抖把点击变成移动节点。
const DRAG_THRESHOLD: f32 = 4.0;
/// 折叠徽标命中宽容度（屏幕像素），低缩放下也能点到。
const BADGE_HIT_PADDING: f32 = 3.0;

impl Shell {
    /// 在已画好的地图上叠加菜单栏、标签条与侧栏，返回需要落实的操作。
    fn draw_egui(
        &mut self,
        target: &wgpu::TextureView,
    ) -> (Vec<OutlineAction>, Vec<TabAction>, Vec<MenuAction>) {
        // 小地图缓存从 self 里取出来用，避免与应用状态的可变借用打架；函数末尾放回
        let mut minimap_cache = std::mem::take(&mut self.minimap_cache);
        // 自动放映：到点就翻页，翻完自动停（演示开关本身在 presentation.rs）
        self.tick_presentation();
        let Some(state) = self.state.as_mut() else {
            self.minimap_cache = minimap_cache;
            return (Vec::new(), Vec::new(), Vec::new());
        };
        // 表格/甘特视图的行按文档内容号缓存，两个视图同时开时共用同一份
        let table_view_open = self.table_view_open;
        let gantt_view_open = self.gantt_view_open;
        let calendar_open = self.calendar_open;
        let mut calendar_view = self.calendar_view;
        let shared_rows = if table_view_open || gantt_view_open || calendar_open {
            Some(state.app.tree_rows_cached())
        } else {
            None
        };
        let raw_input = state.egui_winit.take_egui_input(&state.window);
        let ctx = state.egui_ctx.clone();
        let app = &state.app;
        let outline_state = &mut state.outline;
        let outline_visible = self.outline_visible;
        let minimap_visible = self.minimap_visible;
        let zen_mode = self.zen_mode;
        let view = self.view;
        let about_open = self.about_open;
        let deferred_topics = self.pending_layout.as_ref().map(|pending| pending.topics);
        let diagnostics_open = self.diagnostics_open;
        let diagnostics_text = &self.diagnostics_text;
        let diagnostics_header = format!(
            "OpenMind {} · {} / {}",
            env!("CARGO_PKG_VERSION"),
            state.renderer.backend_name(),
            state.renderer.adapter_name()
        );
        let context_menu = self.context_menu;
        let bookmark_open = self.bookmark_open;
        let bookmark_rows = if bookmark_open {
            state.app.bookmark_rows()
        } else {
            Vec::new()
        };
        let mut bookmark_actions = Vec::new();
        let reminders_open = self.reminders_open;
        let reminders = &self.reminders;
        let search_open = self.search_open;
        let search_query = &self.search_query;
        let search_replace = &self.search_replace;
        let search_replace_active = self.search_replace_active;
        let search_replace_note = &self.search_replace_note;
        let search_hits = &self.search_hits;
        let search_index = self.search_index;
        let mut outline_actions = Vec::new();
        let mut tab_actions = Vec::new();
        let mut menu_actions = Vec::new();
        let mut context_actions = Vec::new();
        let mut search_actions = Vec::new();
        let mut minimap_rect = None;
        let mut minimap_center = None;
        let mut close_about = false;
        let mut close_diagnostics = false;
        // 小地图与相机都按物理像素算，chrome 用量化的物理像素扣掉菜单栏/侧栏
        let presenting = self.presentation.is_some();
        let viewport = [state.config.width as f32, state.config.height as f32];
        let scale = state.window.scale_factor() as f32;
        let chrome = if presenting || zen_mode {
            [0.0, 0.0]
        } else {
            [
                if outline_visible {
                    sidebar_pixels(self.outline_width, scale as f64)
                } else {
                    0.0
                },
                CHROME_HEIGHT * scale,
            ]
        };
        let tabs = &self.tabs;
        let active_tab = self.tabs.active();
        let mut tab_labels = Vec::with_capacity(tabs.len());
        for slot in &tabs.slots {
            match slot {
                Some(tab) => tab_labels.push(TabLabel::of(&tab.app)),
                None => tab_labels.push(TabLabel::of(app)),
            }
        }
        let layout = &state.layout;
        let layout_kind = app.layout_kind();
        let branch_layout = app.branch_layout(app.selected());
        let selected_shape = app.shape(app.selected());
        let elements = app.elements();
        let view_panel_open = self.view_panel_open;
        let selection_count = app.selection().len();
        let selected_title = app
            .document()
            .topic(app.selected())
            .map(|topic| topic.title.clone())
            .unwrap_or_default();
        let table_rows = if table_view_open {
            shared_rows.clone().unwrap_or_default()
        } else {
            std::rc::Rc::new(Vec::new())
        };
        let table_selected = app.selected();
        let gantt_rows = if gantt_view_open {
            table_rows.clone()
        } else {
            std::rc::Rc::new(Vec::new())
        };
        let calendar_rows = if calendar_open {
            shared_rows.clone().unwrap_or_default()
        } else {
            std::rc::Rc::new(Vec::new())
        };
        let mut task_editor = self.task_editor.clone();
        let mut task_apply = false;
        let mut task_cancel = false;
        let png_options_open = self.png_options_open;
        let mut png_scale = self.png_scale;
        let mut png_transparent = self.png_transparent;
        let mut png_export_now = false;
        let mut png_cancel = false;
        let presentation_page = self
            .presentation
            .as_ref()
            .map(|presentation| (presentation.index + 1, presentation.order.len()));
        let presentation_elapsed = self
            .presentation
            .as_ref()
            .map(|presentation| presentation.started.elapsed());
        let presentation_next = self
            .presentation
            .as_ref()
            .and_then(|presentation| presentation.order.get(presentation.index + 1))
            .and_then(|id| app.document().topic(*id))
            .map(|topic| topic.title.clone())
            .filter(|title| !title.trim().is_empty());
        let presentation_flags = self
            .presentation
            .as_ref()
            .map(|presentation| {
                presentation_flags_text(
                    presentation.auto_seconds,
                    presentation.focus,
                    presentation.notes,
                )
            })
            .filter(|flags| !flags.is_empty());
        let presentation_notes_visible = self
            .presentation
            .as_ref()
            .map(|presentation| presentation.notes)
            .unwrap_or(false);
        let presentation_laser = self
            .presentation
            .as_ref()
            .is_some_and(|presentation| presentation.laser);
        let presentation_speaker_notes = self
            .presentation
            .as_ref()
            .and_then(|presentation| presentation.order.get(presentation.index))
            .and_then(|id| app.document().topic(*id))
            .map(|topic| topic.speaker_notes.trim().to_owned())
            .filter(|notes| !notes.is_empty());
        let filter_marker = app.filter().and_then(|filter| filter.marker.clone());
        let filter_label = app.filter().and_then(|filter| filter.label.clone());
        let focus = app.focus();
        let focus_title = focus
            .and_then(|id| app.document().topic(id).map(|topic| topic.title.clone()))
            .unwrap_or_else(|| "无".to_owned());
        let available_markers = app.available_markers();
        let available_labels = app.available_labels();
        let selected_style = app.selected_style();
        let selected_icons = app.selected_icons();
        let selected_image = app.selected_image();
        let attachment_count = app.selected_attachments().len();
        let stats = app.stats();
        let mut view_actions = Vec::new();
        let mut element_editor = self.element_editor.clone();
        let mut element_apply = false;
        let mut element_cancel = false;
        let mut node_meta_editor = self.node_meta_editor.clone();
        let mut node_meta_apply = false;
        let mut node_meta_cancel = false;
        let mut rich_text_editor = self.rich_text_editor.clone();
        let mut rich_text_apply = false;
        let mut rich_text_cancel = false;
        let mut formula_editor = self.formula_editor.clone();
        let mut formula_apply = false;
        let mut formula_cancel = false;
        let shortcuts_open = self.shortcuts_open;
        let shortcuts = self.shortcuts.clone();
        let shortcut_recording = self.shortcut_recording;
        let mut start_shortcut_recording = None;
        let mut shortcut_actions = Vec::new();
        let mut shortcuts_still_open = shortcuts_open;
        let appearance_open = self.appearance_open;
        let appearance_draft = self.appearance_draft.clone();
        let appearance_snapshot = self.appearance_snapshot.clone();
        let mut appearance_draft_out = appearance_draft.clone();
        let mut appearance_still_open = appearance_open;
        let mut appearance_actions = Vec::new();
        let mut password_dialog = self.password_dialog.clone();
        let mut password_action: Option<PasswordDialogAction> = None;
        let mut password_cancel = false;
        let mut history_open = self.history_open;
        let panel_frame = egui::Frame::new()
            .fill(crate::ui_theme::chrome_bg())
            .stroke(egui::Stroke::new(1.0, crate::ui_theme::border()))
            .inner_margin(egui::Margin::symmetric(0, 0));
        // 样式面板的控件自己不带留白，内容一旦贴到 0 内边距就会压着左右分隔线，
        // 所以这里给面板本身留 14 的左右内缩（与大纲标题栏的 14 对齐）。
        let appearance_frame = egui::Frame::new()
            .fill(crate::ui_theme::chrome_bg())
            .stroke(egui::Stroke::new(1.0, crate::ui_theme::border()))
            .inner_margin(egui::Margin::symmetric(
                14,
                crate::ui_theme::PANEL_INNER_PAD_Y,
            ));
        // 浅色玻璃外壳：顶栏用近白玻璃层，底边 1px 深色分割线做出起伏。
        let menu_frame = egui::Frame::new()
            .fill(crate::ui_theme::chrome_bg())
            .stroke(egui::Stroke::new(1.0, crate::ui_theme::border()))
            .inner_margin(egui::Margin::symmetric(12, 4));
        let toolbar_frame = egui::Frame::new()
            .fill(crate::ui_theme::bar_bg())
            .inner_margin(egui::Margin::symmetric(12, 0));
        let tab_frame = egui::Frame::new()
            .fill(crate::ui_theme::chrome_bg())
            .inner_margin(egui::Margin::symmetric(10, 0));
        let zoom_percent = (view.zoom * 100.0).round() as i32;
        let node_count = stats.nodes;
        let format_armed = self.format_brush.is_some();
        let full_output = ctx.run_ui(raw_input, |ui| {
            if !presenting && !zen_mode {
                egui::Panel::top("menubar")
                    .exact_size(MENU_HEIGHT)
                    .frame(menu_frame)
                    .show(ui, |ui| {
                        menu_actions = menu_bar(
                            ui,
                            MenuToggles {
                                outline: outline_visible,
                                minimap: minimap_visible,
                                view_panel: view_panel_open,
                                table_view: table_view_open,
                                gantt_view: gantt_view_open,
                                calendar_open,
                                zen: zen_mode,
                                language: self.language,
                                theme: self.theme_index,
                            },
                            layout_kind,
                            branch_layout,
                            &elements,
                            selected_image.is_some(),
                            attachment_count,
                            self.export_scope,
                        );
                        hairline_bottom(ui);
                    });
                egui::Panel::top("toolbar")
                    .exact_size(TOOLBAR_HEIGHT)
                    .frame(toolbar_frame)
                    .show(ui, |ui| {
                        menu_actions.extend(tool_bar(ui, node_count, zoom_percent, format_armed));
                        hairline_bottom(ui);
                    });
                egui::Panel::top("tabbar")
                    .exact_size(TAB_HEIGHT)
                    .frame(tab_frame)
                    .show(ui, |ui| {
                        tab_actions = tab_bar(ui, &tab_labels, active_tab);
                        hairline_bottom(ui);
                    });
            }
            if outline_visible && !presenting && !zen_mode {
                // 面板自己的 frame 已经画了 1px 边框，egui 默认还会在边框外侧再画一条
                // 分隔线，两条线并排就成了「双线」，其中能拖的那条看着像凭空多出来的。
                // 关掉默认分隔线：平时只留边框，鼠标靠边时才出现拖拽提示线。
                let response = egui::Panel::left("outline")
                    .resizable(true)
                    .show_separator_line(false)
                    .default_size(self.outline_width)
                    .size_range(
                        crate::panel_prefs::OUTLINE_MIN_WIDTH
                            ..=crate::panel_prefs::OUTLINE_MAX_WIDTH,
                    )
                    .frame(panel_frame)
                    .show(ui, |ui| {
                        outline_actions = outline::show(ui, app, outline_state);
                    });
                // egui 记的是上一帧的外框尺寸；拖动当帧就能读到新值，
                // 记下来供画布内缩、适应窗口与退出时落盘使用
                let width = response.response.rect.width();
                if width > 0.0 && (width - self.outline_width).abs() > 0.5 {
                    self.outline_width = width;
                }
            }
            // 并排对照（批19）：右侧只读大纲；不参与画布手势，演示/专注时自动收起
            let mut compare_out = None;
            let mut compare_close = false;
            if let Some(mut compare_doc) = self.compare.take() {
                if presenting || zen_mode {
                    compare_out = Some(compare_doc);
                } else {
                    let revision = app.documents().revision();
                    let response = egui::Panel::right("compare")
                        .resizable(true)
                        .show_separator_line(false)
                        .default_size(self.compare_width)
                        .size_range(220.0..=560.0)
                        .frame(panel_frame)
                        .show(ui, |ui| {
                            compare_close =
                                compare::panel(ui, &mut compare_doc, app.document(), revision);
                            if !compare_close {
                                compare_out = Some(compare_doc);
                            }
                        });
                    let width = response.response.rect.width();
                    if width > 0.0 && (width - self.compare_width).abs() > 0.5 {
                        self.compare_width = width;
                    }
                }
            }
            self.compare = compare_out;
            if appearance_still_open && !presenting && !zen_mode {
                // 样式面板停靠画布右侧：先让右侧栏占位，画布与缩略图都按剩下的区域算
                let response = egui::Panel::right("appearance")
                    .resizable(true)
                    .show_separator_line(false)
                    .default_size(self.appearance_width)
                    .size_range(
                        crate::panel_prefs::APPEARANCE_MIN_WIDTH
                            ..=crate::panel_prefs::APPEARANCE_MAX_WIDTH,
                    )
                    .frame(appearance_frame)
                    .show(ui, |ui| {
                        let outcome = panel_appearance(
                            ui,
                            &ctx,
                            appearance_still_open,
                            &appearance_draft,
                            &appearance_snapshot,
                            &NodeStyleState {
                                selection_count,
                                title: Some(selected_title.as_str()),
                                shape: selected_shape,
                                style: &selected_style,
                                icons: &selected_icons,
                                has_image: selected_image.is_some(),
                                attachment_count,
                            },
                        );
                        appearance_draft_out = outcome.draft;
                        appearance_still_open = outcome.open;
                        appearance_actions.extend(outcome.actions);
                    });
                let width = response.response.rect.width();
                if width > 0.0 && (width - self.appearance_width).abs() > 0.5 {
                    self.appearance_width = width;
                }
            }
            if minimap_visible && !presenting {
                // 停靠面板先占位，这里必须用「面板之后剩下的画布区域」而不是整窗矩形，
                // 否则缩略图会贴到窗口右下角、压到属性面板上
                let canvas = ui.available_rect_before_wrap();
                let output = show_minimap(
                    ui.ctx(),
                    &mut minimap_cache,
                    layout,
                    app.documents().revision(),
                    view,
                    viewport,
                    chrome,
                    canvas,
                    0.0,
                    Some(app.selected()),
                );
                minimap_rect = output.rect;
                minimap_center = output.center;
            }
            // 演示进度浮层（M09）：只留一行提示，不遮挡画布
            if let Some((page, total)) = presentation_page {
                hud_presentation(
                    &ctx,
                    page,
                    total,
                    presentation_elapsed,
                    presentation_next.as_deref(),
                    presentation_flags.as_deref(),
                );
            }
            // 激光笔（L）：鼠标位置画红点，放在所有浮层之上
            if presentation_laser {
                hud_presentation_laser(&ctx);
            }
            // 演说备注（批8）：演示时贴在底部，不挡节点本体；N 键可收起
            if presentation_notes_visible {
                if let Some(notes) = presentation_speaker_notes.as_ref() {
                    hud_presentation_notes(&ctx, notes);
                }
            }
            // 大文档后台排版：先显示进度条，排完由 poll 换成整图
            if let Some(topics) = deferred_topics {
                hud_deferred_layout(&ctx, topics);
            }
            if about_open && panel_about(&ctx) {
                close_about = true;
            }
            if diagnostics_open && panel_diagnostics(&ctx, diagnostics_text, &diagnostics_header) {
                close_diagnostics = true;
            }
            if let Some(editor) = element_editor.as_mut() {
                let (apply, cancel) = panel_element_editor(&ctx, editor);
                element_apply |= apply;
                element_cancel |= cancel;
            }
            if let Some(editor) = node_meta_editor.as_mut() {
                let (apply, cancel) = panel_node_meta(&ctx, editor);
                node_meta_apply |= apply;
                node_meta_cancel |= cancel;
            }
            if png_options_open {
                let (export, cancel) =
                    panel_png_options(&ctx, &mut png_scale, &mut png_transparent);
                png_export_now |= export;
                png_cancel |= cancel;
            }
            if table_view_open {
                panel_tree_table(
                    &ctx,
                    table_rows.as_slice(),
                    table_selected,
                    &mut menu_actions,
                );
            }
            if let Some(editor) = task_editor.as_mut() {
                let (apply, cancel) = panel_task_editor(&ctx, editor);
                task_apply |= apply;
                task_cancel |= cancel;
            }
            if gantt_view_open {
                panel_gantt(
                    &ctx,
                    gantt_rows.as_slice(),
                    table_selected,
                    &mut menu_actions,
                );
            }
            if calendar_open {
                panel_calendar(
                    &ctx,
                    calendar_rows.as_slice(),
                    table_selected,
                    &mut calendar_view,
                    &mut menu_actions,
                );
            }
            if let Some(editor) = rich_text_editor.as_mut() {
                let (apply, cancel) = panel_rich_text(&ctx, editor);
                rich_text_apply |= apply;
                rich_text_cancel |= cancel;
            }
            if let Some(editor) = formula_editor.as_mut() {
                let (apply, cancel) = panel_formula(&ctx, editor);
                formula_apply |= apply;
                formula_cancel |= cancel;
            }
            if let Some(dialog) = password_dialog.as_mut() {
                let (action, cancel) = panel_password(&ctx, dialog);
                if action.is_some() {
                    password_action = action;
                }
                password_cancel |= cancel;
            }
            if history_open {
                panel_version_history(&ctx, &mut history_open, app, &mut menu_actions);
            }
            shortcuts_still_open = panel_shortcuts(
                &ctx,
                shortcuts_still_open,
                &shortcuts,
                shortcut_recording,
                &mut start_shortcut_recording,
                &mut shortcut_actions,
            );

            if view_panel_open {
                panel_view(
                    &ctx,
                    ui.max_rect(),
                    filter_marker.as_deref(),
                    filter_label.as_deref(),
                    &available_markers,
                    &available_labels,
                    focus.is_some(),
                    &focus_title,
                    stats,
                    &mut view_actions,
                );
            }
            if search_open {
                panel_search(
                    &ctx,
                    ui.max_rect(),
                    search_query,
                    ReplaceBox {
                        text: search_replace,
                        active: search_replace_active,
                        note: search_replace_note,
                    },
                    search_hits,
                    search_index,
                    &mut search_actions,
                );
            }
            if reminders_open {
                panel_reminders(&ctx, ui.max_rect(), reminders, &mut bookmark_actions);
            }
            if bookmark_open {
                panel_bookmarks(&ctx, ui.max_rect(), &bookmark_rows, &mut bookmark_actions);
            }
            if let Some(position) = context_menu {
                panel_context(&ctx, position, selected_shape, &mut context_actions);
            }
        });
        // 小地图点击/拖拽：直接把视口中心移过去，和「居中选中」用同一套遮挡补偿
        if let Some(center) = minimap_center {
            self.view.center = center;
            state.window.request_redraw();
        }
        // 小地图首帧位置可能还没稳定（Area 布局/动画），位置变化时补一帧避免停在错误位置
        if minimap_rect != self.minimap_rect {
            state.window.request_redraw();
        }
        self.minimap_rect = minimap_rect;
        menu_actions.extend(bookmark_actions);
        if !context_actions.is_empty() {
            self.context_menu = None;
        }
        menu_actions.extend(context_actions);
        menu_actions.extend(search_actions);
        menu_actions.extend(view_actions);
        self.about_open = about_open && !close_about;
        self.diagnostics_open = diagnostics_open && !close_diagnostics;
        if element_apply {
            if let Some(editor) = element_editor.as_ref() {
                menu_actions.push(MenuAction::SetElementLabel(
                    editor.target,
                    editor.text.clone(),
                ));
                if let ElementTarget::Relationship(id) = editor.target {
                    menu_actions.push(MenuAction::SetRelationshipStyle(
                        id,
                        om_core::RelationshipStyle {
                            color: editor.style_color.clone(),
                            width: Some((editor.style_width * 10.0).round() / 10.0),
                            dash: editor.style_dash,
                        },
                    ));
                }
            }
            self.element_editor = None;
        } else if element_cancel {
            self.element_editor = None;
        } else {
            self.element_editor = element_editor;
        }
        if node_meta_apply {
            if let Some(editor) = node_meta_editor.as_ref() {
                let labels = editor
                    .labels
                    .split([',', '，'])
                    .map(|label| label.trim().to_owned())
                    .filter(|label| !label.is_empty())
                    .collect::<Vec<_>>();
                menu_actions.push(MenuAction::SetNodeMeta(
                    editor.id,
                    crate::NodeMeta {
                        notes: editor.notes.clone(),
                        markers: editor.markers.clone(),
                        labels,
                        hyperlink: Some(editor.hyperlink.trim().to_owned())
                            .filter(|link| !link.is_empty()),
                        speaker_notes: editor.speaker_notes.trim_end().to_owned(),
                        checklist: om_core::CheckItem::parse_lines(&editor.checklist),
                        table: Some(om_core::Table::parse_tsv(&editor.table))
                            .filter(|table| !table.is_empty()),
                    },
                ));
            }
            self.node_meta_editor = None;
        } else if node_meta_cancel {
            self.node_meta_editor = None;
        } else {
            self.node_meta_editor = node_meta_editor;
        }
        if task_apply {
            if let Some(editor) = task_editor.as_ref() {
                let start = editor.start.trim();
                let due = editor.due.trim();
                let (start_day, due_day) = (crate::parse_iso_day(start), crate::parse_iso_day(due));
                let valid = (start.is_empty() || start_day.is_some())
                    && (due.is_empty() || due_day.is_some())
                    && match (start_day, due_day) {
                        (Some(start), Some(due)) => due >= start,
                        _ => true,
                    };
                if valid {
                    menu_actions.push(MenuAction::SetTaskAttrs(
                        editor.id,
                        crate::TaskAttrs {
                            priority: editor.priority,
                            progress: editor.progress,
                            start: Some(start.to_owned()).filter(|value| !value.is_empty()),
                            due: Some(due.to_owned()).filter(|value| !value.is_empty()),
                            milestone: editor.milestone,
                            deps: editor.deps.clone(),
                        },
                    ));
                    self.task_editor = None;
                } else {
                    // 格式不对就不关窗，让用户改完再提交
                    self.task_editor = task_editor.clone();
                }
            }
        } else if task_cancel {
            self.task_editor = None;
        } else {
            self.task_editor = task_editor;
        }
        self.calendar_view = calendar_view;
        self.png_scale = png_scale;
        self.png_transparent = png_transparent;
        if png_export_now {
            self.png_options_open = false;
            menu_actions.push(MenuAction::RunPngExport);
        } else if png_cancel {
            self.png_options_open = false;
        } else {
            self.png_options_open = png_options_open;
        }
        if rich_text_apply {
            if let Some(editor) = rich_text_editor.as_ref() {
                let mut start = char_to_byte(&editor.title, editor.start);
                let mut end = char_to_byte(&editor.title, editor.end);
                if start == end {
                    // 没选择就按整条标题处理，符合「全选后再调样式」的直觉
                    start = 0;
                    end = editor.title.len();
                }
                let runs = apply_run_style(
                    &editor.base_runs,
                    start,
                    end,
                    editor.bold,
                    editor.color.clone(),
                );
                menu_actions.push(MenuAction::SetRichText(
                    editor.topic,
                    editor.title.clone(),
                    runs,
                ));
            }
            self.rich_text_editor = None;
        } else if rich_text_cancel {
            self.rich_text_editor = None;
        } else {
            self.rich_text_editor = rich_text_editor;
        }
        if formula_apply {
            if let Some(editor) = formula_editor.as_ref() {
                let source = editor.source.trim();
                let value = if source.is_empty() {
                    None
                } else {
                    Some(source.to_owned())
                };
                menu_actions.push(MenuAction::SetFormula(value));
            }
            self.formula_editor = None;
        } else if formula_cancel {
            self.formula_editor = None;
        } else {
            self.formula_editor = formula_editor;
        }
        if let Some(action) = start_shortcut_recording {
            self.shortcut_recording = Some(action);
            state.window.request_redraw();
        }
        self.shortcuts_open = shortcuts_still_open;
        menu_actions.extend(shortcut_actions);
        self.appearance_open = appearance_still_open;
        self.appearance_draft = appearance_draft_out;
        menu_actions.extend(appearance_actions);

        if password_cancel {
            password_dialog = None;
        } else if let Some(action) = password_action {
            let consistent = password_dialog
                .as_ref()
                .map(|dialog| !dialog.password.is_empty() && dialog.password == dialog.confirm)
                .unwrap_or(false);
            if action.mode == PasswordMode::Save && !consistent {
                if let Some(dialog) = password_dialog.as_mut() {
                    dialog.error = if dialog.password.is_empty() {
                        t("密码不能为空").to_owned()
                    } else {
                        t("两次输入的密码不一致").to_owned()
                    };
                }
            } else {
                menu_actions.push(MenuAction::ConfirmPassword(action));
            }
        }
        self.password_dialog = password_dialog;
        self.history_open = history_open;
        let repaint_delay = paint::paint_overlay(target, state, &ctx, full_output);
        self.next_repaint = paint::schedule_repaint(repaint_delay, &state.window);
        self.minimap_cache = minimap_cache;
        (outline_actions, tab_actions, menu_actions)
    }
}

#[cfg(test)]
mod tests;
