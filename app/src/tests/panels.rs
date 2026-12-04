//! 数据视图（树形表格 / 甘特）只画可视区：用 2200 行文档做一次离屏排布，数形状个数。

use super::*;
use crate::chrome::MenuAction;

fn big_rows() -> Vec<TreeRow> {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    for branch in 0..200 {
        let id = editor.insert_topic(root, format!("分支 {branch}")).unwrap();
        for leaf in 0..10 {
            editor
                .insert_topic(id, format!("叶 {branch}-{leaf}"))
                .unwrap();
        }
    }
    let app = MindMapApp::from_document(editor.document().clone());
    app.tree_rows()
}

fn run_panel(mut panel: impl FnMut(&egui::Context, &mut Vec<MenuAction>)) -> usize {
    let ctx = egui::Context::default();
    let mut actions = Vec::new();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1100.0, 780.0),
        )),
        ..Default::default()
    };
    // 连跑三帧：滚动区第一帧还没有高度信息，后续帧才是真实渲染量
    let mut counts = Vec::new();
    for _ in 0..3 {
        let mut output = ctx.run_pass(input.clone(), |ctx| panel(ctx, &mut actions));
        output.textures_delta.clear();
        counts.push(output.shapes.len());
    }

    counts[2]
}

#[test]
fn tree_table_paints_only_visible_rows() {
    let rows = big_rows();
    assert_eq!(rows.len(), 2201);
    let shapes = run_panel(|ctx, actions| {
        crate::window::data_panels::panel_tree_table(ctx, &rows, rows[0].id, actions);
    });
    // 未虚拟化时每行都要建按钮、进度条与文字，形状数会到几千；可视区只有十几行
    assert!(
        shapes < 400,
        "树形表格画了 {shapes} 个形状，说明没有按可视区裁剪"
    );
}

#[test]
fn gantt_paints_only_visible_rows() {
    let rows = big_rows();
    let shapes = run_panel(|ctx, actions| {
        let flattened = rows
            .iter()
            .map(|row| crate::TreeRow {
                start: Some("2026-12-01".to_owned()),
                due: Some("2026-12-05".to_owned()),
                ..row.clone()
            })
            .collect::<Vec<_>>();
        crate::window::data_panels::panel_gantt(ctx, &flattened, flattened[0].id, actions);
    });
    assert!(
        shapes < 400,
        "甘特视图画了 {shapes} 个形状，说明没有按可视区裁剪"
    );
}
