//! 标签条自证：新建标签是加号按钮，整块可点。

use super::*;

fn frame(ctx: &egui::Context, events: Vec<egui::Event>, rect: &mut Option<egui::Rect>) -> bool {
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 100.0));
    let mut input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input.events = events;
    let mut clicked = false;
    let mut full = ctx.run_ui(input, |ui| {
        let start = ui.cursor().min;
        clicked = plus_button(ui, "新建标签");
        *rect = Some(egui::Rect::from_min_max(start, ui.min_rect().max));
    });
    full.textures_delta.clear();
    clicked
}

#[test]
fn plus_button_is_square_and_clickable_at_its_edge() {
    let ctx = egui::Context::default();
    let mut slot = None;
    frame(&ctx, Vec::new(), &mut slot);
    frame(&ctx, Vec::new(), &mut slot);
    let rect = slot.expect("加号按钮应有矩形");
    let size = TAB_HEIGHT - 8.0;
    assert!(
        (rect.width() - size).abs() < 0.5 && (rect.height() - size).abs() < 0.5,
        "加号按钮应是 {size} 见方，实测 {}x{}",
        rect.width(),
        rect.height()
    );
    let pos = egui::pos2(rect.right() - 2.0, rect.bottom() - 2.0);
    let button = |pressed: bool| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    assert!(!frame(
        &ctx,
        vec![egui::Event::PointerMoved(pos), button(true)],
        &mut slot
    ));
    assert!(
        frame(&ctx, vec![button(false)], &mut slot),
        "点加号按钮边角也应新建标签"
    );
}
