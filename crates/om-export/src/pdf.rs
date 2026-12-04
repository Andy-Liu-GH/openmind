//! PDF 装配：页面尺寸、底色与图案、外框/概要/联系线、节点卡片、文本轮廓与折叠徽标。
//!
//! 先把整张图渲染成"一张大页"的内容流，再决定怎么装订：
//! 单页模式一个对象直接放进去；分页模式按 A4/A3/Letter 切瓦片，
//! 每页 `cm` 平移 + `re W n` 裁剪，矢量内容只生成一次。

use super::*;

/// 一页内容流的中间产物：整图坐标下的指令，供单页/分页共用。
struct PageRender {
    content: String,
    images: Vec<(u32, u32, Vec<u8>)>,
    width: f32,
    height: f32,
    glyph_count: usize,
    curve_count: usize,
}

/// 附件附录的一行：文字与测量高度（世界单位）。
struct AppendixLine {
    text: String,
    height: f32,
}

/// 整图下方的附件清单：只在文档里真有附件时才生成。
#[derive(Default)]
struct PdfAppendix {
    lines: Vec<AppendixLine>,
    title: String,
    title_height: f32,
    height: f32,
}

fn attachment_appendix(document: &Document, text: &mut TextEngine, width: f32) -> PdfAppendix {
    let mut entries: Vec<String> = Vec::new();
    let mut total = 0usize;
    collect_attachment_entries(
        document,
        document.root(),
        &mut String::new(),
        &mut entries,
        &mut total,
    );
    let floating: Vec<_> = document.floating_roots().map(|topic| topic.id).collect();
    for id in floating {
        collect_attachment_entries(document, id, &mut String::new(), &mut entries, &mut total);
    }
    if total == 0 {
        return PdfAppendix::default();
    }
    let title = format!("附件清单（{total}）");
    let title_height = text.layout(&title, width).size.height;
    let mut lines = Vec::new();
    let mut body = 0.0f32;
    for entry in entries.iter().take(60) {
        let height = text.layout(entry, width).size.height.max(12.0);
        body += height + 4.0;
        lines.push(AppendixLine {
            text: entry.clone(),
            height,
        });
    }
    if total > 60 {
        let more = format!("…另有 {} 个附件未列出", total - 60);
        let height = text.layout(&more, width).size.height.max(12.0);
        body += height + 4.0;
        lines.push(AppendixLine { text: more, height });
    }
    // 上下留白 + 标题 + 一条分隔线
    let height = 12.0 + title_height + 10.0 + body + 10.0;
    PdfAppendix {
        lines,
        title,
        title_height,
        height,
    }
}

fn collect_attachment_entries(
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
    if !path.is_empty() {
        path.push_str(" › ");
    }
    path.push_str(topic.title.trim());
    for asset in &topic.attachments {
        *total += 1;
        entries.push(format!(
            "{}：{}（{}）",
            path,
            asset.name,
            human_size(asset.byte_len())
        ));
    }
    for child in &topic.children {
        collect_attachment_entries(document, *child, path, entries, total);
    }
    path.truncate(previous);
}

fn human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub fn export_pdf(
    document: &Document,
    layout: &Layout,
    text: &mut TextEngine,
    options: PdfOptions,
) -> Result<PdfExport, String> {
    let page = render_full_page(document, layout, text, options, options.max_page_side)?;
    let mut objects = single_page_objects(&page);
    objects.extend(image_objects(&page.images));
    append_pdf_outline(&mut objects, document, 3);
    Ok(PdfExport {
        bytes: assemble_bytes(objects),
        page_width: page.width,
        page_height: page.height,
        glyph_count: page.glyph_count,
        curve_count: page.curve_count,
        pages: 1,
    })
}

/// 导出分页 PDF：按纸张切瓦片，一页放一块，页序从左上到右下。
pub fn export_pdf_paged(
    document: &Document,
    layout: &Layout,
    text: &mut TextEngine,
    options: PdfOptions,
    sheet: PdfSheet,
) -> Result<PdfExport, String> {
    // 分页时整图按 1:1 出，不再整体缩小；留白按纸张算，图内留白归零
    let page = render_full_page(
        document,
        layout,
        text,
        PdfOptions {
            margin: 0.0,
            max_page_side: f32::MAX,
        },
        f32::MAX,
    )?;
    let portrait = sheet.size();
    let landscape = page.width > page.height;
    let (sheet_w, sheet_h) = if landscape {
        (portrait.1, portrait.0)
    } else {
        portrait
    };
    let margin = options.margin.max(0.0);
    let tile_w = (sheet_w - margin * 2.0).max(1.0);
    let tile_h = (sheet_h - margin * 2.0).max(1.0);
    let columns = ((page.width / tile_w).ceil() as usize).max(1);
    let rows = ((page.height / tile_h).ceil() as usize).max(1);
    let mut streams: Vec<String> = Vec::new();
    for row in 0..rows {
        for column in 0..columns {
            // 整图坐标原点在左下，瓦片行号从顶部算 → 第 row 行的下边界
            let x0 = column as f32 * tile_w;
            let y0 = page.height - (row + 1) as f32 * tile_h;
            streams.push(format!(
                "q 1 0 0 1 {:.3} {:.3} cm {margin:.3} {margin:.3} {tile_w:.3} {tile_h:.3} re W n\n{}Q\n",
                margin - x0,
                margin - y0,
                page.content
            ));
        }
    }
    let pages = rows * columns;
    let mut objects = paged_objects(&page, &streams, sheet_w, sheet_h);
    objects.extend(image_objects(&page.images));
    append_pdf_outline(&mut objects, document, 3);
    Ok(PdfExport {
        bytes: assemble_bytes(objects),
        page_width: sheet_w,
        page_height: sheet_h,
        glyph_count: page.glyph_count,
        curve_count: page.curve_count,
        pages,
    })
}

/// 整图渲染：与装订方式无关，只认内容与缩放上限。
fn render_full_page(
    document: &Document,
    layout: &Layout,
    text: &mut TextEngine,
    options: PdfOptions,
    fit_cap: f32,
) -> Result<PageRender, String> {
    let face = Face::parse(om_text::EMBEDDED_FONT, 0)
        .map_err(|error| format!("内置字体解析失败: {error}"))?;
    let units_per_em = f32::from(face.units_per_em().max(1));

    let margin = options.margin.max(0.0);
    let raw_width = (layout.bounds.width + margin * 2.0).max(1.0);
    // 附件附录（批42）：挂在整图下方，单页与分页都会把它算进页面高度
    let appendix = attachment_appendix(document, text, raw_width.max(160.0));
    let raw_height = (layout.bounds.height + margin * 2.0 + appendix.height).max(1.0);
    let fit = (fit_cap / raw_width)
        .min(fit_cap / raw_height)
        .clamp(0.01, 1.0);
    let page_width = raw_width * fit;
    let page_height = raw_height * fit;
    let config = LayoutConfig::default();

    // 世界坐标 → PDF 坐标（Y 轴翻转，整页按 fit 缩放）
    let map_x = |x: f32| (x - layout.bounds.x + margin) * fit;
    let map_y = |y: f32| page_height - (y - layout.bounds.y + margin) * fit;

    let blocks = content_blocks(document, layout, text, config);
    // 节点图片先编码成 JPEG 对象，内容流里按 `/Im{slot}` 引用
    let mut pdf_images: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    let mut image_slots: HashMap<TopicId, usize> = HashMap::new();
    for node in layout.nodes.values() {
        let Some(topic) = document.topic(node.id) else {
            continue;
        };
        let Some(image) = blocks.get(&node.id).and_then(|block| block.image) else {
            continue;
        };
        let Some(asset) = topic.image.as_ref() else {
            continue;
        };
        if let Some((width, height, bytes)) = encode_node_image(asset, [image.width, image.height])
        {
            image_slots.insert(node.id, pdf_images.len());
            pdf_images.push((width, height, bytes));
        }
    }

    let mut content = String::new();
    let background = background_paint(document);
    write_color(&mut content, "rg", background.base);
    let _ = writeln!(content, "0 0 {page_width:.3} {page_height:.3} re f");
    // 背景图案（M14）：画在页面底色之上、外框与节点之下
    if background.pattern.is_some() {
        write_color(&mut content, "rg", background.pattern_color);
        let cells = background_cells(
            &background,
            layout.bounds.x - margin,
            layout.bounds.y - margin,
            raw_width,
            raw_height,
        );
        for cell in cells {
            match cell {
                BackgroundCell::Rect { x, y, w, h } => {
                    let _ = writeln!(
                        content,
                        "{:.3} {:.3} {:.3} {:.3} re f",
                        map_x(x),
                        map_y(y + h),
                        w * fit,
                        h * fit
                    );
                }
                BackgroundCell::Circle { cx, cy, r } => {
                    pdf_circle(&mut content, map_x(cx), map_y(cy), r * fit);
                }
            }
        }
    }

    // 外框与概要底（M11）：先铺底色再描边，最后画连线与节点
    for boundary in &layout.boundaries {
        write_color(&mut content, "rg", BOUNDARY_FILL);
        rounded_rect(
            &mut content,
            map_x(boundary.rect.x),
            map_y(boundary.rect.bottom()),
            boundary.rect.width * fit,
            boundary.rect.height * fit,
            10.0 * fit,
        );
        let _ = writeln!(content, "f");
        write_color(&mut content, "RG", BOUNDARY_STROKE);
        let _ = writeln!(content, "{:.3} w", 1.5 * fit);
        rounded_rect(
            &mut content,
            map_x(boundary.rect.x),
            map_y(boundary.rect.bottom()),
            boundary.rect.width * fit,
            boundary.rect.height * fit,
            10.0 * fit,
        );
        let _ = writeln!(content, "S");
    }
    for summary in &layout.summaries {
        write_color(&mut content, "rg", NODE_FILL);
        rounded_rect(
            &mut content,
            map_x(summary.rect.x),
            map_y(summary.rect.bottom()),
            summary.rect.width * fit,
            summary.rect.height * fit,
            8.0 * fit,
        );
        let _ = writeln!(content, "f");
        write_color(&mut content, "RG", EDGE_COLOR);
        let _ = writeln!(content, "{:.3} w", 1.5 * fit);
        rounded_rect(
            &mut content,
            map_x(summary.rect.x),
            map_y(summary.rect.bottom()),
            summary.rect.width * fit,
            summary.rect.height * fit,
            8.0 * fit,
        );
        let _ = writeln!(content, "S");
    }

    // 连线：与屏幕共用布局层的路径计算（贝塞尔或折线）
    write_color(&mut content, "RG", EDGE_COLOR);
    let _ = writeln!(content, "2 w 1 J 1 j");
    let stroke_path = |content: &mut String, start: [f32; 2], points: &[[f32; 2]]| {
        let _ = writeln!(content, "{:.3} {:.3} m", map_x(start[0]), map_y(start[1]));
        for point in points {
            let _ = writeln!(content, "{:.3} {:.3} l", map_x(point[0]), map_y(point[1]));
        }
        let _ = writeln!(content, "S");
    };
    for edge in &layout.edges {
        match edge.geometry() {
            om_layout::EdgeGeometry::Cubic {
                control_1,
                control_2,
                end,
            } => {
                let _ = writeln!(
                    content,
                    "{:.3} {:.3} m",
                    map_x(edge.start[0]),
                    map_y(edge.start[1])
                );
                let _ = writeln!(
                    content,
                    "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
                    map_x(control_1[0]),
                    map_y(control_1[1]),
                    map_x(control_2[0]),
                    map_y(control_2[1]),
                    map_x(end[0]),
                    map_y(end[1])
                );
                let _ = writeln!(content, "S");
            }
            om_layout::EdgeGeometry::Polyline(points) => {
                stroke_path(&mut content, edge.start, &points);
            }
        }
    }
    if let Some(spine) = layout.spine {
        stroke_path(&mut content, spine.start, &[spine.end]);
    }
    // 概要引线与联系线（M11）：几何来自布局 PostProcess
    for summary in &layout.summaries {
        for stem in &summary.stems {
            stroke_path(&mut content, stem[0], &[stem[1]]);
        }
    }
    for relationship in &layout.relationships {
        write_color(&mut content, "RG", RELATIONSHIP_COLOR);
        let _ = writeln!(
            content,
            "{:.3} {:.3} m",
            map_x(relationship.start[0]),
            map_y(relationship.start[1])
        );
        let _ = writeln!(
            content,
            "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
            map_x(relationship.control_1[0]),
            map_y(relationship.control_1[1]),
            map_x(relationship.control_2[0]),
            map_y(relationship.control_2[1]),
            map_x(relationship.end[0]),
            map_y(relationship.end[1])
        );
        let _ = writeln!(content, "S");
    }

    // 节点与折叠徽标
    for node in layout.nodes.values() {
        let topic = document
            .topic(node.id)
            .ok_or_else(|| format!("布局里的节点 {} 不在文档中", node.id.0))?;
        let is_root = node.id == document.root();
        let underline = node.shape == NodeShape::Underline;
        let start = topic
            .style
            .fill
            .as_deref()
            .and_then(hex_to_rgb01)
            .unwrap_or(if is_root { ROOT_FILL } else { NODE_FILL });
        let gradient = topic
            .style
            .gradient
            .as_deref()
            .and_then(hex_to_rgb01)
            .filter(|_| !underline);
        let left = map_x(node.rect.x);
        let bottom = map_y(node.rect.bottom());
        if let Some(end) = gradient {
            // PDF 没有便捷的内联渐变：用形状路径做裁剪，再按 24 条横带插值填充，
            // 视觉上与画布/SVG 的上下线性渐变一致（上=起始色，下=终点色）。
            let _ = writeln!(content, "q");
            shape_path(
                &mut content,
                node.shape,
                left,
                bottom,
                node.rect.width * fit,
                node.rect.height * fit,
                fit,
            );
            let _ = writeln!(content, "W n");
            const BANDS: usize = 24;
            let height = node.rect.height * fit;
            for band in 0..BANDS {
                let t = (band as f32 + 0.5) / BANDS as f32;
                let color = [
                    start[0] + (end[0] - start[0]) * t,
                    start[1] + (end[1] - start[1]) * t,
                    start[2] + (end[2] - start[2]) * t,
                ];
                write_color(&mut content, "rg", color);
                let y = bottom + height - height * (band as f32 + 1.0) / BANDS as f32;
                let _ = writeln!(
                    content,
                    "{left:.3} {y:.3} {:.3} {:.3} re f",
                    node.rect.width * fit,
                    height / BANDS as f32 + 0.02
                );
            }
            let _ = writeln!(content, "Q");
        } else {
            write_color(
                &mut content,
                "rg",
                if underline { EDGE_COLOR } else { start },
            );
            shape_path(
                &mut content,
                node.shape,
                left,
                bottom,
                node.rect.width * fit,
                node.rect.height * fit,
                fit,
            );
            let _ = writeln!(content, "f");
        }

        if let Some(badge) = layout.collapse_badge(document, node.id) {
            let collapsed = topic.collapsed;
            write_color(
                &mut content,
                "rg",
                if collapsed {
                    BADGE_COLLAPSED
                } else {
                    BADGE_OPEN
                },
            );
            circle(
                &mut content,
                map_x(badge.x + badge.width * 0.5),
                map_y(badge.y + badge.height * 0.5),
                badge.width * 0.5 * fit,
            );
            let _ = writeln!(content, "f");
        }

        // 节点图片（M13-04）：贴在节点底之上、文字之下
        if let (Some(&slot), Some(image)) = (
            image_slots.get(&node.id),
            blocks.get(&node.id).and_then(|block| block.image),
        ) {
            let x = map_x(image.x);
            let top = map_y(image.y);
            let width = image.width * fit;
            let height = image.height * fit;
            let _ = writeln!(
                content,
                "q {width:.3} 0 0 {height:.3} {x:.3} {:.3} cm /Im{slot} Do Q",
                top - height
            );
        }
    }

    // 文字：内置字体字形轮廓 → PDF 路径
    let mut outlines: HashMap<u16, Vec<GlyphOp>> = HashMap::new();
    let mut glyph_count = 0usize;
    let mut curve_count = 0usize;
    for node in layout.nodes.values() {
        let topic = document
            .topic(node.id)
            .ok_or_else(|| format!("布局里的节点 {} 不在文档中", node.id.0))?;
        let is_root = node.id == document.root();
        let font_scale = topic.style.font_scale.unwrap_or(1.0).clamp(0.5, 3.0);
        let block = blocks.get(&node.id);
        let anchor_y = block.map_or(node.rect.center_y(), |block| {
            block.top + block.title_height * 0.5
        });
        write_text_scaled(
            &mut content,
            &face,
            units_per_em,
            text,
            &mut outlines,
            &topic.title,
            [node.rect.x + config.horizontal_padding, anchor_y],
            config.max_text_width * font_scale,
            // 下划线节点没有深色底，根节点文字也用深色
            if is_root && node.shape != NodeShape::Underline {
                NODE_FILL
            } else {
                TEXT_COLOR
            },
            false,
            true,
            &map_x,
            &map_y,
            &mut glyph_count,
            &mut curve_count,
            font_scale,
        );
        // 检查清单（批12）：勾选框先画，再压文字，已完成加一道删除线
        if let Some(rows) = block.and_then(|block| block.checklist.as_ref()) {
            for row in &rows.rows {
                let box_left = map_x(row.x);
                let box_bottom = map_y(row.center_y + 6.5);
                if row.done {
                    let _ = writeln!(
                        content,
                        "0.18 0.56 0.36 rg {box_left:.3} {box_bottom:.3} 13 13 re f"
                    );
                } else {
                    let _ = writeln!(
                        content,
                        "1 1 1 rg {box_left:.3} {box_bottom:.3} 13 13 re f \
                         0.55 0.62 0.70 RG 0.6 w {box_left:.3} {box_bottom:.3} 13 13 re S"
                    );
                }
                let color = if row.done {
                    [0.55, 0.60, 0.66]
                } else {
                    [0.28, 0.34, 0.42]
                };
                write_text(
                    &mut content,
                    &face,
                    units_per_em,
                    text,
                    &mut outlines,
                    &row.text,
                    [row.x + 20.0, row.center_y],
                    (config.max_text_width - 20.0).max(40.0),
                    color,
                    false,
                    true,
                    &map_x,
                    &map_y,
                    &mut glyph_count,
                    &mut curve_count,
                );
                if row.done && row.width > 0.0 {
                    let (x1, x2) = (map_x(row.x + 20.0), map_x(row.x + 20.0 + row.width));
                    let y = map_y(row.center_y);
                    let _ = writeln!(
                        content,
                        "0.55 0.60 0.66 RG 0.6 w {x1:.3} {y:.3} m {x2:.3} {y:.3} l S"
                    );
                }
            }
        }
        // 表格（批13）：表头浅色带 + 行列细线 + 单元格文字（字形转曲线）
        if let (Some(table_top), Some(table)) = (
            block.and_then(|block| block.table_top),
            topic.table.as_ref().filter(|table| !table.is_empty()),
        ) {
            let (widths, heights) = table_metrics(table, text);
            let total_width: f32 = widths.iter().sum();
            let table_x = node.rect.x + config.horizontal_padding;
            let line = "0.72 0.77 0.83 RG 0.8 w";
            if let Some(first) = heights.first() {
                let _ = writeln!(
                    content,
                    "0.94 0.96 0.99 rg {:.3} {:.3} {:.3} {:.3} re f",
                    map_x(table_x),
                    map_y(table_top + *first),
                    total_width * fit,
                    *first * fit
                );
            }
            let mut top = table_top;
            for (row_index, row) in table.rows.iter().enumerate() {
                let row_height = heights.get(row_index).copied().unwrap_or(0.0);
                let _ = writeln!(
                    content,
                    "{line} {:.3} {:.3} m {:.3} {:.3} l S",
                    map_x(table_x),
                    map_y(top),
                    map_x(table_x + total_width),
                    map_y(top)
                );
                let mut left = table_x;
                for (col_index, cell) in row.iter().enumerate() {
                    let width = widths.get(col_index).copied().unwrap_or(0.0);
                    if !cell.is_empty() {
                        let color = if row_index == 0 {
                            [0.16, 0.24, 0.34]
                        } else {
                            [0.26, 0.32, 0.40]
                        };
                        write_text(
                            &mut content,
                            &face,
                            units_per_em,
                            text,
                            &mut outlines,
                            cell,
                            [left + 8.0, top + row_height * 0.5],
                            (width - 16.0).max(8.0),
                            color,
                            false,
                            true,
                            &map_x,
                            &map_y,
                            &mut glyph_count,
                            &mut curve_count,
                        );
                    }
                    left += width;
                    let _ = writeln!(
                        content,
                        "{line} {:.3} {:.3} m {:.3} {:.3} l S",
                        map_x(left),
                        map_y(top),
                        map_x(left),
                        map_y(top + row_height)
                    );
                }
                top += row_height;
            }
            let _ = writeln!(
                content,
                "{line} {:.3} {:.3} m {:.3} {:.3} l S",
                map_x(table_x),
                map_y(top),
                map_x(table_x + total_width),
                map_y(top)
            );
        }
    }

    // 外框标题、概要标题与联系线标签
    for boundary in &layout.boundaries {
        if let Some(element) = document.boundary(boundary.id) {
            write_text(
                &mut content,
                &face,
                units_per_em,
                text,
                &mut outlines,
                &element.title,
                [boundary.rect.x + 8.0, boundary.rect.y + 3.0],
                config.max_text_width,
                BOUNDARY_STROKE,
                false,
                false,
                &map_x,
                &map_y,
                &mut glyph_count,
                &mut curve_count,
            );
        }
    }
    for summary in &layout.summaries {
        if let Some(element) = document.summary(summary.id) {
            write_text(
                &mut content,
                &face,
                units_per_em,
                text,
                &mut outlines,
                &element.title,
                [summary.rect.center_x(), summary.rect.center_y()],
                config.max_text_width,
                TEXT_COLOR,
                true,
                true,
                &map_x,
                &map_y,
                &mut glyph_count,
                &mut curve_count,
            );
        }
    }
    for relationship in &layout.relationships {
        if let Some(element) = document.relationship(relationship.id) {
            write_text(
                &mut content,
                &face,
                units_per_em,
                text,
                &mut outlines,
                &element.label,
                relationship.label_anchor,
                config.max_text_width,
                RELATIONSHIP_COLOR,
                true,
                true,
                &map_x,
                &map_y,
                &mut glyph_count,
                &mut curve_count,
            );
        }
    }

    // 附件附录（批42）：放在整图下方，文字与节点同一套字形轮廓
    if !appendix.lines.is_empty() {
        let app_top = (margin + appendix.height) * fit;
        let app_x = |x: f32| margin + x * fit;
        let app_y = |y: f32| app_top - y * fit;
        let app_width = (raw_width - margin * 2.0).max(160.0);
        let mut cursor = 8.0f32;
        write_text_scaled(
            &mut content,
            &face,
            units_per_em,
            text,
            &mut outlines,
            &appendix.title,
            [0.0, -(cursor + appendix.title_height * 0.5)],
            app_width,
            TEXT_COLOR,
            false,
            true,
            &app_x,
            &app_y,
            &mut glyph_count,
            &mut curve_count,
            1.0,
        );
        cursor += appendix.title_height + 6.0;
        for line in &appendix.lines {
            write_text_scaled(
                &mut content,
                &face,
                units_per_em,
                text,
                &mut outlines,
                &line.text,
                [0.0, -(cursor + line.height * 0.5)],
                app_width,
                [0.38, 0.44, 0.50],
                false,
                true,
                &app_x,
                &app_y,
                &mut glyph_count,
                &mut curve_count,
                1.0,
            );
            cursor += line.height + 4.0;
        }
    }

    Ok(PageRender {
        content,
        images: pdf_images,
        width: page_width,
        height: page_height,
        glyph_count,
        curve_count,
    })
}

/// 资源字典：有图片时挂 XObject，对象号从 `image_base` 起。
fn resources_with_images(image_count: usize, image_base: usize) -> String {
    let mut resources = String::from("<<");
    if image_count > 0 {
        resources.push_str(" /XObject <<");
        for slot in 0..image_count {
            let _ = write!(resources, " /Im{slot} {} 0 R", image_base + slot);
        }
        resources.push_str(" >>");
    }
    resources.push_str(" >>");
    resources
}

fn content_object(content: &str) -> Vec<u8> {
    format!(
        "<< /Length {} >>\nstream\n{content}endstream",
        content.len()
    )
    .into_bytes()
}

/// 单页装订：对象 1 目录、2 页树、3 页、4 内容，图片从 5 起。
fn single_page_objects(page: &PageRender) -> Vec<Vec<u8>> {
    let resources = resources_with_images(page.images.len(), 5);
    vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] \
             /Contents 4 0 R /Resources {resources} >>",
            page.width, page.height
        )
        .into_bytes(),
        content_object(&page.content),
    ]
}

/// 分页装订：对象 1 目录、2 页树，随后逐页"页对象 + 内容对象"，图片接在最后。
fn paged_objects(
    page: &PageRender,
    streams: &[String],
    sheet_w: f32,
    sheet_h: f32,
) -> Vec<Vec<u8>> {
    let pages = streams.len();
    let image_base = 3 + pages * 2;
    let resources = resources_with_images(page.images.len(), image_base);
    let mut kids = String::new();
    for index in 0..pages {
        let _ = write!(kids, "{} 0 R ", 3 + index);
    }
    let mut objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>").into_bytes(),
    ];
    for index in 0..pages {
        let content_object_id = 3 + pages + index;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {sheet_w:.3} {sheet_h:.3}] \
                 /Contents {content_object_id} 0 R /Resources {resources} >>"
            )
            .into_bytes(),
        );
    }
    for stream in streams {
        objects.push(content_object(stream));
    }
    objects
}

fn image_objects(images: &[(u32, u32, Vec<u8>)]) -> Vec<Vec<u8>> {
    let mut objects = Vec::new();
    for (width, height, data) in images {
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            data.len()
        )
        .into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        objects.push(body);
    }
    objects
}

/// 给 PDF 追加书签大纲：每个节点一条，统一指向第一页。
/// 只看标题层级、不重排页面，所以分页导出时也安全；上限 300 条避免超大文档把目录撑爆。
fn append_pdf_outline(objects: &mut Vec<Vec<u8>>, document: &Document, page_id: u32) {
    let mut titles = Vec::new();
    collect_pdf_titles(document, document.root(), &mut titles);
    let floating: Vec<_> = document.floating_roots().map(|topic| topic.id).collect();
    for id in floating {
        collect_pdf_titles(document, id, &mut titles);
    }
    titles.truncate(300);
    if titles.is_empty() {
        return;
    }
    let root_id = objects.len() + 1;
    let first_id = root_id + 1;
    let last_id = root_id + titles.len();
    objects.push(
        format!(
            "<< /Type /Outlines /First {first_id} 0 R /Last {last_id} 0 R /Count {} >>",
            titles.len()
        )
        .into_bytes(),
    );
    for (index, title) in titles.iter().enumerate() {
        let id = first_id + index;
        let prev = if index == 0 {
            "null".to_owned()
        } else {
            format!("{} 0 R", id - 1)
        };
        let next = if index + 1 == titles.len() {
            "null".to_owned()
        } else {
            format!("{} 0 R", id + 1)
        };
        objects.push(
            format!(
                "<< /Title {} /Parent {root_id} 0 R /Prev {prev} /Next {next} /Dest [{page_id} 0 R /Fit] >>",
                pdf_utf16_hex(title)
            )
            .into_bytes(),
        );
    }
    objects[0] =
        format!("<< /Type /Catalog /Pages 2 0 R /Outlines {root_id} 0 R /PageMode /UseOutlines >>")
            .into_bytes();
}

fn collect_pdf_titles(document: &Document, id: TopicId, titles: &mut Vec<String>) {
    let Some(topic) = document.topic(id) else {
        return;
    };
    if !topic.title.trim().is_empty() {
        titles.push(topic.title.clone());
    }
    for child in &topic.children {
        collect_pdf_titles(document, *child, titles);
    }
}

/// PDF 文本字符串：中文用 UTF-16BE 十六进制串，避免依赖 PDFDocEncoding。
fn pdf_utf16_hex(text: &str) -> String {
    let mut hex = String::from("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(hex, "{unit:04X}");
    }
    hex.push('>');
    hex
}

/// 导出到文件。
pub fn export_pdf_file(
    path: impl AsRef<Path>,
    document: &Document,
    layout: &Layout,
    text: &mut TextEngine,
    options: PdfOptions,
) -> Result<PdfExport, String> {
    let export = export_pdf(document, layout, text, options)?;
    std::fs::write(path.as_ref(), &export.bytes)
        .map_err(|error| format!("写入 {} 失败: {error}", path.as_ref().display()))?;
    Ok(export)
}

/// 分页 PDF 落盘。
pub fn export_pdf_paged_file(
    path: impl AsRef<Path>,
    document: &Document,
    layout: &Layout,
    text: &mut TextEngine,
    options: PdfOptions,
    sheet: PdfSheet,
) -> Result<PdfExport, String> {
    let export = export_pdf_paged(document, layout, text, options, sheet)?;
    std::fs::write(path.as_ref(), &export.bytes)
        .map_err(|error| format!("写入 {} 失败: {error}", path.as_ref().display()))?;
    Ok(export)
}

/// 在 PDF 内容流里画一个实心圆（用四段三次贝塞尔近似）。
fn pdf_circle(content: &mut String, cx: f32, cy: f32, radius: f32) {
    let k = KAPPA * radius;
    let _ = writeln!(content, "{:.3} {:.3} m", cx + radius, cy);
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        cx + radius,
        cy + k,
        cx + k,
        cy + radius,
        cx,
        cy + radius
    );
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        cx - k,
        cy + radius,
        cx - radius,
        cy + k,
        cx - radius,
        cy
    );
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        cx - radius,
        cy - k,
        cx - k,
        cy - radius,
        cx,
        cy - radius
    );
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        cx + k,
        cy - radius,
        cx + radius,
        cy - k,
        cx + radius,
        cy
    );
    let _ = writeln!(content, "f");
}
