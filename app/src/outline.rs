//! 大纲视图：左侧树形列表与画布双向联动。
//!
//! 只负责「把文档摊平成可见行 + 画出列表 + 收集动作」，
//! 选中、折叠、居中视口等副作用交回窗口层执行，避免这里再持有一份应用状态。

use crate::MindMapApp;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, ScrollArea, Sense, Ui};
use om_core::{Document, TopicId};
use std::collections::HashSet;

/// 侧栏宽度（逻辑像素），窗口层据此把画布内容居中到右侧剩余区域。
pub const SIDEBAR_WIDTH: f32 = 286.0;
const ROW_HEIGHT: f32 = 27.0;
const INDENT: f32 = 15.0;
const SELECTED_FILL: Color32 = Color32::from_rgb(227, 239, 231);
const HOVER_FILL: Color32 = Color32::from_rgb(240, 245, 238);
const TEXT_COLOR: Color32 = crate::ui_theme::TEXT;
const MUTED_COLOR: Color32 = crate::ui_theme::MUTED;
const ARROW_COLOR: Color32 = Color32::from_rgb(96, 116, 103);
const ACCENT_COLOR: Color32 = crate::ui_theme::ACCENT;
const GUIDE_COLOR: Color32 = Color32::from_rgb(228, 235, 226);

#[derive(Default)]
pub struct OutlineState {
    /// 上一次画布选中的节点；变化时把对应行滚进视野
    pub last_selected: Option<TopicId>,
}

/// 列表里的一次用户操作，由窗口层落实。
pub enum OutlineAction {
    Select(TopicId),
    Toggle(TopicId),
}

struct Row {
    id: TopicId,
    depth: usize,
    title: String,
    has_children: bool,
    collapsed: bool,
}

/// 按展开状态摊平文档；折叠节点不展开其后代。
fn flatten(document: &Document) -> Vec<Row> {
    let mut rows = Vec::with_capacity(document.topic_count());
    let mut stack = vec![(document.root(), 0usize)];
    while let Some((id, depth)) = stack.pop() {
        let Some(topic) = document.topic(id) else {
            continue;
        };
        rows.push(Row {
            id,
            depth,
            title: topic.title.clone(),
            has_children: !topic.children.is_empty(),
            collapsed: topic.collapsed,
        });
        if topic.collapsed {
            continue;
        }
        // 逆序压栈，保证长子节点先被访问
        for child in topic.children.iter().rev() {
            stack.push((*child, depth + 1));
        }
    }
    rows
}

pub fn show(ui: &mut Ui, app: &MindMapApp, state: &mut OutlineState) -> Vec<OutlineAction> {
    let document = app.document();
    let selected = app.selected();
    let selected_set: HashSet<TopicId> = app.selection().into_iter().collect();
    let selection_changed = state.last_selected != Some(selected);
    state.last_selected = Some(selected);

    let mut actions = Vec::new();

    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        ui.label(
            RichText::new("大纲")
                .strong()
                .size(14.0)
                .color(crate::ui_theme::TEXT),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new(format!("{} 节点", document.topic_count()))
                    .size(11.5)
                    .color(MUTED_COLOR),
            );
        });
    });
    ui.add_space(10.0);

    let rows = flatten(document);
    let mut scroll = ScrollArea::vertical().auto_shrink([false, false]);
    if selection_changed {
        // 选中变化时把该行放到视野中部；用户手动滚动的那一帧不会走这里
        let index = rows.iter().position(|row| row.id == selected).unwrap_or(0);
        let visible_rows = (ui.available_height() / ROW_HEIGHT).max(1.0);
        let offset = (index as f32 - visible_rows * 0.5).max(0.0) * ROW_HEIGHT;
        scroll = scroll.vertical_scroll_offset(offset);
    }

    scroll.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
        // 虚拟化按固定行高切分，行间距必须为 0，否则滚动位置会逐渐漂移
        ui.spacing_mut().item_spacing.y = 0.0;
        for row in &rows[range] {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
            let is_selected = selected_set.contains(&row.id);
            if is_selected {
                ui.painter()
                    .rect_filled(rect.shrink2(vec2(4.0, 1.0)), 6.0, SELECTED_FILL);
                ui.painter().vline(
                    rect.left() + 4.5,
                    rect.y_range().shrink(3.0),
                    egui::Stroke::new(2.5, ACCENT_COLOR),
                );
            } else if response.hovered() {
                ui.painter()
                    .rect_filled(rect.shrink2(vec2(4.0, 1.0)), 6.0, HOVER_FILL);
            }

            let arrow_left = rect.left() + 10.0 + row.depth as f32 * INDENT;
            // 层级引导线：每个缩进层级一条浅竖线，深树也能一眼看出归属
            for level in 0..row.depth {
                let x = rect.left() + 17.0 + level as f32 * INDENT;
                ui.painter()
                    .vline(x, rect.y_range(), egui::Stroke::new(1.0, GUIDE_COLOR));
            }
            if row.has_children {
                // 展开/折叠三角用绘制的图形（字体里缺 ▸▾ 时会变成方框）
                let (cx, cy) = (arrow_left + 7.0, rect.center().y);
                let points = if row.collapsed {
                    vec![
                        pos2(cx - 2.5, cy - 4.0),
                        pos2(cx + 4.0, cy),
                        pos2(cx - 2.5, cy + 4.0),
                    ]
                } else {
                    vec![
                        pos2(cx - 4.0, cy - 2.5),
                        pos2(cx + 4.0, cy - 2.5),
                        pos2(cx, cy + 3.5),
                    ]
                };
                ui.painter().add(egui::Shape::convex_polygon(
                    points,
                    ARROW_COLOR,
                    egui::Stroke::NONE,
                ));
            } else {
                ui.painter().circle_filled(
                    pos2(arrow_left + 7.0, rect.center().y),
                    2.2,
                    Color32::from_rgb(176, 190, 178),
                );
            }

            let (title, color) = if row.title.trim().is_empty() {
                ("（空标题）".to_owned(), MUTED_COLOR)
            } else {
                (row.title.clone(), TEXT_COLOR)
            };
            ui.painter().text(
                pos2(arrow_left + 18.0, rect.center().y),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(12.5),
                color,
            );

            if response.clicked() {
                let arrow_zone =
                    Rect::from_min_size(pos2(arrow_left, rect.top()), vec2(18.0, ROW_HEIGHT));
                let on_arrow = row.has_children
                    && response
                        .interact_pointer_pos()
                        .is_some_and(|position| arrow_zone.contains(position));
                if on_arrow {
                    actions.push(OutlineAction::Toggle(row.id));
                } else {
                    actions.push(OutlineAction::Select(row.id));
                }
            }
        }
    });

    // 侧栏右缘一条细线，和画布分开
    let panel = ui.max_rect();
    ui.painter().vline(
        panel.right() - 0.5,
        panel.y_range(),
        egui::Stroke::new(1.0, crate::ui_theme::BORDER),
    );

    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use om_core::DocumentEditor;

    #[test]
    fn collapsed_branch_hides_descendants() {
        let mut editor = DocumentEditor::from_document(Document::new("根"));
        let root = editor.document().root();
        let branch = editor.insert_topic(root, "分支").unwrap();
        editor.insert_topic(branch, "子项").unwrap();
        editor.insert_topic(root, "另一个").unwrap();

        let rows = flatten(editor.document());
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].depth, 0);
        assert_eq!(rows[1].id, branch);
        assert_eq!(rows[2].depth, 2);

        editor.set_collapsed(branch, true).unwrap();
        let rows = flatten(editor.document());
        assert_eq!(rows.len(), 3);
        assert!(rows[1].collapsed);
    }
}
