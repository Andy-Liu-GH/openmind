//! Word（.docx）导出：根节点为一级标题，逐级下沉，最多 6 级标题。

use super::*;

/// 单个附件超过这个体积就不往 Word 里嵌，避免导出包膨胀到无法打开。
const MAX_WORD_EMBED: usize = 32 * 1024 * 1024;
/// OLE 对象图标（1×1 PNG，VML 按 18pt 放大显示）。
const OLE_ICON_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

/// 导出 Word：根节点为一级标题，逐级下沉，最多 6 级标题，更深层级用缩进段落。
pub fn export_word_file(path: impl AsRef<Path>, document: &Document) -> Result<(), IoError> {
    let path = path.as_ref();
    let mut body = String::new();
    let mut images = WordImages::default();
    write_word_children_with_images(document, document.root(), 1, &mut body, &mut images);
    // 自由主题接在正文后，用一级标题分开，避免导出时整块丢失
    let floating: Vec<_> = document.floating_roots().map(|topic| topic.id).collect();
    if !floating.is_empty() {
        let _ = writeln!(
            body,
            "<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t xml:space=\"preserve\">自由主题</w:t></w:r></w:p>"
        );
        for id in floating {
            write_word_children_with_images(document, id, 2, &mut body, &mut images);
        }
    }
    write_word_attachment_appendix(document, &mut body);
    let document_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
xmlns:o=\"urn:schemas-microsoft-com:office:office\" \
xmlns:v=\"urn:schemas-microsoft-com:vml\" \
xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" \
xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1440\" \
w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/>\
</w:sectPr></w:body></w:document>"
    );

    let temporary = temporary_path(path);
    {
        let file = fs::File::create(&temporary)?;
        let mut zip = ZipWriter::new(file);
        zip.start_file("[Content_Types].xml", stored())?;
        zip.write_all(images.content_types().as_bytes())?;
        zip.start_file("_rels/.rels", stored())?;
        zip.write_all(RELS_DOCX.as_bytes())?;
        zip.start_file("word/document.xml", stored())?;
        zip.write_all(document_xml.as_bytes())?;
        if !images.entries.is_empty() || !images.embeddings.is_empty() {
            zip.start_file("word/_rels/document.xml.rels", stored())?;
            zip.write_all(images.document_rels().as_bytes())?;
            for (target, _, bytes) in &images.entries {
                zip.start_file(format!("word/{target}"), stored())?;
                zip.write_all(bytes)?;
            }
            for (target, _, bytes) in &images.embeddings {
                zip.start_file(format!("word/{target}"), stored())?;
                zip.write_all(bytes)?;
            }
        }
        zip.finish()?;
    }
    commit_temp(&temporary, path)?;
    Ok(())
}

/// 导出过程中的图片清单：图片编号、包内目标路径与原图字节。
#[derive(Default)]
struct WordImages {
    /// `(media/imageN.ext, relationship id, bytes)`
    entries: Vec<(String, String, Vec<u8>)>,
    /// `(embeddings/oleObjectN.bin, relationship id, bytes)`：真正嵌入的附件包
    embeddings: Vec<(String, String, Vec<u8>)>,
}

impl WordImages {
    /// 登记一张图片并返回 `(rId, 目标路径, 宽像素, 高像素, 序号)`，无法解码时返回 None。
    fn add(&mut self, image: &om_core::BinaryAsset) -> Option<(String, String, u32, u32, u32)> {
        let bytes = image.decode().ok()?;
        let number = self.entries.len() + 1;
        let ext = word_image_extension(image);
        let target = format!("media/image{number}.{ext}");
        let rid = format!("rIdImg{number}");
        let width = image.width.unwrap_or(480).clamp(1, 960);
        let height = image
            .height
            .map(|height| {
                ((height as f32) * (width as f32) / (image.width.unwrap_or(width) as f32))
                    .round()
                    .max(1.0) as u32
            })
            .unwrap_or(240)
            .clamp(1, 1200);
        self.entries.push((target.clone(), rid.clone(), bytes));
        Some((rid, target, width, height, number as u32))
    }

    /// 把附件包进 Word：返回 `(rId, 包内目标路径, 展示名)`；过大的附件不嵌。
    fn add_attachment(&mut self, asset: &om_core::BinaryAsset) -> Option<(String, String, String)> {
        if asset.byte_len() > MAX_WORD_EMBED {
            return None;
        }
        let bytes = embedded::ole_package(&asset.name, &asset.decode().ok()?).ok()?;
        let number = self.embeddings.len() + 1;
        let target = format!("embeddings/oleObject{number}.bin");
        let rid = format!("rIdOle{number}");
        self.embeddings.push((target.clone(), rid.clone(), bytes));
        Some((rid, target, asset.name.clone()))
    }

    /// OLE 对象需要一个图标：所有附件共用一个 1×1 PNG，按 18pt 显示。
    fn ole_icon_rid(&mut self) -> Option<String> {
        if let Some((_, rid, _)) = self
            .entries
            .iter()
            .find(|(target, _, _)| target.starts_with("media/oleIcon"))
        {
            return Some(rid.clone());
        }
        let icon = om_core::BinaryAsset {
            name: "oleIcon.png".to_owned(),
            mime: "image/png".to_owned(),
            data: OLE_ICON_PNG.to_owned(),
            width: Some(1),
            height: Some(1),
        };
        self.add(&icon).map(|(rid, _, _, _, _)| rid)
    }

    fn content_types(&self) -> String {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>",
        );
        for ext in self.extensions() {
            let mime = match ext.as_str() {
                "png" => "image/png",
                "jpg" => "image/jpeg",
                "gif" => "image/gif",
                "bmp" => "image/bmp",
                "svg" => "image/svg+xml",
                _ => "application/octet-stream",
            };
            let _ = write!(xml, "<Default Extension=\"{ext}\" ContentType=\"{mime}\"/>");
        }
        xml.push_str(
            "<Override PartName=\"/word/document.xml\" \
ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>",
        );
        for (target, _, _) in &self.embeddings {
            let _ = write!(
                xml,
                "<Override PartName=\"/word/{target}\" \
ContentType=\"application/vnd.openxmlformats-officedocument.oleObject\"/>"
            );
        }
        xml.push_str("</Types>");
        xml
    }

    fn extensions(&self) -> Vec<String> {
        let mut list: Vec<String> = Vec::new();
        for (target, _, _) in &self.entries {
            if let Some((_, ext)) = target.rsplit_once('.') {
                if !list.iter().any(|seen| seen == ext) {
                    list.push(ext.to_owned());
                }
            }
        }
        list
    }

    fn document_rels(&self) -> String {
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
        );
        for (target, rid, _) in &self.entries {
            let _ = write!(
                xml,
                "<Relationship Id=\"{rid}\" \
Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" \
Target=\"{target}\"/>"
            );
        }
        for (target, rid, _) in &self.embeddings {
            let _ = write!(
                xml,
                "<Relationship Id=\"{rid}\" \
Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject\" \
Target=\"{target}\"/>"
            );
        }
        xml.push_str("</Relationships>");
        xml
    }
}

fn word_human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn word_image_extension(image: &om_core::BinaryAsset) -> String {
    match image.mime.to_ascii_lowercase().as_str() {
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
            .unwrap_or_else(|| "bin".to_owned()),
    }
}

#[cfg(test)]
pub(crate) fn write_word_children(
    document: &Document,
    id: TopicId,
    depth: usize,
    out: &mut String,
) {
    let mut images = WordImages::default();
    write_word_children_with_images(document, id, depth, out, &mut images);
}

fn write_word_children_with_images(
    document: &Document,
    id: TopicId,
    depth: usize,
    out: &mut String,
    images: &mut WordImages,
) {
    let Some(topic) = document.topic(id) else {
        return;
    };
    if depth <= 6 {
        let _ = writeln!(
            out,
            "<w:p><w:pPr><w:pStyle w:val=\"Heading{depth}\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(&topic.title)
        );
    } else {
        let indent = 240 + (depth - 7) * 240;
        let _ = writeln!(
            out,
            "<w:p><w:pPr><w:ind w:left=\"{indent}\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(&topic.title)
        );
    }
    // 内嵌图片（批34）：内联 DrawingML，按 9525 EMU/px 换算，宽度上限 960 px
    if let Some(image) = topic.image.as_ref() {
        if let Some((rid, name, width, height, number)) = images.add(image) {
            let cx = width as u64 * 9525;
            let cy = height as u64 * 9525;
            let indent = depth.min(7) * 240;
            let _ = writeln!(
                out,
                "<w:p><w:pPr><w:ind w:left=\"{indent}\"/></w:pPr><w:r><w:drawing>\
<wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
<wp:extent cx=\"{cx}\" cy=\"{cy}\"/>\
<wp:docPr id=\"{}\" name=\"{}\"/>\
<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<pic:pic><pic:nvPicPr><pic:cNvPr id=\"{}\" name=\"{}\"/><pic:cNvPicPr/></pic:nvPicPr>\
<pic:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
<pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic>\
</a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>",
                number,
                escape_xml(&format!("图片 {name}")),
                number,
                escape_xml(&name)
            );
        }
    }
    if !topic.notes.trim().is_empty() {
        let _ = writeln!(
            out,
            "<w:p><w:pPr><w:ind w:left=\"{}\"/><w:rPr><w:i/><w:color w:val=\"808080\"/></w:rPr></w:pPr><w:r><w:rPr><w:i/><w:color w:val=\"808080\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            depth.min(7) * 240,
            escape_xml(&topic.notes.replace('\n', " "))
        );
    }
    if !topic.speaker_notes.trim().is_empty() {
        let _ = writeln!(
            out,
            "<w:p><w:pPr><w:ind w:left=\"{}\"/></w:pPr><w:r><w:rPr><w:i/><w:color w:val=\"4F5B66\"/></w:rPr><w:t xml:space=\"preserve\">🎤 {}</w:t></w:r></w:p>",
            depth.min(7) * 240,
            escape_xml(&topic.speaker_notes.replace('\n', " "))
        );
    }
    let task = topic_task_text(topic);
    if !task.is_empty() {
        let _ = writeln!(
            out,
            "<w:p><w:pPr><w:ind w:left=\"{}\"/></w:pPr><w:r><w:rPr><w:color w:val=\"8A9099\"/><w:sz w:val=\"16\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            depth.min(7) * 240,
            escape_xml(&task)
        );
    }
    // 检查清单与表格（批12/13）也落到 Word：清单一行一条带勾选框，表格一行一条按竖线分隔
    for item in &topic.checklist {
        let mark = if item.done { "☑" } else { "☐" };
        let _ = writeln!(
            out,
            "<w:p><w:pPr><w:ind w:left=\"{}\"/></w:pPr><w:r><w:t xml:space=\"preserve\">{} {}</w:t></w:r></w:p>",
            depth.min(7) * 240,
            mark,
            escape_xml(&item.text.replace('\n', " "))
        );
    }
    if let Some(table) = topic.table.as_ref().filter(|table| !table.is_empty()) {
        for row in &table.rows {
            let _ = writeln!(
                out,
                "<w:p><w:pPr><w:ind w:left=\"{}\"/></w:pPr><w:r><w:rPr><w:color w:val=\"5B6B78\"/><w:sz w:val=\"18\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                depth.min(7) * 240,
                escape_xml(&row.join(" | "))
            );
        }
    }
    if !topic.labels.is_empty() {
        let labels = topic.labels.join(" · ");
        let _ = writeln!(
            out,
            "<w:p><w:pPr><w:ind w:left=\"{}\"/></w:pPr><w:r><w:rPr><w:color w:val=\"3D7A57\"/><w:sz w:val=\"16\"/></w:rPr><w:t xml:space=\"preserve\">标签：{}</w:t></w:r></w:p>",
            depth.min(7) * 240,
            escape_xml(&labels)
        );
    }
    if let Some(link) = topic.hyperlink.as_deref().map(str::trim) {
        if !link.is_empty() {
            let _ = writeln!(
                out,
                "<w:p><w:pPr><w:ind w:left=\"{}\"/></w:pPr><w:r><w:rPr><w:color w:val=\"2F5D8A\"/><w:u w:val=\"single\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
                depth.min(7) * 240,
                escape_xml(link)
            );
        }
    }
    if !topic.attachments.is_empty() {
        for asset in &topic.attachments {
            let indent = depth.min(7) * 240;
            match images.add_attachment(asset) {
                Some((rid, _target, name)) => {
                    let number = images.embeddings.len();
                    let icon_rid = images.ole_icon_rid().unwrap_or_default();
                    let _ = writeln!(
                        out,
                        "<w:p><w:pPr><w:ind w:left=\"{indent}\"/></w:pPr>\
<w:r><w:rPr><w:color w:val=\"5B6B78\"/><w:sz w:val=\"16\"/></w:rPr><w:t xml:space=\"preserve\">📎 附件：</w:t></w:r>\
<w:r><w:object w:dxaOrig=\"360\" w:dyaOrig=\"360\"><v:shape id=\"_x0000_i{shape}\" type=\"#_x0000_t75\" \
style=\"width:18pt;height:18pt\" o:ole=\"\"><v:imagedata r:id=\"{icon_rid}\" o:title=\"\"/></v:shape>\
<o:OLEObject Type=\"Embed\" ProgID=\"Package\" ShapeID=\"_x0000_i{shape}\" DrawAspect=\"Icon\" \
ObjectID=\"_om{number}\" r:id=\"{rid}\"/></w:object></w:r>\
<w:r><w:rPr><w:color w:val=\"5B6B78\"/><w:sz w:val=\"16\"/></w:rPr><w:t xml:space=\"preserve\"> \
{name}（{}，双击打开）</w:t></w:r></w:p>",
                        word_human_size(asset.byte_len()),
                        name = escape_xml(&name),
                        shape = 1025 + number,
                    );
                }
                None => {
                    let _ = writeln!(
                        out,
                        "<w:p><w:pPr><w:ind w:left=\"{indent}\"/></w:pPr><w:r><w:rPr>\
<w:color w:val=\"5B6B78\"/><w:sz w:val=\"16\"/></w:rPr><w:t xml:space=\"preserve\">📎 附件：{}（{}，体积过大未嵌入）</w:t></w:r></w:p>",
                        escape_xml(&asset.name),
                        word_human_size(asset.byte_len())
                    );
                }
            }
        }
    }
    for child in &topic.children {
        write_word_children_with_images(document, *child, depth + 1, out, images);
    }
}

/// 文末附件清单：单独起一页，列「节点路径：文件名（体积）」。
/// 节点里已有附件小字行，这里补的是路径和全局总览；没有附件时什么也不加。
fn write_word_attachment_appendix(document: &Document, out: &mut String) {
    let mut entries = Vec::new();
    let mut total = 0usize;
    collect_word_attachments(
        document,
        document.root(),
        &mut String::new(),
        &mut entries,
        &mut total,
    );
    let floating: Vec<_> = document.floating_roots().map(|topic| topic.id).collect();
    for id in floating {
        collect_word_attachments(document, id, &mut String::new(), &mut entries, &mut total);
    }
    if total == 0 {
        return;
    }
    let _ = writeln!(
        out,
        "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>\
<w:p><w:pPr><w:pStyle w:val=\"Heading1\"/></w:pPr><w:r><w:t xml:space=\"preserve\">附件清单（{total}）</w:t></w:r></w:p>"
    );
    for entry in &entries {
        let _ = writeln!(
            out,
            "<w:p><w:r><w:rPr><w:color w:val=\"4A606D\"/><w:sz w:val=\"18\"/></w:rPr>\
<w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>",
            escape_xml(entry)
        );
    }
}

fn collect_word_attachments(
    document: &Document,
    id: TopicId,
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
            word_human_size(asset.byte_len())
        ));
    }
    for child in &topic.children {
        collect_word_attachments(document, *child, path, entries, total);
    }
    path.truncate(previous);
}

const RELS_DOCX: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
</Relationships>";
