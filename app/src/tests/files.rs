//! 文件与导出用例：脏标记、历史回滚、自动保存、打开导入与导出。

use super::*;
#[test]
fn edits_mark_dirty_and_save_clears_it() {
    let dir = TempDir::new("dirty");
    let mut app = MindMapApp::new("草稿");
    assert!(!app.is_dirty());
    assert!(matches!(app.save(), Err(AppError::NoSavePath)));

    app.input_text("改了标题").unwrap();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("新分支").unwrap();
    assert!(app.is_dirty());

    let path = dir.join("draft.omd");
    let report = app.save_to(&path).unwrap();
    assert_eq!(report.topic_count, 2);
    assert!(!app.is_dirty());
    assert_eq!(app.current_path(), Some(path.as_path()));

    // 保存后再无改动，重复 tick 不应产生自动保存
    app.enable_autosave(&dir.path, "draft", Duration::from_secs(1));
    assert_eq!(app.tick_autosave(Instant::now()).unwrap(), None);

    let reopened = MindMapApp::from_document(om_io::load_document(&path).unwrap().document);
    assert_eq!(reopened.document(), app.document());
}

#[test]
fn history_snapshot_rolls_back_to_previous_document() {
    let dir = TempDir::new("history");
    let mut app = MindMapApp::new("原始标题");
    app.enable_history(&dir.path, "draft");

    let path = dir.join("draft.omd");
    app.save_to(&path).unwrap();

    let root = app.document().root();
    app.rename_topic(root, "改后的标题".to_string()).unwrap();
    assert_eq!(app.document().topic(root).unwrap().title, "改后的标题");

    let snapshots = app.history_list().unwrap();
    assert_eq!(snapshots.len(), 1);
    app.rollback_history(&snapshots[0].path).unwrap();
    assert_eq!(app.document().topic(root).unwrap().title, "原始标题");
    assert!(app.is_dirty());
}

#[test]
fn autosave_writes_after_interval_and_recovers_after_crash() {
    let dir = TempDir::new("autosave");
    let mut app = MindMapApp::new("未保存的文档");
    app.enable_autosave(&dir.path, "crash-test", Duration::from_secs(30));
    app.handle_key(Key::Tab).unwrap();
    app.input_text("崩溃前输入").unwrap();
    app.commit_edit().unwrap();

    let start = Instant::now();
    let written = app
        .tick_autosave(start)
        .unwrap()
        .expect("首次脏 tick 立即写盘，尽早保护未保存内容");
    assert!(written.exists());
    assert_eq!(
        app.tick_autosave(start + Duration::from_secs(1)).unwrap(),
        None,
        "未到间隔不重复写"
    );
    assert!(app
        .tick_autosave(start + Duration::from_secs(31))
        .unwrap()
        .is_some());

    // 模拟崩溃：丢掉当前 app，用新实例恢复
    let mut restarted = MindMapApp::new("空");
    restarted.enable_autosave(&dir.path, "crash-test", Duration::from_secs(30));
    let recovered = restarted
        .recover_autosave()
        .unwrap()
        .expect("应能读到自动保存文件");
    assert_eq!(&recovered.document, app.document());
    assert!(recovered.document.topic_count() == 2);

    restarted.clear_autosave().unwrap();
    assert!(restarted.recover_autosave().unwrap().is_none());
}

#[test]
fn open_replaces_document_and_resets_undo_history() {
    let dir = TempDir::new("open");
    let path = dir.join("source.omd");

    let mut source = MindMapApp::new("外部文档");
    source.handle_key(Key::Tab).unwrap();
    source.input_text("已有内容").unwrap();
    source.save_to(&path).unwrap();
    let expected = source.document().clone();

    let mut target = MindMapApp::new("别的文档");
    target.handle_key(Key::Tab).unwrap();
    assert_eq!(target.documents().undo_len(), 1);

    let loaded = target.open(&path).unwrap();
    assert_eq!(loaded.container, om_io::Container::Omind);
    assert_eq!(target.document(), &expected);
    assert_eq!(target.selected(), expected.root());
    assert_eq!(target.documents().undo_len(), 0);
    assert!(!target.is_dirty());
    assert_eq!(target.current_path(), Some(path.as_path()));
    assert!(!target.handle_key(Key::Undo).is_err());
    assert_eq!(target.document(), &expected, "打开后不应撤销到上一个文件");
}

#[test]
fn import_replaces_document_and_leaves_no_save_path() {
    let dir = TempDir::new("import");
    let path = dir.join("outline.md");
    std::fs::write(&path, "# 导入根\n## 分支\n").unwrap();

    let mut app = MindMapApp::new("原标题");
    app.handle_key(Key::Tab).unwrap();
    assert_eq!(app.import(&path).unwrap(), 2);

    let root = app.document().root();
    assert_eq!(app.document().topic(root).unwrap().title, "导入根");
    assert_eq!(app.selected(), root);
    assert!(app.current_path().is_none());
    assert!(app.is_dirty());
    assert_eq!(app.documents().undo_len(), 0);
    assert_eq!(app.selection().len(), 1);
}

#[test]
fn export_markdown_and_opml_write_current_document() {
    let dir = TempDir::new("export");
    let mut app = MindMapApp::new("规划");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("阶段一").unwrap();
    app.commit_edit().unwrap();

    let markdown = dir.join("plan.md");
    let opml = dir.join("plan.opml");
    assert_eq!(app.export_markdown(&markdown).unwrap(), 2);
    assert_eq!(app.export_opml(&opml).unwrap(), 2);

    let markdown_text = std::fs::read_to_string(&markdown).unwrap();
    assert!(markdown_text.starts_with("# 规划\n"));
    assert!(markdown_text.contains("## 阶段一"));
    let opml_text = std::fs::read_to_string(&opml).unwrap();
    assert!(opml_text.contains("<outline text=\"规划\">"));
    assert!(opml_text.contains("<outline text=\"阶段一\"/>"));

    // 导出不应把文档标记成已保存，也不应改变保存路径
    assert!(app.is_dirty());
    assert!(app.current_path().is_none());
    assert_eq!(app.suggested_file_name_with("md"), "规划.md");
}

#[test]
fn node_meta_edit_is_single_undo_and_exported() {
    let dir = TempDir::new("meta");
    let mut app = MindMapApp::new("根");
    app.handle_key(Key::Tab).unwrap();
    app.input_text("分支").unwrap();
    app.commit_edit().unwrap();
    let child = app.selected();
    let undo_before = app.documents().undo_len();

    let meta = NodeMeta {
        notes: "第一行\n第二行".to_owned(),
        markers: vec!["star".to_owned()],
        labels: vec!["重要".to_owned(), "待办".to_owned()],
        hyperlink: Some("https://example.com".to_owned()),
        speaker_notes: "开场先讲结论".to_owned(),
        checklist: vec![
            om_core::CheckItem::new("写稿"),
            om_core::CheckItem {
                text: "彩排".to_owned(),
                done: true,
            },
        ],
        table: Some(om_core::Table::new(vec![
            vec!["阶段".to_owned(), "日期".to_owned()],
            vec!["彩排".to_owned(), "周五".to_owned()],
        ])),
    };
    app.set_node_meta(child, meta.clone()).unwrap();
    assert_eq!(app.node_meta(child), meta);
    // 五项修改合并成一次撤销
    assert_eq!(app.documents().undo_len(), undo_before + 1);
    assert!(app.is_dirty());

    let path = dir.join("meta.md");
    app.export_markdown(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("`重要` `待办`"));
    assert!(text.contains("> 第一行"));
    assert!(text.contains("> 第二行"));
    assert!(text.contains("[链接](https://example.com)"));

    app.handle_key(Key::Undo).unwrap();
    assert_eq!(app.node_meta(child), NodeMeta::default());
    app.handle_key(Key::Redo).unwrap();
    assert_eq!(
        app.node_meta(child).labels,
        vec!["重要".to_owned(), "待办".to_owned()]
    );

    // 带标记/标签的节点在布局里比普通节点更宽更高
    let decorated = app.layout().unwrap().node(child).unwrap().rect;
    let mut plain = MindMapApp::new("根");
    plain.handle_key(Key::Tab).unwrap();
    plain.input_text("分支").unwrap();
    plain.commit_edit().unwrap();
    let plain_child = plain.selected();
    let plain_rect = plain.layout().unwrap().node(plain_child).unwrap().rect;
    assert!(decorated.width > plain_rect.width);
}

#[test]
fn export_scope_limits_topics() {
    let mut app = MindMapApp::new("根");
    let root = app.document().root();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("分支").unwrap();
    app.commit_edit().unwrap();
    let branch = app.selected();
    app.handle_key(Key::Tab).unwrap();
    app.input_text("叶子").unwrap();
    app.commit_edit().unwrap();
    let leaf = app.selected();
    app.select(root).unwrap();

    assert!(app.export_topics(ExportScope::Whole).is_none());

    app.select(branch).unwrap();
    let scoped = app.export_topics(ExportScope::Branch).unwrap();
    assert!(scoped.contains(&branch));
    assert!(scoped.contains(&leaf));
    assert!(!scoped.contains(&root));

    let only = app.export_topics(ExportScope::Selection).unwrap();
    assert_eq!(only.len(), 1);
    assert!(only.contains(&branch));
}

#[test]
fn recovered_file_content_keeps_its_path_and_is_dirty() {
    // 崩溃恢复的语义：内容换成自动保存那一版，但文件路径不变（Ctrl+S 写回原位），
    // 且必须置脏——磁盘上还是旧的，用户得知道这份东西没落盘。
    let directory = TempDir::new("recover-path");
    let path = directory.join("规划.omd");
    let mut app = MindMapApp::new("中心主题");
    app.save_to(&path).expect("save original");
    assert!(app.current_path().is_some());

    // 模拟"崩溃前自动保存的那一版"：多了一条子题
    let mut crashed = MindMapApp::new("中心主题");
    crashed.input_text("中心主题").unwrap();
    crashed.handle_key(Key::Tab).unwrap();
    crashed.input_text("恢复出来的子题").unwrap();
    let autosave = directory.join("autosave.omd");
    crashed.save_to(&autosave).unwrap();
    let loaded = om_io::load_document(&autosave).unwrap();
    app.adopt_recovered(loaded);

    assert_eq!(app.current_path(), Some(path.as_path()));
    assert!(app.is_dirty());
    assert_eq!(app.document().topic_count(), 2);
}

#[test]
fn repeated_saves_do_not_duplicate_history() {
    let dir = TempDir::new("history-dedupe");
    let mut app = MindMapApp::new("去重");
    app.enable_history(&dir.path, "draft");
    let path = dir.join("draft.omd");
    // 内容没变的连续保存只留一份快照
    app.save_to(&path).unwrap();
    app.save_to(&path).unwrap();
    app.save_to(&path).unwrap();
    assert_eq!(
        app.history_list().unwrap().len(),
        1,
        "同一内容重复保存不该追加快照"
    );

    let root = app.document().root();
    app.rename_topic(root, "改过".to_owned()).unwrap();
    app.save_to(&path).unwrap();
    assert_eq!(app.history_list().unwrap().len(), 2, "内容变了必须新落一份");

    // 撤销回到旧内容也是一次真实变化，照常快照
    app.handle_key(Key::Undo).unwrap();
    app.save_to(&path).unwrap();
    assert_eq!(app.history_list().unwrap().len(), 3);
}
