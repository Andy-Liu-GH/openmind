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
fn text_color() -> Color32 {
    crate::ui_theme::text()
}
fn muted_color() -> Color32 {
    crate::ui_theme::muted()
}
fn accent_color() -> Color32 {
    crate::ui_theme::accent()
}
fn accent_soft_color() -> Color32 {
    crate::ui_theme::accent_soft()
}
/// 选中行、悬停行、折线箭头、缩进引导线全部走主题令牌，切深色外壳时自动跟随。
fn selected_fill() -> Color32 {
    crate::ui_theme::accent_faint()
}
fn hover_fill() -> Color32 {
    crate::ui_theme::hover_bg()
}
fn arrow_color() -> Color32 {
    crate::ui_theme::muted()
}
fn guide_color() -> Color32 {
    crate::ui_theme::border()
}

#[derive(Default)]
pub struct OutlineState {
    /// 上一次画布选中的节点；变化时把对应行滚进视野
    pub last_selected: Option<TopicId>,
    /// 正在行内重命名的节点
    pub editing: Option<TopicId>,
    /// 行内重命名输入缓冲
    pub edit_buffer: String,
}

/// 列表里的一次用户操作，由窗口层落实。
pub enum OutlineAction {
    Select(TopicId),
    Toggle(TopicId),
    Rename(TopicId, String),
    AddChild(TopicId),
    AddSibling(TopicId),
    Delete(TopicId),
    Indent(TopicId),
    Outdent(TopicId),
    Move {
        id: TopicId,
        target: TopicId,
        position: crate::DropPosition,
    },
}

struct Row {
    id: TopicId,
    depth: usize,
    title: String,
    has_children: bool,
    collapsed: bool,
    /// 自由主题（不参与树布局）：行首用方形标记，与树内节点区分
    floating: bool,
}

/// 按展开状态摊平文档；折叠节点不展开其后代。
///
/// 树之外还有一层：自由主题（无父节点、不参与树布局）。它们不挂在 root 下，
/// 只沿 children 走就会整片漏掉——所以树走完再按画布位置（上→下、左→右）补一遍。
fn flatten(document: &Document) -> Vec<Row> {
    let mut rows = Vec::with_capacity(document.topic_count());
    walk(document, document.root(), 0, false, &mut rows);
    let mut floating: Vec<&om_core::Topic> = document.floating_roots().collect();
    floating.sort_by(|a, b| {
        let (a, b) = (
            a.position.unwrap_or_default(),
            b.position.unwrap_or_default(),
        );
        a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0]))
    });
    for topic in floating {
        // 自由主题与根同级显示（缩进仍为 0），行首换成方形标记，一眼能和树区分
        walk(document, topic.id, 0, true, &mut rows);
    }
    rows
}

/// 深度优先摊平一个节点及其后代；`floating` 只对自由主题的自身成立。
fn walk(document: &Document, id: TopicId, depth: usize, floating: bool, rows: &mut Vec<Row>) {
    let mut stack = vec![(id, depth, floating)];
    while let Some((id, depth, is_floating)) = stack.pop() {
        let Some(topic) = document.topic(id) else {
            continue;
        };
        rows.push(Row {
            id,
            depth,
            title: topic.title.clone(),
            has_children: !topic.children.is_empty(),
            collapsed: topic.collapsed,
            floating: is_floating,
        });
        if topic.collapsed {
            continue;
        }
        // 逆序压栈，保证长子节点先被访问
        for child in topic.children.iter().rev() {
            stack.push((*child, depth + 1, false));
        }
    }
}
/// 大纲侧栏右上角的节点计数。
fn outline_count(topics: usize) -> String {
    if crate::i18n::language() == crate::i18n::Language::En {
        format!("{topics} topics")
    } else {
        format!("{topics} 节点")
    }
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
            RichText::new(crate::i18n::t("大纲"))
                .strong()
                .size(14.0)
                .color(crate::ui_theme::text()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(12.0);
            ui.label(
                RichText::new(outline_count(document.topic_count()))
                    .size(11.5)
                    .color(muted_color()),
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
            let (rect, response) = ui.allocate_exact_size(
                vec2(ui.available_width(), ROW_HEIGHT),
                Sense::click_and_drag(),
            );
            let is_selected = selected_set.contains(&row.id);
            let is_editing = state.editing == Some(row.id);
            if is_selected {
                ui.painter()
                    .rect_filled(rect.shrink2(vec2(4.0, 1.0)), 6.0, selected_fill());
                ui.painter().vline(
                    rect.left() + 4.5,
                    rect.y_range().shrink(3.0),
                    egui::Stroke::new(2.5, accent_color()),
                );
            } else if response.hovered() {
                ui.painter()
                    .rect_filled(rect.shrink2(vec2(4.0, 1.0)), 6.0, hover_fill());
            }

            let arrow_left = rect.left() + 10.0 + row.depth as f32 * INDENT;
            // 层级引导线：每个缩进层级一条浅竖线，深树也能一眼看出归属
            for level in 0..row.depth {
                let x = rect.left() + 17.0 + level as f32 * INDENT;
                ui.painter()
                    .vline(x, rect.y_range(), egui::Stroke::new(1.0, guide_color()));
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
                    arrow_color(),
                    egui::Stroke::NONE,
                ));
            } else if row.floating {
                // 自由主题：空心方框标记，和树内节点的圆点明显不同
                let center = pos2(arrow_left + 7.0, rect.center().y);
                let square = Rect::from_center_size(center, vec2(6.5, 6.5));
                ui.painter().rect_stroke(
                    square,
                    1.5,
                    egui::Stroke::new(1.2, accent_soft_color()),
                    egui::StrokeKind::Inside,
                );
            } else {
                ui.painter().circle_filled(
                    pos2(arrow_left + 7.0, rect.center().y),
                    2.2,
                    crate::ui_theme::muted(),
                );
            }

            if is_editing {
                let edit_rect = Rect::from_min_max(
                    pos2(arrow_left + 4.0, rect.top() + 2.0),
                    pos2(rect.right() - 4.0, rect.bottom() - 2.0),
                );
                let edit = ui.put(
                    edit_rect,
                    egui::TextEdit::singleline(&mut state.edit_buffer)
                        .font(FontId::proportional(12.5))
                        .desired_width(edit_rect.width()),
                );
                if edit.lost_focus() {
                    if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                        state.editing = None;
                    } else {
                        let title = state.edit_buffer.clone();
                        actions.push(OutlineAction::Rename(row.id, title));
                        state.editing = None;
                    }
                    state.edit_buffer.clear();
                }
                continue;
            }

            let (title, color) = if row.title.trim().is_empty() {
                (crate::i18n::t("（空标题）").to_owned(), muted_color())
            } else {
                (row.title.clone(), text_color())
            };
            ui.painter().text(
                pos2(arrow_left + 18.0, rect.center().y),
                Align2::LEFT_CENTER,
                title,
                FontId::proportional(12.5),
                color,
            );

            // 拖拽源：行拖动开始时把节点 id 作为载荷
            response.dnd_set_drag_payload(row.id);

            // 拖拽悬停：按落点三分区绘制插入指示线
            if let Some(payload) = response.dnd_hover_payload::<TopicId>() {
                let id = *payload;
                if id != row.id {
                    let pointer = response.hover_pos().unwrap_or(rect.center());
                    let third = rect.height() / 3.0;
                    let position = if pointer.y < rect.top() + third {
                        crate::DropPosition::Before
                    } else if pointer.y > rect.bottom() - third {
                        crate::DropPosition::After
                    } else {
                        crate::DropPosition::Child
                    };
                    let y = match position {
                        crate::DropPosition::Before => rect.top(),
                        crate::DropPosition::After => rect.bottom(),
                        crate::DropPosition::Child => rect.center().y,
                    };
                    let (x0, x1) = if position == crate::DropPosition::Child {
                        (arrow_left + 18.0, arrow_left + 34.0)
                    } else {
                        (arrow_left + 18.0, rect.right() - 6.0)
                    };
                    ui.painter()
                        .hline(x0..=x1, y, egui::Stroke::new(2.0, accent_color()));
                }
            }

            // 拖拽释放：生成重排动作
            if let Some(payload) = response.dnd_release_payload::<TopicId>() {
                let id = *payload;
                if id != row.id {
                    let pointer = response.hover_pos().unwrap_or(rect.center());
                    let third = rect.height() / 3.0;
                    let position = if pointer.y < rect.top() + third {
                        crate::DropPosition::Before
                    } else if pointer.y > rect.bottom() - third {
                        crate::DropPosition::After
                    } else {
                        crate::DropPosition::Child
                    };
                    actions.push(OutlineAction::Move {
                        id,
                        target: row.id,
                        position,
                    });
                }
            }

            if response.double_clicked() {
                state.editing = Some(row.id);
                state.edit_buffer = row.title.clone();
                continue;
            }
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

            let root = document.root();
            response.context_menu(|ui| {
                let row_width = 208.0;
                if crate::chrome::menu_row_width(
                    ui,
                    row_width,
                    crate::i18n::t("新建子节点"),
                    None,
                    None,
                    true,
                ) {
                    actions.push(OutlineAction::AddChild(row.id));
                    ui.close();
                }
                if row.id != root
                    && crate::chrome::menu_row_width(
                        ui,
                        row_width,
                        crate::i18n::t("新建兄弟节点"),
                        None,
                        None,
                        true,
                    )
                {
                    actions.push(OutlineAction::AddSibling(row.id));
                    ui.close();
                }
                ui.separator();
                if row.id != root
                    && crate::chrome::menu_row_width(
                        ui,
                        row_width,
                        crate::i18n::t("缩进（Tab）"),
                        None,
                        None,
                        true,
                    )
                {
                    actions.push(OutlineAction::Indent(row.id));
                    ui.close();
                }
                if row.id != root
                    && crate::chrome::menu_row_width(
                        ui,
                        row_width,
                        crate::i18n::t("提升层级（Shift+Tab）"),
                        None,
                        None,
                        true,
                    )
                {
                    actions.push(OutlineAction::Outdent(row.id));
                    ui.close();
                }
                ui.separator();
                if row.id != root
                    && crate::chrome::menu_row_width(
                        ui,
                        row_width,
                        crate::i18n::t("删除节点"),
                        None,
                        None,
                        true,
                    )
                {
                    actions.push(OutlineAction::Delete(row.id));
                    ui.close();
                }
            });
        }
    });

    // 侧栏右缘一条细线，和画布分开
    let panel = ui.max_rect();
    ui.painter().vline(
        panel.right() - 0.5,
        panel.y_range(),
        egui::Stroke::new(1.0, crate::ui_theme::border()),
    );

    actions
}

#[cfg(test)]
mod tests;

impl MindMapApp {
    /// 切换当前选中节点的书签（批10）。
    pub fn toggle_bookmark_selected(&mut self) -> Result<bool, om_core::CoreError> {
        self.commit_edit()?;
        let id = self.selected;
        let added = self.documents.toggle_bookmark(id)?;
        self.dirty = true;
        Ok(added)
    }

    /// 取消某个书签。
    pub fn remove_bookmark(&mut self, id: TopicId) -> Result<(), om_core::CoreError> {
        self.commit_edit()?;
        if self.documents.is_bookmarked(id) {
            self.documents.toggle_bookmark(id)?;
            self.dirty = true;
        }
        Ok(())
    }

    /// 书签列表：跳过已不存在的节点，带层级用于面板缩进。
    pub fn bookmark_rows(&self) -> Vec<(TopicId, String, usize)> {
        let document = self.documents.document();
        document
            .bookmarks()
            .iter()
            .filter_map(|id| {
                document
                    .topic(*id)
                    .map(|topic| (*id, topic.title.clone(), document.depth(*id).unwrap_or(1)))
            })
            .collect()
    }
}
