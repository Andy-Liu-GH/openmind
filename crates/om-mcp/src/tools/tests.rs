//! 工具层测试：建树、增删改、互转、缓存新鲜度、字节级搜索。
//!
//! 另有一个 `#[ignore]` 的性能基线：`cargo test -p om-mcp --release -- --ignored --nocapture`。

use super::read::contains_fold;
use super::*;
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("om-mcp-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时目录");
    dir
}

#[test]
fn build_tree_then_outline() {
    let dir = temp_dir("tree");
    let path = dir.join("a.omd");
    let created = call(
        "openmind_build_tree",
        &json!({
            "path": path.display().to_string(),
            "title": "项目",
            "children": [
                { "title": "需求", "children": [ { "title": "访谈" }, { "title": "问卷" } ] },
                { "title": "开发", "notes": "含联调" }
            ]
        }),
    )
    .expect("建树成功");
    assert!(created.contains("4 棵子树"));
    let text = call(
        "openmind_outline",
        &json!({ "path": path.display().to_string(), "max_depth": 8, "include_notes": true }),
    )
    .expect("读大纲");
    assert!(text.contains("需求"));
    assert!(text.contains("访谈"));
    assert!(text.contains("共 5 个节点"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn add_update_delete_roundtrip() {
    let dir = temp_dir("edit");
    let path = dir.join("b.omd");
    call(
        "openmind_create",
        &json!({ "path": path.display().to_string(), "title": "根" }),
    )
    .expect("建文档");
    let added = call(
        "openmind_add_node",
        &json!({ "path": path.display().to_string(), "title": "子", "notes": "备注" }),
    )
    .expect("加节点");
    assert!(added.contains("#2"));
    call(
        "openmind_update_node",
        &json!({
            "path": path.display().to_string(),
            "node_id": 2,
            "title": "子2",
            "priority": 3,
            "progress": 40
        }),
    )
    .expect("改节点");
    let node = call(
        "openmind_read_node",
        &json!({ "path": path.display().to_string(), "node_id": 2 }),
    )
    .expect("读节点");
    assert!(node.contains("子2"));
    assert!(node.contains("40"));
    call(
        "openmind_delete_node",
        &json!({ "path": path.display().to_string(), "node_id": 2 }),
    )
    .expect("删节点");
    let info = call(
        "openmind_info",
        &json!({ "path": path.display().to_string() }),
    )
    .expect("概况");
    assert!(info.contains("\"topics\": 1"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn create_refuses_existing_file() {
    let dir = temp_dir("exist");
    let path = dir.join("c.omd");
    call(
        "openmind_create",
        &json!({ "path": path.display().to_string() }),
    )
    .expect("建文档");
    let again = call(
        "openmind_create",
        &json!({ "path": path.display().to_string() }),
    );
    assert!(again.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn markdown_import_and_export() {
    let dir = temp_dir("io");
    let md = dir.join("in.md");
    std::fs::write(&md, "# 根\n\n## 甲\n\n## 乙\n").expect("写 md");
    let omd = dir.join("out.omd");
    call(
        "openmind_import",
        &json!({
            "input_path": md.display().to_string(),
            "output_path": omd.display().to_string()
        }),
    )
    .expect("导入");
    assert!(omd.exists());
    let back = dir.join("back.md");
    call(
        "openmind_export",
        &json!({
            "path": omd.display().to_string(),
            "output_path": back.display().to_string()
        }),
    )
    .expect("导出");
    let text = std::fs::read_to_string(&back).expect("读回");
    assert!(text.contains("甲"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unknown_tool_is_an_error() {
    assert!(call("nope", &json!({})).is_err());
}

#[test]
fn tools_declare_mcp_annotations() {
    let tools = specs().as_array().expect("工具清单是数组");
    assert_eq!(tools.len(), 12);
    for tool in tools {
        let annotations = &tool["annotations"];
        for key in [
            "readOnlyHint",
            "destructiveHint",
            "idempotentHint",
            "openWorldHint",
        ] {
            assert!(
                annotations[key].is_boolean(),
                "{} 缺注解 {key}",
                tool["name"]
            );
        }
    }
}

#[test]
fn encrypted_document_round_trip() {
    let dir = temp_dir("enc");
    let path = dir.join("e.omd");
    let plain = path.display().to_string();
    call(
        "openmind_create",
        &json!({ "path": plain, "title": "密件", "password": "s3cret" }),
    )
    .expect("建加密文档");

    // 不给口令：读不出来
    let denied = call("openmind_outline", &json!({ "path": plain }));
    assert!(denied.is_err(), "没有口令不应该读得出来");

    let outline = call(
        "openmind_outline",
        &json!({ "path": plain, "password": "s3cret" }),
    )
    .expect("带口令读");
    assert!(outline.contains("密件"), "{outline}");

    call(
        "openmind_add_node",
        &json!({ "path": plain, "title": "子节点", "password": "s3cret" }),
    )
    .expect("写加密文档");
    let bytes = std::fs::read(&path).expect("读文件");
    assert!(
        bytes.starts_with(b"OMENC"),
        "写回后必须仍是加密容器，不能被明文覆盖"
    );

    let after = call(
        "openmind_outline",
        &json!({ "path": plain, "password": "s3cret" }),
    )
    .expect("再读");
    assert!(after.contains("子节点"), "{after}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn write_lock_blocks_concurrent_writer() {
    let dir = temp_dir("lock");
    let path = dir.join("l.omd");
    let plain = path.display().to_string();
    call("openmind_create", &json!({ "path": plain })).expect("建文档");

    let lock_path = path.with_extension("omd.lock");
    std::fs::write(&lock_path, "pid=99999").expect("放一把新鲜锁");
    let blocked = call(
        "openmind_add_node",
        &json!({ "path": plain, "title": "子" }),
    );
    assert!(blocked.is_err(), "锁存在时写入必须被拒");
    assert!(lock_path.exists(), "失败路径不能删掉别人的锁");

    std::fs::remove_file(&lock_path).expect("松锁");
    call(
        "openmind_add_node",
        &json!({ "path": plain, "title": "子" }),
    )
    .expect("松锁后可写");
    assert!(!lock_path.exists(), "正常写完要自己把锁删掉");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stale_lock_is_taken_over() {
    let dir = temp_dir("stale");
    let path = dir.join("s.omd");
    let plain = path.display().to_string();
    call("openmind_create", &json!({ "path": plain })).expect("建文档");

    let lock_path = path.with_extension("omd.lock");
    std::fs::write(&lock_path, "pid=1").expect("放假锁");
    // 把 mtime 拨到 2 分钟前，模拟崩溃后残留的锁
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&lock_path)
        .expect("打开锁文件");
    file.set_modified(old).expect("改 mtime");

    call(
        "openmind_add_node",
        &json!({ "path": plain, "title": "接手" }),
    )
    .expect("陈旧锁应被接管");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cache_sees_external_rewrite() {
    let dir = temp_dir("cache");
    let path = dir.join("d.omd");
    call(
        "openmind_create",
        &json!({ "path": path.display().to_string(), "title": "旧" }),
    )
    .expect("建文档");
    let before = call(
        "openmind_info",
        &json!({ "path": path.display().to_string() }),
    )
    .expect("概况");
    assert!(before.contains("\"topics\": 1"));

    // 绕过 MCP 直接改写文件：缓存必须靠 mtime / 长度失效，读到新内容
    let mut editor = om_core::DocumentEditor::new("外部改写");
    editor
        .insert_topic(editor.document().root(), "甲")
        .expect("加节点");
    editor
        .insert_topic(editor.document().root(), "乙")
        .expect("加节点");
    om_io::save_document(&path, editor.document()).expect("直接写盘");

    let after = call(
        "openmind_info",
        &json!({ "path": path.display().to_string() }),
    )
    .expect("概况");
    assert!(
        after.contains("\"topics\": 3"),
        "缓存应因文件变化失效：{after}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn byte_search_handles_case_and_cjk() {
    let needle = "openmind";
    assert!(contains_fold("OpenMind 思维导图", needle.as_bytes()));
    assert!(contains_fold("OPENMIND", needle.as_bytes()));
    assert!(!contains_fold("Open Mina", needle.as_bytes()));
    assert!(contains_fold("项目 / 需求评审", "需求".as_bytes()));
    assert!(!contains_fold("项目 / 设计评审", "需求".as_bytes()));
    assert!(contains_fold("任意文本", b""));
}

/// 5000 节点规模下的工具耗时基线。只作观测，不进常规门禁：
/// `cargo test -p om-mcp --release -- --ignored --nocapture`
#[test]
#[ignore = "性能基线，手动在 release 下跑"]
fn perf_baseline_five_thousand_nodes() {
    let dir = temp_dir("perf");
    let path = dir.join("big.omd");
    let mut editor = om_core::DocumentEditor::new("大文档");
    let root = editor.document().root();
    let started = Instant::now();
    for index in 0..5000 {
        editor
            .insert_topic(root, format!("节点 {index} 说明"))
            .expect("建节点");
    }
    let build = started.elapsed();
    let save_start = Instant::now();
    om_io::save_document(&path, editor.document()).expect("写盘");
    let save = save_start.elapsed();

    let args = json!({ "path": path.display().to_string(), "max_depth": 3 });
    let cold = Instant::now();
    call("openmind_outline", &args).expect("首次大纲");
    let cold_read = cold.elapsed();
    let warm = Instant::now();
    call("openmind_outline", &args).expect("二次大纲");
    let warm_read = warm.elapsed();

    let search_args = json!({ "path": path.display().to_string(), "query": "说明", "limit": 50 });
    let search_start = Instant::now();
    call("openmind_search", &search_args).expect("搜索");
    let search = search_start.elapsed();

    println!(
        "5000 节点：建树 {:?} / 写盘 {:?} / 首次读（含解析）{:?} / 二次读（命中缓存）{:?} / 搜索 {:?}",
        build, save, cold_read, warm_read, search
    );
    // 宽松上限，只用来抓「突然慢一个数量级」的回归
    assert!(warm_read < cold_read, "缓存命中应快于首次解析");
    assert!(search.as_millis() < 500, "搜索不应超过 500ms：{search:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
