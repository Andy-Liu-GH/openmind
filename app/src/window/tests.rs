//! 窗口外壳测试：键位映射、标签页切换、小地图、菜单弹出与高 DPI。

use super::*;

use appearance_panels::{read_tab, write_tab};

/// 测试里构造命名键事件。
fn named(key: NamedKey) -> WinitKey {
    WinitKey::Named(key)
}

use crate::minimap::{MINIMAP_MARGIN, MINIMAP_PADDING, MINIMAP_SIZE};
use om_layout::LayoutKind;
use winit::keyboard::SmolStr;

#[test]
fn presentation_elapsed_formats_minutes_and_seconds() {
    let text = presentation_elapsed_text(std::time::Duration::from_secs(125));
    assert!(text.contains("02:05"), "计时格式不对: {text}");
    let zero = presentation_elapsed_text(std::time::Duration::from_secs(0));
    assert!(zero.contains("00:00"));
}

#[test]
fn presentation_next_label_carries_topic_title() {
    let text = presentation_next_text("数据洞察");
    assert!(text.contains("数据洞察"));
}

#[test]
fn dropped_files_are_classified_by_extension() {
    assert_eq!(
        dropped_kind(Path::new("D:/笔记/方案.omd")),
        Some(DroppedKind::Document)
    );
    assert_eq!(
        dropped_kind(Path::new("D:/笔记/方案.JSON")),
        Some(DroppedKind::Document)
    );
    assert_eq!(
        dropped_kind(Path::new("D:/笔记/大纲.md")),
        Some(DroppedKind::Import)
    );
    assert_eq!(
        dropped_kind(Path::new("D:/笔记/结构.xmind")),
        Some(DroppedKind::Import)
    );
    assert_eq!(
        dropped_kind(Path::new("D:/笔记/自由.mm")),
        Some(DroppedKind::Import)
    );
    assert_eq!(dropped_kind(Path::new("D:/笔记/图片.png")), None);
    assert_eq!(dropped_kind(Path::new("D:/笔记/无扩展名")), None);
}

#[test]
fn tab_and_shift_tab_map_to_create_and_outdent() {
    assert_eq!(
        map_logical_key(&named(NamedKey::Tab), false, false),
        Some(Key::Tab)
    );
    assert_eq!(
        map_logical_key(&named(NamedKey::Tab), false, true),
        Some(Key::Outdent)
    );
}

#[test]
fn editing_named_keys_are_mapped() {
    for (key, expected) in [
        (NamedKey::Enter, Key::Enter),
        (NamedKey::Backspace, Key::Backspace),
        (NamedKey::Delete, Key::Delete),
        (NamedKey::ArrowLeft, Key::ArrowLeft),
        (NamedKey::ArrowRight, Key::ArrowRight),
        (NamedKey::Escape, Key::Escape),
    ] {
        assert_eq!(map_logical_key(&named(key), false, false), Some(expected));
    }
}

#[test]
fn undo_redo_shortcuts_require_control() {
    let z = WinitKey::Character(SmolStr::new("z"));
    let y = WinitKey::Character(SmolStr::new("y"));
    assert_eq!(map_logical_key(&z, true, false), Some(Key::Undo));
    assert_eq!(map_logical_key(&z, true, true), Some(Key::Redo));
    assert_eq!(map_logical_key(&y, true, false), Some(Key::Redo));
    assert_eq!(map_logical_key(&z, false, false), None);
    assert_eq!(
        map_logical_key(&WinitKey::Character(SmolStr::new("a")), true, false),
        Some(Key::SelectAll)
    );
    assert_eq!(
        map_logical_key(&WinitKey::Character(SmolStr::new("c")), true, false),
        Some(Key::Copy)
    );
    assert_eq!(
        map_logical_key(&WinitKey::Character(SmolStr::new("v")), true, false),
        Some(Key::Paste)
    );
    assert_eq!(
        map_logical_key(&WinitKey::Character(SmolStr::new("q")), true, false),
        None
    );
}

#[test]
fn plain_characters_are_left_to_ime_and_text_input() {
    let key = WinitKey::Character(SmolStr::new("中"));
    assert_eq!(map_logical_key(&key, false, false), None);
}

#[test]
fn composing_ime_owns_plain_keys_but_not_commands_or_escape() {
    let letter = WinitKey::Character(SmolStr::new("n"));
    let arrow = named(NamedKey::ArrowLeft);
    let enter = named(NamedKey::Enter);
    // 组字中：字母、方向键、回车都归输入法，应用不能把它们当成导航或快捷键
    assert!(ime_owns_key("n", false, false, &letter));
    assert!(ime_owns_key("ni", false, false, &arrow));
    assert!(ime_owns_key("ni", false, false, &enter));
    // 没在组字时不拦
    assert!(!ime_owns_key("", false, false, &letter));
    // Ctrl / Alt 组合始终是命令（Ctrl+S 存盘、Ctrl+Z 撤销）
    assert!(!ime_owns_key("ni", true, false, &letter));
    assert!(!ime_owns_key("ni", false, true, &arrow));
    // Esc 留给应用：放下格式刷、取消拖拽
    assert!(!ime_owns_key("ni", false, false, &named(NamedKey::Escape)));
}

#[test]
fn file_shortcuts_cover_new_open_save_and_save_as() {
    let n = WinitKey::Character(SmolStr::new("n"));
    let o = WinitKey::Character(SmolStr::new("o"));
    let s = WinitKey::Character(SmolStr::new("S"));
    assert_eq!(map_file_command(&n, false), Some(FileCommand::New));
    assert_eq!(map_file_command(&o, false), Some(FileCommand::Open));
    assert_eq!(map_file_command(&s, false), Some(FileCommand::Save));
    assert_eq!(map_file_command(&s, true), Some(FileCommand::SaveAs));
    assert_eq!(
        map_file_command(&WinitKey::Character(SmolStr::new("z")), false),
        None
    );
    assert_eq!(map_file_command(&named(NamedKey::Tab), false), None);
}

#[test]
fn window_title_shows_file_name_and_dirty_marker() {
    assert_eq!(window_title(None, false, false), "未命名 — OpenMind");
    assert_eq!(window_title(None, true, false), "未命名 * — OpenMind");
    // 崩溃恢复：标题里必须能看出来这份内容还没落盘
    assert_eq!(
        window_title(None, true, true),
        "未命名 *（已恢复） — OpenMind"
    );
    assert_eq!(
        window_title(None, false, true),
        "未命名（已恢复） — OpenMind"
    );
    assert_eq!(
        window_title(
            Some(std::path::Path::new("D:/notes/规划.omd")),
            false,
            false
        ),
        "规划.omd — OpenMind"
    );
    assert_eq!(
        window_title(Some(std::path::Path::new("D:/notes/规划.omd")), true, false),
        "规划.omd * — OpenMind"
    );
}

#[test]
fn autosave_key_follows_saved_file_name() {
    assert_eq!(autosave_key(None), AUTOSAVE_KEY_UNTITLED);
    assert_eq!(
        autosave_key(Some(std::path::Path::new("D:/notes/产品规划.omd"))),
        "产品规划"
    );
}

/// 两块节点拼成的固定布局，避免测试依赖字体度量。
fn sample_layout() -> Layout {
    let mut nodes = std::collections::BTreeMap::new();
    for (index, rect) in [
        Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 60.0,
        },
        Rect {
            x: 320.0,
            y: 120.0,
            width: 160.0,
            height: 44.0,
        },
    ]
    .into_iter()
    .enumerate()
    {
        let id = TopicId(index as u64 + 1);
        nodes.insert(
            id,
            om_layout::LayoutNode {
                id,
                rect,
                subtree_bounds: rect,
                children_layout: LayoutKind::Right,
                shape: NodeShape::default(),
                checklist_rows: Vec::new(),
            },
        );
    }
    Layout {
        nodes,
        edges: Vec::new(),
        bounds: Rect {
            x: 0.0,
            y: 0.0,
            width: 480.0,
            height: 164.0,
        },
        kind: LayoutKind::Right,
        spine: None,
        boundaries: Vec::new(),
        relationships: Vec::new(),
        summaries: Vec::new(),
    }
}

/// 用真实 egui 上下文驱动两帧（按下 + 拖动），验证小地图的命中与换算。
#[test]
fn minimap_drag_recenters_view_on_mapped_world_point() {
    let layout = sample_layout();
    let view = ViewState::new(1.0, [240.0, 82.0]);
    let viewport = [800.0, 600.0];
    let chrome = [0.0, CHROME_HEIGHT];
    let screen =
        egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(viewport[0], viewport[1]));
    let ctx = egui::Context::default();
    let mut cache = crate::minimap::MinimapCache::new();
    let mut frame = |events: Vec<egui::Event>| {
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        input.events = events;
        let mut rect = None;
        let mut center = None;
        let mut full = ctx.run_ui(input, |ui| {
            let output = show_minimap(
                ui.ctx(),
                &mut cache,
                &layout,
                0,
                view,
                viewport,
                chrome,
                screen,
                0.0,
                None,
            );
            rect = output.rect;
            center = output.center;
        });
        // 没有渲染后端消费纹理增量，不清空会在 debug 构建析构时 panic
        full.textures_delta.clear();
        (rect, center)
    };

    let map_center = egui::pos2(
        screen.right() - MINIMAP_SIZE[0] - MINIMAP_MARGIN + MINIMAP_SIZE[0] * 0.5,
        screen.bottom() - MINIMAP_SIZE[1] - MINIMAP_MARGIN + MINIMAP_SIZE[1] * 0.5,
    );
    let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    // 前两帧只是为了登记小地图控件：egui 的命中测试用的是上一帧的控件矩形，
    // 而 Area 的首帧位置还没稳定，要等一帧让 fixed_pos 生效
    frame(Vec::new());
    let (rect, _) = frame(Vec::new());
    let rect = rect.expect("可见时应记录小地图矩形");
    assert!((rect[2] - rect[0] - MINIMAP_SIZE[0]).abs() < 1.0);

    let (_, center) = frame(vec![
        egui::Event::PointerMoved(map_center),
        button(map_center, true),
    ]);
    assert!(center.is_none(), "按下尚未形成拖拽");

    // 按住后在小地图内移动 = 拖拽视口
    let drag_to = map_center + egui::vec2(24.0, -12.0);
    let (_, center) = frame(vec![egui::Event::PointerMoved(drag_to)]);
    let center = center.expect("拖拽小地图应给出新的视口中心");
    let area = Rect {
        x: rect[0],
        y: rect[1],
        width: rect[2] - rect[0],
        height: rect[3] - rect[1],
    };
    let map = om_layout::Minimap::new(layout.bounds, area, MINIMAP_PADDING).expect("非退化包围盒");
    let world = map.map_to_world([drag_to.x, drag_to.y]);
    // 视口中心 = 落点世界坐标 - 菜单栏遮挡的一半（zoom = 1）
    assert!((center[0] - world[0]).abs() < 0.5);
    assert!((center[1] - (world[1] - CHROME_HEIGHT * 0.5)).abs() < 0.5);
}

fn tab(title: &str) -> Tab {
    let mut app = MindMapApp::new(title);
    let layout = app.layout().expect("标签布局");
    Tab {
        app,
        layout,
        view: ViewState::new(1.0, [0.0, 0.0]),
    }
}

fn root_title(tab: &Tab) -> String {
    let document = tab.app.document();
    document
        .topic(document.root())
        .map(|topic| topic.title.clone())
        .unwrap_or_default()
}

#[test]
fn tabs_swap_active_document_through_slots() {
    let mut tabs = Tabs::new();
    assert_eq!(tabs.len(), 1);
    assert!(tabs.slots[0].is_none(), "活动槽位应为占位");
    tabs.store(0, tab("first"));
    assert_eq!(tabs.insert_after_active(), 1);
    assert_eq!(tabs.active(), 1);
    // 新标签的文档还在窗口里，容器槽位保持占位
    assert!(tabs.take(1).is_none());
    // 切回第一个标签：取出挂起文档，把当前文档存回它的槽位
    let target = tabs.take(0).expect("第一个标签应可取出");
    assert_eq!(root_title(&target), "first");
    tabs.store(1, tab("second"));
    tabs.set_active(0);
    assert_eq!(tabs.active(), 0);
    assert!(tabs.slots[0].is_none());
    assert_eq!(
        tabs.slots[1].as_ref().map(root_title),
        Some("second".to_owned())
    );
}

#[test]
fn closing_active_tab_hands_over_neighbor() {
    let mut tabs = Tabs::new();
    tabs.store(0, tab("a"));
    tabs.insert_after_active();
    tabs.store(1, tab("b"));
    tabs.insert_after_active();
    // 只剩占位槽的活动标签，关掉后应接管相邻标签
    let next = tabs.close_active().expect("应接管相邻标签");
    assert_eq!(root_title(&next), "b");
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs.active(), 1);
    assert!(tabs.slots[1].is_none());
}

#[test]
fn closing_inactive_tab_keeps_active_document() {
    let mut tabs = Tabs::new();
    tabs.store(0, tab("a"));
    tabs.insert_after_active();
    let removed = tabs.remove(0).expect("非活动标签可关闭");
    assert_eq!(root_title(&removed), "a");
    assert_eq!(tabs.len(), 1);
    assert_eq!(tabs.active(), 0);
    assert!(tabs.slots[0].is_none());
    assert!(tabs.remove(0).is_none(), "活动标签不能从容器直接移除");
}

#[test]
fn tab_label_shows_untitled_name_and_dirty_mark() {
    let mut app = MindMapApp::new("临时文档");
    let label = TabLabel::of(&app);
    assert_eq!(label.name, t("未命名"));
    assert!(!label.dirty);
    app.mark_dirty();
    assert!(TabLabel::of(&app).dirty);
}

#[test]
fn high_dpi_scales_chrome_and_shrinks_fit_zoom() {
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 500.0,
    };
    let viewport = [1600.0, 1000.0];
    let at_1x = fit_view(bounds, viewport, 1.0, outline::SIDEBAR_WIDTH, 0.0);
    let at_2x = fit_view(bounds, viewport, 2.0, outline::SIDEBAR_WIDTH, 0.0);
    // 2x 下侧栏与菜单栏占用的物理像素翻倍，可用画布更小，内容只能缩得更小
    assert!(
        at_2x.zoom < at_1x.zoom,
        "2x 应比 1x 缩得更小: {} vs {}",
        at_2x.zoom,
        at_1x.zoom
    );
    // 隐藏侧栏后可用宽度变大，同一缩放下能放得更大
    let without_sidebar = fit_view(bounds, viewport, 2.0, 0.0, 0.0);
    assert!(without_sidebar.zoom > at_2x.zoom);
    // 缩放比保持有限且为正，避免高 DPI 下出现零/负缩放
    assert!(at_2x.zoom.is_finite() && at_2x.zoom > 0.0);
    // 侧栏宽度可拖：拖宽后画布可视区变窄，相机中心要跟着往左让，内容才不会压在侧栏下
    let narrow = fit_view(bounds, viewport, 1.0, 220.0, 0.0);
    let wide = fit_view(bounds, viewport, 1.0, 480.0, 0.0);
    assert!(
        wide.center[0] < narrow.center[0],
        "侧栏拖宽后中心应更靠左: {} vs {}",
        wide.center[0],
        narrow.center[0]
    );
    assert!(wide.zoom.is_finite() && wide.zoom > 0.0);
}

#[test]
fn right_docked_style_panel_shifts_fit_centre_and_zoom() {
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 500.0,
    };
    let viewport = [1600.0, 1000.0];
    let closed = fit_view(bounds, viewport, 1.0, outline::SIDEBAR_WIDTH, 0.0);
    let open = fit_view(
        bounds,
        viewport,
        1.0,
        outline::SIDEBAR_WIDTH,
        crate::panel_prefs::APPEARANCE_DEFAULT_WIDTH,
    );
    // 右侧面板吃掉可用宽度：缩放更小，相机中心往右让半个面板，内容才不会压在面板下
    assert!(
        open.zoom < closed.zoom,
        "面板打开后可用宽度变小: {} vs {}",
        open.zoom,
        closed.zoom
    );
    assert!(
        open.center[0] > closed.center[0],
        "内容应右移避开面板: {} vs {}",
        open.center[0],
        closed.center[0]
    );
    // 面板拖宽同理：中心继续右移
    let wider = fit_view(
        bounds,
        viewport,
        1.0,
        outline::SIDEBAR_WIDTH,
        crate::panel_prefs::APPEARANCE_MAX_WIDTH,
    );
    assert!(wider.center[0] > open.center[0]);
    assert!(wider.zoom.is_finite() && wider.zoom > 0.0);
}

#[test]
fn run_style_splits_overlapping_range() {
    let base = vec![
        TextRun {
            start: 0,
            end: 6,
            bold: true,
            color: None,
        },
        TextRun {
            start: 10,
            end: 16,
            bold: false,
            color: Some("#c0392b".to_owned()),
        },
    ];
    // 在 3..12 上刷蓝色：左边加粗段被切成 0..3，右边红字段被切成 12..16
    let runs = apply_run_style(&base, 3, 12, false, Some("#1f4e9c".to_owned()));
    assert_eq!(
        runs,
        vec![
            TextRun {
                start: 0,
                end: 3,
                bold: true,
                color: None
            },
            TextRun {
                start: 12,
                end: 16,
                bold: false,
                color: Some("#c0392b".to_owned())
            },
            TextRun {
                start: 3,
                end: 12,
                bold: false,
                color: Some("#1f4e9c".to_owned())
            },
        ]
    );
}

#[test]
fn empty_style_clears_range_without_adding_run() {
    let base = vec![TextRun {
        start: 0,
        end: 4,
        bold: true,
        color: None,
    }];
    // 取消加粗 + 不选颜色 = 清除该段样式，而不是写入一条空样式
    let runs = apply_run_style(&base, 0, 4, false, None);
    assert!(runs.is_empty());
}

#[test]
fn char_index_maps_to_utf8_boundaries() {
    let text = "中文abc";
    assert_eq!(char_to_byte(text, 0), 0);
    assert_eq!(char_to_byte(text, 2), 6);
    assert_eq!(char_to_byte(text, 5), text.len());
    assert_eq!(char_to_byte(text, 99), text.len());
}

/// 菜单机制自证：点击菜单按钮后，egui 确实会进入弹出状态。
/// 这条测试只覆盖 egui 侧；窗口侧的事件转发另由真机验证。
#[test]
fn menu_button_click_opens_popup() {
    fn run_frame(
        ctx: &egui::Context,
        screen: egui::Rect,
        events: Vec<egui::Event>,
        rect: &mut Option<egui::Rect>,
    ) {
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        input.events = events;
        let mut full = ctx.run_ui(input, |ui| {
            egui::Panel::top("menubar")
                .exact_size(MENU_HEIGHT)
                .show(ui, |ui| {
                    egui::MenuBar::new().ui(ui, |ui| {
                        let response = ui.menu_button("文件", |ui| {
                            let _ = ui.button("新建标签");
                        });
                        if rect.is_none() {
                            *rect = Some(response.response.rect);
                        }
                    });
                });
        });
        full.textures_delta.clear();
    }

    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 600.0));
    let mut slot = None;
    // 首帧只登记控件矩形，egui 的命中测试用上一帧的布局
    run_frame(&ctx, screen, Vec::new(), &mut slot);
    run_frame(&ctx, screen, Vec::new(), &mut slot);
    let rect = slot.expect("菜单按钮应有矩形");
    let pos = rect.center();
    let button = |pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    run_frame(
        &ctx,
        screen,
        vec![egui::Event::PointerMoved(pos), button(true)],
        &mut slot,
    );
    assert!(
        !egui::Popup::is_any_open(&ctx),
        "按下还没释放，此时不应弹层"
    );
    run_frame(&ctx, screen, vec![button(false)], &mut slot);
    assert!(egui::Popup::is_any_open(&ctx), "点击后菜单应处于弹出状态");
}

/// 菜单机制自证之二：套上真实外观（深色 Visuals + 动画时长 0）并连跑空闲帧，
/// 弹层必须仍然存在且真的产生绘制指令，而不是只在点击那一帧"闪一下"。
#[test]
fn menu_popup_survives_idle_frames_with_real_theme() {
    fn run_frame(
        ctx: &egui::Context,
        screen: egui::Rect,
        events: Vec<egui::Event>,
        rect: &mut Option<egui::Rect>,
    ) -> usize {
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        input.events = events;
        let mut full = ctx.run_ui(input, |ui| {
            egui::Panel::top("menubar")
                .exact_size(MENU_HEIGHT)
                .show(ui, |ui| {
                    egui::MenuBar::new().ui(ui, |ui| {
                        let response = ui.menu_button("文件", |ui| {
                            let _ = ui.button("新建标签");
                            let _ = ui.button("打开…");
                        });
                        if rect.is_none() {
                            *rect = Some(response.response.rect);
                        }
                    });
                });
        });
        full.textures_delta.clear();
        ctx.tessellate(full.shapes, full.pixels_per_point).len()
    }

    let ctx = egui::Context::default();
    crate::ui_theme::apply(&ctx);
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 600.0));
    let mut slot = None;
    run_frame(&ctx, screen, Vec::new(), &mut slot);
    run_frame(&ctx, screen, Vec::new(), &mut slot);
    let rect = slot.expect("菜单按钮应有矩形");
    let pos = rect.center();
    let button = |pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    run_frame(
        &ctx,
        screen,
        vec![egui::Event::PointerMoved(pos), button(true)],
        &mut slot,
    );
    let open_frame = run_frame(&ctx, screen, vec![button(false)], &mut slot);
    assert!(egui::Popup::is_any_open(&ctx), "点击后菜单应处于弹出状态");
    let idle_frame = run_frame(&ctx, screen, Vec::new(), &mut slot);
    assert!(egui::Popup::is_any_open(&ctx), "空闲帧不应把菜单弹层收掉");
    // 弹层真的进入了绘制队列：命中点击帧与空闲帧都必须有图元
    assert!(open_frame > 0 && idle_frame > 0, "菜单弹层没有产生绘制指令");
}

#[test]
fn appearance_tab_index_round_trips_and_defaults_to_nodes() {
    let ctx = egui::Context::default();
    assert_eq!(read_tab(&ctx), 0, "默认应停在「节点」页");
    write_tab(&ctx, 2);
    assert_eq!(read_tab(&ctx), 2, "写回的页签应能读出来");
    write_tab(&ctx, 1);
    assert_eq!(read_tab(&ctx), 1);
}

#[test]
fn style_panel_shows_selection_block_without_touching_document_draft() {
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 860.0));
    let draft = om_core::DocumentStyle::modern();
    let snapshot = draft.clone();
    let style = om_core::TopicStyle::default();
    let icons: Vec<String> = Vec::new();
    let selection = NodeStyleState {
        selection_count: 1,
        title: Some("目标"),
        shape: NodeShape::RoundedRect,
        style: &style,
        icons: &icons,
        has_image: false,
        attachment_count: 0,
    };
    // 打开后不做任何点击：窗口仍开着、草稿不被动过
    let mut input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input.time = Some(1.0);
    let mut slot: Option<AppearanceOutcome> = None;
    let mut full = ctx.run_ui(input, |ui| {
        let frame_ctx = ui.ctx().clone();
        slot = Some(panel_appearance(
            ui, &frame_ctx, true, &draft, &snapshot, &selection,
        ));
    });
    full.textures_delta.clear();
    let outcome = slot.expect("一帧内应产出一份面板结果");
    assert!(outcome.open, "没有点取消/完成，面板应保持打开");
    assert_eq!(
        outcome.draft.node.fill, draft.node.fill,
        "未操作时草稿不应变化"
    );
    assert!(
        !outcome
            .actions
            .iter()
            .any(|action| matches!(action, MenuAction::PreviewDocumentStyle(_))),
        "未操作时不应预览文档样式"
    );
}

/// 最窄面板（320 宽）下的三个页签都要能完整摆一帧：不 panic、不提前关闭。
/// 这一帧只做布局，用来守住分段控件、折叠主题区与底部按钮的溢出问题。
#[test]
fn style_panel_renders_at_minimum_width_on_all_tabs() {
    for tab in 0..3usize {
        let ctx = egui::Context::default();
        write_tab(&ctx, tab);
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(320.0, 720.0));
        let draft = om_core::DocumentStyle::modern();
        let snapshot = draft.clone();
        let style = om_core::TopicStyle::default();
        let icons: Vec<String> = Vec::new();
        let selection = NodeStyleState {
            selection_count: 1,
            title: Some("目标"),
            shape: NodeShape::RoundedRect,
            style: &style,
            icons: &icons,
            has_image: false,
            attachment_count: 0,
        };
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        input.time = Some(1.0);
        let mut slot: Option<AppearanceOutcome> = None;
        let mut full = ctx.run_ui(input, |ui| {
            ui.set_width(300.0);
            let frame_ctx = ui.ctx().clone();
            slot = Some(panel_appearance(
                ui, &frame_ctx, true, &draft, &snapshot, &selection,
            ));
        });
        full.textures_delta.clear();
        let outcome = slot.expect("一帧内应产出一份面板结果");
        assert!(outcome.open, "最窄宽度下第 {tab} 页应保持打开");
        assert_eq!(read_tab(&ctx), tab, "页签状态不应被渲染打乱");
    }
}

/// 深色外壳整窗帧：按真实结构摆一帧顶栏（菜单栏 + 工具条），
/// 断言深色令牌真的落到了绘制队列，而不是只活在色板常量里。
#[test]
fn dark_shell_paints_dark_top_bar_in_a_real_frame() {
    fn collect_fills(shape: &egui::Shape, out: &mut Vec<egui::Color32>) {
        match shape {
            egui::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_fills(shape, out);
                }
            }
            egui::Shape::Rect(rect) => out.push(rect.fill),
            _ => {}
        }
    }
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::ui_theme::set_dark(self.0);
        }
    }

    let _lock = crate::ui_theme::theme_test_lock();
    let _restore = Restore(crate::ui_theme::dark());
    crate::ui_theme::set_dark(true);
    let ctx = egui::Context::default();
    crate::ui_theme::apply(&ctx);
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 700.0));
    let mut fills = Vec::new();
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let mut full = ctx.run_ui(input, |ui| {
            let menu_frame = egui::Frame::new()
                .fill(crate::ui_theme::chrome_bg())
                .stroke(egui::Stroke::new(1.0, crate::ui_theme::border()))
                .inner_margin(egui::Margin::symmetric(12, 4));
            egui::Panel::top("menubar")
                .exact_size(MENU_HEIGHT)
                .frame(menu_frame)
                .show(ui, |ui| {
                    let _ = crate::chrome::menu_bar(
                        ui,
                        crate::chrome::MenuToggles {
                            calendar_open: false,
                            outline: true,
                            minimap: true,
                            view_panel: false,
                            table_view: false,
                            gantt_view: false,
                            zen: false,
                            language: crate::i18n::Language::Zh,
                            theme: 0,
                        },
                        om_core::LayoutKind::Right,
                        None,
                        &[],
                        false,
                        0,
                        crate::ExportScope::Whole,
                    );
                    crate::chrome::hairline_bottom(ui);
                });
            let toolbar_frame = egui::Frame::new()
                .fill(crate::ui_theme::bar_bg())
                .inner_margin(egui::Margin::symmetric(12, 0));
            egui::Panel::top("toolbar")
                .exact_size(TOOLBAR_HEIGHT)
                .frame(toolbar_frame)
                .show(ui, |ui| {
                    crate::chrome::hairline_bottom(ui);
                });
        });
        full.textures_delta.clear();
        fills.clear();
        for clipped in &full.shapes {
            collect_fills(&clipped.shape, &mut fills);
        }
    }
    assert!(
        fills.contains(&crate::ui_theme::DARK.chrome_bg),
        "菜单栏底色没走深色令牌，帧里的填充色只有 {fills:?}"
    );
    assert!(
        fills.contains(&crate::ui_theme::DARK.bar_bg),
        "工具条底色没走深色令牌"
    );
    assert!(
        !fills.contains(&crate::ui_theme::LIGHT.chrome_bg)
            && !fills.contains(&crate::ui_theme::LIGHT.bar_bg),
        "深色外壳里混进了浅色面板底"
    );
}

#[test]
fn auto_presentation_interval_cycles_15_30_off() {
    let mut step = next_auto_interval(None);
    assert_eq!(step, Some(15.0));
    step = next_auto_interval(step);
    assert_eq!(step, Some(30.0));
    assert_eq!(next_auto_interval(step), None);
    // 手动翻页不改变档位
    assert_eq!(next_auto_interval(None), Some(15.0));
}

#[test]
fn focus_bounds_pads_node_with_minimum_margins() {
    let rect = Rect {
        x: 10.0,
        y: 20.0,
        width: 200.0,
        height: 60.0,
    };
    let bounds = presentation_focus_bounds(rect);
    // 横 35%（70）不足 120 → 取 120；纵 55%（33）不足 90 → 取 90
    assert!((bounds.x - (10.0 - 120.0)).abs() < 0.01);
    assert!((bounds.y - (20.0 - 90.0)).abs() < 0.01);
    assert!((bounds.width - (200.0 + 240.0)).abs() < 0.01);
    assert!((bounds.height - (60.0 + 180.0)).abs() < 0.01);
    // 大节点按比例扩，不会被压扁
    let big = Rect {
        x: 0.0,
        y: 0.0,
        width: 600.0,
        height: 400.0,
    };
    let padded = presentation_focus_bounds(big);
    assert!((padded.width - 600.0 * 1.7).abs() < 0.01);
    assert!((padded.height - 400.0 * 2.1).abs() < 0.01);
}

#[test]
fn presentation_flags_text_reflects_toggles() {
    assert_eq!(presentation_flags_text(None, false, true), "");
    assert_eq!(presentation_flags_text(Some(15.0), false, true), "自动 15s");
    assert_eq!(
        presentation_flags_text(Some(30.0), true, false),
        "自动 30s · 镜头聚焦 · 备注已收起"
    );
}
