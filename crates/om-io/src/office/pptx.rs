//! PPTX 导出（批14）：不依赖 Office 库，手写最小 OOXML 包。
//!
//! 一页一个一级分支：标题是分支名，正文挂它的后代（最多两层、12 条），
//! 没有分支时退化成一页，标题为根节点、正文为全部一级子节点。
//! 走的是和 docx/xlsx 同一套 `zip` + `stored()`，生成物能被 PowerPoint / WPS / Keynote 打开。

use om_core::Document;
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;

use super::{escape_xml, stored, temporary_path};
use crate::IoError;
use zip::ZipWriter;

/// 幻灯片画布：16:9，单位 EMU（英寸的 1/914400）。
const SLIDE_CX: u32 = 12_192_000;
const SLIDE_CY: u32 = 6_858_000;
/// 正文最多挂多少条。
const MAX_BULLETS: usize = 12;

/// 一页的内容：标题 + 正文条目 + 可选配图 + 备注讲稿。
struct Slide {
    title: String,
    bullets: Vec<String>,
    image: Option<SlideImage>,
    notes: String,
}

/// 已解码的幻灯片配图：包内扩展名、原图字节、像素宽高。
struct SlideImage {
    ext: String,
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

fn slide_image(image: &om_core::BinaryAsset) -> Option<SlideImage> {
    let bytes = image.decode().ok()?;
    let ext = match image.mime.to_ascii_lowercase().as_str() {
        "image/png" => "png".to_owned(),
        "image/jpeg" | "image/jpg" => "jpg".to_owned(),
        "image/gif" => "gif".to_owned(),
        "image/bmp" => "bmp".to_owned(),
        "image/svg+xml" => "svg".to_owned(),
        _ => image
            .name
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .filter(|ext| !ext.is_empty() && ext.len() <= 5)
            .unwrap_or_else(|| "png".to_owned()),
    };
    Some(SlideImage {
        ext,
        bytes,
        width: image.width.unwrap_or(480).max(1),
        height: image.height.unwrap_or(300).max(1),
    })
}

/// 分支没有配图时，取子树里第一张图，保证带图内容不整页丢。
fn first_image(document: &Document, children: &[om_core::TopicId]) -> Option<SlideImage> {
    for id in children {
        let Some(topic) = document.topic(*id) else {
            continue;
        };
        if let Some(image) = topic.image.as_ref().and_then(slide_image) {
            return Some(image);
        }
        if let Some(image) = first_image(document, &topic.children) {
            return Some(image);
        }
    }
    None
}

/// 把文档摊成一页一分支的放映稿。
fn plan_slides(document: &Document) -> Vec<Slide> {
    let root = document.root();
    let branches = document
        .topic(root)
        .map(|topic| topic.children.clone())
        .unwrap_or_default();
    if branches.is_empty() {
        let root_topic = document.topic(root);
        let mut slides = vec![Slide {
            title: root_topic.map(|t| t.title.clone()).unwrap_or_default(),
            bullets: Vec::new(),
            image: root_topic.and_then(|topic| {
                topic
                    .image
                    .as_ref()
                    .and_then(slide_image)
                    .or_else(|| first_image(document, &topic.children))
            }),
            notes: collect_speaker_notes(document, root),
        }];
        append_attachment_slides(document, &mut slides);
        return slides;
    }
    let mut slides: Vec<Slide> = branches
        .iter()
        .filter_map(|id| document.topic(*id).map(|topic| (*id, topic)))
        .map(|(id, branch)| {
            let mut bullets = Vec::new();
            collect_bullets(document, &branch.children, 1, &mut bullets);
            Slide {
                title: branch.title.clone(),
                bullets,
                image: branch
                    .image
                    .as_ref()
                    .and_then(slide_image)
                    .or_else(|| first_image(document, &branch.children)),
                notes: collect_speaker_notes(document, id),
            }
        })
        .collect();
    append_attachment_slides(document, &mut slides);
    slides
}

/// 附件清单页：放映稿末尾按 12 条一页列出「节点路径：文件名（体积）」。
/// 没有附件时什么都不加，页数与旧版一致。
fn append_attachment_slides(document: &Document, slides: &mut Vec<Slide>) {
    const PER_SLIDE: usize = 12;
    let mut entries = Vec::new();
    let mut total = 0usize;
    collect_attachment_lines(
        document,
        document.root(),
        &mut String::new(),
        &mut entries,
        &mut total,
    );
    let floating: Vec<_> = document.floating_roots().map(|topic| topic.id).collect();
    for id in floating {
        collect_attachment_lines(document, id, &mut String::new(), &mut entries, &mut total);
    }
    if total == 0 {
        return;
    }
    let pages = entries.len().div_ceil(PER_SLIDE);
    for (page, chunk) in entries.chunks(PER_SLIDE).enumerate() {
        let title = if pages > 1 {
            format!("附件清单（{total}）{}/{}", page + 1, pages)
        } else {
            format!("附件清单（{total}）")
        };
        slides.push(Slide {
            title,
            bullets: chunk.to_vec(),
            image: None,
            notes: String::new(),
        });
    }
}

fn collect_attachment_lines(
    document: &Document,
    id: om_core::TopicId,
    path: &mut String,
    entries: &mut Vec<String>,
    total: &mut usize,
) {
    let Some(topic) = document.topic(id) else {
        return;
    };
    let previous = path.len();
    if !topic.title.trim().is_empty() {
        if !path.is_empty() {
            path.push('›');
        }
        path.push_str(topic.title.trim());
    }
    for asset in &topic.attachments {
        *total += 1;
        entries.push(format!(
            "{path}：{}（{}）",
            asset.name,
            attachment_size(asset.byte_len())
        ));
    }
    for child in &topic.children {
        collect_attachment_lines(document, *child, path, entries, total);
    }
    path.truncate(previous);
}

fn attachment_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn collect_bullets(
    document: &Document,
    children: &[om_core::TopicId],
    depth: usize,
    out: &mut Vec<String>,
) {
    for id in children {
        if out.len() >= MAX_BULLETS {
            return;
        }
        let Some(topic) = document.topic(*id) else {
            continue;
        };
        let indent = "    ".repeat(depth.saturating_sub(1));
        out.push(format!("{indent}{}", topic.title));
        if depth < 2 {
            collect_bullets(document, &topic.children, depth + 1, out);
        }
    }
}

/// 备注页讲稿：分支自己的演说备注打头，子树的备注按「标题：讲稿」逐条接上。
fn collect_speaker_notes(document: &Document, id: om_core::TopicId) -> String {
    fn walk(document: &Document, id: om_core::TopicId, lines: &mut Vec<String>) {
        let Some(topic) = document.topic(id) else {
            return;
        };
        let speech = topic.speaker_notes.trim();
        if !speech.is_empty() {
            if lines.is_empty() {
                lines.push(speech.to_owned());
            } else {
                lines.push(format!("{}：{}", topic.title.trim(), speech));
            }
        }
        for child in &topic.children {
            walk(document, *child, lines);
        }
    }
    let mut lines = Vec::new();
    walk(document, id, &mut lines);
    lines.join("\n")
}

fn shape_tree() -> &'static str {
    r#"<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#
}

/// 标题框的排版预算：宽 10,516,000 EMU ≈ 828 pt、高 ≈ 94 pt，按两行估。
const TITLE_BOX_WIDTH_PT: f64 = 828.0;
const TITLE_MAX_LINES: f64 = 2.0;
/// 逐级缩小字号（单位：百分之一磅），从 32pt 一路降到 20pt。
const TITLE_SIZES: [u32; 7] = [3200, 3000, 2800, 2600, 2400, 2200, 2000];

fn glyph_weight(character: char) -> f64 {
    // 中文与全角字符按 1 em 计，拉丁字母与数字按 0.55 em 计
    if (character as u32) < 0x2E80 {
        0.55
    } else {
        1.0
    }
}

fn title_width(title: &str) -> f64 {
    title.chars().map(glyph_weight).sum()
}

/// 长标题自适应：先逐级缩字号，缩到 20pt 还放不下就截断补省略号。
/// 否则 PowerPoint 里标题会溢出标题框，压到正文上。
fn fit_title(raw: &str) -> (String, u32) {
    let usable = TITLE_BOX_WIDTH_PT * 0.9 * TITLE_MAX_LINES;
    let width = title_width(raw);
    for size in TITLE_SIZES {
        if width * (size as f64 / 100.0) <= usable {
            return (raw.to_owned(), size);
        }
    }
    let size = TITLE_SIZES[TITLE_SIZES.len() - 1];
    let capacity = usable / (size as f64 / 100.0) - 1.0;
    let mut kept = String::new();
    let mut used = 0.0;
    for character in raw.chars() {
        let weight = glyph_weight(character);
        if used + weight > capacity {
            break;
        }
        used += weight;
        kept.push(character);
    }
    kept.push('…');
    (kept, size)
}

/// 文本框：左上角 + 宽高 + 字号；段落逐条写，标题加粗。
#[allow(clippy::too_many_arguments)] // 几何参数按 OOXML 顺序平铺，比塞结构体更好读
fn text_box(
    id: u32,
    name: &str,
    x: u32,
    y: u32,
    cx: u32,
    cy: u32,
    size: u32,
    bold: bool,
    lines: &[String],
) -> String {
    let mut body = String::new();
    if lines.is_empty() {
        body.push_str(r#"<a:p><a:endParaRPr lang="zh-CN"/></a:p>"#);
    }
    for line in lines {
        let _ = write!(
            body,
            r#"<a:p><a:pPr marL="0" indent="0"/><a:r><a:rPr lang="zh-CN" sz="{size}"{} dirty="0"/><a:t>{}</a:t></a:r></a:p>"#,
            if bold { r#" b="1""# } else { "" },
            escape_xml(line)
        );
    }
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr wrap="square" lIns="91440" tIns="45720" rIns="91440" bIns="45720"/><a:lstStyle/>{body}</p:txBody></p:sp>"#
    )
}

/// 右侧配图框，按原图比例缩进 4300×3400 千 EMU 的框内居中。
fn picture_xml(image: &SlideImage) -> String {
    let box_w = 4_300_000f64;
    let box_h = 3_400_000f64;
    let box_x = 7_200_000f64;
    let box_y = 1_900_000f64;
    let scale = (box_w / image.width as f64).min(box_h / image.height as f64);
    let cx = (image.width as f64 * scale).round().max(1.0) as u32;
    let cy = (image.height as f64 * scale).round().max(1.0) as u32;
    let x = (box_x + (box_w - cx as f64) / 2.0).round() as u32;
    let y = (box_y + (box_h - cy as f64) / 2.0).round() as u32;
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="4" name="Slide Image"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdImg1"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    )
}

/// 备注页：一条备注一段，空行用空段落保留。
fn notes_slide_xml(slide: &Slide) -> String {
    let mut paragraphs = String::new();
    for line in slide.notes.split('\n') {
        if line.trim().is_empty() {
            paragraphs.push_str(r#"<a:p><a:endParaRPr lang="zh-CN"/></a:p>"#);
        } else {
            let _ = write!(
                paragraphs,
                r#"<a:p><a:r><a:rPr lang="zh-CN" sz="1200" dirty="0"/><a:t>{}</a:t></a:r></a:p>"#,
                escape_xml(line)
            );
        }
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:notes xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld>{}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes"/><p:cNvSpPr txBox="1"/><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="914400"/><a:ext cx="5480760" cy="6858000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>"#,
        shape_tree()
    )
}

/// 备注母版：只为让 PowerPoint / WPS 有合法的备注占位结构。
fn notes_master_xml() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:notesMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld name="OpenMind Notes">{}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Notes Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="body" idx="1"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="685800" y="914400"/><a:ext cx="5480760" cy="6858000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="zh-CN"/></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:notesStyle><a:lvl1pPr><a:defRPr sz="1200"/></a:lvl1pPr></p:notesStyle></p:notesMaster>"#,
        shape_tree()
    )
}

fn slide_xml(slide: &Slide) -> String {
    let (title_text, title_size) = fit_title(slide.title.trim());
    let title = text_box(
        2,
        "Title",
        838_100,
        457_200,
        10_516_000,
        1_200_000,
        title_size,
        true,
        std::slice::from_ref(&title_text),
    );
    let body = text_box(
        3,
        "Body",
        838_100,
        1_828_800,
        10_516_000,
        4_572_000,
        1800,
        false,
        &slide.bullets,
    );
    let picture = slide.image.as_ref().map(picture_xml).unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld>{}{title}{body}{picture}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#,
        shape_tree()
    )
}

fn theme_xml() -> &'static str {
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="OpenMind"><a:themeElements><a:clrScheme name="OpenMind"><a:dk1><a:srgbClr val="1A262E"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="22302A"/></a:dk2><a:lt2><a:srgbClr val="F2F6F3"/></a:lt2><a:accent1><a:srgbClr val="3D7A57"/></a:accent1><a:accent2><a:srgbClr val="2E5F8A"/></a:accent2><a:accent3><a:srgbClr val="C07A2C"/></a:accent3><a:accent4><a:srgbClr val="8C5A8C"/></a:accent4><a:accent5><a:srgbClr val="4C8C8C"/></a:accent5><a:accent6><a:srgbClr val="A34A4A"/></a:accent6><a:hlink><a:srgbClr val="1C4EC4"/></a:hlink><a:folHlink><a:srgbClr val="6A508C"/></a:folHlink></a:clrScheme><a:fontScheme name="OpenMind"><a:majorFont><a:latin typeface="Segoe UI"/><a:ea typeface="Microsoft YaHei"/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Segoe UI"/><a:ea typeface="Microsoft YaHei"/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="OpenMind"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:tint val="50000"/></a:schemeClr></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:shade val="50000"/></a:schemeClr></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/></a:ln><a:ln w="12700" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/></a:ln><a:ln w="19050" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:tint val="95000"/></a:schemeClr></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:shade val="90000"/></a:schemeClr></a:solidFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#
}

fn presentation_xml(slides: usize, notes_master: bool) -> String {
    let mut ids = String::new();
    for index in 0..slides {
        let _ = write!(
            ids,
            r#"<p:sldId id="{}" r:id="rId{}"/>"#,
            256 + index,
            index + 2
        );
    }
    let notes_id = if notes_master {
        format!(
            r#"<p:notesMasterIdLst><p:notesMasterId r:id="rId{}"/></p:notesMasterIdLst>"#,
            slides + 3
        )
    } else {
        String::new()
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>{notes_id}<p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx="{SLIDE_CX}" cy="{SLIDE_CY}" type="screen16x9"/><p:notesSz cx="6858000" cy="9144000"/><p:defaultTextStyle><a:defPPr><a:defRPr lang="zh-CN"/></a:defPPr></p:defaultTextStyle></p:presentation>"#
    )
}

fn presentation_rels(slides: usize, notes_master: bool) -> String {
    let mut rels = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>"#,
    );
    for index in 0..slides {
        let _ = write!(
            rels,
            r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{}.xml"/>"#,
            index + 2,
            index + 1
        );
    }
    let _ = write!(
        rels,
        r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>"#,
        slides + 2
    );
    if notes_master {
        let _ = write!(
            rels,
            r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster" Target="notesMasters/notesMaster1.xml"/>"#,
            slides + 3
        );
    }
    rels.push_str("</Relationships>");
    rels
}

fn content_types(slides: &[Slide]) -> String {
    let mut overrides = String::new();
    for index in 0..slides.len() {
        let _ = write!(
            overrides,
            r#"<Override PartName="/ppt/slides/slide{}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>"#,
            index + 1
        );
    }
    let mut defaults = String::new();
    let mut seen: Vec<String> = Vec::new();
    for slide in slides {
        let Some(image) = slide.image.as_ref() else {
            continue;
        };
        if seen.iter().any(|ext| ext == &image.ext) {
            continue;
        }
        let mime = match image.ext.as_str() {
            "png" => "image/png",
            "jpg" => "image/jpeg",
            "gif" => "image/gif",
            "bmp" => "image/bmp",
            "svg" => "image/svg+xml",
            _ => "application/octet-stream",
        };
        let _ = write!(
            defaults,
            r#"<Default Extension="{}" ContentType="{mime}"/>"#,
            image.ext
        );
        seen.push(image.ext.clone());
    }
    let has_notes = slides.iter().any(|slide| !slide.notes.trim().is_empty());
    if has_notes {
        overrides.push_str(
            r#"<Override PartName="/ppt/notesMasters/notesMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"/>"#,
        );
        for (index, slide) in slides.iter().enumerate() {
            if slide.notes.trim().is_empty() {
                continue;
            }
            let _ = write!(
                overrides,
                r#"<Override PartName="/ppt/notesSlides/notesSlide{}.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.notesSlide+xml"/>"#,
                index + 1
            );
        }
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{defaults}<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/><Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>{overrides}</Types>"#
    )
}

/// 导出 PPTX：一页一个一级分支，返回页数。
pub fn export_pptx_file(path: &Path, document: &Document) -> Result<usize, IoError> {
    let slides = plan_slides(document);
    let bytes = export_pptx(document)?;
    let temporary = temporary_path(path);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    {
        let mut file = fs::File::create(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    fs::rename(&temporary, path)?;
    Ok(slides.len())
}

/// 生成 PPTX 字节（供自检与测试直接核对包结构）。
pub fn export_pptx(document: &Document) -> Result<Vec<u8>, IoError> {
    let slides = plan_slides(document);
    let has_notes = slides.iter().any(|slide| !slide.notes.trim().is_empty());
    let mut writer = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let put = |name: &str, body: &str, writer: &mut ZipWriter<std::io::Cursor<Vec<u8>>>| {
        writer.start_file(name, stored())?;
        writer.write_all(body.as_bytes())?;
        Ok::<(), IoError>(())
    };
    put("[Content_Types].xml", &content_types(&slides), &mut writer)?;
    put(
        "_rels/.rels",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/></Relationships>"#,
        &mut writer,
    )?;
    put(
        "ppt/presentation.xml",
        &presentation_xml(slides.len(), has_notes),
        &mut writer,
    )?;
    put(
        "ppt/_rels/presentation.xml.rels",
        &presentation_rels(slides.len(), has_notes),
        &mut writer,
    )?;
    put("ppt/theme/theme1.xml", theme_xml(), &mut writer)?;
    put(
        "ppt/slideMasters/slideMaster1.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld name="OpenMind">{}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="838100" y="457200"/><a:ext cx="10516000" cy="1325563"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="zh-CN"/></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle><a:lvl1pPr><a:defRPr sz="3200" b="1"/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr><a:defRPr sz="1800"/></a:lvl1pPr></p:bodyStyle><p:otherStyle/></p:txStyles></p:sldMaster>"#,
            shape_tree()
        ),
        &mut writer,
    )?;
    put(
        "ppt/slideMasters/_rels/slideMaster1.xml.rels",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/></Relationships>"#,
        &mut writer,
    )?;
    put(
        "ppt/slideLayouts/slideLayout1.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="blank" preserve="1"><p:cSld name="Blank">{}<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title Placeholder"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="zh-CN"/></a:p></p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#,
            shape_tree()
        ),
        &mut writer,
    )?;
    put(
        "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#,
        &mut writer,
    )?;
    if has_notes {
        put(
            "ppt/notesMasters/notesMaster1.xml",
            &notes_master_xml(),
            &mut writer,
        )?;
        put(
            "ppt/notesMasters/_rels/notesMaster1.xml.rels",
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/></Relationships>"#,
            &mut writer,
        )?;
    }
    for (index, slide) in slides.iter().enumerate() {
        let number = index + 1;
        put(
            &format!("ppt/slides/slide{number}.xml"),
            &slide_xml(slide),
            &mut writer,
        )?;
        let mut rels = String::from(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>"#,
        );
        if let Some(image) = slide.image.as_ref() {
            let _ = write!(
                rels,
                r#"<Relationship Id="rIdImg1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image{number}.{}"/>"#,
                image.ext
            );
        }
        if !slide.notes.trim().is_empty() {
            let _ = write!(
                rels,
                r#"<Relationship Id="rIdNotes" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide{number}.xml"/>"#
            );
        }
        rels.push_str("</Relationships>");
        put(
            &format!("ppt/slides/_rels/slide{number}.xml.rels"),
            &rels,
            &mut writer,
        )?;
        if let Some(image) = slide.image.as_ref() {
            writer.start_file(format!("ppt/media/image{number}.{}", image.ext), stored())?;
            writer.write_all(&image.bytes)?;
        }
        if !slide.notes.trim().is_empty() {
            put(
                &format!("ppt/notesSlides/notesSlide{number}.xml"),
                &notes_slide_xml(slide),
                &mut writer,
            )?;
            put(
                &format!("ppt/notesSlides/_rels/notesSlide{number}.xml.rels"),
                &format!(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesMaster" Target="../notesMasters/notesMaster1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="../slides/slide{number}.xml"/></Relationships>"#
                ),
                &mut writer,
            )?;
        }
    }
    let cursor = writer.finish()?;
    Ok(cursor.into_inner())
}

#[cfg(test)]
mod title_tests {
    use super::{fit_title, title_width};

    #[test]
    fn short_title_keeps_full_size() {
        let (text, size) = fit_title("季度复盘");
        assert_eq!(text, "季度复盘");
        assert_eq!(size, 3200);
    }

    #[test]
    fn medium_title_shrinks_without_cutting() {
        // 54 个汉字：32pt 两行放不下，26pt 刚好放得下，所以只缩字号、不截断
        let raw = "渠道结构复盘".repeat(9);
        let (text, size) = fit_title(&raw);
        assert_eq!(text, raw, "还能放下时不许截断");
        assert_eq!(size, 2600, "54 字应在 26pt 收住");
    }

    #[test]
    fn very_long_title_is_truncated_with_ellipsis() {
        // 84 个汉字：连 20pt 两行都放不下，必须截断
        let raw = "全渠道经营复盘".repeat(12);
        let (text, size) = fit_title(&raw);
        assert_eq!(size, 2000);
        assert!(text.ends_with('…'), "{text}");
        assert!(text.chars().count() < raw.chars().count());
    }

    #[test]
    fn width_counts_cjk_double() {
        assert!(title_width("中文标题") > title_width("abcdef"));
    }
}
