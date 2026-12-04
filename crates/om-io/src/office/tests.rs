use super::excel::write_excel_rows;
use super::html::html_tree;
use super::word::write_word_children;
use super::*;
use om_core::DocumentEditor;

fn sample() -> om_core::Document {
    let mut editor = DocumentEditor::new("产品规划");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "调研").unwrap();
    editor.set_labels(child, vec!["重要".to_owned()]).unwrap();
    editor.insert_topic(child, "竞品").unwrap();
    editor.document().clone()
}

#[test]
fn word_and_html_exports_include_speaker_notes_and_task_fields() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor.set_speaker_notes(root, "讲开场").unwrap();
    editor.set_priority(root, 3).unwrap();
    editor.set_due(root, Some("2026-12-31".to_owned())).unwrap();
    editor.set_progress(root, 60).unwrap();
    editor
        .set_labels(root, vec!["重点".to_owned(), "Q4".to_owned()])
        .unwrap();
    editor
        .set_hyperlink(root, Some("https://openmind.local/w".to_owned()))
        .unwrap();
    let document = editor.document().clone();

    let mut xml = String::new();
    write_word_children(&document, root, 1, &mut xml);
    assert!(xml.contains("🎤 讲开场"), "{xml}");
    assert!(
        xml.contains("优先级 高 · 截止 2026-12-31 · 进度 60%"),
        "{xml}"
    );
    assert!(xml.contains("标签：重点 · Q4"), "{xml}");
    assert!(xml.contains("https://openmind.local/w"), "{xml}");

    let node = html_tree(&document, root);
    assert_eq!(node.speaker, "讲开场");
    assert_eq!(node.task, "优先级 高 · 截止 2026-12-31 · 进度 60%");
}

#[test]
fn excel_rows_include_speaker_notes_and_task_columns() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor.set_speaker_notes(root, "开场先报结论").unwrap();
    editor.set_priority(root, 2).unwrap();
    editor.set_progress(root, 45).unwrap();
    let document = editor.document().clone();
    let mut rows = String::new();
    let mut row_number = 1usize;
    write_excel_rows(&document, root, 1, &mut rows, &mut row_number);
    assert!(rows.contains("开场先报结论"), "{rows}");
    assert!(rows.contains("优先级 中 · 进度 45%"), "{rows}");
    assert!(rows.contains("r=\"I2\""), "{rows}");
    assert!(rows.contains("r=\"J2\""), "{rows}");
}

#[test]
fn word_and_excel_exports_keep_floating_topics() {
    let mut editor = DocumentEditor::new("根");
    editor.insert_floating("游离想法", [12.0, 34.0]).unwrap();
    let document = editor.document().clone();
    assert_eq!(document.floating_roots().count(), 1);

    let dir = std::env::temp_dir().join("openmind-office-floating");
    let _ = fs::create_dir_all(&dir);

    let docx = dir.join("floating.docx");
    export_word_file(&docx, &document).unwrap();
    let text = read_zip_entry(&docx, "word/document.xml");
    assert!(text.contains("游离想法"), "{text}");
    assert!(text.contains("自由主题"), "{text}");
    let _ = fs::remove_file(&docx);

    let xlsx = dir.join("floating.xlsx");
    export_excel_file(&xlsx, &document).unwrap();
    let sheet = read_zip_entry(&xlsx, "xl/worksheets/sheet1.xml");
    assert!(sheet.contains("游离想法"), "{sheet}");
    let _ = fs::remove_file(&xlsx);

    let html = dir.join("floating.html");
    export_html_file(&html, &document).unwrap();
    let page = fs::read_to_string(&html).unwrap();
    assert!(
        page.contains("游离想法"),
        "{}",
        &page[..page.len().min(4000)]
    );
    let _ = fs::remove_file(&html);
}

fn read_zip_entry(path: &std::path::Path, name: &str) -> String {
    let file = fs::File::open(path).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut entry = zip.by_name(name).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut entry, &mut text).unwrap();
    text
}

#[test]
fn word_export_builds_valid_package() {
    let document = sample();
    let dir = std::env::temp_dir().join("openmind-office-word");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("mind.docx");
    export_word_file(&path, &document).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_eq!(&bytes[0..2], b"PK", "docx 是 zip 包");
    assert!(bytes.len() > 1_000);
    let _ = fs::remove_file(&path);
}

#[test]
fn excel_export_builds_valid_package() {
    let document = sample();
    let dir = std::env::temp_dir().join("openmind-office-excel");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("mind.xlsx");
    export_excel_file(&path, &document).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_eq!(&bytes[0..2], b"PK", "xlsx 是 zip 包");
    assert!(bytes.len() > 1_000);
    let _ = fs::remove_file(&path);
}

#[test]
fn html_export_is_self_contained_and_searchable() {
    let document = sample();
    let html = {
        let dir = std::env::temp_dir().join("openmind-office-html");
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("mind.html");
        export_html_file(&path, &document).unwrap();
        fs::read_to_string(&path).unwrap()
    };
    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("产品规划"));
    assert!(html.contains("重要"));
    // 脚本标签完整闭合
    assert!(html.contains("<script>"));
    assert!(html.contains("</script>"));
    assert!(html.ends_with("</html>\n"));
}

#[test]
fn html_export_escapes_script_breaking_content() {
    let mut editor = DocumentEditor::new("<script>alert(1)</script>");
    let root = editor.document().root();
    editor.insert_topic(root, "正常").unwrap();
    let document = editor.document().clone();
    let dir = std::env::temp_dir().join("openmind-office-html-escape");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("mind.html");
    export_html_file(&path, &document).unwrap();
    let html = fs::read_to_string(&path).unwrap();
    // 数据里的 `<` 会被转成 \u003c，不会形成可执行的 script 标签
    assert!(!html.contains("<script>alert(1)</script>"));
    assert!(html.contains("\\u003cscript\\u003ealert(1)"));
}

#[test]
fn pptx_package_has_one_slide_per_branch() {
    let document = sample();
    let bytes = export_pptx(&document).expect("pptx");
    assert!(bytes.starts_with(b"PK"), "必须是 zip 容器");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    // 必需部件一个都不能少，PowerPoint 才会认
    for name in [
        "[Content_Types].xml",
        "_rels/.rels",
        "ppt/presentation.xml",
        "ppt/_rels/presentation.xml.rels",
        "ppt/theme/theme1.xml",
        "ppt/slideMasters/slideMaster1.xml",
        "ppt/slideLayouts/slideLayout1.xml",
    ] {
        assert!(archive.by_name(name).is_ok(), "缺部件 {name}");
    }
    // 一个一级分支一页（sample 里只有「调研」一个）
    let mut slides = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("entry");
        let name = entry.name().to_owned();
        if name.starts_with("ppt/slides/slide") && name.ends_with(".xml") {
            let mut body = String::new();
            std::io::Read::read_to_string(&mut entry, &mut body).expect("slide");
            slides.push((name, body));
        }
    }
    assert_eq!(slides.len(), 1, "一页一分支：{slides:?}");
    assert!(slides[0].1.contains("调研"), "页标题取分支名");
    assert!(slides[0].1.contains("竞品"), "正文要挂孙节点");
}

fn with_todo_and_grid() -> om_core::Document {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor
        .set_checklist(
            root,
            vec![
                om_core::CheckItem {
                    text: "报价".to_owned(),
                    done: true,
                },
                om_core::CheckItem {
                    text: "签单".to_owned(),
                    done: false,
                },
            ],
        )
        .unwrap();
    editor
        .set_table(
            root,
            Some(om_core::Table::new(vec![
                vec!["季度".to_owned(), "目标".to_owned()],
                vec!["Q4".to_owned(), "120 万".to_owned()],
            ])),
        )
        .unwrap();
    editor.document().clone()
}

#[test]
fn checklist_and_table_reach_word_excel_html() {
    let document = with_todo_and_grid();
    // Word：清单一条一段带勾选框，表格一行一段用竖线分隔
    let mut body = String::new();
    write_word_children(&document, document.root(), 1, &mut body);
    assert!(
        body.contains("☑ 报价") && body.contains("☐ 签单"),
        "Word 要带勾选框：{body}"
    );
    assert!(body.contains("Q4 | 120 万"), "Word 要带表格行");

    // Excel：K 清单、L 表格两列
    let mut rows = String::new();
    rows.push_str("<row r=\"1\"/>");
    let mut number = 1usize;
    write_excel_rows(&document, document.root(), 1, &mut rows, &mut number);
    assert!(rows.contains("☑ 报价&#10;☐ 签单"), "Excel 清单列：{rows}");
    assert!(rows.contains("季度 | 目标"), "Excel 表格列");

    // HTML：节点数据里带 checklist 与 table 数组
    let node = html_tree(&document, document.root());
    assert_eq!(node.checklist.len(), 2);
    assert_eq!(node.table.len(), 2);
    assert_eq!(node.table[1], vec!["Q4".to_owned(), "120 万".to_owned()]);
}

#[test]
fn word_packages_embedded_image_with_drawing_and_relationship() {
    let dir = std::env::temp_dir().join(format!("om-word-image-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("image.docx");
    let mut editor = DocumentEditor::new("根");
    let child = editor.insert_topic(editor.document().root(), "图").unwrap();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    editor
        .set_image(
            child,
            Some(om_core::BinaryAsset {
                name: "dot.png".to_owned(),
                mime: "image/png".to_owned(),
                data: png.to_owned(),
                width: Some(320),
                height: Some(240),
            }),
        )
        .unwrap();
    // 第二张同宽图：docPr 编号必须各自唯一，不能按宽度推导
    let second = editor
        .insert_topic(editor.document().root(), "图二")
        .unwrap();
    editor
        .set_image(
            second,
            Some(om_core::BinaryAsset {
                name: "dot2.png".to_owned(),
                mime: "image/png".to_owned(),
                data: png.to_owned(),
                width: Some(320),
                height: Some(240),
            }),
        )
        .unwrap();
    export_word_file(&path, editor.document()).unwrap();

    let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let names: Vec<String> = archive.file_names().map(str::to_owned).collect();
    assert!(
        names.iter().any(|name| name.starts_with("word/media/")),
        "图片要进 word/media/：{names:?}"
    );
    let mut document_xml = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("word/document.xml").unwrap(),
        &mut document_xml,
    )
    .unwrap();
    assert!(document_xml.contains("<w:drawing>"), "正文要内联图片");
    assert!(
        document_xml.contains("r:embed=\"rIdImg1\""),
        "图片要用关系 id 引用"
    );
    assert!(
        document_xml.contains("<wp:docPr id=\"2\""),
        "第二张图应有独立的 docPr 编号"
    );
    assert!(
        crate::xml::parse_xml(&document_xml).is_ok(),
        "带图片的 document.xml 必须是良构 XML"
    );
    let mut rels = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("word/_rels/document.xml.rels").unwrap(),
        &mut rels,
    )
    .unwrap();
    assert!(rels.contains("relationships/image"), "关系类型应为 image");
    assert!(rels.contains("media/image1.png"), "关系目标指向媒体文件");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pptx_embeds_branch_image_into_slide_and_media() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let branch = editor.insert_topic(root, "配图分支").unwrap();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    editor
        .set_image(
            branch,
            Some(om_core::BinaryAsset {
                name: "dot.png".to_owned(),
                mime: "image/png".to_owned(),
                data: png.to_owned(),
                width: Some(320),
                height: Some(240),
            }),
        )
        .unwrap();
    let document = editor.document().clone();
    let bytes = export_pptx(&document).expect("pptx");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    let names: Vec<String> = archive.file_names().map(str::to_owned).collect();
    assert!(
        names.iter().any(|name| name == "ppt/media/image1.png"),
        "图片要进 ppt/media/：{names:?}"
    );
    let mut slide = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("ppt/slides/slide1.xml").unwrap(),
        &mut slide,
    )
    .unwrap();
    assert!(slide.contains("<p:pic>"), "幻灯片要含图片形状");
    assert!(slide.contains("r:embed=\"rIdImg1\""), "图片用关系 id 引用");
    assert!(
        crate::xml::parse_xml(&slide).is_ok(),
        "带图片的 slide XML 必须良构"
    );
    let mut rels = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("ppt/slides/_rels/slide1.xml.rels").unwrap(),
        &mut rels,
    )
    .unwrap();
    assert!(rels.contains("../media/image1.png"), "关系指向媒体文件");
    let mut content_types = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("[Content_Types].xml").unwrap(),
        &mut content_types,
    )
    .unwrap();
    assert!(
        content_types.contains("Extension=\"png\""),
        "png 要登记内容类型"
    );
}

#[test]
fn pptx_writes_speaker_notes_slide_and_master() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let branch = editor.insert_topic(root, "开场").unwrap();
    editor
        .set_speaker_notes(branch, "开场先讲结论\n再给两组数据")
        .unwrap();
    let document = editor.document().clone();
    let bytes = export_pptx(&document).expect("pptx");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    let mut notes = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("ppt/notesSlides/notesSlide1.xml").unwrap(),
        &mut notes,
    )
    .unwrap();
    assert!(
        notes.contains("开场先讲结论"),
        "备注正文要进备注页：{notes}"
    );
    assert!(notes.contains("再给两组数据"), "换行后第二段也要在");
    assert!(crate::xml::parse_xml(&notes).is_ok(), "备注页 XML 必须良构");
    let mut rels = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("ppt/slides/_rels/slide1.xml.rels").unwrap(),
        &mut rels,
    )
    .unwrap();
    assert!(rels.contains("notesSlide1.xml"), "slide 要挂备注页关系");
    let mut content_types = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("[Content_Types].xml").unwrap(),
        &mut content_types,
    )
    .unwrap();
    assert!(
        content_types.contains("notesSlide+xml"),
        "备注页要登记内容类型"
    );
    let mut master = String::new();
    std::io::Read::read_to_string(
        &mut archive
            .by_name("ppt/notesMasters/notesMaster1.xml")
            .unwrap(),
        &mut master,
    )
    .unwrap();
    assert!(
        crate::xml::parse_xml(&master).is_ok(),
        "备注母版 XML 必须良构"
    );
    let mut presentation = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("ppt/presentation.xml").unwrap(),
        &mut presentation,
    )
    .unwrap();
    assert!(
        presentation.contains("<p:notesMasterIdLst>"),
        "有备注时要登记备注母版"
    );
    assert!(crate::xml::parse_xml(&presentation).is_ok());
}

#[test]
fn pptx_appends_attachment_slide_with_paths() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor.insert_topic(root, "目标").unwrap();
    editor
        .set_attachments(
            root,
            vec![om_core::BinaryAsset {
                name: "报价单.txt".to_owned(),
                mime: "text/plain".to_owned(),
                data: "aGVsbG8=".to_owned(),
                width: None,
                height: None,
            }],
        )
        .unwrap();
    let bytes = export_pptx(editor.document()).expect("pptx");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    let names: Vec<String> = archive.file_names().map(str::to_owned).collect();
    assert!(
        names.iter().any(|name| name == "ppt/slides/slide2.xml"),
        "附件清单单独占一页"
    );
    let mut slide = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("ppt/slides/slide2.xml").unwrap(),
        &mut slide,
    )
    .unwrap();
    assert!(slide.contains("附件清单（1）"));
    assert!(slide.contains("报价单.txt"), "要带附件名");
    assert!(slide.contains("5 B"), "要带体积");
    assert!(crate::xml::parse_xml(&slide).is_ok());
}

#[test]
fn word_attachment_is_embedded_as_ole_package() {
    use std::io::Read as _;

    let dir = std::env::temp_dir().join(format!("om-ole-word-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut editor = DocumentEditor::new("根");
    editor
        .set_attachments(
            editor.document().root(),
            vec![om_core::BinaryAsset {
                name: "说明.txt".to_owned(),
                mime: "text/plain".to_owned(),
                data: "aGVsbG8=".to_owned(),
                width: None,
                height: None,
            }],
        )
        .unwrap();
    let word = dir.join("embed.docx");
    export_word_file(&word, editor.document()).unwrap();
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&word).unwrap()).unwrap();
    assert!(
        archive.by_name("word/embeddings/oleObject1.bin").is_ok(),
        "附件应以 OLE 包写进 docx"
    );
    let mut rels = String::new();
    archive
        .by_name("word/_rels/document.xml.rels")
        .unwrap()
        .read_to_string(&mut rels)
        .unwrap();
    assert!(rels.contains("relationships/oleObject"));
    let mut native = Vec::new();
    archive
        .by_name("word/embeddings/oleObject1.bin")
        .unwrap()
        .read_to_end(&mut native)
        .unwrap();
    let package = dir.join("ole.bin");
    std::fs::write(&package, &native).unwrap();
    let mut compound = cfb::open(&package).unwrap();
    let mut stream = compound.open_stream("\u{1}Ole10Native").unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut stream, &mut text).unwrap();
    assert!(text.contains("hello"), "OLE 包内要带原始字节");
    drop(stream);
    drop(compound);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn attachments_show_up_in_word_excel_markdown_and_html() {
    use std::io::Read as _;

    let dir = std::env::temp_dir().join(format!("om-attachments-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut editor = DocumentEditor::new("根");
    editor
        .set_attachments(
            editor.document().root(),
            vec![om_core::BinaryAsset {
                name: "notes.txt".to_owned(),
                mime: "text/plain".to_owned(),
                // "hello" 的 base64
                data: "aGVsbG8=".to_owned(),
                width: None,
                height: None,
            }],
        )
        .unwrap();
    editor
        .set_image(
            editor.document().root(),
            Some(om_core::BinaryAsset {
                name: "dot.png".to_owned(),
                mime: "image/png".to_owned(),
                data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==".to_owned(),
                width: Some(1),
                height: Some(1),
            }),
        )
        .unwrap();
    let word = dir.join("a.docx");
    export_word_file(&word, editor.document()).unwrap();
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&word).unwrap()).unwrap();
    let mut word_xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut word_xml)
        .unwrap();
    assert!(word_xml.contains("📎 附件"), "Word 要列附件名");
    assert!(word_xml.contains("notes.txt"), "Word 要带附件文件名");
    assert!(word_xml.contains("附件清单（1）"), "文末要有附件总览页");
    assert!(
        word_xml.contains("<w:br w:type=\"page\"/>"),
        "附件总览另起一页"
    );
    assert!(
        word_xml.contains("根：notes.txt（5 B）"),
        "总览要带节点路径、文件名与体积"
    );
    assert!(word_xml.contains("5 B"), "Word 要带附件体积");

    let excel = dir.join("a.xlsx");
    export_excel_file(&excel, editor.document()).unwrap();
    let mut archive = zip::ZipArchive::new(std::fs::File::open(&excel).unwrap()).unwrap();
    let mut sheet = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut sheet)
        .unwrap();
    assert!(sheet.contains("<t>附件</t>"), "Excel 要有附件列");
    assert!(sheet.contains("notes.txt"), "Excel 要写附件名");
    assert!(
        archive.by_name("xl/embeddings/oleObject1.bin").is_ok(),
        "Excel 要把附件字节嵌进包"
    );

    let markdown = dir.join("a.md");
    crate::export_markdown_file(&markdown, editor.document()).unwrap();
    let text = std::fs::read_to_string(&markdown).unwrap();
    assert!(
        text.contains("📎 附件：notes.txt（5 B）"),
        "Markdown 要列附件"
    );
    assert!(
        text.contains("📎 文件：notes.txt（5 B）[下载](data:text/plain;base64,aGVsbG8=)"),
        "Markdown 要给附件下载链接"
    );
    let reimported = crate::import_markdown(&text).unwrap();
    let root = reimported.topic(reimported.root()).unwrap();
    assert_eq!(root.attachments.len(), 1, "Markdown 导入要带回附件");
    assert_eq!(root.attachments[0].name, "notes.txt");
    assert_eq!(
        root.attachments[0].decode().unwrap(),
        b"hello",
        "附件字节要原样往返"
    );

    let html = dir.join("a.html");
    export_html_file(&html, editor.document()).unwrap();
    let page = std::fs::read_to_string(&html).unwrap();
    assert!(page.contains("notes.txt"), "HTML 数据里要有附件名");
    assert!(
        page.contains("\"data\":\"aGVsbG8=\""),
        "HTML 数据里要带附件原始字节"
    );
    assert!(
        page.contains("href=\"data:'+esc(a.mime)+';base64,'+a.data"),
        "HTML 详情面板要拼 data URI 下载链接"
    );
    assert!(
        page.contains("\"image\":{\"mime\":\"image/png\""),
        "HTML 数据里要带节点图片"
    );
    assert!(
        page.contains("class=\"node-image\""),
        "HTML 详情面板要展示节点图片"
    );

    let node = html_tree(editor.document(), editor.document().root());
    assert_eq!(node.attachments.len(), 1);
    assert_eq!(node.attachments[0].size, "5 B");
    assert_eq!(node.attachments[0].mime, "text/plain");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn excel_packages_node_image_drawing_and_media() {
    use std::io::Read as _;

    let dir = std::env::temp_dir().join(format!("om-excel-image-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("image.xlsx");
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    let mut editor = DocumentEditor::new("根");
    editor
        .set_image(
            editor.document().root(),
            Some(om_core::BinaryAsset {
                name: "dot.png".to_owned(),
                mime: "image/png".to_owned(),
                data: png.to_owned(),
                width: Some(64),
                height: Some(48),
            }),
        )
        .unwrap();
    export_excel_file(&path, editor.document()).unwrap();

    let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let names: Vec<String> = archive.file_names().map(str::to_owned).collect();
    assert!(
        names.iter().any(|name| name == "xl/media/image1.png"),
        "图片要进 xl/media/：{names:?}"
    );
    assert!(
        names.iter().any(|name| name == "xl/drawings/drawing1.xml"),
        "要有绘图部件"
    );
    assert!(
        names
            .iter()
            .any(|name| name == "xl/worksheets/_rels/sheet1.xml.rels"),
        "工作表要挂关系"
    );

    let mut sheet = String::new();
    archive
        .by_name("xl/worksheets/sheet1.xml")
        .unwrap()
        .read_to_string(&mut sheet)
        .unwrap();
    assert!(
        sheet.contains("<drawing r:id=\"rIdDraw1\"/>"),
        "工作表要引用绘图"
    );
    assert!(sheet.contains("<t>图片</t>"), "图片列要有表头");
    assert!(sheet.contains("state=\"frozen\""), "表头要冻结");
    assert!(
        sheet.contains("<col min=\"2\" max=\"2\" width=\"30\""),
        "标题列要加宽"
    );

    let mut drawing = String::new();
    archive
        .by_name("xl/drawings/drawing1.xml")
        .unwrap()
        .read_to_string(&mut drawing)
        .unwrap();
    assert!(drawing.contains("<xdr:oneCellAnchor>"), "图片用单元格锚点");
    assert!(drawing.contains("r:embed=\"rIdImg1\""), "图片用关系 id");
    assert!(
        crate::xml::parse_xml(&drawing).is_ok(),
        "drawing1.xml 要良构"
    );

    let mut rels = String::new();
    archive
        .by_name("xl/drawings/_rels/drawing1.xml.rels")
        .unwrap()
        .read_to_string(&mut rels)
        .unwrap();
    assert!(
        rels.contains("Target=\"../media/image1.png\""),
        "绘图关系要指向媒体"
    );

    let mut types = String::new();
    archive
        .by_name("[Content_Types].xml")
        .unwrap()
        .read_to_string(&mut types)
        .unwrap();
    assert!(types.contains("Extension=\"png\""), "内容类型要登记 png");
    assert!(types.contains("drawing+xml"), "内容类型要登记绘图部件");
    assert!(crate::xml::parse_xml(&types).is_ok(), "内容类型要良构");

    let _ = std::fs::remove_dir_all(&dir);
}
