//! 样式控件自证：形状按钮整块可点。

use super::*;

fn frame(ctx: &egui::Context, events: Vec<egui::Event>, rect: &mut Option<egui::Rect>) -> bool {
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 200.0));
    let mut input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input.events = events;
    let mut clicked = false;
    let mut full = ctx.run_ui(input, |ui| {
        let start = ui.cursor().min;
        clicked = shape_button(ui, NodeShape::Ellipse, false);
        *rect = Some(egui::Rect::from_min_max(start, ui.min_rect().max));
    });
    full.textures_delta.clear();
    clicked
}

#[test]
fn shape_button_click_lands_anywhere_inside() {
    let ctx = egui::Context::default();
    let mut slot = None;
    frame(&ctx, Vec::new(), &mut slot);
    frame(&ctx, Vec::new(), &mut slot);
    let rect = slot.expect("形状按钮应有矩形");
    // 点在按钮右下角，离缩略图本体还有几像素，仍应算点中整块按钮
    let pos = egui::pos2(rect.right() - 3.0, rect.bottom() - 3.0);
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
        "形状按钮整块都应可点"
    );
}
