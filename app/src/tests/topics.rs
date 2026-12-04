//! 结构编辑用例：键盘录入、撤销、浮动节点、选择、父子移动与元素增删。

use super::*;
#[test]
fn background_font_snapshot_reproduces_layout() {
    let mut app = MindMapApp::new("中心主题");
    app.input_text("产品规划").unwrap();
    app.handle_key(Key::Enter).unwrap();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("一级分支").unwrap();

    let foreground = app.layout().unwrap();
    let document = app.document().clone();
    let snapshot = app.text().font_snapshot();
    let mut text = om_text::TextEngine::from_snapshot(snapshot);
    let background =
        om_layout::layout(&document, &mut text, app.layout_config(), app.layout_kind());

    assert_eq!(foreground.nodes.len(), background.nodes.len());
    for (id, node) in &foreground.nodes {
        let other = background.nodes.get(id).expect("后台排版覆盖同一批主题");
        assert!(
            (node.rect.width - other.rect.width).abs() < 0.5,
            "后台字体快照量出的宽度应与主线程一致: {id:?}"
        );
        assert!((node.rect.height - other.rect.height).abs() < 0.5);
    }
}

#[test]
fn keyboard_only_input_builds_three_levels() {
    let mut app = MindMapApp::new("中心主题");
    app.input_text("产品规划").unwrap();
    app.handle_key(Key::Enter).unwrap();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("一级分支").unwrap();
    app.handle_key(Key::Enter).unwrap();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("二级分支").unwrap();
    app.handle_key(Key::Enter).unwrap();

    assert_eq!(app.document().topic_count(), 3);
    assert_eq!(app.document().depth(app.selected()), Some(3));
    assert_eq!(
        app.document().topic(app.selected()).unwrap().title,
        "二级分支"
    );
    let layout = app.layout().unwrap();
    assert_eq!(layout.nodes.len(), 3);
    assert_eq!(layout.edges.len(), 2);
    assert_eq!(layout.kind, LayoutKind::Right);
}

#[test]
fn continuous_typing_is_one_undoable_title_edit() {
    let mut app = MindMapApp::new("原标题");
    app.input_text("完整的一次中文输入").unwrap();
    app.commit_edit().unwrap();
    assert_eq!(
        app.document().topic(app.selected()).unwrap().title,
        "完整的一次中文输入"
    );
    app.handle_key(Key::Undo).unwrap();
    assert_eq!(
        app.document().topic(app.selected()).unwrap().title,
        "原标题"
    );
    app.handle_key(Key::Redo).unwrap();
    assert_eq!(
        app.document().topic(app.selected()).unwrap().title,
        "完整的一次中文输入"
    );
}

#[test]
fn delete_then_undo_restores_edited_node() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("待恢复分支").unwrap();
    app.handle_key(Key::Enter).unwrap();
    let child = app.selected();
    app.handle_key(Key::Delete).unwrap();
    assert_eq!(app.document().topic_count(), 1);
    app.handle_key(Key::Undo).unwrap();
    assert_eq!(app.document().topic(child).unwrap().title, "待恢复分支");
    assert_eq!(app.document().topic_count(), 2);
}

#[test]
fn floating_topic_can_be_inserted_moved_and_removed() {
    let mut app = MindMapApp::new("根");
    let id = app.insert_floating([240.0, -80.0]).unwrap();
    assert_eq!(app.selected(), id);
    assert!(app.is_floating(id));
    assert!(app.is_dirty());
    assert_eq!(
        app.document().topic(id).unwrap().position,
        Some([240.0, -80.0])
    );

    app.move_floating(id, [400.0, 120.0]).unwrap();
    assert_eq!(
        app.document().topic(id).unwrap().position,
        Some([400.0, 120.0])
    );
    assert!(
        app.layout().unwrap().node(id).is_some(),
        "自由主题也要进布局"
    );

    app.handle_key(Key::Delete).unwrap();
    assert!(app.document().topic(id).is_none());
    app.handle_key(Key::Undo).unwrap();
    assert_eq!(
        app.document().topic(id).unwrap().position,
        Some([400.0, 120.0])
    );
}

#[test]
fn escape_cancels_uncommitted_edit() {
    let mut app = MindMapApp::new("原标题");
    app.input_text("不应提交").unwrap();
    app.handle_key(Key::Escape).unwrap();
    assert!(!app.is_editing());
    assert_eq!(
        app.document().topic(app.selected()).unwrap().title,
        "原标题"
    );
}

#[test]
fn beautify_selection_normalizes_titles() {
    let mut app = MindMapApp::new("  中心  主题  ABC  ");
    let changed = app.beautify_selection().unwrap();
    assert_eq!(changed, 1);
    assert_eq!(
        app.document().topic(app.selected()).unwrap().title,
        "中心主题 ABC"
    );
}

#[test]
fn arrow_keys_move_selection_between_siblings() {
    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    let a = app.documents.insert_topic(root, "A").unwrap();
    let b = app.documents.insert_topic(root, "B").unwrap();
    let c = app.documents.insert_topic(root, "C").unwrap();
    app.selected = b;
    app.handle_key(Key::ArrowUp).unwrap();
    assert_eq!(app.selected(), a);
    app.handle_key(Key::ArrowDown).unwrap();
    app.handle_key(Key::ArrowDown).unwrap();
    assert_eq!(app.selected(), c);
}

#[test]
fn tree_rows_follow_depth_and_collapsed_state() {
    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    let a = app.documents.insert_topic(root, "A").unwrap();
    let a1 = app.documents.insert_topic(a, "A1").unwrap();
    let b = app.documents.insert_topic(root, "B").unwrap();
    app.documents.insert_floating("浮", [40.0, 40.0]).unwrap();
    app.select(b).unwrap();
    app.set_priority_for_selection(2).unwrap();

    let rows = app.tree_rows();
    let shape = |rows: &[crate::TreeRow]| {
        rows.iter()
            .map(|row| (row.title.clone(), row.depth, row.floating))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shape(&rows),
        vec![
            ("根".to_owned(), 0, false),
            ("A".to_owned(), 1, false),
            ("A1".to_owned(), 2, false),
            ("B".to_owned(), 1, false),
            ("浮".to_owned(), 0, true),
        ]
    );
    let row_b = rows.iter().find(|row| row.id == b).unwrap();
    assert_eq!(row_b.priority, 2);
    assert_eq!(rows.iter().find(|row| row.id == a1).unwrap().depth, 2);
    let row_a = rows.iter().find(|row| row.id == a).unwrap();
    assert!(row_a.has_children);
    assert!(!row_a.collapsed);

    // 折叠 A 后它的子节点不再出现，但 A 自己仍在
    app.toggle_collapsed(a).unwrap();
    let rows = app.tree_rows();
    assert_eq!(
        shape(&rows),
        vec![
            ("根".to_owned(), 0, false),
            ("A".to_owned(), 1, false),
            ("B".to_owned(), 1, false),
            ("浮".to_owned(), 0, true),
        ]
    );
    assert!(rows.iter().find(|row| row.id == a).unwrap().collapsed);
}

#[test]
fn multi_selection_delete_is_a_single_undo_step() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("A").unwrap();
    app.commit_edit().unwrap();
    let a = app.selected();
    app.handle_key(Key::Enter).unwrap();
    app.input_text("B").unwrap();
    app.commit_edit().unwrap();
    let b = app.selected();

    app.toggle_select(a).unwrap();
    assert_eq!(app.selection().len(), 2);
    assert_eq!(app.delete_selection().unwrap(), 2);
    assert_eq!(app.document().topic_count(), 1);
    assert_eq!(app.selected(), app.document().root());

    app.handle_key(Key::Undo).unwrap();
    assert_eq!(app.document().topic_count(), 3);
    assert_eq!(app.document().topic(a).unwrap().title, "A");
    assert_eq!(app.document().topic(b).unwrap().title, "B");
}

#[test]
fn copy_and_paste_subtree_creates_independent_nodes() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("分支").unwrap();
    app.commit_edit().unwrap();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("叶子").unwrap();
    app.commit_edit().unwrap();
    let leaf = app.selected();
    let branch = app.document().topic(leaf).unwrap().parent.unwrap();

    app.select(branch).unwrap();
    assert_eq!(app.copy_selection().unwrap(), 1);
    app.select(app.document().root()).unwrap();
    assert_eq!(app.paste_clipboard().unwrap(), 1);

    let pasted = app.selected();
    assert_ne!(pasted, branch);
    assert_eq!(app.document().topic(pasted).unwrap().title, "分支");
    assert_eq!(app.document().topic(pasted).unwrap().children.len(), 1);
    let pasted_leaf = app.document().topic(pasted).unwrap().children[0];
    assert_ne!(pasted_leaf, leaf);
    assert_eq!(app.document().topic(pasted_leaf).unwrap().title, "叶子");
}

#[test]
fn move_reparents_selected_node() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("A").unwrap();
    app.commit_edit().unwrap();
    let a = app.selected();
    app.handle_key(Key::Enter).unwrap();
    app.input_text("B").unwrap();
    app.commit_edit().unwrap();
    let b = app.selected();

    app.move_selected_to(a, 0).unwrap();
    assert_eq!(app.document().topic(a).unwrap().children, vec![b]);
    assert_eq!(app.document().topic(b).unwrap().parent, Some(a));
    assert!(app.is_dirty());

    app.handle_key(Key::Undo).unwrap();
    assert_eq!(
        app.document()
            .topic(app.document().root())
            .unwrap()
            .children,
        vec![a, b]
    );
}

#[test]
fn outdent_moves_node_to_grandparent_level() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("A").unwrap();
    app.commit_edit().unwrap();
    let a = app.selected();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("叶子").unwrap();
    app.commit_edit().unwrap();
    let leaf = app.selected();

    assert_eq!(app.outdent_selection().unwrap(), 1);
    assert_eq!(
        app.document().topic(leaf).unwrap().parent,
        Some(app.document().root())
    );
    assert_eq!(
        app.document()
            .topic(app.document().root())
            .unwrap()
            .children,
        vec![a, leaf]
    );

    // 根节点的子节点已经在最高层，Shift+Tab 不再变化
    assert_eq!(app.outdent_selection().unwrap(), 0);
}

#[test]
fn collapse_toggle_applies_to_selection() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("A").unwrap();
    app.commit_edit().unwrap();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("叶子").unwrap();
    app.commit_edit().unwrap();
    let leaf = app.selected();
    let branch = app.document().topic(leaf).unwrap().parent.unwrap();

    app.select(branch).unwrap();
    assert_eq!(app.toggle_collapsed_selection().unwrap(), 1);
    assert!(app.document().topic(branch).unwrap().collapsed);
    assert_eq!(app.toggle_collapsed_selection().unwrap(), 1);
    assert!(!app.document().topic(branch).unwrap().collapsed);
}

#[test]
fn advanced_elements_are_created_labeled_and_removed() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("甲").unwrap();
    app.commit_edit().unwrap();
    let first = app.selected();
    app.handle_key(Key::Enter).unwrap();
    app.input_text("乙").unwrap();
    app.commit_edit().unwrap();
    let second = app.selected();

    app.select_many(&[first, second]);
    let relationship = app
        .add_relationship_for_selection()
        .unwrap()
        .expect("两个节点生成联系线");
    assert_eq!(app.document().relationships().len(), 1);
    assert_eq!(
        app.element_label(ElementTarget::Relationship(relationship)),
        Some("关联".to_owned())
    );
    app.set_element_label(ElementTarget::Relationship(relationship), "因果".to_owned())
        .unwrap();
    assert_eq!(
        app.document().relationship(relationship).unwrap().label,
        "因果"
    );
    assert!(app.is_dirty());

    let boundary = app
        .add_boundary_for_selection()
        .unwrap()
        .expect("选中节点生成外框");
    assert_eq!(app.document().boundaries().len(), 2);
    assert!(app.document().boundary(boundary).is_some());

    app.select_many(&[first, second]);
    let summary = app
        .add_summary_for_selection()
        .unwrap()
        .expect("兄弟节点生成概要");
    assert_eq!(
        app.document().summary(summary).unwrap().children,
        vec![first, second]
    );
    assert_eq!(app.elements().len(), 4);

    let layout = app.layout().unwrap();
    assert_eq!(layout.relationships.len(), 1);
    assert_eq!(layout.boundaries.len(), 2);
    assert_eq!(layout.summaries.len(), 1);

    // 删除元素后布局同步减少
    app.delete_element(ElementTarget::Summary(summary)).unwrap();
    assert!(app.layout().unwrap().summaries.is_empty());

    // 删除节点自动清理引用它的元素
    app.select(first).unwrap();
    app.delete_selection().unwrap();
    assert!(app.document().relationships().is_empty());
    assert!(app
        .document()
        .boundaries()
        .iter()
        .all(|boundary| boundary.topic != first));
    assert!(app.document().summaries().is_empty());
}

#[test]
fn moving_many_topics_is_one_undo_step() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("甲").unwrap();
    app.commit_edit().unwrap();
    app.handle_key(Key::Enter).unwrap();
    app.input_text("乙").unwrap();
    app.commit_edit().unwrap();
    app.handle_key(Key::Enter).unwrap();
    app.input_text("丙").unwrap();
    app.commit_edit().unwrap();

    let root = app.document().root();
    let children: Vec<TopicId> = app.document().topic(root).unwrap().children.clone();
    let (first, second, third) = (children[0], children[1], children[2]);
    let steps_before = app.documents().undo_len();

    // 甲乙一起挪到丙后面：两条 MoveTopic 应合并成一次撤销
    app.select_many(&[first, second]);
    app.move_selected_to(root, 3).unwrap();
    let steps_after = app.documents().undo_len();
    assert_eq!(steps_after, steps_before + 1, "批量移动只记一步");

    app.handle_key(Key::Undo).unwrap();
    let order = app.document().topic(root).unwrap().children.clone();
    assert_eq!(order, vec![first, second, third], "一次撤销全回来");
}

#[test]
fn tree_rows_cached_reuses_rows_until_document_changes() {
    use std::rc::Rc;

    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    for index in 0..5 {
        app.insert_child(root).unwrap();
        app.input_text(&format!("行{index}")).unwrap();
        app.commit_edit().unwrap();
    }

    let first = app.tree_rows_cached();
    let second = app.tree_rows_cached();
    assert!(Rc::ptr_eq(&first, &second), "文档没变必须复用同一份行");
    assert_eq!(first.len(), 6, "根 + 5 个分支");

    // 折叠改的是文档状态，行随之失效（空节点没有折叠意义，先给它挂一个子节点）
    let branch = first[1].id;
    app.insert_child(branch).unwrap();
    app.input_text("孙").unwrap();
    app.commit_edit().unwrap();
    let nested = app.tree_rows_cached();
    app.toggle_collapsed(branch).unwrap();
    assert_eq!(nested.len(), 7, "挂上孙节点后多一行");
    let third = app.tree_rows_cached();
    assert!(!Rc::ptr_eq(&nested, &third), "折叠后必须重建");

    // 改了标题也要重建，内容对得上
    app.select(branch).unwrap();
    app.set_title_with_runs(branch, "改名".to_owned(), Vec::new())
        .unwrap();
    let fourth = app.tree_rows_cached();
    assert!(!Rc::ptr_eq(&third, &fourth));
    assert_eq!(fourth[1].title, "改名");
}
