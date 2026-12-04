//! 菜单行命中区自证：整行是一块可点区域，鼠标不必压在文字上。
//! 右键菜单与侧栏菜单都复用 `menu_row_width`，这里守住它的行为。

use super::*;

/// 在离屏 egui 里画一行菜单项；返回（行矩形，本次是否被点中）。
fn frame(ctx: &egui::Context, events: Vec<egui::Event>, rect: &mut Option<egui::Rect>) -> bool {
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(600.0, 400.0));
    let mut input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input.events = events;
    let mut clicked = false;
    let mut full = ctx.run_ui(input, |ui| {
        let start = ui.cursor().min;
        clicked = menu_row_width(ui, 220.0, "重命名", Some("F2"), None, true);
        let end = ui.min_rect().max;
        *rect = Some(egui::Rect::from_min_max(start, end));
    });
    full.textures_delta.clear();
    clicked
}

#[test]
fn row_click_lands_anywhere_across_the_row() {
    let ctx = egui::Context::default();
    let mut slot = None;
    // 前两帧只做布局与命中登记，egui 用上一帧的控件矩形判断点击
    frame(&ctx, Vec::new(), &mut slot);
    frame(&ctx, Vec::new(), &mut slot);
    let rect = slot.expect("菜单行应有矩形");
    assert!((rect.width() - 220.0).abs() < 1.0, "行宽应铺满整行");
    // 点在行尾空白处：文字只占左侧一小段，这里必须仍然算点中
    let pos = egui::pos2(rect.right() - 8.0, rect.center().y);
    let button = |pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    assert!(
        !frame(
            &ctx,
            vec![egui::Event::PointerMoved(pos), button(true)],
            &mut slot
        ),
        "按下未释放时不应触发"
    );
    assert!(
        frame(&ctx, vec![button(false)], &mut slot),
        "行尾空白的点击必须命中这一行"
    );
}

#[test]
fn submenu_row_reports_full_row_hit_area() {
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(600.0, 400.0));
    let mut slot = None;
    let mut full = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| {
            let start = ui.cursor().min;
            let response = submenu_row(ui, 220.0, "形状");
            slot = Some(
                response
                    .rect
                    .union(egui::Rect::from_min_max(start, ui.min_rect().max)),
            );
        },
    );
    full.textures_delta.clear();
    let rect = slot.expect("子菜单行应有矩形");
    assert!((rect.width() - 220.0).abs() < 1.0, "子菜单行也应铺满整行");
}

/// 顶栏菜单按钮自证：悬停必须画出与下拉同源的菜单底色，点击必须真正弹层。
/// 顶栏菜单按钮自证：点击必须真正弹层，且展开状态下按钮本身要铺出与下拉同源的菜单底色。
/// 之前顶栏用的是 `ui.menu_button`，底色由 egui 内建按钮画，和下拉行是两套质感。
#[test]
fn menu_bar_button_paints_menu_hover_and_opens_popup() {
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(1.0);
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 600.0));
    let run = |events: Vec<egui::Event>| {
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        input.events = events;
        let mut full = ctx.run_ui(input, |ui| {
            egui::Panel::top("menubar").exact_size(40.0).show(ui, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    menu_bar_menu(ui, "文件", |ui| {
                        let _ = ui.button("新建");
                    });
                });
            });
        });
        full.textures_delta.clear();
        full
    };
    // 前两帧只做布局登记，第三帧把指针放到菜单栏上并按下、第四帧释放
    run(Vec::new());
    run(Vec::new());
    let pos = egui::pos2(40.0, 18.0);
    let button = |pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    run(vec![egui::Event::PointerMoved(pos), button(true)]);
    run(vec![button(false)]);
    assert!(egui::Popup::is_any_open(&ctx), "点击顶栏按钮应弹出菜单");
    let opened = run(Vec::new());
    let expected = crate::ui_theme::menu_hover_bg();
    let painted = opened.shapes.iter().any(|clipped| {
        matches!(&clipped.shape, egui::epaint::Shape::Rect(rect)
            if rect.fill == expected && rect.corner_radius.nw > 0)
    });
    assert!(painted, "展开状态下按钮必须铺一层菜单悬停底色");
}
