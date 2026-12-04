//! 「节点」页自证：窄宽不下溢、无选区不误触、点中色块回抛对应动作。

use super::*;

/// 样式面板里「节点」页的可用宽度。
const TAB_WIDTH: f32 = 400.0;

fn frame(
    ctx: &egui::Context,
    events: Vec<egui::Event>,
    selected: bool,
) -> (Vec<MenuAction>, egui::Rect) {
    let screen =
        egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(TAB_WIDTH + 32.0, 1200.0));
    let mut input = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    input.events = events;
    let style = om_core::TopicStyle::default();
    let icons: Vec<String> = Vec::new();
    let mut actions = Vec::new();
    let mut rect = None;
    let mut panel = ctx.run_ui(input, |ui| {
        ui.set_width(TAB_WIDTH);
        let start = ui.cursor().min;
        actions = node_tab(
            ui,
            &NodeStyleState {
                selection_count: usize::from(selected),
                title: selected.then_some("目标"),
                shape: NodeShape::RoundedRect,
                style: &style,
                icons: &icons,
                has_image: false,
                attachment_count: 0,
            },
        );
        rect = Some(egui::Rect::from_min_max(start, ui.min_rect().max));
    });
    panel.textures_delta.clear();
    (actions, rect.expect("「节点」页应有内容矩形"))
}

#[test]
fn tab_fits_panel_width() {
    // 三列宽的控制在 400 里排得下，不会横向溢出
    let ctx = egui::Context::default();
    let (_, rect) = frame(&ctx, Vec::new(), true);
    assert!(
        rect.width() <= TAB_WIDTH + 1.0,
        "节点页内容宽度 {} 超出面板宽度",
        rect.width()
    );
    assert!(rect.height() > 400.0, "七节内容应撑起纵向高度");
}

#[test]
fn empty_selection_yields_no_actions() {
    let ctx = egui::Context::default();
    let (actions, _) = frame(&ctx, Vec::new(), false);
    assert!(actions.is_empty(), "无选区时节点页不该自己抛动作");
}

#[test]
fn color_chip_emits_fill_action() {
    let ctx = egui::Context::default();
    // 面板行高不定，扫一遍各行找填充色块：命中任意一块即可
    let (_, rect) = frame(&ctx, Vec::new(), true);
    let mut found = 0;
    let mut y = rect.top() + 24.0;
    while y < rect.bottom() - 24.0 {
        let pos = egui::pos2(rect.left() + 60.0, y);
        // 每次换行都要重新定位（egui 需要一帧 PointerMoved 才知道悬停在哪）
        frame(&ctx, vec![egui::Event::PointerMoved(pos)], true);
        let button = |pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        frame(&ctx, vec![button(true)], true);
        let (actions, _) = frame(&ctx, vec![button(false)], true);
        if actions
            .iter()
            .any(|action| matches!(action, MenuAction::SetFill(_)))
        {
            found += 1;
        }
        y += 18.0;
    }
    assert!(found > 0, "节点页里应存在可点出 SetFill 的填充色块");
}
