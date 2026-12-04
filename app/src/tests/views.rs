//! 视图与样式用例：版式、形状、检索、日期、任务属性、筛选与统计。

use super::*;
#[test]
fn switching_layout_kind_recomputes_geometry() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("分支").unwrap();
    app.handle_key(Key::Enter).unwrap();

    app.set_layout_kind(LayoutKind::Down);
    let down = app.layout().unwrap();
    assert_eq!(down.kind, LayoutKind::Down);
    let root_id = app.document().root();
    let child_id = app.document().topic(root_id).unwrap().children[0];
    let root = down.node(root_id).unwrap().rect;
    let child = down.node(child_id).unwrap().rect;
    assert!(child.y > root.bottom());

    app.set_layout_kind(LayoutKind::Left);
    let left = app.layout().unwrap();
    assert_eq!(left.kind, LayoutKind::Left);
    let root = left.node(root_id).unwrap().rect;
    let child = left.node(child_id).unwrap().rect;
    assert!(child.right() < root.x);
}

#[test]
fn branch_layout_override_is_undoable_and_changes_geometry() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("分支").unwrap();
    app.handle_key(Key::Enter).unwrap();
    let branch = app.selected();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("叶子").unwrap();
    app.commit_edit().unwrap();
    let leaf = app.selected();

    app.set_branch_layout(branch, Some(LayoutKind::Down))
        .unwrap();
    assert_eq!(app.branch_layout(branch), Some(LayoutKind::Down));
    assert!(app.is_dirty());
    let layout = app.layout().unwrap();
    let branch_rect = layout.node(branch).unwrap().rect;
    let leaf_rect = layout.node(leaf).unwrap().rect;
    assert!(
        leaf_rect.y > branch_rect.bottom(),
        "分支改向下后子节点在下方"
    );
    assert_eq!(layout.kind, LayoutKind::Right, "整图布局不受影响");

    app.handle_key(Key::Undo).unwrap();
    assert_eq!(app.branch_layout(branch), None);
    let layout = app.layout().unwrap();
    let branch_rect = layout.node(branch).unwrap().rect;
    let leaf_rect = layout.node(leaf).unwrap().rect;
    assert!(leaf_rect.x > branch_rect.right(), "撤销后恢复继承向右树");
}

#[test]
fn shape_change_resizes_node_and_is_undoable() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("分支").unwrap();
    app.commit_edit().unwrap();
    let branch = app.selected();
    let before = app.layout().unwrap().node(branch).unwrap().rect;

    app.set_shape_of_selection(NodeShape::Diamond).unwrap();
    assert_eq!(app.shape(branch), NodeShape::Diamond);
    assert!(app.is_dirty());
    let layout = app.layout().unwrap();
    let node = layout.node(branch).unwrap();
    assert_eq!(node.shape, NodeShape::Diamond);
    assert!(node.rect.height > before.height, "菱形外接框要变大");

    app.handle_key(Key::Undo).unwrap();
    assert_eq!(app.shape(branch), NodeShape::Rect);
    assert_eq!(app.layout().unwrap().node(branch).unwrap().rect, before);
}

#[test]
fn search_matches_titles_case_insensitively() {
    let mut app = MindMapApp::new("项目计划");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("Roadmap").unwrap();
    app.handle_key(Key::Enter).unwrap();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("里程碑 M1").unwrap();
    app.commit_edit().unwrap();

    let all = app.search("  ");
    assert!(all.is_empty());
    let lower = app.search("road");
    assert_eq!(lower.len(), 1);
    assert_eq!(lower[0].title, "Roadmap");
    assert_eq!(lower[0].depth, 2);

    let milestone = app.search("里程碑");
    assert_eq!(milestone.len(), 1);
    assert_eq!(milestone[0].depth, 3);
    assert!(app.search("不存在的关键字").is_empty());

    // 命中根节点时层级为 1
    let root = app.search("项目");
    assert_eq!(root.len(), 1);
    assert_eq!(root[0].id, app.document().root());
    assert_eq!(root[0].depth, 1);
}

#[test]
fn search_and_replace_reach_checklist_and_table() {
    let mut editor = om_core::DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "交付").unwrap();
    editor
        .set_checklist(
            child,
            vec![om_core::CheckItem {
                text: "验收标准确认".to_owned(),
                done: false,
            }],
        )
        .unwrap();
    editor
        .set_table(
            child,
            Some(om_core::Table::new(vec![
                vec!["阶段".to_owned(), "周次".to_owned()],
                vec!["联调".to_owned(), "第 3 周".to_owned()],
            ])),
        )
        .unwrap();
    let app = crate::MindMapApp::from_document(editor.document().clone());

    // 清单条目与表格单元格都能搜到，命中节点是它所在的那个节点
    let by_check = app.search("验收标准");
    assert_eq!(by_check.len(), 1, "清单条目要能被搜到");
    assert_eq!(by_check[0].title, "交付");
    let by_cell = app.search("第 3 周");
    assert_eq!(by_cell.len(), 1, "表格单元格要能被搜到");
    assert_eq!(by_cell[0].id, child);

    // 替换一次覆盖标题/备注/清单/表格，且只产生一个撤销帧
    editor
        .set_notes(child, "备注里也写验收".to_owned())
        .unwrap();
    let mut app = crate::MindMapApp::from_document(editor.document().clone());
    let report = app.replace_text("验收", "验收A").unwrap();
    assert_eq!(report.notes, 1);
    assert_eq!(report.checklists, 1);
    assert_eq!(report.tables, 0, "表格里没有这个词");
    let topic = app.document().topic(child).unwrap();
    assert_eq!(topic.checklist[0].text, "验收A标准确认");
    assert!(!topic.checklist[0].done, "替换不该动完成状态");
    assert_eq!(topic.notes, "备注里也写验收A");

    let table_report = app.replace_text("联调", "联调B").unwrap();
    assert_eq!(table_report.tables, 1);
    assert_eq!(
        app.document()
            .topic(child)
            .unwrap()
            .table
            .as_ref()
            .unwrap()
            .rows[1][0],
        "联调B"
    );
    app.documents.undo().expect("undo");
    assert_eq!(
        app.document()
            .topic(child)
            .unwrap()
            .table
            .as_ref()
            .unwrap()
            .rows[1][0],
        "联调"
    );
}

#[test]
fn iso_day_helpers_round_trip_and_reject_bad_input() {
    for date in ["1970-01-01", "2024-02-29", "2026-11-29", "2038-01-19"] {
        let day = crate::parse_iso_day(date).expect("合法日期");
        assert_eq!(crate::format_iso_day(day), date);
    }
    assert_eq!(crate::parse_iso_day("1970-01-02"), Some(1));
    assert!(crate::parse_iso_day("2026-13-01").is_none());
    assert!(crate::parse_iso_day("2026-02-30").is_none());
    assert!(crate::parse_iso_day("2026-1-1-1").is_none());
    assert!(crate::parse_iso_day("abc").is_none());
    // 今天落在合理区间（2000 年之后）
    assert!(crate::today_iso_day() > crate::parse_iso_day("2000-01-01").unwrap());
}

#[test]
fn task_attrs_are_one_undo_and_keep_start() {
    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    let id = app.documents.insert_topic(root, "任务").unwrap();
    app.select(id).unwrap();
    let undo_before = app.documents().undo_len();
    app.set_task_attrs(
        id,
        crate::TaskAttrs {
            priority: 3,
            progress: 40,
            start: Some("2026-12-01".to_owned()),
            due: Some("2026-12-10".to_owned()),
            ..crate::TaskAttrs::default()
        },
    )
    .unwrap();
    assert_eq!(app.documents().undo_len(), undo_before + 1);
    let attrs = app.task_attrs(id);
    assert_eq!(attrs.priority, 3);
    assert_eq!(attrs.progress, 40);
    assert_eq!(attrs.start.as_deref(), Some("2026-12-01"));
    assert_eq!(attrs.due.as_deref(), Some("2026-12-10"));
    app.handle_key(Key::Undo).unwrap();
    let attrs = app.task_attrs(id);
    assert_eq!(attrs, crate::TaskAttrs::default());
}

#[test]
fn task_attributes_round_trip_and_undo() {
    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    let id = app.documents.insert_topic(root, "任务").unwrap();
    app.select(id).unwrap();
    app.set_priority_for_selection(3).unwrap();
    app.set_progress_for_selection(60).unwrap();
    app.set_due_for_selection(Some("2026-12-31".into()))
        .unwrap();
    let topic = app.document().topic(id).unwrap();
    assert_eq!(topic.priority, 3);
    assert_eq!(topic.progress, 60);
    assert_eq!(topic.due.as_deref(), Some("2026-12-31"));
    for _ in 0..3 {
        app.handle_key(Key::Undo).unwrap();
    }
    let topic = app.document().topic(id).unwrap();
    assert_eq!(topic.priority, 0);
    assert_eq!(topic.progress, 0);
    assert!(topic.due.is_none());
}

#[test]
fn filter_focus_and_stats_limit_visible_nodes() {
    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("分支A").unwrap();
    app.commit_edit().unwrap();
    let a = app.selected();
    app.handle_key(Key::Enter).unwrap();
    app.input_text("分支B").unwrap();
    app.commit_edit().unwrap();
    let b = app.selected();
    app.set_node_meta(
        a,
        NodeMeta {
            markers: vec!["priority-1".to_owned()],
            labels: vec!["重要".to_owned()],
            ..NodeMeta::default()
        },
    )
    .unwrap();

    assert!(app.visible_topics().is_none());
    assert_eq!(app.available_markers(), vec!["priority-1".to_owned()]);
    assert_eq!(app.available_labels(), vec!["重要".to_owned()]);

    app.set_filter(Some("priority-1".to_owned()), None);
    let visible = app.visible_topics().unwrap();
    assert!(visible.contains(&root));
    assert!(visible.contains(&a));
    assert!(!visible.contains(&b));

    // 同时设置标记与标签时要都满足
    app.set_filter(Some("priority-1".to_owned()), Some("重要".to_owned()));
    assert!(app.visible_topics().unwrap().contains(&a));
    app.set_filter(None, Some("重要".to_owned()));
    assert!(app.visible_topics().unwrap().contains(&a));

    // 聚焦分支 B：只剩 B 与它的祖先链
    app.set_filter(None, None);
    app.set_focus(Some(b)).unwrap();
    let focused = app.visible_topics().unwrap();
    assert!(focused.contains(&b));
    assert!(focused.contains(&root));
    assert!(!focused.contains(&a));

    let stats = app.stats();
    assert_eq!(stats.nodes, 3);
    assert_eq!(stats.depth, 2);
    assert_eq!(stats.chars, 7);

    app.set_focus(None).unwrap();
    assert!(app.visible_topics().is_none());
}

#[test]
fn presentation_order_is_breadth_first_and_skips_collapsed() {
    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("A").unwrap();
    app.commit_edit().unwrap();
    let a = app.selected();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("A1").unwrap();
    app.commit_edit().unwrap();
    let a1 = app.selected();
    app.select(root).unwrap();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("B").unwrap();
    app.commit_edit().unwrap();
    let b = app.selected();

    let order = app.presentation_order();
    assert_eq!(order, vec![root, a, b, a1]);

    app.toggle_collapsed(a).unwrap();
    assert_eq!(app.presentation_order(), vec![root, a, b]);
}

#[test]
fn node_style_edit_is_undoable_and_affects_layout() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("分支").unwrap();
    app.commit_edit().unwrap();
    let child = app.selected();
    let base = app.layout().unwrap().node(child).unwrap().rect;

    app.set_fill_for_selection(Some("#fff3bf".to_owned()))
        .unwrap();
    assert_eq!(app.selected_style().fill.as_deref(), Some("#fff3bf"));
    app.set_text_color_for_selection(Some("#c0392b".to_owned()))
        .unwrap();
    app.set_font_scale_for_selection(Some(1.5)).unwrap();
    assert_eq!(app.selected_style().font_scale, Some(1.5));
    let scaled = app.layout().unwrap().node(child).unwrap().rect;
    assert!(scaled.height > base.height);

    app.handle_key(Key::Undo).unwrap();
    assert_eq!(app.selected_style().font_scale, None);
    app.handle_key(Key::Undo).unwrap();
    assert_eq!(app.selected_style().text, None);
    app.handle_key(Key::Undo).unwrap();
    assert_eq!(app.selected_style(), om_core::TopicStyle::default());
}

#[test]
fn format_brush_copies_shape_style_and_icons_to_many_and_undoes_as_one_step() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("源节点").unwrap();
    app.commit_edit().unwrap();
    app.handle_key(Key::Enter).unwrap();
    app.input_text("目标节点").unwrap();
    app.commit_edit().unwrap();

    let root = app.document().root();
    let source = app.document().topic(root).unwrap().children[0];
    let target = app.document().topic(root).unwrap().children[1];

    // 把源节点打扮成"粗框 + 深色填充 + 星标"
    app.select(source).unwrap();
    app.set_shape_of_selection(NodeShape::Capsule).unwrap();
    app.set_fill_for_selection(Some("#1F4E9C".to_string()))
        .unwrap();
    app.set_icons_for_selection(vec!["star".to_string()])
        .unwrap();

    let brush = app.format_brush_of(source).expect("取到格式刷快照");
    assert_eq!(brush.shape, NodeShape::Capsule);
    assert_eq!(brush.icons, vec!["star".to_string()]);

    let painted = app
        .paint_format(&[target], &brush, FormatScope::All)
        .unwrap();
    assert_eq!(painted, 1);
    let painted_topic = app.document().topic(target).unwrap();
    assert_eq!(painted_topic.shape, NodeShape::Capsule);
    assert_eq!(
        painted_topic.style.fill.as_deref(),
        Some("#1F4E9C"),
        "填充色应随格式刷一起过来"
    );
    assert_eq!(painted_topic.icons, vec!["star".to_string()]);

    // 一次撤销把形状、样式、图标全部退回
    app.handle_key(Key::Undo).unwrap();
    let restored = app.document().topic(target).unwrap();
    assert_eq!(restored.shape, NodeShape::Rect);
    assert!(restored.style.fill.is_none());
    assert!(restored.icons.is_empty());
}

#[test]
fn format_brush_reports_no_change_when_target_already_matches() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("子节点").unwrap();
    let root = app.document().root();
    let child = app.document().topic(root).unwrap().children[0];
    let brush = app.format_brush_of(root).unwrap();

    // 根节点本身套自己那套格式：没有差异，不该产生撤销步骤
    assert_eq!(
        app.paint_format(&[root], &brush, FormatScope::All).unwrap(),
        0
    );
    assert_eq!(app.paint_format(&[], &brush, FormatScope::All).unwrap(), 0);
    assert!(app.document().topic(child).is_some());
}

#[test]
fn format_brush_text_scope_keeps_shape_fill_and_icons() {
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("源").unwrap();
    app.commit_edit().unwrap();
    app.handle_key(Key::Enter).unwrap();
    app.input_text("目标").unwrap();
    app.commit_edit().unwrap();
    let root = app.document().root();
    let source = app.document().topic(root).unwrap().children[0];
    let target = app.document().topic(root).unwrap().children[1];

    // 源：胶囊 + 深色填充 + 星标 + 红字 + 1.2 倍字号
    app.select(source).unwrap();
    app.set_shape_of_selection(NodeShape::Capsule).unwrap();
    app.set_fill_for_selection(Some("#123456".to_string()))
        .unwrap();
    app.set_icons_for_selection(vec!["star".to_string()])
        .unwrap();
    app.set_text_color_for_selection(Some("#C0392B".to_string()))
        .unwrap();
    app.set_font_scale_for_selection(Some(1.2)).unwrap();

    // 目标：先给一套完全不同的形状与填充
    app.select(target).unwrap();
    app.set_shape_of_selection(NodeShape::Diamond).unwrap();
    app.set_fill_for_selection(Some("#EEEEEE".to_string()))
        .unwrap();

    let brush = app.format_brush_of(source).unwrap();
    app.paint_format(&[target], &brush, FormatScope::Text)
        .unwrap();
    let painted = app.document().topic(target).unwrap();
    assert_eq!(painted.shape, NodeShape::Diamond, "只刷文字不该改形状");
    assert_eq!(
        painted.style.fill.as_deref(),
        Some("#EEEEEE"),
        "填充保持不变"
    );
    assert!(painted.icons.is_empty(), "图标保持不变");
    assert_eq!(painted.style.text.as_deref(), Some("#C0392B"));
    assert_eq!(painted.style.font_scale, Some(1.2));

    app.handle_key(Key::Undo).unwrap();
    let restored = app.document().topic(target).unwrap();
    assert!(restored.style.text.is_none());
    assert!(restored.style.font_scale.is_none());
}

#[test]
fn view_epoch_moves_on_geometry_level_view_changes_only() {
    let mut app = MindMapApp::new("根");
    app.input_text("分支").unwrap();
    app.handle_key(Key::Tab).unwrap();

    let epoch = app.view_epoch();
    let revision = app.documents().revision();

    // 选中不改文档、也不改几何
    let branch = app.selected();
    app.select(app.document().root()).unwrap();
    assert_eq!(app.documents().revision(), revision, "选中不应换内容号");
    assert_eq!(app.view_epoch(), epoch, "选中不应换视图号");

    // 筛选、聚焦、骨架都会改几何
    app.set_filter(Some(")".to_owned()), None);
    let after_filter = app.view_epoch();
    assert_ne!(after_filter, epoch);
    app.set_focus(Some(branch)).unwrap();
    let after_focus = app.view_epoch();
    assert_ne!(after_focus, after_filter);
    app.set_layout_kind(LayoutKind::Down);
    assert_ne!(app.view_epoch(), after_focus);
    // 同一骨架再设一次不算变化
    let after_kind = app.view_epoch();
    app.set_layout_kind(LayoutKind::Down);
    assert_eq!(app.view_epoch(), after_kind);
}

#[test]
fn resource_template_keeps_version_placeholders() {
    // 版本号只从 CARGO_PKG_VERSION 来：模板里必须留占位符，写死具体版本就说明有人手改了
    let template = include_str!("../../app.rc");
    assert!(
        template.contains("__OM_VERSION_CSV__"),
        "FILEVERSION 要用占位符"
    );
    assert!(
        template.contains("__OM_VERSION_STR__"),
        "字符串版本要用占位符"
    );
    assert!(template.contains("IDI_ICON1 ICON"), "图标条目不能丢");
    assert!(template.contains("FileDescription"), "资源段要带文件说明");
}

#[test]
fn due_items_lists_overdue_and_upcoming_tasks_only() {
    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    let overdue = app.documents.insert_topic(root, "逾期").expect("child");
    app.documents
        .set_due(overdue, Some("2000-01-01".to_owned()))
        .expect("due");
    let soon = app.documents.insert_topic(root, "快到期").expect("child");
    app.documents
        .set_due(soon, Some("2026-12-05".to_owned()))
        .expect("due");
    let far = app.documents.insert_topic(root, "远期").expect("child");
    app.documents
        .set_due(far, Some("2027-06-01".to_owned()))
        .expect("due");
    let done = app.documents.insert_topic(root, "已完成").expect("child");
    app.documents
        .set_due(done, Some("2000-01-01".to_owned()))
        .expect("due");
    app.documents.set_progress(done, 100).expect("progress");
    let rows = app.due_items("2026-12-02", 7);
    assert_eq!(rows.len(), 2, "只报逾期与七天内：{rows:?}");
    assert!(rows.iter().any(|(id, ..)| *id == overdue));
    assert!(rows.iter().any(|(id, ..)| *id == soon));
    assert!(rows.iter().all(|(id, ..)| *id != far && *id != done));
}

#[test]
fn task_attrs_carry_milestone_and_deps_and_rows_expose_them() {
    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    let a = app.documents.insert_topic(root, "A").expect("a");
    let b = app.documents.insert_topic(root, "B").expect("b");
    let attrs = crate::TaskAttrs {
        milestone: true,
        deps: vec![a],
        ..crate::TaskAttrs::default()
    };
    app.set_task_attrs(b, attrs).expect("attrs");
    assert!(app.task_attrs(b).milestone);
    assert_eq!(app.task_attrs(b).deps, vec![a]);
    let rows = app.tree_rows();
    let row = rows.iter().find(|row| row.id == b).expect("row");
    assert!(row.milestone);
    assert_eq!(row.deps, vec![a]);
    // 里程碑与依赖进同一批撤销：一次撤销两项都回退
    app.documents.undo().expect("undo");
    assert!(!app.task_attrs(b).milestone);
    assert!(app.task_attrs(b).deps.is_empty());
}

#[test]
fn search_matches_attachment_names_and_mime() {
    let mut app = MindMapApp::new("项目");
    app.add_attachment(om_core::BinaryAsset::new(
        "报价单.txt",
        "text/plain",
        b"quote",
    ))
    .unwrap();

    let by_name = app.search("报价单");
    assert_eq!(by_name.len(), 1);
    assert_eq!(by_name[0].id, app.document().root());

    let by_mime = app.search("text/plain");
    assert_eq!(by_mime.len(), 1, "MIME 也应能搜到");

    app.set_image_for_selection(Some(om_core::BinaryAsset {
        name: "dot.png".to_owned(),
        mime: "image/png".to_owned(),
        data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==".to_owned(),
        width: Some(1),
        height: Some(1),
    }))
    .unwrap();
    let stats = app.stats();
    assert_eq!(stats.attachments, 1);
    assert_eq!(stats.attachment_bytes, 5);
    assert_eq!(stats.images, 1);
    let by_image = app.search("dot.png");
    assert_eq!(by_image.len(), 1, "图片名也应能搜到");
}

#[test]
fn attachment_weight_warns_only_above_threshold() {
    let stats = DocStats {
        attachment_bytes: ATTACHMENT_HEAVY_BYTES,
        ..DocStats::default()
    };
    assert_eq!(
        stats.attachment_weight(),
        AttachmentWeight::Normal,
        "正好 8 MB 还不算超"
    );
    let stats = DocStats {
        attachment_bytes: ATTACHMENT_HEAVY_BYTES + 1,
        ..DocStats::default()
    };
    assert_eq!(
        stats.attachment_weight(),
        AttachmentWeight::Heavy,
        "超过 8 MB 要提示"
    );
    let stats = DocStats {
        attachment_bytes: ATTACHMENT_VERY_HEAVY_BYTES,
        ..DocStats::default()
    };
    assert_eq!(
        stats.attachment_weight(),
        AttachmentWeight::Heavy,
        "正好 32 MB 仍是偏大一级"
    );
    let stats = DocStats {
        attachment_bytes: ATTACHMENT_VERY_HEAVY_BYTES + 1,
        ..DocStats::default()
    };
    assert_eq!(
        stats.attachment_weight(),
        AttachmentWeight::VeryHeavy,
        "超过 32 MB 要建议拆分"
    );
}
