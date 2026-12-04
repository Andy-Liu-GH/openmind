//! Excel（.xlsx）导出：每行一个节点，含 ID、标题、父 ID、层级、备注、标签、图标列。

use super::*;

/// 导出 Excel：每行一个节点，含 ID、标题、父 ID、层级、备注、标签、图标列。
pub fn export_excel_file(path: impl AsRef<Path>, document: &Document) -> Result<(), IoError> {
    let path = path.as_ref();
    let mut rows = String::new();
    rows.push_str("<row r=\"1\"><c r=\"A1\" t=\"inlineStr\"><is><t>ID</t></is></c>");
    rows.push_str("<c r=\"B1\" t=\"inlineStr\"><is><t>标题</t></is></c>");
    rows.push_str("<c r=\"C1\" t=\"inlineStr\"><is><t>父ID</t></is></c>");
    rows.push_str("<c r=\"D1\" t=\"inlineStr\"><is><t>层级</t></is></c>");
    rows.push_str("<c r=\"E1\" t=\"inlineStr\"><is><t>备注</t></is></c>");
    rows.push_str("<c r=\"F1\" t=\"inlineStr\"><is><t>标签</t></is></c>");
    rows.push_str("<c r=\"G1\" t=\"inlineStr\"><is><t>图标</t></is></c>");
    rows.push_str("<c r=\"H1\" t=\"inlineStr\"><is><t>链接</t></is></c>");
    rows.push_str("<c r=\"I1\" t=\"inlineStr\"><is><t>演说备注</t></is></c>");
    rows.push_str("<c r=\"J1\" t=\"inlineStr\"><is><t>任务</t></is></c>");
    rows.push_str("<c r=\"K1\" t=\"inlineStr\"><is><t>清单</t></is></c>");
    rows.push_str("<c r=\"L1\" t=\"inlineStr\"><is><t>表格</t></is></c>");
    rows.push_str("<c r=\"M1\" t=\"inlineStr\"><is><t>附件</t></is></c>");
    rows.push_str("<c r=\"N1\" t=\"inlineStr\"><is><t>图片</t></is></c></row>");

    let mut row_number = 1usize;
    write_excel_rows(document, document.root(), 1, &mut rows, &mut row_number);
    // 自由主题排在根节点之后，父ID 留空，层级记 1
    let floating: Vec<_> = document.floating_roots().map(|topic| topic.id).collect();
    for id in floating {
        write_excel_rows(document, id, 1, &mut rows, &mut row_number);
    }

    // 节点图片（批39）：单独走一遍同样的行序号，图片锚在 N 列
    let images = collect_excel_images(document);
    let attachments = collect_excel_attachments(document);
    let mut worksheet = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheetViews><sheetView workbookViewId=\"0\">\
<pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/>\
</sheetView></sheetViews>",
    );
    // 冻结表头 + 按内容给列宽：导出的表直接能读，不用先手动拉列
    worksheet.push_str(EXCEL_COLS_XML);
    let _ = write!(worksheet, "<sheetData>{rows}</sheetData>");
    if !images.is_empty() {
        worksheet.push_str("<drawing r:id=\"rIdDraw1\"/>");
    }
    worksheet.push_str("</worksheet>");

    let temporary = temporary_path(path);
    {
        let file = fs::File::create(&temporary)?;
        let mut zip = ZipWriter::new(file);
        zip.start_file("[Content_Types].xml", stored())?;
        let mut content_types = CONTENT_TYPES_XLSX.trim_end_matches("</Types>").to_owned();
        if !images.is_empty() {
            content_types.push_str(
                "<Override PartName=\"/xl/drawings/drawing1.xml\" \
ContentType=\"application/vnd.openxmlformats-officedocument.drawing+xml\"/>",
            );
            for image in &images {
                if !content_types.contains(&format!("Extension=\"{}\"", image.ext)) {
                    let _ = write!(
                        content_types,
                        "<Default Extension=\"{}\" ContentType=\"image/{}\"/>",
                        image.ext,
                        image.content_type()
                    );
                }
            }
        }
        for (index, _) in attachments.iter().enumerate() {
            let _ = write!(
                content_types,
                "<Override PartName=\"/xl/embeddings/oleObject{}.bin\" \
ContentType=\"application/vnd.openxmlformats-officedocument.oleObject\"/>",
                index + 1
            );
        }
        content_types.push_str("</Types>");
        zip.write_all(content_types.as_bytes())?;
        zip.start_file("_rels/.rels", stored())?;
        zip.write_all(RELS_XLSX.as_bytes())?;
        zip.start_file("xl/workbook.xml", stored())?;
        zip.write_all(WORKBOOK_XLSX.as_bytes())?;
        zip.start_file("xl/_rels/workbook.xml.rels", stored())?;
        zip.write_all(WORKBOOK_RELS_XLSX.as_bytes())?;
        zip.start_file("xl/worksheets/sheet1.xml", stored())?;
        zip.write_all(worksheet.as_bytes())?;
        if !images.is_empty() || !attachments.is_empty() {
            zip.start_file("xl/worksheets/_rels/sheet1.xml.rels", stored())?;
            let mut rels = String::from(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
            );
            if !images.is_empty() {
                rels.push_str(
                    "<Relationship Id=\"rIdDraw1\" \
Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/drawing\" \
Target=\"../drawings/drawing1.xml\"/>",
                );
            }
            for index in 0..attachments.len() {
                let _ = write!(
                    rels,
                    "<Relationship Id=\"rIdOle{}\" \
Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/oleObject\" \
Target=\"../embeddings/oleObject{}.bin\"/>",
                    index + 1,
                    index + 1
                );
            }
            rels.push_str("</Relationships>");
            zip.write_all(rels.as_bytes())?;
        }
        if !images.is_empty() {
            zip.start_file("xl/drawings/drawing1.xml", stored())?;
            zip.write_all(excel_drawing_xml(&images).as_bytes())?;
            zip.start_file("xl/drawings/_rels/drawing1.xml.rels", stored())?;
            zip.write_all(excel_drawing_rels(&images).as_bytes())?;
            for (index, image) in images.iter().enumerate() {
                zip.start_file(
                    format!("xl/media/image{}.{}", index + 1, image.ext),
                    stored(),
                )?;
                zip.write_all(&image.bytes)?;
            }
        }
        for (index, bytes) in attachments.iter().enumerate() {
            zip.start_file(
                format!("xl/embeddings/oleObject{}.bin", index + 1),
                stored(),
            )?;
            zip.write_all(bytes)?;
        }
        zip.finish()?;
    }
    commit_temp(&temporary, path)?;
    Ok(())
}

pub(crate) fn write_excel_rows(
    document: &Document,
    id: TopicId,
    depth: usize,
    rows: &mut String,
    row_number: &mut usize,
) {
    let Some(topic) = document.topic(id) else {
        return;
    };
    *row_number += 1;
    let r = *row_number;
    let parent = topic
        .parent
        .map(|parent| parent.0.to_string())
        .unwrap_or_default();
    let labels = topic.labels.join("；");
    let icons = topic.icons.join("、");
    let link = topic.hyperlink.as_deref().unwrap_or("");
    let task = topic_task_text(topic);
    // 清单用 ☑/☐ 前缀拼成一格，表格按行用换行拼成一格，Excel 里可读也能再粘回面板
    let checklist = topic
        .checklist
        .iter()
        .map(|item| format!("{} {}", if item.done { "☑" } else { "☐" }, item.text))
        .collect::<Vec<_>>()
        .join("\n");
    let table = topic
        .table
        .as_ref()
        .filter(|table| !table.is_empty())
        .map(|table| {
            table
                .rows
                .iter()
                .map(|row| row.join(" | "))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    let attachments = topic
        .attachments
        .iter()
        .map(|asset| {
            format!(
                "{}（{}，已内嵌）",
                asset.name,
                excel_human_size(asset.byte_len())
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let cells = [
        ("A", id.0.to_string()),
        ("B", topic.title.clone()),
        ("C", parent),
        ("D", depth.to_string()),
        ("E", topic.notes.clone()),
        ("F", labels),
        ("G", icons),
        ("H", link.to_owned()),
        ("I", topic.speaker_notes.clone()),
        ("J", task),
        ("K", checklist),
        ("L", table),
        ("M", attachments),
    ];
    let _ = write!(rows, "<row r=\"{r}\">");
    for (column, value) in cells {
        let _ = write!(
            rows,
            "<c r=\"{column}{r}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>",
            escape_xml(&value).replace('\n', "&#10;")
        );
    }
    rows.push_str("</row>");
    for child in &topic.children {
        write_excel_rows(document, *child, depth + 1, rows, row_number);
    }
}

/// 单元格图片：行序号、扩展名、原始字节与显示像素尺寸（批39）。
struct ExcelImage {
    row: usize,
    ext: String,
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

impl ExcelImage {
    fn content_type(&self) -> &'static str {
        match self.ext.as_str() {
            "svg" => "svg+xml",
            "jpg" | "jpeg" => "jpeg",
            "gif" => "gif",
            "webp" => "webp",
            "bmp" => "bmp",
            _ => "png",
        }
    }
}

fn collect_excel_images(document: &Document) -> Vec<ExcelImage> {
    let mut images = Vec::new();
    let mut row = 1usize;
    collect_excel_image_rows(document, document.root(), &mut row, &mut images);
    let floating: Vec<_> = document.floating_roots().map(|topic| topic.id).collect();
    for id in floating {
        collect_excel_image_rows(document, id, &mut row, &mut images);
    }
    images
}

/// 把所有附件包成 OLE 复合文档；超过 32 MB 的跳过，避免工作簿膨胀。
fn collect_excel_attachments(document: &Document) -> Vec<Vec<u8>> {
    const MAX_EMBED: usize = 32 * 1024 * 1024;
    let mut out = Vec::new();
    let visit = |id: TopicId, out: &mut Vec<Vec<u8>>| {
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            let Some(topic) = document.topic(id) else {
                continue;
            };
            for asset in &topic.attachments {
                if asset.byte_len() <= MAX_EMBED {
                    if let Ok(bytes) = super::embedded::ole_package(
                        &asset.name,
                        &asset.decode().unwrap_or_default(),
                    ) {
                        out.push(bytes);
                    }
                }
            }
            stack.extend(topic.children.iter().copied());
        }
    };
    visit(document.root(), &mut out);
    for id in document
        .floating_roots()
        .map(|topic| topic.id)
        .collect::<Vec<_>>()
    {
        visit(id, &mut out);
    }
    out
}

fn collect_excel_image_rows(
    document: &Document,
    id: TopicId,
    row: &mut usize,
    images: &mut Vec<ExcelImage>,
) {
    let Some(topic) = document.topic(id) else {
        return;
    };
    *row += 1;
    if let Some(image) = topic.image.as_ref().filter(|image| image.is_image()) {
        if let Ok(bytes) = image.decode() {
            // 单元格里不铺原图：等比缩到 96 px 以内，保持可读列高
            let (source_width, source_height) = image
                .width
                .zip(image.height)
                .filter(|(width, height)| *width > 0 && *height > 0)
                .unwrap_or((96, 96));
            let scale = (96.0 / source_width as f32)
                .min(96.0 / source_height as f32)
                .min(1.0);
            images.push(ExcelImage {
                row: *row,
                ext: excel_image_extension(image),
                bytes,
                width: ((source_width as f32 * scale).round() as u32).max(16),
                height: ((source_height as f32 * scale).round() as u32).max(16),
            });
        }
    }
    for child in &topic.children {
        collect_excel_image_rows(document, *child, row, images);
    }
}

fn excel_image_extension(image: &om_core::BinaryAsset) -> String {
    match image.mime.trim() {
        "image/png" => "png".to_owned(),
        "image/jpeg" => "jpg".to_owned(),
        "image/gif" => "gif".to_owned(),
        "image/webp" => "webp".to_owned(),
        "image/bmp" => "bmp".to_owned(),
        "image/svg+xml" => "svg".to_owned(),
        _ => image
            .name
            .rsplit_once('.')
            .map(|(_, extension)| {
                let lower = extension.to_ascii_lowercase();
                if lower.is_empty() {
                    "png".to_owned()
                } else {
                    lower
                }
            })
            .unwrap_or_else(|| "png".to_owned()),
    }
}

fn excel_drawing_xml(images: &[ExcelImage]) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" \
xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">",
    );
    for (index, image) in images.iter().enumerate() {
        let cx = image.width * 9525;
        let cy = image.height * 9525;
        let _ = write!(
            xml,
            "<xdr:oneCellAnchor>\
<xdr:from><xdr:col>13</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>\
<xdr:ext cx=\"{cx}\" cy=\"{cy}\"/>\
<xdr:pic>\
<xdr:nvPicPr><xdr:cNvPr id=\"{}\" name=\"Picture {}\"/><xdr:cNvPicPr/></xdr:nvPicPr>\
<xdr:blipFill><a:blip r:embed=\"rIdImg{}\"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>\
<xdr:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr>\
</xdr:pic><xdr:clientData/></xdr:oneCellAnchor>",
            image.row - 1,
            index + 1,
            index + 1,
            index + 1
        );
    }
    xml.push_str("</xdr:wsDr>");
    xml
}

fn excel_drawing_rels(images: &[ExcelImage]) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    for (index, image) in images.iter().enumerate() {
        let _ = write!(
            xml,
            "<Relationship Id=\"rIdImg{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/image\" Target=\"../media/image{}.{}\"/>",
            index + 1,
            index + 1,
            image.ext
        );
    }
    xml.push_str("</Relationships>");
    xml
}

fn excel_human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

const CONTENT_TYPES_XLSX: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
<Default Extension=\"xml\" ContentType=\"application/xml\"/>\
<Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
<Override PartName=\"/xl/worksheets/sheet1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>\
</Types>";

const RELS_XLSX: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
</Relationships>";

const WORKBOOK_XLSX: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\">\
<sheets><sheet name=\"思维导图\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>";

const WORKBOOK_RELS_XLSX: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
<Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet1.xml\"/>\
</Relationships>";

/// 列宽（字符单位）：标题、备注、链接、表格这些长文本列给足宽度，纯编号列收窄
const EXCEL_COLS_XML: &str = "<cols>\
<col min=\"1\" max=\"1\" width=\"8\" customWidth=\"1\"/>\
<col min=\"2\" max=\"2\" width=\"30\" customWidth=\"1\"/>\
<col min=\"3\" max=\"4\" width=\"8\" customWidth=\"1\"/>\
<col min=\"5\" max=\"5\" width=\"34\" customWidth=\"1\"/>\
<col min=\"6\" max=\"6\" width=\"18\" customWidth=\"1\"/>\
<col min=\"7\" max=\"7\" width=\"12\" customWidth=\"1\"/>\
<col min=\"8\" max=\"8\" width=\"28\" customWidth=\"1\"/>\
<col min=\"9\" max=\"9\" width=\"30\" customWidth=\"1\"/>\
<col min=\"10\" max=\"10\" width=\"18\" customWidth=\"1\"/>\
<col min=\"11\" max=\"11\" width=\"26\" customWidth=\"1\"/>\
<col min=\"12\" max=\"12\" width=\"34\" customWidth=\"1\"/>\
<col min=\"13\" max=\"13\" width=\"24\" customWidth=\"1\"/>\
<col min=\"14\" max=\"14\" width=\"14\" customWidth=\"1\"/>\
</cols>";
