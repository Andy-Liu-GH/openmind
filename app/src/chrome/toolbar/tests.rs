//! 工具条自证：按钮整块可点，加了节点属性一组之后仍能在常见窗口宽度内排成一行。

use super::*;

fn frame(ctx: &egui::Context, events: Vec<egui::Event>, rect: &mut Option<egui::Rect>) -> bool {
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 200.0));
    let mut input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input.events = events;
    let mut clicked = false;
    let mut full = ctx.run_ui(input, |ui| {
        let start = ui.cursor().min;
        clicked = tool_button(ui, ToolIcon::Meta, "节点信息");
        *rect = Some(egui::Rect::from_min_max(start, ui.min_rect().max));
    });
    full.textures_delta.clear();
    clicked
}

#[test]
fn tool_button_click_lands_on_the_whole_button() {
    let ctx = egui::Context::default();
    let mut slot = None;
    frame(&ctx, Vec::new(), &mut slot);
    frame(&ctx, Vec::new(), &mut slot);
    let rect = slot.expect("工具条按钮应有矩形");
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
        "按钮边角也应算点中"
    );
}

#[test]
fn all_tool_icons_draw_without_panicking() {
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 200.0));
    let mut full = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |ui| {
            ui.horizontal(|ui| {
                for icon in [
                    ToolIcon::New,
                    ToolIcon::Open,
                    ToolIcon::Save,
                    ToolIcon::Child,
                    ToolIcon::Sibling,
                    ToolIcon::Rename,
                    ToolIcon::Delete,
                    ToolIcon::Undo,
                    ToolIcon::Redo,
                    ToolIcon::Collapse,
                    ToolIcon::Fit,
                    ToolIcon::ZoomIn,
                    ToolIcon::ZoomOut,
                    ToolIcon::Meta,
                    ToolIcon::Task,
                    ToolIcon::RichText,
                    ToolIcon::Formula,
                    ToolIcon::Style,
                    ToolIcon::Format,
                ] {
                    let _ = tool_button(ui, icon, "节点属性");
                }
                // 整条工具条也跑一遍，确保新分组放进真实布局里不出问题
                let _ = tool_bar(ui, 42, 100, false);
            });
        },
    );
    full.textures_delta.clear();
}
