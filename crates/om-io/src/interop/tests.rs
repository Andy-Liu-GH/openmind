use super::*;
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("om-interop-{label}-{stamp}"));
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

#[test]
fn markdown_and_opml_exports_keep_floating_topics() {
    let mut editor = DocumentEditor::new("根");
    editor.insert_floating("浮动", [10.0, 10.0]).unwrap();
    let document = editor.document().clone();

    let markdown = export_markdown(&document);
    assert!(markdown.contains("## 自由主题"), "{markdown}");
    assert!(markdown.contains("### 浮动"), "{markdown}");

    let opml = export_opml(&document);
    assert!(opml.contains("text=\"浮动\""), "{opml}");
}

#[test]
fn xmind_export_round_trips_structure() {
    let mut editor = DocumentEditor::new("年度规划");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "产品").unwrap();
    editor.insert_topic(a, "路线图").unwrap();
    editor.insert_topic(root, "市场").unwrap();
    editor
        .set_notes(root, "年度目标与关键结果".to_owned())
        .unwrap();
    editor
        .set_hyperlink(root, Some("https://openmind.local/plan".to_owned()))
        .unwrap();
    editor.set_priority(root, 3).unwrap();
    editor.set_progress(root, 60).unwrap();
    let document = editor.document().clone();

    let path = std::env::temp_dir().join("openmind-xmind-export.xmind");
    export_xmind(&path, &document).expect("导出 XMind");
    let imported = import_xmind(&path).expect("回读 XMind");
    let _ = fs::remove_file(&path);

    let root_topic = imported.topic(imported.root()).unwrap();
    assert_eq!(root_topic.title, "年度规划");
    assert_eq!(root_topic.notes, "年度目标与关键结果");
    assert_eq!(
        root_topic.hyperlink.as_deref(),
        Some("https://openmind.local/plan")
    );
    assert_eq!(root_topic.priority, 3);
    assert!(
        (50..=70).contains(&root_topic.progress),
        "{}",
        root_topic.progress
    );
    assert_eq!(root_topic.children.len(), 2);
    let first = imported.topic(root_topic.children[0]).unwrap();
    assert_eq!(first.title, "产品");
    assert_eq!(first.children.len(), 1);
    assert_eq!(imported.topic(first.children[0]).unwrap().title, "路线图");
}

#[test]
fn freemind_import_keeps_note_line_breaks() {
    let mm = r#"<map version="1.0.1"><node TEXT="根"><richcontent TYPE="NOTE"><html><body><p>第一行<br/>第二行</p></body></html></richcontent></node></map>"#;
    let document = import_freemind(mm).expect("导入 FreeMind");
    let notes = &document.topic(document.root()).expect("根节点").notes;
    assert!(notes.contains("第一行"), "{notes}");
    assert!(notes.contains("第二行"), "{notes}");
}

#[test]
fn freemind_export_round_trips_titles_folding_and_notes() {
    let mut editor = DocumentEditor::new("根 <&>");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "分支").unwrap();
    editor.set_notes(root, "备注内容".to_owned()).unwrap();
    editor
        .set_hyperlink(root, Some("https://example.com/a?b=1".to_owned()))
        .unwrap();
    editor.set_collapsed(child, true).unwrap();
    let document = editor.document().clone();

    let mm = export_freemind(&document);
    assert!(mm.starts_with("<?xml"));
    assert!(mm.contains("TEXT=\"根 &lt;&amp;&gt;\""), "{mm}");
    assert!(mm.contains("FOLDED=\"true\""), "{mm}");
    assert!(mm.contains("<richcontent TYPE=\"NOTE\""), "{mm}");
    assert!(mm.contains("LINK=\"https://example.com/a?b=1\""), "{mm}");

    let imported = import_freemind(&mm).expect("回读 FreeMind");
    assert_eq!(imported.topic(imported.root()).unwrap().title, "根 <&>");
    assert_eq!(imported.topic(imported.root()).unwrap().notes, "备注内容");
    assert_eq!(
        imported
            .topic(imported.root())
            .unwrap()
            .hyperlink
            .as_deref(),
        Some("https://example.com/a?b=1")
    );
    assert_eq!(imported.topic(imported.root()).unwrap().children.len(), 1);
    let child = imported.topic(imported.root()).unwrap().children[0];
    assert!(imported.topic(child).unwrap().collapsed);
}

#[test]
fn markdown_export_carries_speaker_notes_and_task_fields() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor
        .set_speaker_notes(root, "先讲结论\n再讲数据")
        .expect("写演说备注");
    editor.set_priority(root, 3).expect("设优先级");
    editor
        .set_due(root, Some("2026-12-31".to_owned()))
        .expect("设截止");
    editor.set_progress(root, 60).expect("设进度");
    editor
        .set_labels(root, vec!["重点".to_owned(), "Q4".to_owned()])
        .expect("设标签");
    editor
        .set_hyperlink(root, Some("https://openmind.local/doc".to_owned()))
        .expect("设超链接");
    let document = editor.document().clone();

    let markdown = export_markdown(&document);
    assert!(markdown.contains("🎤 先讲结论"), "{markdown}");
    assert!(markdown.contains("> 再讲数据"), "{markdown}");
    assert!(
        markdown.contains("> 任务：优先级 高 · 截止 2026-12-31 · 进度 60%"),
        "{markdown}"
    );
    // 引用行在回读时不应变成子节点
    let imported = import_markdown(&markdown).expect("回读 Markdown");
    assert_eq!(imported.topic_count(), 1, "{}", markdown);
    let root_topic = imported.topic(imported.root()).expect("根节点");
    assert_eq!(root_topic.speaker_notes, "先讲结论\n再讲数据");
    assert_eq!(root_topic.priority, 3);
    assert_eq!(root_topic.due.as_deref(), Some("2026-12-31"));
    assert_eq!(root_topic.progress, 60);
    assert_eq!(root_topic.labels, vec!["重点".to_owned(), "Q4".to_owned()]);
    assert_eq!(
        root_topic.hyperlink.as_deref(),
        Some("https://openmind.local/doc")
    );
}

#[test]
fn labels_with_spaces_survive_markdown_round_trip() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor
        .set_labels(root, vec!["重要 且 紧急".to_owned(), "Q4 规划".to_owned()])
        .expect("设带空格的标签");
    let markdown = export_markdown(editor.document());
    assert!(markdown.contains("`重要 且 紧急`"), "{markdown}");
    let imported = import_markdown(&markdown).expect("回读 Markdown");
    let root_topic = imported.topic(imported.root()).expect("根节点");
    // 反引号分隔，标签内部的空格不会被拆成两个标签
    assert_eq!(
        root_topic.labels,
        vec!["重要 且 紧急".to_owned(), "Q4 规划".to_owned()]
    );
}

/// 递归导出「深度 + 标题」序列，用来比较结构而不比较 ID。
fn outline(document: &Document) -> Vec<(usize, String)> {
    fn walk(document: &Document, id: TopicId, depth: usize, out: &mut Vec<(usize, String)>) {
        let Some(topic) = document.topic(id) else {
            return;
        };
        out.push((depth, topic.title.clone()));
        for child in &topic.children {
            walk(document, *child, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(document, document.root(), 1, &mut out);
    out
}

fn nested_document(depth: usize) -> Document {
    let mut editor = DocumentEditor::new("根");
    let mut parent = editor.document().root();
    for index in 2..=depth {
        parent = editor
            .insert_topic(parent, format!("层级 {index}"))
            .unwrap();
    }
    let root = editor.document().root();
    editor.insert_topic(root, "旁支").unwrap();
    editor.insert_topic(root, "旁支二").unwrap();
    editor.document().clone()
}

#[test]
fn markdown_round_trip_preserves_deep_structure_and_order() {
    let document = nested_document(8);
    let text = export_markdown(&document);
    assert!(text.starts_with("# 根\n"));
    assert!(text.contains("###### 层级 6\n"));
    assert!(text.contains("- 层级 7\n"));
    assert!(text.contains("  - 层级 8\n"));

    let imported = import_markdown(&text).unwrap();
    assert_eq!(outline(&imported), outline(&document));
}

#[test]
fn markdown_import_handles_multiple_roots_blank_lines_and_fences() {
    let text = "# 根\n\n## 甲\n### 乙\n\n## 丙\n# 第二个根\n\n```\n# 代码里的井号\n```\n- 列表项\n";
    let document = import_markdown(text).unwrap();
    assert_eq!(document.depth(document.root()), Some(1));
    assert_eq!(
        outline(&document),
        vec![
            (1, "根".to_owned()),
            (2, "甲".to_owned()),
            (3, "乙".to_owned()),
            (2, "丙".to_owned()),
            (2, "第二个根".to_owned()),
            (3, "列表项".to_owned()),
        ]
    );
}

#[test]
fn empty_markdown_yields_a_single_root() {
    let document = import_markdown("\n\n  \n").unwrap();
    assert_eq!(document.topic_count(), 1);
    assert_eq!(document.topic(document.root()).unwrap().title, "未命名");
}

#[test]
fn opml_round_trip_escapes_special_characters() {
    let mut editor = DocumentEditor::new("根 & <规划>");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "引号 \"双\" 与 '单'").unwrap();
    editor.insert_topic(child, "叶子").unwrap();
    editor.insert_topic(root, "旁支").unwrap();
    let document = editor.document().clone();

    let xml = export_opml(&document);
    assert!(xml.contains("text=\"根 &amp; &lt;规划&gt;\""));
    assert!(xml.contains("text=\"引号 &quot;双&quot; 与 &apos;单&apos;\""));

    let imported = import_opml(&xml).unwrap();
    assert_eq!(outline(&imported), outline(&document));
}

#[test]
fn opml_round_trips_notes_and_hyperlink() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor
        .set_notes(root, "第一行\n第二行 & 结束".to_owned())
        .unwrap();
    editor
        .set_hyperlink(root, Some("https://openmind.local/opml?a=1&b=2".to_owned()))
        .unwrap();
    let document = editor.document().clone();

    let xml = export_opml(&document);
    assert!(
        xml.contains("_note=\"第一行&#10;第二行 &amp; 结束\""),
        "{xml}"
    );
    assert!(
        xml.contains("url=\"https://openmind.local/opml?a=1&amp;b=2\""),
        "{xml}"
    );

    let imported = import_opml(&xml).unwrap();
    let root_topic = imported.topic(imported.root()).unwrap();
    assert_eq!(root_topic.notes, "第一行\n第二行 & 结束");
    assert_eq!(
        root_topic.hyperlink.as_deref(),
        Some("https://openmind.local/opml?a=1&b=2")
    );
}

#[test]
fn opml_import_handles_self_closing_and_nested_outlines() {
    let text = r#"<?xml version="1.0"?>
<opml version="2.0"><body>
  <outline text="A">
    <outline text="B"/>
    <outline text="C"><outline title="D"/></outline>
  </outline>
  <outline text="E"/>
</body></opml>"#;
    let document = import_opml(text).unwrap();
    assert_eq!(
        outline(&document),
        vec![
            (1, "A".to_owned()),
            (2, "B".to_owned()),
            (2, "C".to_owned()),
            (3, "D".to_owned()),
            (2, "E".to_owned()),
        ]
    );
}

#[test]
fn opml_without_outlines_is_an_error() {
    assert!(matches!(
        import_opml("<opml version=\"2.0\"><body/></opml>"),
        Err(IoError::InvalidDocument(_))
    ));
}

#[test]
fn xmind_import_maps_titles_children_and_folded() {
    let dir = TempDir::new("xmind");
    let path = dir.join("sample.xmind");
    let content = serde_json::json!([{
        "rootTopic": {
            "title": "中心",
            "children": {"attached": [
                {
                    "title": "分支",
                    "branch": "folded",
                    "children": {"attached": [{"title": "叶子"}]}
                }
            ]}
        }
    }]);
    {
        let file = fs::File::create(&path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file(
                "content.json",
                SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
            )
            .unwrap();
        writer
            .write_all(&serde_json::to_vec(&content).unwrap())
            .unwrap();
        writer.finish().unwrap();
    }

    let document = import_xmind(&path).unwrap();
    assert_eq!(
        outline(&document),
        vec![
            (1, "中心".to_owned()),
            (2, "分支".to_owned()),
            (3, "叶子".to_owned()),
        ]
    );
    let root = document.root();
    let branch = document.topic(root).unwrap().children[0];
    assert!(document.topic(branch).unwrap().collapsed);
}

#[test]
fn xmind_legacy_content_xml_is_imported() {
    let dir = TempDir::new("xmind-old");
    let path = dir.join("old.xmind");
    let content = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<xmap-content xmlns="urn:xmind:xmap:xmlns:content:2.0" version="2.0">
  <sheet id="sheet1">
    <topic id="root">
      <title>中心 &amp; 主题</title>
      <children>
        <topics type="attached">
          <topic id="a" branch="folded">
            <title>分支</title>
            <marker-refs>
              <marker-ref markerId="priority-1"/>
              <marker-ref markerId="task-done"/>
            </marker-refs>
            <children>
              <topics type="attached">
                <topic id="b"><title>叶子</title></topic>
              </topics>
            </children>
          </topic>
        </topics>
      </children>
    </topic>
  </sheet>
</xmap-content>"#;
    {
        let file = fs::File::create(&path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("content.xml", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(content.as_bytes()).unwrap();
        writer.finish().unwrap();
    }
    let document = import_xmind(&path).unwrap();
    assert_eq!(
        outline(&document),
        vec![
            (1, "中心 & 主题".to_owned()),
            (2, "分支".to_owned()),
            (3, "叶子".to_owned()),
        ]
    );
    let root = document.root();
    let branch = document.topic(root).unwrap().children[0];
    assert_eq!(document.topic(branch).unwrap().priority, 3);
    assert_eq!(document.topic(branch).unwrap().progress, 100);
}

#[test]
fn xmind_without_any_content_reports_clear_error() {
    let dir = TempDir::new("xmind-empty");
    let path = dir.join("empty.xmind");
    {
        let file = fs::File::create(&path).unwrap();
        let mut writer = ZipWriter::new(file);
        writer
            .start_file("README.txt", SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"nothing").unwrap();
        writer.finish().unwrap();
    }
    let error = import_xmind(&path).unwrap_err();
    assert!(error.to_string().contains("content.json"));
}

#[test]
fn freemind_mm_import_maps_text_folded_and_entities() {
    let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.0.1">
  <node TEXT="根 &amp; 中心" FOLDED="true">
    <node TEXT="分支 A" POSITION="right">
      <node TEXT="叶子"/>
    </node>
    <node TEXT="分支 B"/>
    <!-- 注释不影响解析 -->
  </node>
</map>"#;
    let document = import_freemind(text).unwrap();
    assert_eq!(
        outline(&document),
        vec![
            (1, "根 & 中心".to_owned()),
            (2, "分支 A".to_owned()),
            (3, "叶子".to_owned()),
            (2, "分支 B".to_owned()),
        ]
    );
    assert!(document.topic(document.root()).unwrap().collapsed);
}

#[test]
fn freemind_self_closing_and_dispatch_by_extension() {
    let dir = TempDir::new("freemind");
    let path = dir.join("plan.mm");
    fs::write(
        &path,
        "<map><node TEXT=\"A\"><node TEXT=\"B\"/></node></map>",
    )
    .unwrap();
    let document = import_document(&path).unwrap();
    assert_eq!(
        outline(&document),
        vec![(1, "A".to_owned()), (2, "B".to_owned())]
    );
}

#[test]
fn unsupported_extension_is_rejected() {
    let dir = TempDir::new("unsupported");
    let path = dir.join("notes.txt");
    fs::write(&path, "hello").unwrap();
    assert!(matches!(
        import_document(&path),
        Err(IoError::InvalidDocument(_))
    ));
}

#[test]
fn import_document_dispatches_by_extension() {
    let dir = TempDir::new("dispatch");
    let markdown = dir.join("outline.md");
    fs::write(&markdown, "# 标题\n## 子节点\n").unwrap();
    let document = import_document(&markdown).unwrap();
    assert_eq!(
        outline(&document),
        vec![(1, "标题".to_owned()), (2, "子节点".to_owned()),]
    );

    let opml = dir.join("outline.opml");
    fs::write(&opml, "<opml><body><outline text=\"A\"/></body></opml>").unwrap();
    assert_eq!(import_document(&opml).unwrap().topic_count(), 1);
}

#[test]
fn markdown_round_trip_keeps_checklist_and_table() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "里程碑").unwrap();
    editor
        .set_checklist(
            child,
            vec![
                om_core::CheckItem {
                    text: "需求确认".to_owned(),
                    done: true,
                },
                om_core::CheckItem {
                    text: "联调".to_owned(),
                    done: false,
                },
            ],
        )
        .unwrap();
    editor
        .set_table(
            child,
            Some(om_core::Table::new(vec![
                vec!["阶段".to_owned(), "负责人".to_owned()],
                vec!["开发".to_owned(), "小王".to_owned()],
            ])),
        )
        .unwrap();
    let document = editor.document().clone();

    let markdown = export_markdown(&document);
    assert!(
        markdown.contains("> ☑ 需求确认"),
        "完成项要带勾导出：{markdown}"
    );
    assert!(markdown.contains("> ☐ 联调"), "未完成项要带空框导出");
    assert!(
        markdown.contains("| 阶段 | 负责人 |"),
        "表头行要按表格语法导出"
    );

    let imported = import_markdown(&markdown).unwrap();
    let topic = imported
        .topics()
        .find(|topic| topic.title == "里程碑")
        .expect("节点还在");
    assert_eq!(topic.checklist.len(), 2, "清单条数要还原");
    assert!(
        topic.checklist[0].done && !topic.checklist[1].done,
        "勾选状态要还原"
    );
    let table = topic.table.as_ref().expect("表格要还原");
    assert_eq!(table.rows.len(), 2, "表格行数要还原");
    assert_eq!(table.rows[1], vec!["开发".to_owned(), "小王".to_owned()]);
}

#[test]
fn markdown_table_separator_row_is_ignored() {
    let document =
        import_markdown("# 根\n\n| 列一 | 列二 |\n| --- | :---: |\n| 甲 | 乙 |\n").unwrap();
    let root = document.topic(document.root()).unwrap();
    let table = root.table.as_ref().expect("表格");
    assert_eq!(table.rows.len(), 2, "分隔行不算数据：{table:?}");
    assert_eq!(table.rows[0], vec!["列一".to_owned(), "列二".to_owned()]);
}

fn todo_document() -> Document {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "交付").unwrap();
    editor.set_notes(child, "原备注第一行".to_owned()).unwrap();
    editor
        .set_checklist(
            child,
            vec![
                om_core::CheckItem {
                    text: "打样".to_owned(),
                    done: true,
                },
                om_core::CheckItem {
                    text: "量产".to_owned(),
                    done: false,
                },
            ],
        )
        .unwrap();
    editor
        .set_table(
            child,
            Some(om_core::Table::new(vec![
                vec!["工序".to_owned(), "周".to_owned()],
                vec!["贴片".to_owned(), "第 3 周".to_owned()],
            ])),
        )
        .unwrap();
    editor.document().clone()
}

#[test]
fn opml_and_freemind_round_trip_checklist_and_table() {
    let document = todo_document();

    let opml = export_opml(&document);
    assert!(opml.contains("清单："), "OPML 备注里要有清单段");
    let imported = import_opml(&opml).unwrap();
    assert_extras(&imported);

    let freemind = export_freemind(&document);
    assert!(
        freemind.contains("清单：") && freemind.contains("<p>☐ 量产</p>"),
        "备注一行一个 <p>"
    );
    let imported = import_freemind(&freemind).unwrap();
    assert_extras(&imported);
}

#[test]
fn xmind_round_trip_checklist_and_table() {
    let document = todo_document();
    let dir = TempDir::new("todo");
    let path = dir.join("todo.xmind");
    export_xmind(&path, &document).unwrap();
    let imported = import_xmind(&path).unwrap();
    assert_extras(&imported);
}

fn assert_extras(document: &Document) {
    let topic = document
        .topics()
        .find(|topic| topic.title == "交付")
        .expect("节点还在");
    assert_eq!(topic.notes, "原备注第一行", "备注不该带上清单/表格尾巴");
    assert_eq!(topic.checklist.len(), 2, "清单条数");
    assert!(
        topic.checklist[0].done && !topic.checklist[1].done,
        "勾选状态"
    );
    let table = topic.table.as_ref().expect("表格");
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[1], vec!["贴片".to_owned(), "第 3 周".to_owned()]);
}
