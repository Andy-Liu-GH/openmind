use super::*;
use om_core::DocumentEditor;
use std::path::PathBuf;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("om-io-{label}-{stamp}"));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn sample_document() -> Document {
    let mut editor = DocumentEditor::new("中心主题");
    let root = editor.document().root();
    let branch = editor.insert_topic(root, "分支一").unwrap();
    editor.insert_topic(root, "分支二").unwrap();
    editor.insert_topic(branch, "叶子").unwrap();
    editor.set_collapsed(branch, true).unwrap();
    editor.document().clone()
}

#[test]
fn omind_round_trip_preserves_structure_and_ids() {
    let dir = TempDir::new("roundtrip");
    let path = dir.join("sample.omind");
    let original = sample_document();

    let report = save_document(&path, &original).unwrap();
    assert_eq!(report.container, Container::Omind);
    assert!(report.bytes > 0);
    assert!(path.starts_with(&dir.path));

    let loaded = load_document(&path).unwrap();
    assert_eq!(loaded.container, Container::Omind);
    assert_eq!(loaded.document, original);
    assert_eq!(loaded.document.root(), original.root());
    assert_eq!(loaded.document.topic_count(), 4);
    assert!(loaded.document.topic(original.root()).is_some());
    let manifest = loaded.manifest.expect("manifest present");
    assert_eq!(manifest.format, FORMAT_NAME);
    assert_eq!(manifest.format_version, FORMAT_VERSION);
    assert_eq!(manifest.topic_count, 4);
}

#[test]
fn floating_topics_survive_round_trip() {
    let dir = TempDir::new("floating");
    let path = dir.join("floating.omind");
    let mut editor = DocumentEditor::new("中心主题");
    let floating = editor.insert_floating("浮动主题", [880.0, -120.0]).unwrap();
    editor.insert_topic(floating, "浮动子节点").unwrap();
    let original = editor.document().clone();

    save_document(&path, &original).unwrap();
    let loaded = load_document(&path).unwrap();
    assert_eq!(loaded.document, original);
    let topic = loaded.document.topic(floating).expect("floating topic");
    assert_eq!(topic.position, Some([880.0, -120.0]));
    assert_eq!(loaded.document.floating_roots().count(), 1);
    assert!(loaded.document.is_floating(floating));
}

#[test]
fn plain_json_is_written_and_read_back() {
    let dir = TempDir::new("plain");
    let path = dir.join("sample.json");
    let original = sample_document();

    let report = save_json_document(&path, &original).unwrap();
    assert_eq!(report.container, Container::PlainJson);
    assert!(path.exists());

    let loaded = load_document(&path).unwrap();
    assert_eq!(loaded.container, Container::PlainJson);
    assert_eq!(loaded.document, original);
    assert!(loaded.manifest.is_none());
}

#[test]
fn encrypted_round_trip_restores_document() {
    let dir = TempDir::new("encrypted");
    let path = dir.join("secret.omind");
    let original = sample_document();

    let report = save_document_encrypted(&path, &original, "correct horse").unwrap();
    assert_eq!(report.container, Container::Encrypted);
    let raw = fs::read(&path).unwrap();
    assert!(raw.starts_with(&ENC_MAGIC));
    assert_eq!(classify(&raw), Container::Encrypted);

    let loaded = load_document_encrypted(&path, "correct horse").unwrap();
    assert_eq!(loaded.container, Container::Encrypted);
    assert_eq!(loaded.document, original);

    // 错误口令必须被 GCM 认证拦下，不能解出半成品。
    let wrong = load_document_encrypted(&path, "wrong password");
    assert!(wrong.is_err());
    // 未走密码入口直接打开加密文件，应得到明确提示。
    assert!(load_document(&path).is_err());
}

#[test]
fn history_snapshots_list_descending_and_restore() {
    let dir = TempDir::new("history");
    let store = HistoryStore::new(dir.join("snapshots"));
    let first = sample_document();
    store.push(&first, "0.1.0").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2));
    let second = Document::new("修改后的中心");
    store.push(&second, "0.1.0").unwrap();

    let list = store.list().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].topic_count, second.topic_count());
    assert_eq!(list[1].topic_count, first.topic_count());

    let restored = store.restore(&list[1].path).unwrap();
    assert_eq!(restored, first);
}

#[test]
fn history_prunes_beyond_keep_limit() {
    let dir = TempDir::new("history-prune");
    let store = HistoryStore::new(dir.join("snapshots"));
    let document = sample_document();
    for _ in 0..(HISTORY_KEEP + 2) {
        std::thread::sleep(std::time::Duration::from_millis(1));
        store.push(&document, "0.1.0").unwrap();
    }
    assert_eq!(store.list().unwrap().len(), HISTORY_KEEP);
}

#[test]
fn legacy_document_without_style_gets_default_appearance() {
    let dir = TempDir::new("legacy-style");
    let source = dir.join("old.json");
    // 老文件：没有 style 字段，也不带任何样式覆盖
    let legacy = serde_json::json!({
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
    });
    fs::write(&source, serde_json::to_vec(&legacy).unwrap()).unwrap();

    let loaded = load_document(&source).unwrap();
    assert_eq!(*loaded.document.style(), om_core::DocumentStyle::modern());

    // 已经有样式的文档原样保留，不会被迁移覆盖
    let styled = Document::new("根");
    let path = dir.join("styled.json");
    save_json_document(&path, &styled).unwrap();
    let reloaded = load_document(&path).unwrap();
    assert_eq!(*reloaded.document.style(), om_core::DocumentStyle::modern());
}

#[test]
fn unknown_fields_survive_load_and_save() {
    let dir = TempDir::new("forward");
    let source = dir.join("future.json");
    let legacy = serde_json::json!({
        "root": 1,
        "next_id": 3,
        "topics": {
            "1": {
                "id": 1,
                "title": "根",
                "parent": null,
                "children": [2],
                "collapsed": false,
                "futureFlag": {"nested": 1},
                "futureText": "保留我"
            },
            "2": {
                "id": 2,
                "title": "子",
                "parent": 1,
                "children": [],
                "collapsed": false
            }
        },
        "futureDocField": [1, 2, 3]
    });
    fs::write(&source, serde_json::to_vec(&legacy).unwrap()).unwrap();

    let loaded = load_document(&source).unwrap();
    assert_eq!(
        loaded
            .document
            .topic_extra(TopicId(1))
            .unwrap()
            .get("futureText"),
        Some(&serde_json::json!("保留我"))
    );
    assert_eq!(
        loaded.document.extra().get("futureDocField"),
        Some(&serde_json::json!([1, 2, 3]))
    );

    let target = dir.join("resaved.omind");
    save_document(&target, &loaded.document).unwrap();
    let reloaded = load_document(&target).unwrap();
    let topic_extra = reloaded.document.topic_extra(TopicId(1)).unwrap();
    assert_eq!(
        topic_extra.get("futureFlag"),
        Some(&serde_json::json!({"nested": 1}))
    );
    assert_eq!(
        reloaded.document.extra().get("futureDocField"),
        Some(&serde_json::json!([1, 2, 3]))
    );
    assert_eq!(reloaded.document, loaded.document);
}

#[test]
fn newer_format_version_is_rejected() {
    let dir = TempDir::new("version");
    let path = dir.join("future.omind");
    let manifest = serde_json::json!({
        "format": FORMAT_NAME,
        "format_version": FORMAT_VERSION + 1,
        "app_version": "9.9.9",
        "saved_at_unix_ms": 0,
        "root": 1,
        "topic_count": 1
    });
    let content = serde_json::json!({
        "root": 1,
        "next_id": 2,
        "topics": {"1": {"id": 1, "title": "根", "parent": null, "children": [], "collapsed": false}}
    });
    {
        let file = fs::File::create(&path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer.start_file(MANIFEST_ENTRY, stored()).unwrap();
        writer
            .write_all(&serde_json::to_vec(&manifest).unwrap())
            .unwrap();
        writer.start_file(CONTENT_ENTRY, stored()).unwrap();
        writer
            .write_all(&serde_json::to_vec(&content).unwrap())
            .unwrap();
        writer.finish().unwrap();
    }
    assert!(matches!(
        load_document(&path),
        Err(IoError::UnsupportedVersion { .. })
    ));
}

#[test]
fn broken_structure_is_rejected() {
    let dir = TempDir::new("broken");
    let path = dir.join("broken.json");
    let broken = serde_json::json!({
        "root": 1,
        "next_id": 3,
        "topics": {
            "1": {"id": 1, "title": "根", "parent": null, "children": [7], "collapsed": false},
            "2": {"id": 2, "title": "孤立", "parent": 1, "children": [], "collapsed": false}
        }
    });
    fs::write(&path, serde_json::to_vec(&broken).unwrap()).unwrap();
    assert!(matches!(
        load_document(&path),
        Err(IoError::InvalidDocument(_))
    ));
}

#[test]
fn stale_next_id_is_repaired_on_load() {
    let dir = TempDir::new("nextid");
    let path = dir.join("stale.json");
    let stale = serde_json::json!({
        "root": 1,
        "next_id": 1,
        "topics": {
            "1": {"id": 1, "title": "根", "parent": null, "children": [5], "collapsed": false},
            "5": {"id": 5, "title": "子", "parent": 1, "children": [], "collapsed": false}
        }
    });
    fs::write(&path, serde_json::to_vec(&stale).unwrap()).unwrap();
    let loaded = load_document(&path).unwrap().document;
    let mut editor = DocumentEditor::from_document(loaded);
    let new_id = editor.insert_topic(TopicId(1), "新增").unwrap();
    assert!(new_id.0 > 5);
    assert_eq!(editor.document().topic_count(), 3);
}

#[test]
fn saving_over_existing_file_replaces_it() {
    let dir = TempDir::new("overwrite");
    let path = dir.join("same.omind");
    save_document(&path, &Document::new("第一版")).unwrap();
    let original = sample_document();
    save_document(&path, &original).unwrap();

    let loaded = load_document(&path).unwrap();
    assert_eq!(loaded.document, original);
    assert!(!dir.join("same.omind.tmp").exists());
}

#[test]
fn autosave_writes_only_when_dirty_and_due() {
    let dir = TempDir::new("autosave");
    let store = AutosaveStore::new(&dir.path, "document:1/草稿");
    assert!(store.path().ends_with("document_1_草稿.autosave.omd"));
    let original = sample_document();
    let mut autosave = Autosave::new(store, std::time::Duration::from_secs(5));
    let start = std::time::Instant::now();

    assert_eq!(autosave.tick(&original, false, start).unwrap(), None);
    let first = autosave.tick(&original, true, start).unwrap();
    assert!(first.is_some(), "脏文档首次 tick 应立即写盘");
    assert_eq!(
        autosave.tick(&original, true, start).unwrap(),
        None,
        "未到间隔不重复写"
    );

    let later = start + std::time::Duration::from_secs(6);
    assert!(autosave.tick(&original, true, later).unwrap().is_some());
    assert_eq!(autosave.tick(&original, false, later).unwrap(), None);
}

#[test]
fn autosave_recovers_latest_and_clears() {
    let dir = TempDir::new("recover");
    let store = AutosaveStore::new(&dir.path, "recovery");
    let mut autosave = Autosave::new(store, std::time::Duration::from_secs(1));
    assert!(autosave.recover().unwrap().is_none());

    let mut editor = DocumentEditor::new("崩溃前的文档");
    let root = editor.document().root();
    editor.insert_topic(root, "未保存的分支").unwrap();
    let document = editor.document().clone();
    autosave
        .tick(&document, true, std::time::Instant::now())
        .unwrap();

    let recovered = autosave.recover().unwrap().expect("恢复文件存在");
    assert_eq!(recovered.document, document);
    assert_eq!(recovered.manifest.unwrap().format, FORMAT_NAME);

    autosave.clear().unwrap();
    assert!(autosave.recover().unwrap().is_none());
    autosave.clear().unwrap();
}

#[test]
fn corrupt_autosave_is_reported_not_silently_ignored() {
    let dir = TempDir::new("corrupt");
    let store = AutosaveStore::new(&dir.path, "broken");
    fs::create_dir_all(&dir.path).unwrap();
    fs::write(store.path(), b"PK\x03\x04not a real zip").unwrap();
    assert!(store.latest().is_err());
}

#[test]
fn recent_list_keeps_newest_first_deduped_and_capped() {
    let dir = TempDir::new("recent");
    let store = dir.join("recent.json");
    let mut recent = RecentList::new(&store);
    assert_eq!(recent.load().unwrap(), &[] as &[PathBuf]);

    for index in 0..(MAX_RECENT + 3) {
        recent
            .record(dir.path.join(format!("file-{index}.omind")))
            .unwrap();
    }
    assert_eq!(recent.files().len(), MAX_RECENT);
    assert_eq!(
        recent.files()[0],
        dir.path.join(format!("file-{}.omind", MAX_RECENT + 2)),
        "最新的排最前"
    );

    // 重复记录同一个文件只保留一份，并提到最前
    recent.record(dir.join("file-5.omind")).unwrap();
    assert_eq!(
        recent
            .files()
            .iter()
            .filter(|path| path.ends_with("file-5.omind"))
            .count(),
        1
    );
    assert_eq!(recent.files()[0], dir.join("file-5.omind"));

    // 重新载入读到同样的顺序
    let mut reloaded = RecentList::new(&store);
    reloaded.load().unwrap();
    assert_eq!(reloaded.files(), recent.files());

    reloaded.clear().unwrap();
    assert!(reloaded.files().is_empty());
    let mut empty = RecentList::new(&store);
    assert!(empty.load().unwrap().is_empty());
}

#[test]
fn recent_list_prunes_missing_files() {
    let dir = TempDir::new("recent-prune");
    let store = dir.join("recent.json");
    let existing = dir.join("kept.omind");
    fs::write(&existing, b"{}").unwrap();
    let missing = dir.join("gone.omind");

    let mut recent = RecentList::new(&store);
    recent.record(&existing).unwrap();
    recent.record(&missing).unwrap();
    assert_eq!(recent.files().len(), 2);

    assert_eq!(recent.prune_missing().unwrap(), 1);
    assert_eq!(recent.files(), std::slice::from_ref(&existing));

    let mut reloaded = RecentList::new(&store);
    reloaded.load().unwrap();
    assert_eq!(reloaded.files(), std::slice::from_ref(&existing));
}

#[test]
fn corrupt_recent_list_is_an_error_not_a_panic() {
    let dir = TempDir::new("recent-broken");
    let store = dir.join("recent.json");
    fs::write(&store, b"not json").unwrap();
    let mut recent = RecentList::new(&store);
    assert!(recent.load().is_err());
}

#[test]
fn file_stem_sanitizer_keeps_readable_characters() {
    assert_eq!(sanitize_file_stem("产品规划 v2"), "产品规划_v2");
    assert_eq!(sanitize_file_stem("a/b:c*d"), "a_b_c_d");
    assert_eq!(sanitize_file_stem(""), "untitled");
    assert_eq!(sanitize_file_stem("///"), "___");
}

#[test]
fn saved_json_declares_schema_version_and_rejects_newer_files() {
    // 写出：纯 JSON 顶层必须带 schemaVersion，读到后不落进文档模型
    let document = Document::new("中心主题");
    let value = serde_json::to_value(&document).expect("serialize");
    assert!(
        value.get("schemaVersion").is_none(),
        "文档模型自己不带版本字段"
    );
    let path = std::env::temp_dir().join("omind-schema-check.json");
    save_json_document(&path, &document).expect("save json");
    let text = std::fs::read_to_string(&path).expect("read json");
    let parsed: serde_json::Value = serde_json::from_str(&text).expect("parse json");
    assert_eq!(
        parsed
            .get("schemaVersion")
            .and_then(serde_json::Value::as_u64),
        Some(FORMAT_VERSION as u64)
    );
    let loaded = load_document(&path).expect("load json");
    assert_eq!(*loaded.document.style(), om_core::DocumentStyle::modern());
    let _ = std::fs::remove_file(&path);

    // 读到更高版本：拒绝，而不是按旧结构硬解
    let mut newer = parsed.clone();
    newer["schemaVersion"] = serde_json::json!(FORMAT_VERSION + 1);
    let bytes = serde_json::to_vec(&newer).expect("encode");
    match parse_bytes(&bytes) {
        Err(IoError::UnsupportedVersion { found, supported }) => {
            assert_eq!(found, FORMAT_VERSION + 1);
            assert_eq!(supported, FORMAT_VERSION);
        }
        other => panic!("更高版本应被拒绝，实际 {other:?}"),
    }

    // 没有版本字段的旧 JSON：按 0 处理，照常读
    newer
        .as_object_mut()
        .expect("object")
        .remove("schemaVersion");
    let legacy = serde_json::to_vec(&newer).expect("encode");
    assert!(parse_bytes(&legacy).is_ok(), "缺版本字段的旧文件必须能打开");
}

#[test]
fn xmind_metadata_carries_cargo_version() {
    let dir = std::env::temp_dir().join("OpenMindXmindVersion");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("version.xmind");
    let mut editor = DocumentEditor::new("根");
    editor.insert_topic(editor.document().root(), "子").unwrap();
    crate::xmind::export_xmind(&path, editor.document()).unwrap();

    let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut metadata = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("metadata.json").unwrap(),
        &mut metadata,
    )
    .unwrap();
    assert!(
        metadata.contains(env!("CARGO_PKG_VERSION")),
        "metadata.json 里的版本应跟 Cargo 一致：{metadata}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn xmind_image_round_trip_keeps_resource_and_node_ref() {
    let dir = std::env::temp_dir().join("OpenMindXmindImage");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("image.xmind");
    let mut editor = DocumentEditor::new("根");
    let child = editor.insert_topic(editor.document().root(), "图").unwrap();
    // 1x1 透明 PNG（标准 base64），只为验证资源搬运，不校验像素
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    editor
        .set_image(
            child,
            Some(om_core::BinaryAsset {
                name: "dot.png".to_owned(),
                mime: "image/png".to_owned(),
                data: png.to_owned(),
                width: Some(1),
                height: Some(1),
            }),
        )
        .unwrap();
    crate::xmind::export_xmind(&path, editor.document()).unwrap();

    let resource_count = {
        let archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let names: Vec<String> = archive.file_names().map(str::to_owned).collect();
        names
            .iter()
            .filter(|name| name.starts_with("resources/") && name.ends_with(".png"))
            .count()
    };
    assert_eq!(resource_count, 1, "图片应作为 resources/ 条目落进包里");

    let imported = crate::xmind::import_xmind(&path).unwrap();
    let topic = imported
        .topics()
        .find(|topic| topic.title == "图")
        .expect("图节点");
    let image = topic.image.as_ref().expect("图片应读回");
    assert_eq!(image.data, png, "图片字节应原样往返");
    assert_eq!(image.mime, "image/png");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn default_topic_fields_are_not_written() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor.insert_topic(root, "子").unwrap();
    let json = crate::document_json(editor.document(), false).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
    let topics = value.get("topics").and_then(|it| it.as_object()).unwrap();
    for (id, topic) in topics {
        for key in ["collapsed", "shape", "priority", "progress"] {
            assert!(
                topic.get(key).is_none(),
                "节点 {id} 的默认字段 {key} 不该写进 json：{topic}"
            );
        }
    }
    // 省略字段后仍要能读回同一棵树
    let back = crate::parse_bytes(&json).unwrap();
    assert_eq!(
        back.document.topic_count(),
        editor.document().topic_count(),
        "省略默认字段后读回的节点数必须一致"
    );
    assert_eq!(
        back.document.root(),
        editor.document().root(),
        "根节点编号必须一致"
    );
}

#[test]
fn failed_save_leaves_no_temp_file_behind() {
    let dir = TempDir::new("save-failure");
    let document = sample_document();
    // 目标路径先占成一个目录：rename 文件盖目录必失败，用来走"最终失败"分支
    let blocked = dir.join("blocked.omind");
    fs::create_dir_all(&blocked).expect("create blocking dir");
    let temporary = temporary_path(&blocked);
    let result = save_document(&blocked, &document);
    assert!(result.is_err(), "覆盖目录应当失败");
    assert!(
        !temporary.exists(),
        "失败后不能把 {} 留在用户目录里",
        temporary.display()
    );
}

#[test]
fn commit_temp_replaces_existing_file_and_drops_temp() {
    let dir = TempDir::new("commit-temp");
    let document = sample_document();
    let path = dir.join("目标.omind");
    save_document(&path, &document).expect("first save");
    save_document(&path, &document).expect("second save");
    assert!(!temporary_path(&path).exists());
    assert!(path.exists());
}

#[test]
fn default_extension_is_omd_and_legacy_suffix_still_loads() {
    assert_eq!(EXTENSION, "omd");
    let dir = TempDir::new("legacy-suffix");
    let document = sample_document();
    let path = dir.join(format!("旧版.{}", LEGACY_EXTENSIONS[0]).as_str());
    save_document(&path, &document).expect("save legacy name");
    let loaded = load_document(&path).expect("legacy suffix load");
    assert_eq!(loaded.document, document);
    assert!(path.to_string_lossy().ends_with(".omind"));
}

#[test]
fn legacy_autosave_file_is_recovered_and_cleared() {
    let dir = TempDir::new("legacy-autosave");
    let key = "legacy";
    let document = sample_document();
    let legacy = dir.join(format!("{key}.autosave.{}", LEGACY_EXTENSIONS[0]).as_str());
    save_document(&legacy, &document).expect("write legacy autosave");
    let store = AutosaveStore::new(dir.path.clone(), key);
    let recovered = store.latest().expect("latest").expect("recovered");
    assert_eq!(recovered.document, document);
    store.clear().expect("clear");
    assert!(!legacy.exists(), "清理时要连旧后缀的自动保存一起删");
}

#[test]
fn markdown_round_trip_keeps_node_image() {
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let mut editor = om_core::DocumentEditor::new("根");
    editor
        .set_image(
            editor.document().root(),
            Some(om_core::BinaryAsset {
                name: "dot.png".to_owned(),
                mime: "image/png".to_owned(),
                data: png.to_owned(),
                width: Some(1),
                height: Some(1),
            }),
        )
        .unwrap();
    let markdown = export_markdown(editor.document());
    assert!(
        markdown.contains("![图片](data:image/png;base64,"),
        "Markdown 要内嵌图片：{markdown}"
    );

    let imported = import_markdown(&markdown).unwrap();
    let image = imported
        .topic(imported.root())
        .and_then(|topic| topic.image.as_ref())
        .expect("导入后图片不能丢");
    assert_eq!(image.mime, "image/png");
    assert_eq!(image.data, png);
    assert_eq!((image.width, image.height), (Some(1), Some(1)));
}
