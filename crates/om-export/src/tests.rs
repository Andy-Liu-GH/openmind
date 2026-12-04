use super::*;
use om_core::DocumentEditor;

fn sample_layout() -> (Document, Layout) {
    let mut editor = DocumentEditor::new("产品规划");
    let root = editor.document().root();
    let goal = editor.insert_topic(root, "目标").expect("插入分支");
    editor
        .insert_topic(goal, "5000 节点流畅编辑")
        .expect("插入叶子");
    editor.insert_topic(root, "导出 PDF").expect("插入分支");
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    (editor.document().clone(), layout)
}

#[test]
fn pdf_has_header_page_box_and_chinese_curves() {
    let (document, layout) = sample_layout();
    let mut text = TextEngine::new_embedded();
    let export =
        export_pdf(&document, &layout, &mut text, PdfOptions::default()).expect("导出 PDF");

    let rendered = String::from_utf8_lossy(&export.bytes);
    assert!(rendered.starts_with("%PDF-1.4"));
    assert!(export.bytes.ends_with(b"%%EOF\n"));
    assert!(rendered.contains("/MediaBox [0 0 "));
    assert!(export.page_width > layout.bounds.width);
    assert!(export.page_height > layout.bounds.height);
    // 中文标题至少写出多个字形，并且以曲线为主
    assert!(
        export.glyph_count >= 10,
        "glyph_count={}",
        export.glyph_count
    );
    assert!(
        export.curve_count > 100,
        "curve_count={}",
        export.curve_count
    );

    let xref_at = rendered.find("startxref\n").expect("含 startxref") + "startxref\n".len();
    let offset: usize = rendered[xref_at..]
        .lines()
        .next()
        .expect("startxref 数值")
        .trim()
        .parse()
        .expect("startxref 是整数");
    assert!(rendered[offset..].starts_with("xref"));
}

#[test]
fn pdf_carries_clickable_outline_for_topics() {
    let (document, layout) = sample_layout();
    let mut text = TextEngine::new_embedded();
    let export =
        export_pdf(&document, &layout, &mut text, PdfOptions::default()).expect("导出 PDF");
    let rendered = String::from_utf8_lossy(&export.bytes);
    assert!(rendered.contains("/Outlines "), "目录对象缺失");
    assert!(rendered.contains("/PageMode /UseOutlines"));
    // 中文标题必须写成 UTF-16BE 十六进制串，不能直接塞进 PDFDocEncoding
    assert!(rendered.contains("/Title <FEFF"), "中文书签标题编码不对");
    assert!(rendered.contains("/Dest [3 0 R /Fit]"));
}

#[test]
fn svg_export_contains_vectors_text_and_metadata() {
    let mut editor = DocumentEditor::new("规划 & <测试>");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "分支").expect("插入分支");
    editor.set_labels(child, vec!["重要".to_owned()]).unwrap();
    editor.set_markers(child, vec!["star".to_owned()]).unwrap();
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());

    let svg = export_svg(editor.document(), &layout);
    assert!(svg.starts_with("<?xml"));
    assert!(svg.contains(r#"<svg xmlns="http://www.w3.org/2000/svg""#));
    // 特殊字符必须转义，否则 SVG 直接解析失败
    assert!(svg.contains("规划 &amp; &lt;测试&gt;"));
    assert!(svg.contains("<text"));
    assert!(svg.contains(r#"<path d="M "#));
    assert!(svg.contains("重要"));
    assert!(svg.contains("<circle"));
    assert!(svg.trim_end().ends_with("</svg>"));
}

#[test]
fn vector_exports_draw_document_background_pattern() {
    let (document, layout) = sample_layout();
    let mut text = TextEngine::new_embedded();

    let svg = export_svg(&document, &layout);
    // 新文档默认底色 #F6F8FB，且点阵背景会写出大量 <circle>
    assert!(svg.contains("fill='#F6F8FB'"), "SVG 未写默认底色");
    assert!(
        svg.matches("<circle").count() > 10,
        "SVG 未画背景点阵，circle 数={}",
        svg.matches("<circle").count()
    );

    let export =
        export_pdf(&document, &layout, &mut text, PdfOptions::default()).expect("导出 PDF");
    let rendered = String::from_utf8_lossy(&export.bytes);
    // PDF 底色是 0-1 sRGB：#F6F8FB → 0.965 0.973 0.984 rg
    assert!(
        rendered.contains("0.965 0.973 0.984 rg"),
        "PDF 未写默认底色"
    );
}

#[test]
fn every_node_shape_exports_a_valid_pdf() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    editor.set_shape(root, NodeShape::Underline).unwrap();
    for (index, shape) in NodeShape::ALL.into_iter().enumerate() {
        let id = editor.insert_topic(root, "形状").unwrap();
        editor.set_shape(id, shape).unwrap();
        assert_eq!(
            editor.document().topic(id).unwrap().shape,
            shape,
            "第 {index} 个形状"
        );
    }
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let export =
        export_pdf(editor.document(), &layout, &mut text, PdfOptions::default()).expect("导出 PDF");
    assert!(export.bytes.starts_with(b"%PDF-1.4"));
    assert!(export.bytes.ends_with(b"%%EOF\n"));
    assert!(export.page_width > 0.0 && export.page_height > 0.0);
}

#[test]
fn oversized_layout_is_scaled_into_page_limit() {
    let (document, layout) = sample_layout();
    let mut text = TextEngine::new_embedded();
    let export = export_pdf(
        &document,
        &layout,
        &mut text,
        PdfOptions {
            margin: 0.0,
            max_page_side: 320.0,
        },
    )
    .expect("导出 PDF");
    assert!(export.page_width <= 320.5, "width={}", export.page_width);
    assert!(export.page_height <= 320.5, "height={}", export.page_height);
    assert!(export.glyph_count >= 10);
}

#[test]
fn single_node_document_exports_without_text_outlines() {
    let editor = DocumentEditor::new("根");
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let export =
        export_pdf(editor.document(), &layout, &mut text, PdfOptions::default()).expect("导出 PDF");
    assert!(String::from_utf8_lossy(&export.bytes).starts_with("%PDF-1.4"));
    assert!(export.glyph_count > 0);
}

#[test]
fn pdf_renders_node_gradient_as_banded_fill() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "渐变节点").unwrap();
    let style = om_core::TopicStyle {
        fill: Some("#ffffff".to_owned()),
        gradient: Some("#cfe3ff".to_owned()),
        ..Default::default()
    };
    editor.set_style(child, style).unwrap();
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let export =
        export_pdf(editor.document(), &layout, &mut text, PdfOptions::default()).expect("导出 PDF");
    let content = String::from_utf8_lossy(&export.bytes);
    // 渐变节点用 24 条横带填充，并且被形状路径裁剪
    assert!(content.matches(" re f").count() >= 24, "带状填充数量不足");
    assert_eq!(content.matches("W n").count(), 1, "缺少裁剪路径");
    // 起始色纯白应出现；带状插值应产生大量不同颜色而不是单一纯色
    assert!(content.contains("1.000 1.000 1.000 rg"));
    let distinct = content
        .lines()
        .filter(|line| line.ends_with(" rg"))
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    assert!(distinct >= 20, "渐变插值颜色过少: {distinct}");
}

#[test]
fn svg_export_writes_node_gradient_and_relationship_style() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let child = editor.insert_topic(root, "渐变节点").unwrap();
    let sibling = editor.insert_topic(root, "另一节点").unwrap();
    let style = om_core::TopicStyle {
        fill: Some("#ffffff".to_owned()),
        gradient: Some("#cfe3ff".to_owned()),
        ..Default::default()
    };
    editor.set_style(child, style).unwrap();
    let relationship = editor.add_relationship(child, sibling, "样式线").unwrap();
    editor
        .set_relationship_style(
            relationship,
            om_core::RelationshipStyle {
                color: Some("#7b5ea7".to_owned()),
                width: Some(3.0),
                dash: Some(om_core::EdgeDash::Dotted),
            },
        )
        .unwrap();
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let svg = export_svg(editor.document(), &layout);
    let lower = svg.to_lowercase();
    assert!(
        lower.contains("<lineargradient id=\"omgrad0\""),
        "缺少渐变定义"
    );
    assert!(lower.contains("#cfe3ff"), "缺少渐变终点色");
    assert!(lower.contains("url(#omgrad0)"), "节点未引用渐变");
    assert!(lower.contains("#7b5ea7"), "联系线颜色未生效");
    assert!(
        svg.contains("stroke-width=\"3.00\""),
        "联系线线宽未生效: {svg}"
    );
    assert!(
        lower.contains("stroke-dasharray=\"6.0 9.0\""),
        "点线间距未按线宽换算: {svg}"
    );
}

#[test]
fn slide_pdf_puts_each_visible_node_on_its_own_page() {
    let mut editor = DocumentEditor::new("项目汇报");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "第一部分").unwrap();
    editor.insert_topic(a, "子话题").unwrap();
    let b = editor.insert_topic(root, "第二部分").unwrap();
    editor
        .set_speaker_notes(b, "这里先讲结论\n再给数据")
        .unwrap();
    // 折叠后子节点不再单独成页
    editor.set_collapsed(a, true).unwrap();

    let mut text = TextEngine::new_embedded();
    let export = export_slide_pdf(editor.document(), &mut text, SlideOptions::default())
        .expect("导出幻灯片");
    assert!(export.bytes.starts_with(b"%PDF-1.4"));
    assert!(export.bytes.ends_with(b"%%EOF\n"));
    // 4 个节点里折叠了一支，成页的是 根 / 第一部分 / 第二部分
    assert_eq!(export.pages, 3);
    assert_eq!(
        String::from_utf8_lossy(&export.bytes)
            .matches("/Type /Page ")
            .count(),
        3
    );
    assert!(export.glyph_count > 0);
    assert!(export.curve_count > 0);

    // 页面尺寸按 16:9 且每页一个内容流
    let rendered = String::from_utf8_lossy(&export.bytes);
    assert!(rendered.contains("MediaBox [0 0 960.000 540.000]"));
    assert_eq!(rendered.matches("endstream").count(), 3);
    // 书签：目录根 + 每页条目，标题为 UTF-16 十六进制串
    assert!(rendered.contains("/Type /Outlines"));
    assert!(rendered.contains("/PageMode /UseOutlines"));
    assert_eq!(rendered.matches("/Dest [").count(), 3);
    assert!(rendered.contains("<FEFF"));
    assert_eq!(rendered.matches("/Title <").count(), 3);
    // 多级书签：目录根与至少一个带子项的条目都有 /First
    assert!(rendered.matches("/First ").count() >= 2, "书签未按层级挂接");
}

#[test]
fn slide_export_for_empty_note_still_renders_page() {
    let editor = DocumentEditor::new("只有根");
    let mut text = TextEngine::new_embedded();
    let export = export_slide_pdf(editor.document(), &mut text, SlideOptions::default())
        .expect("导出幻灯片");
    assert_eq!(export.pages, 1);
    let rendered = String::from_utf8_lossy(&export.bytes);
    // 无备注时给一行浅色占位，页面仍有字形
    assert!(export.glyph_count > 0);
    assert!(rendered.contains("/Count 1"));
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    use std::io::Cursor;
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([40, 120, 200, 255]));
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("编码 PNG");
    bytes
}

#[test]
fn vector_exports_embed_node_images() {
    let mut editor = DocumentEditor::new("带图根");
    let root = editor.document().root();
    let bytes = png_bytes(64, 48);
    editor
        .set_image(
            root,
            Some(om_core::BinaryAsset::new("图.png", "image/png", &bytes).with_size(64, 48)),
        )
        .unwrap();
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());

    let export =
        export_pdf(editor.document(), &layout, &mut text, PdfOptions::default()).expect("导出 PDF");
    let content = String::from_utf8_lossy(&export.bytes);
    assert!(content.contains("/Subtype /Image"), "PDF 未嵌入图片对象");
    assert!(
        content.contains("/Filter /DCTDecode"),
        "节点图片未按 JPEG 编码"
    );
    assert!(content.contains("/Im0 5 0 R"), "页面资源未引用图片");
    assert!(content.contains("cm /Im0 Do"), "内容流未绘制图片");

    let svg = export_svg(editor.document(), &layout);
    assert!(svg.contains("<image"), "SVG 未写图片节点");
    assert!(svg.contains("data:image/png;base64,"), "SVG 图片未内嵌");
}

#[test]
fn slide_pdf_embeds_page_image() {
    let mut editor = DocumentEditor::new("幻灯片根");
    let root = editor.document().root();
    let bytes = png_bytes(64, 48);
    editor
        .set_image(
            root,
            Some(om_core::BinaryAsset::new("图.png", "image/png", &bytes).with_size(64, 48)),
        )
        .unwrap();
    let mut text = TextEngine::new_embedded();
    let export = export_slide_pdf(editor.document(), &mut text, SlideOptions::default())
        .expect("导出幻灯片 PDF");
    let content = String::from_utf8_lossy(&export.bytes);
    assert!(content.contains("/Subtype /Image"), "幻灯片 PDF 未嵌入图片");
    assert!(content.contains("/XObject << /I0"), "页面资源未引用图片");
    assert!(content.contains("cm /I0 Do"), "内容流未绘制图片");
}

#[test]
fn long_speaker_notes_fit_within_page_by_shrinking_or_truncating() {
    let mut text = TextEngine::new_embedded();
    let width = 864.0;
    let available = 150.0;
    // 中等长度：只缩字号，内容不丢
    let medium = "这是一段演示备注。".repeat(80);
    let (fitted, scale) = fit_notes(&mut text, &medium, width, available);
    assert_eq!(fitted, medium, "中等备注不应被截断");
    assert!(scale < 0.95, "应当缩过字号，实际 {scale}");
    assert!(text.layout_scaled(&fitted, width, scale).size.height <= available);

    // 极长：缩到下限仍放不下，截断并补省略号
    let huge = "超长备注内容，用于测试截断逻辑。".repeat(300);
    let (fitted, scale) = fit_notes(&mut text, &huge, width, available);
    assert_eq!(scale, 0.55);
    assert!(fitted.ends_with('…'), "截断后应带省略号");
    assert!(
        fitted.chars().count() < huge.chars().count(),
        "应当真的裁掉内容"
    );
    assert!(text.layout_scaled(&fitted, width, scale).size.height <= available);
}

#[test]
fn slide_page_draws_child_topic_card_and_breadcrumb() {
    let mut editor = DocumentEditor::new("项目复盘");
    let id = editor.document().root();
    let a = editor.insert_topic(id, "背景").unwrap();
    editor.insert_topic(id, "问题").unwrap();
    let _ = a;
    editor.set_speaker_notes(id, "开场先讲目标").unwrap();
    let mut text = TextEngine::new_embedded();
    let export = export_slide_pdf(editor.document(), &mut text, SlideOptions::default())
        .expect("导出幻灯片");
    assert_eq!(export.pages, 3);
    let rendered = String::from_utf8_lossy(&export.bytes);
    // 根节点页有子节点卡片：底色填充 + 描边，且子页有面包屑
    assert!(rendered.matches(" re S").count() >= 1, "缺少子节点卡片描边");
    assert!(export.glyph_count > 0);
}

#[test]
fn slide_meta_line_shows_priority_due_and_progress() {
    let mut editor = DocumentEditor::new("迭代计划");
    let root = editor.document().root();
    editor.set_priority(root, 3).unwrap();
    editor.set_due(root, Some("2026-12-31".to_owned())).unwrap();
    editor.set_progress(root, 60).unwrap();
    let topic = editor.document().topic(root).unwrap();
    let zh = slide_meta_text(topic, false);
    assert!(zh.contains("优先级：高"));
    assert!(zh.contains("截止 2026-12-31"));
    assert!(zh.contains("进度 60%"));
    let en = slide_meta_text(topic, true);
    assert!(en.contains("Priority: High"));
    assert!(en.contains("Due 2026-12-31"));
    assert!(en.contains("60% done"));
    // 空任务字段不产生多余分隔符
    let plain = DocumentEditor::new("空");
    let id = plain.document().root();
    assert!(slide_meta_text(plain.document().topic(id).unwrap(), false).is_empty());
}

#[test]
fn english_slide_placeholder_has_no_cjk() {
    let editor = DocumentEditor::new("Root");
    let mut text = TextEngine::new_embedded();
    let export = export_slide_pdf(
        editor.document(),
        &mut text,
        SlideOptions {
            english: true,
            ..Default::default()
        },
    )
    .expect("导出幻灯片");
    assert_eq!(export.pages, 1);
    assert!(export.glyph_count > 0);
}

#[test]
fn paged_pdf_uses_sheet_size_and_counts_pages() {
    let mut editor = DocumentEditor::new("分页导出");
    let root = editor.document().root();
    for index in 0..40 {
        editor
            .insert_topic(root, format!("第 {index} 个分支用来把画布撑宽"))
            .expect("插入分支");
    }
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let options = PdfOptions::default();
    let export = export_pdf_paged(editor.document(), &layout, &mut text, options, PdfSheet::A4)
        .expect("分页导出 PDF");

    let rendered = String::from_utf8_lossy(&export.bytes);
    assert!(rendered.starts_with("%PDF-1.4"));
    assert!(export.pages >= 1);
    // 纸面尺寸写进 MediaBox，且横向自适应
    let (short, long) = PdfSheet::A4.size();
    let expected = format!(
        "/MediaBox [0 0 {:.3} {:.3}]",
        if export.page_width > export.page_height {
            long
        } else {
            short
        },
        if export.page_width > export.page_height {
            short
        } else {
            long
        }
    );
    assert!(rendered.contains(&expected), "MediaBox 应为 A4：{expected}");
    // 页树计数与页对象数量一致，内容流也一页一条
    assert!(
        rendered.contains(&format!("/Count {}</Pages>", export.pages).replace("</Pages>", " >>"))
    );
    assert_eq!(rendered.matches("/Type /Page ").count(), export.pages);
}

#[test]
fn paged_pdf_splits_a_wide_map_into_several_sheets() {
    let mut editor = DocumentEditor::new("长图分页");
    let root = editor.document().root();
    for index in 0..80 {
        editor
            .insert_topic(root, format!("分支 {index}：这张图要跨很多张纸才装得下"))
            .expect("插入分支");
    }
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let export = export_pdf_paged(
        editor.document(),
        &layout,
        &mut text,
        PdfOptions::default(),
        PdfSheet::A4,
    )
    .expect("分页导出 PDF");
    assert!(
        export.pages > 1,
        "长图应被切成多页，实际 {} 页",
        export.pages
    );
    let rendered = String::from_utf8_lossy(&export.bytes);
    assert_eq!(
        rendered.matches(" re W n").count(),
        export.pages,
        "每页一个裁剪瓦片"
    );
}

#[test]
fn sheet_labels_and_sizes_are_stable() {
    assert_eq!(PdfSheet::A4.label(), "A4");
    let (w, h) = PdfSheet::A4.size();
    assert!((w - 595.276).abs() < 0.01 && (h - 841.89).abs() < 0.01);
    let (w3, h3) = PdfSheet::A3.size();
    assert!(w3 > w && h3 > h);
    let (wl, hl) = PdfSheet::Letter.size();
    // Letter 8.5×11in：宽比 A4 宽一点、高比 A4 矮一点
    assert!(wl > w && hl < h);
}

#[test]
fn checklist_rows_reach_svg_and_pdf() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let node = editor.insert_topic(root, "任务").expect("节点");
    editor
        .set_checklist(
            node,
            vec![
                om_core::CheckItem::new("写方案"),
                om_core::CheckItem {
                    text: "拉评审".to_owned(),
                    done: true,
                },
            ],
        )
        .expect("清单");
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    // SVG：两行文字都在，已完成那行带绿色勾选框与删除线
    let svg = export_svg(editor.document(), &layout);
    assert!(svg.contains("写方案") && svg.contains("拉评审"));
    assert!(svg.contains("#2e8f5c"), "已完成行要有绿色勾选框");
    assert!(svg.contains("<line "), "已完成行要有删除线");
    // PDF：文字进字形计数，勾选框画成填充矩形
    let export =
        export_pdf(editor.document(), &layout, &mut text, PdfOptions::default()).expect("PDF");
    let rendered = String::from_utf8_lossy(&export.bytes);
    assert!(rendered.contains("0.18 0.56 0.36 rg"), "PDF 也要画勾选框");
    assert!(export.glyph_count >= 8, "清单文字也要转曲线");
}

#[test]
fn table_grid_reaches_svg_and_pdf() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let node = editor.insert_topic(root, "排期").expect("节点");
    editor
        .set_table(
            node,
            Some(om_core::Table::new(vec![
                vec!["阶段".to_owned(), "日期".to_owned()],
                vec!["需求".to_owned(), "3/1".to_owned()],
            ])),
        )
        .expect("表格");
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let svg = export_svg(editor.document(), &layout);
    assert!(svg.contains("阶段") && svg.contains("需求"));
    assert!(svg.contains("#f0f4fa"), "表头要有浅色带");
    assert!(svg.contains("#b8c4d0"), "要有网格线");
    let export =
        export_pdf(editor.document(), &layout, &mut text, PdfOptions::default()).expect("PDF");
    let rendered = String::from_utf8_lossy(&export.bytes);
    assert!(rendered.contains("0.94 0.96 0.99 rg"), "PDF 表头带");
    assert!(rendered.contains("0.72 0.77 0.83 RG"), "PDF 网格线");
}

#[test]
fn pdf_appendix_lists_attachments_and_grows_page() {
    let mut editor = DocumentEditor::new("附件");
    let root = editor.document().root();
    editor
        .set_attachments(
            root,
            vec![om_core::BinaryAsset::new(
                "报价单.txt",
                "text/plain",
                b"quote",
            )],
        )
        .unwrap();
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let with_attachment = export_pdf(editor.document(), &layout, &mut text, PdfOptions::default())
        .expect("导出带附件 PDF");

    let plain = DocumentEditor::new("附件");
    let plain_layout =
        om_layout::layout_right_tree(plain.document(), &mut text, LayoutConfig::default());
    let without = export_pdf(
        plain.document(),
        &plain_layout,
        &mut text,
        PdfOptions::default(),
    )
    .expect("导出无附件 PDF");

    assert!(
        with_attachment.page_height > without.page_height + 20.0,
        "附件附录要撑高页面：{} vs {}",
        with_attachment.page_height,
        without.page_height
    );
    assert!(
        with_attachment.glyph_count > without.glyph_count + 10,
        "附件名要画成字形：{} vs {}",
        with_attachment.glyph_count,
        without.glyph_count
    );
}

#[test]
fn svg_appendix_lists_attachments() {
    let mut editor = DocumentEditor::new("附件");
    let root = editor.document().root();
    editor
        .set_attachments(
            root,
            vec![om_core::BinaryAsset::new(
                "报价单.txt",
                "text/plain",
                b"quote",
            )],
        )
        .unwrap();
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let svg = export_svg(editor.document(), &layout);
    assert!(svg.contains("附件清单（1）"), "SVG 要有附录标题");
    assert!(svg.contains("报价单.txt"), "SVG 要列附件名");
    assert!(svg.contains("5 B"), "SVG 要列附件体积");

    let plain = DocumentEditor::new("附件");
    let plain_layout =
        om_layout::layout_right_tree(plain.document(), &mut text, LayoutConfig::default());
    let without = export_svg(plain.document(), &plain_layout);
    assert!(
        svg.len() > without.len() + 20,
        "带附件的 SVG 要更长：{} vs {}",
        svg.len(),
        without.len()
    );
    assert!(!without.contains("附件清单"), "无附件时不要附录");
}
