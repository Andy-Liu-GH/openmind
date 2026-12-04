//! `om-core` 的测试：文档结构与编辑、样式与元素、资产与校对。

use super::*;

#[test]
fn trunk_keeps_only_requested_depth() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let first = editor.insert_topic(root, "一级 A").unwrap();
    let second = editor.insert_topic(root, "一级 B").unwrap();
    editor.insert_topic(first, "二级 X").unwrap();

    // 只留根：一级、二级都丢掉
    let only_root = editor.document().trunk(0);
    assert_eq!(only_root.topic_count(), 1);
    assert!(only_root.topic(root).unwrap().children.is_empty());

    // 留两层：根 + 两个一级，二级截断
    let two_levels = editor.document().trunk(2);
    assert_eq!(two_levels.topic_count(), 3);
    let children = &two_levels.topic(root).unwrap().children;
    assert_eq!(children, &vec![first, second]);
    assert!(two_levels.topic(first).unwrap().children.is_empty());
    // 外部元素不进入骨架
    assert!(two_levels.relationships().is_empty());
}

#[test]
fn document_style_defaults_and_undo_round_trip() {
    let mut editor = DocumentEditor::new("根");
    // 新文档带默认外观
    assert_eq!(*editor.document().style(), DocumentStyle::modern());
    assert_eq!(
        editor.document().style().background.pattern,
        Some(BackgroundPattern::Dots)
    );

    editor
        .apply_style_preset(DocumentStyle::midnight())
        .unwrap();
    assert_eq!(*editor.document().style(), DocumentStyle::midnight());

    // 一次撤销退回上一版外观
    assert!(editor.undo().unwrap());
    assert_eq!(*editor.document().style(), DocumentStyle::modern());

    // 清空覆盖后所有字段回到「跟随主题」
    editor.reset_document_style().unwrap();
    assert!(editor.document().style().node.fill.is_none());
    assert!(editor.document().style().edge.color.is_none());
}

#[test]
fn document_style_is_serde_round_trip_safe() {
    let document = Document::new("根");
    let json = serde_json::to_string(&document).unwrap();
    assert!(json.contains("\"pattern\":\"dots\""));
    let restored: Document = serde_json::from_str(&json).unwrap();
    assert_eq!(*restored.style(), DocumentStyle::modern());

    // 老文件没有 style 字段：读进来应为全 None，渲染跟随主题
    let mut legacy: serde_json::Value = serde_json::from_str(&json).unwrap();
    legacy.as_object_mut().unwrap().remove("style");
    let parsed: Document = serde_json::from_str(&legacy.to_string()).unwrap();
    assert!(parsed.style().node.fill.is_none());
    assert!(parsed.style().background.pattern.is_none());
}

#[test]
fn insert_undo_redo_keeps_stable_ids() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "子节点").unwrap();
    assert_eq!(editor.document().topic(child).unwrap().title, "子节点");

    assert!(editor.undo().unwrap());
    assert!(editor.document().topic(child).is_none());
    assert!(editor.redo().unwrap());
    assert_eq!(editor.document().topic(child).unwrap().id, child);
    assert_eq!(editor.document().topic(root).unwrap().children, vec![child]);
}

#[test]
fn delete_and_undo_restores_whole_subtree_at_original_index() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let first = editor.insert_topic(root, "一").unwrap();
    let second = editor.insert_topic(root, "二").unwrap();
    let leaf = editor.insert_topic(first, "叶子").unwrap();
    editor.set_title(leaf, "已修改".into()).unwrap();

    editor.delete_topic(first).unwrap();
    assert_eq!(editor.document().topic_count(), 2);
    assert!(editor.undo().unwrap());
    assert_eq!(editor.document().topic_count(), 4);
    assert_eq!(editor.document().topic(leaf).unwrap().title, "已修改");
    assert_eq!(
        editor.document().topic(root).unwrap().children,
        vec![first, second]
    );
    assert_eq!(editor.document().topic(first).unwrap().children, vec![leaf]);
}

#[test]
fn title_edits_are_coalesced_by_the_caller_into_one_command() {
    let mut editor = DocumentEditor::new("原标题");
    let root = editor.document().root();
    editor.set_title(root, "一次完整输入".into()).unwrap();
    assert_eq!(editor.undo_len(), 1);
    editor.undo().unwrap();
    assert_eq!(editor.document().topic(root).unwrap().title, "原标题");
    editor.redo().unwrap();
    assert_eq!(editor.document().topic(root).unwrap().title, "一次完整输入");
}

#[test]
fn batch_delete_is_one_undo_step_and_skips_nested_selection() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "A").unwrap();
    let b = editor.insert_topic(root, "B").unwrap();
    let a_leaf = editor.insert_topic(a, "A 的子").unwrap();
    let undo_before = editor.undo_len();

    let removed = editor.delete_topics(&[a, a_leaf, b]).unwrap();
    assert_eq!(removed, 2, "祖先被选中时应跳过其后代");
    assert_eq!(editor.document().topic_count(), 1, "只剩根节点");
    assert_eq!(
        editor.undo_len(),
        undo_before + 1,
        "一次用户操作只占一个撤销帧"
    );

    assert!(editor.undo().unwrap());
    assert_eq!(editor.document().topic_count(), 4);
    assert_eq!(editor.document().topic(root).unwrap().children, vec![a, b]);
    assert_eq!(editor.document().topic(a).unwrap().children, vec![a_leaf]);
}

#[test]
fn floating_topic_is_an_independent_root_with_position() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let floating = editor.insert_floating("浮动", [320.0, 180.0]).unwrap();
    assert!(editor.document().is_floating(floating));
    assert_eq!(editor.document().topic(floating).unwrap().parent, None);
    assert_eq!(
        editor.document().topic(floating).unwrap().position,
        Some([320.0, 180.0])
    );
    assert_eq!(editor.document().floating_roots().count(), 1);
    assert_eq!(editor.document().depth(floating), Some(1));
    assert!(!editor
        .document()
        .topic(root)
        .unwrap()
        .children
        .contains(&floating));
}

#[test]
fn floating_move_and_delete_are_undoable() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let floating = editor.insert_floating("浮动", [0.0, 0.0]).unwrap();
    let child = editor.insert_topic(floating, "子").unwrap();
    assert_eq!(
        editor.set_position(root, [1.0, 1.0]),
        Err(CoreError::InvalidMove(root)),
        "树内节点不能改自由位置"
    );
    editor.set_position(floating, [90.0, 40.0]).unwrap();
    assert_eq!(
        editor.document().topic(floating).unwrap().position,
        Some([90.0, 40.0])
    );

    editor.delete_topic(floating).unwrap();
    assert!(editor.document().topic(floating).is_none());
    assert!(editor.document().topic(child).is_none());
    assert_eq!(editor.document().topic_count(), 1);

    // 一次撤销删回整棵浮动子树，位置也跟着回来
    assert!(editor.undo().unwrap());
    assert_eq!(
        editor.document().topic(floating).unwrap().position,
        Some([90.0, 40.0])
    );
    assert_eq!(
        editor.document().topic(floating).unwrap().children,
        vec![child]
    );
    // 再撤销位置变更
    assert!(editor.undo().unwrap());
    assert_eq!(
        editor.document().topic(floating).unwrap().position,
        Some([0.0, 0.0])
    );
}

#[test]
fn root_is_never_deleted_by_batch_delete() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    assert_eq!(editor.delete_topics(&[root]).unwrap(), 0);
    assert_eq!(editor.document().topic_count(), 1);
}

#[test]
fn root_cannot_be_deleted() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    assert_eq!(editor.delete_topic(root), Err(CoreError::CannotDeleteRoot));
}

#[test]
fn undo_restores_unknown_fields_collected_from_file() {
    let future = serde_json::json!({
        "root": 1,
        "next_id": 4,
        "topics": {
            "1": {
                "id": 1,
                "title": "根",
                "parent": null,
                "children": [2],
                "collapsed": false
            },
            "2": {
                "id": 2,
                "title": "带未来字段的分支",
                "parent": 1,
                "children": [3],
                "collapsed": false,
                "futureMarker": {"priority": 7}
            },
            "3": {
                "id": 3,
                "title": "叶子",
                "parent": 2,
                "children": [],
                "collapsed": false
            }
        }
    });
    let document: Document = serde_json::from_value(future).unwrap();
    let mut editor = DocumentEditor::from_document(document);
    editor.delete_topic(TopicId(2)).unwrap();
    assert!(editor.document().topic(TopicId(2)).is_none());

    assert!(editor.undo().unwrap());
    assert_eq!(
        editor
            .document()
            .topic_extra(TopicId(2))
            .unwrap()
            .get("futureMarker"),
        Some(&serde_json::json!({"priority": 7}))
    );
    assert_eq!(editor.document().topic_count(), 3);
}

#[test]
fn move_within_parent_reorders_and_undoes() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "A").unwrap();
    let b = editor.insert_topic(root, "B").unwrap();
    let c = editor.insert_topic(root, "C").unwrap();
    assert_eq!(
        editor.document().topic(root).unwrap().children,
        vec![a, b, c]
    );

    editor.move_topic(c, root, 0).unwrap();
    assert_eq!(
        editor.document().topic(root).unwrap().children,
        vec![c, a, b]
    );

    assert!(editor.undo().unwrap());
    assert_eq!(
        editor.document().topic(root).unwrap().children,
        vec![a, b, c]
    );
    assert!(editor.redo().unwrap());
    assert_eq!(
        editor.document().topic(root).unwrap().children,
        vec![c, a, b]
    );
}

#[test]
fn move_across_parents_updates_both_sides_and_undoes() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "A").unwrap();
    let b = editor.insert_topic(root, "B").unwrap();
    let leaf = editor.insert_topic(a, "叶子").unwrap();

    editor.move_topic(leaf, b, 0).unwrap();
    assert!(editor.document().topic(a).unwrap().children.is_empty());
    assert_eq!(editor.document().topic(b).unwrap().children, vec![leaf]);
    assert_eq!(editor.document().topic(leaf).unwrap().parent, Some(b));

    editor.undo().unwrap();
    assert_eq!(editor.document().topic(a).unwrap().children, vec![leaf]);
    assert!(editor.document().topic(b).unwrap().children.is_empty());
    assert_eq!(editor.document().topic(leaf).unwrap().parent, Some(a));
}

#[test]
fn cannot_move_topic_into_its_own_descendant() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "A").unwrap();
    let leaf = editor.insert_topic(a, "叶子").unwrap();
    assert_eq!(
        editor.move_topic(a, leaf, 0),
        Err(CoreError::InvalidMove(a))
    );
    assert_eq!(
        editor.move_topic(root, a, 0),
        Err(CoreError::InvalidMove(root))
    );
    assert_eq!(editor.document().topic_count(), 3);
}

#[test]
fn copied_subtree_gets_fresh_ids_and_keeps_text() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let branch = editor.insert_topic(root, "原分支").unwrap();
    let leaf = editor.insert_topic(branch, "叶子").unwrap();
    editor.set_title(leaf, "叶子正文".into()).unwrap();

    let snapshot = editor.snapshot_of(branch).unwrap();
    let copy = editor.insert_copy(root, 1, &snapshot).unwrap();
    assert_ne!(copy, branch);

    let copied = editor.document().topic(copy).unwrap();
    assert_eq!(copied.title, "原分支");
    assert_eq!(copied.children.len(), 1);
    let copied_leaf = copied.children[0];
    assert_ne!(copied_leaf, leaf);
    assert_eq!(
        editor.document().topic(copied_leaf).unwrap().title,
        "叶子正文"
    );
    assert_eq!(
        editor.document().topic(root).unwrap().children,
        vec![branch, copy]
    );
    assert_eq!(editor.document().topic_count(), 5);
}

#[test]
fn branch_layout_override_is_undoable_and_copied_with_subtree() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let branch = editor.insert_topic(root, "分支").unwrap();

    editor.set_layout(branch, Some(LayoutKind::Down)).unwrap();
    assert_eq!(
        editor.document().topic(branch).unwrap().layout,
        Some(LayoutKind::Down)
    );
    assert!(editor.undo().unwrap());
    assert_eq!(editor.document().topic(branch).unwrap().layout, None);
    assert!(editor.redo().unwrap());
    assert_eq!(
        editor.document().topic(branch).unwrap().layout,
        Some(LayoutKind::Down)
    );

    // 删除后再撤销，布局覆盖随快照一起回来
    editor.delete_topic(branch).unwrap();
    assert!(editor.undo().unwrap());
    assert_eq!(
        editor.document().topic(branch).unwrap().layout,
        Some(LayoutKind::Down)
    );

    // 复制粘贴保留分支布局
    let snapshot = editor.snapshot_of(branch).unwrap();
    let copy = editor.insert_copy(root, 0, &snapshot).unwrap();
    assert_eq!(
        editor.document().topic(copy).unwrap().layout,
        Some(LayoutKind::Down)
    );

    // 清除覆盖 = 重新继承
    editor.set_layout(copy, None).unwrap();
    assert_eq!(editor.document().topic(copy).unwrap().layout, None);
}

#[test]
fn layout_override_round_trips_through_json() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor
        .set_layout(root, Some(LayoutKind::TimelineHorizontal))
        .unwrap();
    let json = serde_json::to_string(editor.document()).unwrap();
    assert!(json.contains("\"layout\":\"timeline_horizontal\""));
    let back: Document = serde_json::from_str(&json).unwrap();
    assert_eq!(
        back.topic(root).unwrap().layout,
        Some(LayoutKind::TimelineHorizontal)
    );

    // 旧文件没有 layout 字段时按继承处理
    let legacy: Document = serde_json::from_value(serde_json::json!({
        "root": 1,
        "next_id": 2,
        "topics": {
            "1": {
                "id": 1,
                "title": "根",
                "parent": null,
                "children": [],
                "collapsed": false
            }
        }
    }))
    .unwrap();
    assert_eq!(legacy.topic(legacy.root()).unwrap().layout, None);
}

#[test]
fn node_shape_is_undoable_copied_and_defaults_for_old_files() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let branch = editor.insert_topic(root, "分支").unwrap();
    assert_eq!(
        editor.document().topic(branch).unwrap().shape,
        NodeShape::Rect,
        "默认直角矩形"
    );

    editor.set_shape(branch, NodeShape::Diamond).unwrap();
    assert_eq!(
        editor.document().topic(branch).unwrap().shape,
        NodeShape::Diamond
    );
    assert!(editor.undo().unwrap());
    assert_eq!(
        editor.document().topic(branch).unwrap().shape,
        NodeShape::Rect
    );
    assert!(editor.redo().unwrap());
    assert_eq!(
        editor.document().topic(branch).unwrap().shape,
        NodeShape::Diamond
    );

    // 删除撤销与复制粘贴都要保留形状
    editor.delete_topic(branch).unwrap();
    assert!(editor.undo().unwrap());
    assert_eq!(
        editor.document().topic(branch).unwrap().shape,
        NodeShape::Diamond
    );
    let snapshot = editor.snapshot_of(branch).unwrap();
    let copy = editor.insert_copy(root, 0, &snapshot).unwrap();
    assert_eq!(
        editor.document().topic(copy).unwrap().shape,
        NodeShape::Diamond
    );

    // JSON 往返保留形状；旧文件缺字段时按默认值读入
    let json = serde_json::to_string(editor.document()).unwrap();
    assert!(json.contains("\"shape\":\"diamond\""));
    let back: Document = serde_json::from_str(&json).unwrap();
    assert_eq!(back.topic(branch).unwrap().shape, NodeShape::Diamond);
    let legacy: Document = serde_json::from_value(serde_json::json!({
        "root": 1,
        "next_id": 2,
        "topics": {
            "1": {
                "id": 1,
                "title": "根",
                "parent": null,
                "children": [],
                "collapsed": false
            }
        }
    }))
    .unwrap();
    assert_eq!(legacy.topic(legacy.root()).unwrap().shape, NodeShape::Rect);
}

#[test]
fn relationship_boundary_and_summary_are_undoable() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let first = editor.insert_topic(root, "甲").unwrap();
    let second = editor.insert_topic(root, "乙").unwrap();

    let relationship = editor.add_relationship(first, second, "关联").unwrap();
    assert_eq!(editor.document().relationships().len(), 1);
    assert_eq!(
        editor.document().relationship(relationship).unwrap().label,
        "关联"
    );
    // 同一对节点重复创建返回已有元素，不产生第二条线
    assert_eq!(
        editor.add_relationship(second, first, "").unwrap(),
        relationship
    );

    let boundary = editor.add_boundary(first, "分组").unwrap();
    assert_eq!(editor.document().boundaries()[0].topic, first);
    assert_eq!(editor.document().boundary(boundary).unwrap().title, "分组");

    let summary = editor
        .add_summary(root, vec![second, first], "概要")
        .unwrap();
    assert_eq!(
        editor.document().summary(summary).unwrap().children,
        vec![first, second],
        "概要子节点按父节点顺序排列"
    );

    editor
        .set_relationship_label(relationship, "强关联".to_owned())
        .unwrap();
    assert_eq!(
        editor.document().relationship(relationship).unwrap().label,
        "强关联"
    );
    // 联系线独立样式（批9）：改颜色/线宽/线型后序列化往返，撤销能回退
    let style = RelationshipStyle {
        color: Some("#3d7ea6".to_owned()),
        width: Some(2.6),
        dash: Some(EdgeDash::Dotted),
    };
    editor
        .set_relationship_style(relationship, style.clone())
        .unwrap();
    {
        let json = serde_json::to_string(editor.document()).unwrap();
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(back.relationship(relationship).unwrap().style, style);
    }
    editor.undo().unwrap();
    assert!(editor
        .document()
        .relationship(relationship)
        .unwrap()
        .style
        .is_default());
    editor.redo().unwrap();
    assert_eq!(
        editor.document().relationship(relationship).unwrap().style,
        style
    );
    editor.undo().unwrap();
    assert_eq!(
        editor.document().relationship(relationship).unwrap().style,
        RelationshipStyle::default()
    );

    assert!(editor.undo().unwrap());
    assert_eq!(
        editor.document().relationship(relationship).unwrap().label,
        "关联"
    );
    assert!(editor.undo().unwrap());
    assert!(editor.document().summary(summary).is_none());
    assert!(editor.undo().unwrap());
    assert!(editor.document().boundary(boundary).is_none());
    assert!(editor.undo().unwrap());
    assert!(editor.document().relationship(relationship).is_none());
}

#[test]
fn deleting_topic_cleans_elements_and_undo_restores_them() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let first = editor.insert_topic(root, "甲").unwrap();
    let second = editor.insert_topic(root, "乙").unwrap();

    let relationship = editor.add_relationship(first, second, "关联").unwrap();
    let boundary = editor.add_boundary(first, "分组").unwrap();
    let summary = editor
        .add_summary(root, vec![first, second], "概要")
        .unwrap();

    editor.delete_topic(first).unwrap();
    assert!(editor.document().topic(first).is_none());
    assert!(editor.document().relationship(relationship).is_none());
    assert!(editor.document().boundary(boundary).is_none());
    assert!(editor.document().summary(summary).is_none());

    // 一次撤销同时恢复节点与全部关联元素
    assert!(editor.undo().unwrap());
    assert!(editor.document().topic(first).is_some());
    assert!(editor.document().relationship(relationship).is_some());
    assert!(editor.document().boundary(boundary).is_some());
    assert!(editor.document().summary(summary).is_some());

    // 手动删除元素也能撤销
    editor.remove_element(summary).unwrap();
    assert!(editor.document().summary(summary).is_none());
    assert!(editor.undo().unwrap());
    assert!(editor.document().summary(summary).is_some());
}

#[test]
fn elements_round_trip_and_default_for_old_files() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "分支").unwrap();
    editor.add_relationship(root, child, "关联").unwrap();
    editor.add_boundary(child, "分组").unwrap();
    let third = editor.insert_topic(root, "另一支").unwrap();
    editor
        .add_summary(root, vec![child, third], "概要")
        .unwrap();

    let json = serde_json::to_string(editor.document()).unwrap();
    let back: Document = serde_json::from_str(&json).unwrap();
    assert_eq!(back.relationships().len(), 1);
    assert_eq!(back.relationships()[0].label, "关联");
    assert_eq!(back.boundaries().len(), 1);
    assert_eq!(back.summaries().len(), 1);

    let legacy: Document = serde_json::from_value(serde_json::json!({
        "root": 1,
        "next_id": 2,
        "topics": {
            "1": {
                "id": 1,
                "title": "根",
                "parent": null,
                "children": [],
                "collapsed": false
            }
        }
    }))
    .unwrap();
    assert!(legacy.relationships().is_empty());
    assert!(legacy.boundaries().is_empty());
    assert!(legacy.summaries().is_empty());

    // 外部文件元素 ID 偏大时修复分配计数器，避免复用
    let mut loaded: Document = serde_json::from_value(serde_json::json!({
        "root": 1,
        "next_id": 2,
        "topics": {
            "1": {
                "id": 1,
                "title": "根",
                "parent": null,
                "children": [],
                "collapsed": false
            }
        },
        "relationships": [{"id": 9, "from": 1, "to": 1, "label": ""}]
    }))
    .unwrap();
    loaded.repair_next_id();
    let mut editor = DocumentEditor::from_document(loaded);
    let root = editor.document().root();
    let created = editor.add_boundary(root, "").unwrap();
    assert!(created.0 > 9);
}

#[test]
fn node_metadata_is_undoable_copied_and_default_for_old_files() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "分支").unwrap();
    editor
        .set_notes(child, "第一行\n第二行".to_owned())
        .unwrap();
    editor
        .set_markers(child, vec!["priority-1".into(), "star".into()])
        .unwrap();
    editor.set_labels(child, vec!["重要".into()]).unwrap();
    editor
        .set_hyperlink(child, Some("https://example.com".into()))
        .unwrap();
    // 空白链接按「没有链接」处理，不会在文件里留下空字段
    editor.set_hyperlink(child, Some("   ".into())).unwrap();
    assert_eq!(editor.document().topic(child).unwrap().hyperlink, None);

    // 撤销顺序：链接（含清空那一步）→ 标签 → 标记 → 备注
    editor.undo().unwrap();
    assert_eq!(
        editor.document().topic(child).unwrap().hyperlink.as_deref(),
        Some("https://example.com")
    );
    editor.undo().unwrap();
    assert_eq!(editor.document().topic(child).unwrap().hyperlink, None);
    editor.undo().unwrap();
    assert!(editor.document().topic(child).unwrap().labels.is_empty());
    editor.undo().unwrap();
    assert!(editor.document().topic(child).unwrap().markers.is_empty());
    editor.undo().unwrap();
    assert_eq!(editor.document().topic(child).unwrap().notes, "");
    // 重做整批：备注、标记、标签、链接依次回来
    for _ in 0..5 {
        editor.redo().unwrap();
    }
    assert_eq!(
        editor.document().topic(child).unwrap().notes,
        "第一行\n第二行"
    );
    assert_eq!(
        editor.document().topic(child).unwrap().labels,
        vec!["重要".to_owned()]
    );
    // 清空链接那一步重做后仍是「没有链接」，重新挂上链接再做快照断言
    assert_eq!(editor.document().topic(child).unwrap().hyperlink, None);
    editor
        .set_hyperlink(child, Some("https://example.com".into()))
        .unwrap();

    let snapshot = editor.snapshot_of(child).unwrap();
    assert_eq!(snapshot.labels, vec!["重要".to_owned()]);
    assert_eq!(snapshot.hyperlink.as_deref(), Some("https://example.com"));
    let copy = editor.insert_copy(root, 0, &snapshot).unwrap();
    let copied = editor.document().topic(copy).unwrap();
    assert_eq!(copied.notes, "第一行\n第二行");
    assert_eq!(
        copied.markers,
        vec!["priority-1".to_owned(), "star".to_owned()]
    );

    // 删除后撤销要连备注一起回来
    editor.delete_topic(copy).unwrap();
    editor.undo().unwrap();
    assert_eq!(
        editor.document().topic(copy).unwrap().notes,
        "第一行\n第二行"
    );

    let json = serde_json::to_string(editor.document()).unwrap();
    let back: Document = serde_json::from_str(&json).unwrap();
    assert_eq!(back.topic(child).unwrap().labels, vec!["重要".to_owned()]);

    // 旧文件没有这些字段时按空值读入
    let legacy: Document = serde_json::from_value(serde_json::json!({
        "root": 1,
        "next_id": 2,
        "topics": {
            "1": {
                "id": 1,
                "title": "根",
                "parent": null,
                "children": [],
                "collapsed": false
            }
        }
    }))
    .unwrap();
    let topic = legacy.topic(legacy.root()).unwrap();
    assert!(topic.notes.is_empty());
    assert!(topic.markers.is_empty());
    assert!(topic.labels.is_empty());
    assert_eq!(topic.hyperlink, None);
}

#[test]
fn speaker_notes_survive_undo_redo_copy_and_serde() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "讲稿").unwrap();
    editor
        .set_speaker_notes(child, "开场先讲结论\n再用数据支撑")
        .unwrap();
    assert_eq!(
        editor.document().topic(child).unwrap().speaker_notes,
        "开场先讲结论\n再用数据支撑"
    );

    // 快照带讲稿，复制粘贴不丢
    let snapshot = editor.snapshot_of(child).unwrap();
    assert_eq!(snapshot.speaker_notes, "开场先讲结论\n再用数据支撑");
    let copy = editor.insert_copy(root, 0, &snapshot).unwrap();
    assert_eq!(
        editor.document().topic(copy).unwrap().speaker_notes,
        "开场先讲结论\n再用数据支撑"
    );

    // 删除后撤销连讲稿一起回来
    editor.delete_topic(copy).unwrap();
    editor.undo().unwrap();
    assert_eq!(
        editor.document().topic(copy).unwrap().speaker_notes,
        "开场先讲结论\n再用数据支撑"
    );

    // 撤销 / 重做：先撤删除、再撤复制、最后撤讲稿
    editor.undo().unwrap();
    editor.undo().unwrap();
    assert_eq!(editor.document().topic(child).unwrap().speaker_notes, "");
    editor.redo().unwrap();
    editor.redo().unwrap();
    assert_eq!(
        editor.document().topic(child).unwrap().speaker_notes,
        "开场先讲结论\n再用数据支撑"
    );

    // 序列化往返 + 旧文件缺字段按空串
    let json = serde_json::to_string(editor.document()).unwrap();
    let back: Document = serde_json::from_str(&json).unwrap();
    assert_eq!(
        back.topic(child).unwrap().speaker_notes,
        "开场先讲结论\n再用数据支撑"
    );
    let legacy: Document = serde_json::from_value(serde_json::json!({
        "root": 1,
        "next_id": 2,
        "topics": {
            "1": {
                "id": 1,
                "title": "根",
                "parent": null,
                "children": [],
                "collapsed": false
            }
        }
    }))
    .unwrap();
    assert!(legacy
        .topic(legacy.root())
        .unwrap()
        .speaker_notes
        .is_empty());
}

#[test]
fn node_style_is_undoable_and_saved_in_snapshots() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "分支").unwrap();
    let style = TopicStyle {
        fill: Some("#ffcc00".to_owned()),
        text: Some("#333333".to_owned()),
        font_scale: Some(1.4),
        gradient: Some("#d6e9ff".to_owned()),
    };
    editor.set_style(child, style.clone()).unwrap();
    assert_eq!(editor.document().topic(child).unwrap().style, style);

    editor.undo().unwrap();
    assert!(editor.document().topic(child).unwrap().style.is_default());
    editor.redo().unwrap();
    assert_eq!(editor.snapshot_of(child).unwrap().style, style);

    let json = serde_json::to_string(editor.document()).unwrap();
    let back: Document = serde_json::from_str(&json).unwrap();
    assert_eq!(back.topic(child).unwrap().style.font_scale, Some(1.4));
}

#[test]
fn base64_round_trips_binary_payloads() {
    for bytes in [
        b"".to_vec(),
        b"a".to_vec(),
        b"ab".to_vec(),
        b"abc".to_vec(),
        (0..=255u8).collect::<Vec<_>>(),
    ] {
        let encoded = base64::encode(&bytes);
        assert_eq!(base64::decode(&encoded).unwrap(), bytes);
        assert_eq!(base64::decoded_len(&encoded), bytes.len());
    }
    assert_eq!(base64::encode(b"hi"), "aGk=");
    assert!(base64::decode("@@@").is_err());
}

#[test]
fn rich_text_runs_are_normalized_and_survive_undo() {
    let mut editor = DocumentEditor::new("项目计划");
    let root = editor.document().root();
    let runs = vec![
        TextRun {
            start: 0,
            end: 6,
            bold: true,
            color: Some("#c0392b".to_owned()),
        },
        // 与上一段重叠：后写入的覆盖前者，重叠部分只保留新样式
        TextRun {
            start: 3,
            end: 9,
            bold: false,
            color: Some("#1f4e9c".to_owned()),
        },
        // 没有任何样式，应该被丢掉
        TextRun {
            start: 9,
            end: 12,
            bold: false,
            color: None,
        },
        // 越界区间被裁掉
        TextRun {
            start: 6,
            end: 100,
            bold: true,
            color: None,
        },
    ];
    editor.set_runs(root, runs).unwrap();
    let topic = editor.document().topic(root).unwrap().clone();
    assert_eq!(topic.runs.len(), 3);
    assert_eq!((topic.runs[0].start, topic.runs[0].end), (0, 3));
    assert!(topic.runs[0].bold);
    assert_eq!((topic.runs[1].start, topic.runs[1].end), (3, 6));
    assert_eq!(topic.runs[1].color.as_deref(), Some("#1f4e9c"));
    assert_eq!((topic.runs[2].start, topic.runs[2].end), (6, 12));

    editor.undo().unwrap();
    assert!(editor.document().topic(root).unwrap().runs.is_empty());
    editor.redo().unwrap();
    assert_eq!(editor.document().topic(root).unwrap().runs.len(), 3);
}

#[test]
fn title_shrink_clamps_rich_text_runs() {
    let mut editor = DocumentEditor::new("一二三四五六");
    let root = editor.document().root();
    editor
        .set_runs(
            root,
            vec![TextRun {
                start: 6,
                end: 18,
                bold: true,
                color: None,
            }],
        )
        .unwrap();
    assert_eq!(editor.document().topic(root).unwrap().runs.len(), 1);
    editor.set_title(root, "一二三".to_owned()).unwrap();
    // 原标题长 18 字节，新标题只剩 9 字节，落在 9 之前的尾巴要保留
    let expected = 9;
    assert_eq!(editor.document().topic(root).unwrap().runs[0].end, expected);
    editor.set_title(root, "一".to_owned()).unwrap();
    assert!(editor.document().topic(root).unwrap().runs.is_empty());
}

#[test]
fn icons_formula_image_and_attachments_persist() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor
        .set_icons(root, vec!["star".to_owned(), "idea".to_owned()])
        .unwrap();
    editor
        .set_formula(root, Some("\\frac{a}{b} + \\alpha^2".to_owned()))
        .unwrap();
    let image = BinaryAsset::new("图.png", "image/png", b"pngbytes").with_size(320, 200);
    editor.set_image(root, Some(image.clone())).unwrap();
    let attachment = BinaryAsset::new("说明.txt", "text/plain", b"hello");
    editor
        .set_attachments(root, vec![attachment.clone()])
        .unwrap();

    let json = serde_json::to_string(editor.document()).unwrap();
    let back: Document = serde_json::from_str(&json).unwrap();
    let topic = back.topic(root).unwrap();
    assert_eq!(topic.icons, vec!["star".to_owned(), "idea".to_owned()]);
    assert_eq!(topic.image.as_ref().unwrap().name, "图.png");
    assert_eq!(topic.image.as_ref().unwrap().decode().unwrap(), b"pngbytes");
    assert_eq!(
        topic
            .image
            .as_ref()
            .unwrap()
            .display_size(200.0, 160.0)
            .unwrap()[0],
        200.0
    );
    assert_eq!(topic.attachments[0].name, "说明.txt");
    assert_eq!(topic.attachments[0].decode().unwrap(), b"hello");

    // 删除节点再撤销，图片与 run 都要一起回来
    let snapshot = editor.snapshot_of(root).unwrap();
    assert_eq!(snapshot.image.unwrap(), image);
    assert_eq!(snapshot.attachments, vec![attachment]);
}

#[test]
fn formula_source_turns_into_readable_text() {
    assert_eq!(formula_display("$\\alpha^2 + \\beta$"), "α² + β");
    assert_eq!(formula_display("\\frac{a}{b}"), "a/b");
    assert_eq!(formula_display("\\sqrt{x} \\leq 3"), "√{x} ≤ 3");
    assert_eq!(formula_display("a \\times b"), "a × b");
    assert_eq!(formula_display("\\unknowncmd"), "\\unknowncmd");
    assert_eq!(formula_display(""), "");
}

#[test]
fn icon_presets_have_unique_keys_and_glyphs() {
    let mut keys = std::collections::BTreeSet::new();
    for glyph in ICON_PRESETS.iter() {
        assert!(keys.insert(glyph.key), "图标键重复: {}", glyph.key);
        assert!(!glyph.label.is_empty());
        assert!(
            !glyph.prims().is_empty(),
            "图标 {} 应至少有一笔几何",
            glyph.key
        );
        for prim in glyph.prims() {
            match prim {
                IconPrim::Disc { center, radius } => {
                    assert!(*radius > 0.0);
                    assert!(center.0.abs() <= 1.0 && center.1.abs() <= 1.0);
                }
                IconPrim::Box { center, half, .. } => {
                    assert!(half.0 > 0.0 && half.1 > 0.0);
                    assert!(center.0.abs() <= 1.0 && center.1.abs() <= 1.0);
                }
                IconPrim::Stroke { points, width } => {
                    assert!(points.len() >= 2, "描边至少要两个点");
                    assert!(*width > 0.0);
                    for point in points.iter() {
                        assert!(
                            point.0.abs() <= 1.0 && point.1.abs() <= 1.0,
                            "图标 {} 的点越界: {point:?}",
                            glyph.key
                        );
                    }
                }
            }
        }
        assert_eq!(icon_glyph(glyph.key).map(|g| g.key), Some(glyph.key));
        assert_eq!(icon_label(glyph.key), Some(glyph.label));
    }
    assert!(icon_glyph("unknown").is_none());
}

#[test]
fn icon_presets_look_different_from_each_other() {
    // 用户反馈「很多图标都是方框里一个叉、看起来一模一样」：除了改成矢量，
    // 再锁一条——20 个图标的笔画签名两两不同，不许有两个预设画出来一样。
    let mut signatures = std::collections::BTreeSet::new();
    for glyph in ICON_PRESETS.iter() {
        let mut signature = String::new();
        for prim in glyph.prims() {
            match prim {
                IconPrim::Disc { center, radius } => {
                    let _ = (center, radius);
                    signature.push_str(&format!("d{:.2},{:.2},{:.2};", center.0, center.1, radius));
                }
                IconPrim::Box { center, half, .. } => {
                    signature.push_str(&format!(
                        "b{:.2},{:.2},{:.2},{:.2};",
                        center.0, center.1, half.0, half.1
                    ));
                }
                IconPrim::Stroke { points, width } => {
                    signature.push('s');
                    for point in points.iter() {
                        signature.push_str(&format!("{:.2},{:.2},", point.0, point.1));
                    }
                    signature.push_str(&format!("w{width:.2};"));
                }
            }
        }
        assert!(
            signatures.insert(signature),
            "图标 {} 和别的预设画出来一样",
            glyph.key
        );
    }
    assert_eq!(signatures.len(), ICON_PRESETS.len());
}

#[test]
fn style_drag_preview_folds_into_one_undo() {
    let mut editor = DocumentEditor::new("根");
    let origin = editor.document().style().clone();
    let mut style = origin.clone();
    // 模拟拖动滑块：每一帧都改值并预览
    for step in 1..=20 {
        style.node.border_width = Some(step as f32 * 0.1);
        editor.preview_document_style(style.clone());
    }
    let after_drag = editor.document().style().clone();
    editor.commit_document_style_since(origin.clone());
    assert_eq!(editor.undo_len(), 1, "一次拖动只应留下一条撤销");
    assert_eq!(editor.document().style(), &after_drag);

    editor.undo().expect("撤销一次拖动");
    assert_eq!(editor.document().style(), &origin);
}

#[test]
fn adopt_style_sets_initial_appearance() {
    // 外壳联动给新建文档定初始外观：直接写入，不产生撤销条目
    let mut document = Document::new("中心主题");
    assert_eq!(*document.style(), DocumentStyle::modern());
    document.adopt_style(DocumentStyle::glass_dark());
    assert_eq!(*document.style(), DocumentStyle::glass_dark());
}

#[test]
fn document_revision_changes_only_when_document_changes() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let start = editor.revision();
    let child = editor.insert_topic(root, "分支").unwrap();
    let after_insert = editor.revision();
    assert_ne!(start, after_insert, "插入节点必须换号");

    // 只读操作不换号
    let _ = editor.document().topic(child).unwrap();
    assert_eq!(editor.revision(), after_insert);

    // 改标题换号，撤销也换号（几何要回到旧样子）
    editor.set_title(child, "改了".to_owned()).unwrap();
    let after_title = editor.revision();
    assert_ne!(after_title, after_insert);
    assert!(editor.undo().unwrap());
    let after_undo = editor.revision();
    assert_ne!(after_undo, after_title);
    assert!(editor.redo().unwrap());
    assert_ne!(editor.revision(), after_undo);

    // 两份文档的版本号不会撞（窗口层靠它区分"换文档"）
    let other = DocumentEditor::new("另一份");
    assert_ne!(other.revision(), editor.revision());
}

#[test]
fn undo_stack_keeps_only_latest_frames() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    for index in 0..250 {
        editor.set_title(root, format!("标题{index}")).unwrap();
    }
    assert_eq!(editor.undo_len(), MAX_UNDO_FRAMES);
    let mut undone = 0;
    while editor.undo().unwrap() {
        undone += 1;
    }
    assert_eq!(undone, MAX_UNDO_FRAMES, "只该能撤销保留的那 200 帧");
    // 最旧的 50 帧已被丢掉，所以停在“标题49”这一版，而不是初始的“根”
    assert_eq!(editor.document().topic(root).unwrap().title, "标题49");
    assert_eq!(editor.redo_len(), MAX_UNDO_FRAMES);
}

#[test]
fn replace_text_hits_titles_notes_and_formulas_in_one_frame() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "旧标题").expect("child");
    editor
        .set_notes(child, "备注里也有旧标题".to_owned())
        .expect("notes");
    editor
        .set_formula(child, Some("f(旧标题)".to_owned()))
        .expect("formula");
    editor
        .set_speaker_notes(child, "讲稿提到旧标题")
        .expect("speaker");
    editor
        .set_hyperlink(child, Some("https://旧标题.example/doc".to_owned()))
        .expect("link");
    editor
        .set_labels(child, vec!["旧标题".to_owned(), "稳定".to_owned()])
        .expect("labels");
    let before = editor.undo_len();
    let report = editor.replace_text("旧标题", "新名字").expect("replace");
    assert_eq!(report.titles, 1);
    assert_eq!(report.notes, 1);
    assert_eq!(report.formulas, 1);
    assert_eq!(report.speaker, 1, "演说备注也要进替换");
    assert_eq!(report.hyperlinks, 1, "超链接也要进替换");
    assert_eq!(report.labels, 1, "标签也要进替换");
    assert_eq!(report.total(), 6);
    assert_eq!(editor.undo_len(), before + 1, "替换应合成一次撤销");
    let topic = editor.document().topic(child).expect("topic");
    assert_eq!(topic.title, "新名字");
    assert_eq!(topic.notes, "备注里也有新名字");
    assert_eq!(topic.formula.as_deref(), Some("f(新名字)"));
    assert_eq!(topic.speaker_notes, "讲稿提到新名字");
    assert_eq!(
        topic.hyperlink.as_deref(),
        Some("https://新名字.example/doc")
    );
    assert_eq!(topic.labels, vec!["新名字".to_owned(), "稳定".to_owned()]);
    editor.undo().expect("undo");
    assert_eq!(
        editor.document().topic(child).expect("topic").title,
        "旧标题"
    );
}

#[test]
fn bookmarks_toggle_prune_and_undo() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "要点").expect("child");
    assert!(editor.toggle_bookmark(child).expect("add"));
    assert_eq!(editor.bookmarks(), &[child]);
    assert!(!editor.toggle_bookmark(child).expect("remove"));
    assert!(editor.bookmarks().is_empty());
    editor.undo().expect("undo");
    assert_eq!(editor.bookmarks(), &[child]);
    // 老文件里指向已删节点的书签在接管时静默清掉
    let mut document = editor.document().clone();
    document.bookmarks.push(TopicId(9999));
    let taken = DocumentEditor::from_document(document);
    assert_eq!(taken.bookmarks(), &[child]);
}

#[test]
fn dependencies_reject_cycles_and_self_and_undo() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "A").expect("a");
    let b = editor.insert_topic(root, "B").expect("b");
    let c = editor.insert_topic(root, "C").expect("c");
    // b 的前驱是 c：正常
    assert!(editor.set_dependencies(b, vec![c]).is_ok());
    assert_eq!(editor.dependencies(b), vec![c]);
    // 反向加回去会成环：静默丢弃，不会写进列表
    editor.set_dependencies(c, vec![b, a]).expect("deps");
    assert_eq!(editor.dependencies(c), vec![a], "成环的那条必须被丢弃");
    // 自我指涉与未知节点同样被丢
    editor
        .set_dependencies(a, vec![a, TopicId(9999)])
        .expect("deps");
    assert!(editor.dependencies(a).is_empty());
    // 一次撤销把依赖退回空表（自我指涉那次不产生撤销帧，不会顶掉这一条）
    editor.undo().expect("undo");
    assert!(editor.dependencies(c).is_empty());
    // 里程碑可开关、可撤销
    assert!(editor.set_milestone(a, true).is_ok());
    editor.undo().expect("undo");
    assert!(!editor.document().topic(a).expect("topic").milestone);
}

#[test]
fn checklist_parses_lines_and_round_trips() {
    let items = CheckItem::parse_lines("写方案\n[x] 拉评审\n[X] 定稿\n  [ ] 发版  ");
    assert_eq!(items.len(), 4);
    assert!(!items[0].done);
    assert_eq!(items[0].text, "写方案");
    assert!(items[1].done && items[2].done);
    assert!(!items[3].done, "空格后的小写 x 之外都算未完成");
    assert_eq!(items[3].text, "发版");
    // 回填成可再解析的文本，往返不丢勾选状态
    let rendered = CheckItem::to_lines(&items);
    assert_eq!(CheckItem::parse_lines(&rendered), items);
    // 全空白行被丢掉
    assert!(CheckItem::parse_lines("\n   \n\n").is_empty());
}

#[test]
fn checklist_set_toggle_and_undo() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let node = editor.insert_topic(root, "任务").expect("node");
    let items = vec![
        CheckItem::new("一"),
        CheckItem::new("  二  "),
        CheckItem::new("   "),
    ];
    editor.set_checklist(node, items).expect("set");
    let stored = editor.checklist(node);
    assert_eq!(stored.len(), 2, "空白条目被过滤");
    assert_eq!(stored[1].text, "二", "两侧空白被修剪");
    // 勾选翻转并留一次撤销帧
    assert!(editor.toggle_check_item(node, 0).expect("toggle"));
    assert!(editor.checklist(node)[0].done);
    editor.undo().expect("undo");
    assert!(!editor.checklist(node)[0].done);
    // 越界报错，且不吃掉撤销栈
    assert!(editor.toggle_check_item(node, 9).is_err());
    // 重复设置同一份清单不产生撤销帧
    let same = editor.checklist(node);
    editor.set_checklist(node, same).expect("same");
    editor.undo().expect("undo");
    assert!(editor.checklist(node).is_empty());
}

#[test]
fn table_parses_tsv_and_normalizes() {
    let table = Table::parse_tsv("阶段\t开始\t结束\n需求\t3/1\t3/8\n上线\t3/9\t3/15");
    assert_eq!(table.rows.len(), 3);
    assert_eq!(table.cols(), 3);
    assert_eq!(table.rows[0], vec!["阶段", "开始", "结束"]);
    // 空行整行丢掉、单元格两侧修剪、短行补齐
    let ragged = Table::parse_tsv("\n 甲 | 乙 \n丙\n\n");
    assert_eq!(ragged.rows.len(), 2);
    assert_eq!(ragged.rows[0], vec!["甲", "乙"]);
    assert_eq!(ragged.rows[1], vec!["丙", ""]);
    // TSV 往返后再解析，内容一致
    assert_eq!(Table::parse_tsv(&table.to_tsv()), table);
    assert!(Table::parse_tsv("   \n\n").is_empty());
}

#[test]
fn table_set_and_undo_with_cleanup() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let node = editor.insert_topic(root, "表").expect("node");
    let table = Table::new(vec![
        vec![" 列A ".to_owned(), "列B".to_owned()],
        vec!["  ".to_owned(), "值".to_owned()],
    ]);
    editor.set_table(node, Some(table.clone())).expect("set");
    let stored = editor.table(node).expect("table");
    assert_eq!(stored.cols(), 2);
    assert_eq!(stored.rows[0][0], "列A", "单元格两侧空白被修剪");
    assert_eq!(stored.rows[1][0], "", "全空单元格保留占位");
    // 再设同值不产生撤销帧
    let same = stored.clone();
    editor.set_table(node, Some(same)).expect("same");
    editor.undo().expect("undo");
    assert!(editor.table(node).is_none());
    // 设空表等于摘掉表格
    editor.set_table(node, Some(table.clone())).expect("again");
    editor
        .set_table(node, Some(Table::new(Vec::new())))
        .expect("clear");
    assert!(editor.table(node).is_none());
}
