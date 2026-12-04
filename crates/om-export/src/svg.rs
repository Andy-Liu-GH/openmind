//! SVG 导出：节点、连线、外框、概要与联系线都写成矢量路径，文字保留为可编辑的 `<text>`，用系统字体渲染。

use super::*;

const SVG_FONT_FAMILY: &str = "Microsoft YaHei, PingFang SC, Noto Sans CJK SC, sans-serif";

/// 导出 SVG（M08-03）：节点、连线、外框、概要与联系线都是矢量路径，
/// 文字保留为可编辑的 `<text>`，用系统字体渲染。
pub fn export_svg(document: &Document, layout: &Layout) -> String {
    // SVG 是矢量导出，但图片仍按世界坐标贴图；用一次内置字体测量还原内容块位置。
    let mut measure = TextEngine::new_embedded();
    let blocks = content_blocks(document, layout, &mut measure, LayoutConfig::default());
    let margin = MARGIN;
    let view_x = layout.bounds.x - margin;
    let view_y = layout.bounds.y - margin;
    let width = (layout.bounds.width + margin * 2.0).max(1.0);
    let base_height = (layout.bounds.height + margin * 2.0).max(1.0);
    let appendix = svg_attachment_lines(document);
    let appendix_height = svg_appendix_height(&appendix);
    let height = base_height + appendix_height;
    let mut svg = String::new();
    let _ = writeln!(svg, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.1}" height="{height:.1}" viewBox="{view_x:.1} {view_y:.1} {width:.1} {height:.1}">"#
    );
    let background = background_paint(document);
    let _ = writeln!(
        svg,
        r#"<rect x="{view_x:.1}" y="{view_y:.1}" width="{width:.1}" height="{height:.1}" fill='{}'/>"#,
        rgb01_to_hex(background.base)
    );
    // 背景图案（M14）：世界坐标直接对应 viewBox
    if background.pattern.is_some() {
        let color = rgb01_to_hex(background.pattern_color);
        for cell in background_cells(&background, view_x, view_y, width, height) {
            match cell {
                BackgroundCell::Circle { cx, cy, r } => {
                    let _ = writeln!(
                        svg,
                        r#"<circle cx="{:.1}" cy="{:.1}" r="{:.2}" fill='{color}'/>"#,
                        cx, cy, r
                    );
                }
                BackgroundCell::Rect { x, y, w, h } => {
                    let _ = writeln!(
                        svg,
                        r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill='{color}'/>"#,
                        x, y, w, h
                    );
                }
            }
        }
    }

    // 外框与概要底
    for boundary in &layout.boundaries {
        let rect = boundary.rect;
        let _ = writeln!(
            svg,
            r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="10" fill='#e3edfa' stroke='#5c8cc7' stroke-width="1.5"/>"#,
            rect.x, rect.y, rect.width, rect.height
        );
        if let Some(element) = document.boundary(boundary.id) {
            if !element.title.trim().is_empty() {
                let _ = writeln!(
                    svg,
                    r#"<text x="{:.1}" y="{:.1}" font-size="13" fill='#2e568f' font-family="{SVG_FONT_FAMILY}">{}</text>"#,
                    rect.x + 8.0,
                    rect.y + 18.0,
                    escape_xml(&element.title)
                );
            }
        }
    }
    for summary in &layout.summaries {
        let rect = summary.rect;
        for stem in &summary.stems {
            let _ = writeln!(
                svg,
                r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke='#6d949e' stroke-width="1.5"/>"#,
                stem[0][0], stem[0][1], stem[1][0], stem[1][1]
            );
        }
        let _ = writeln!(
            svg,
            r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="8" fill='#ffffff' stroke='#6d949e' stroke-width="1.5"/>"#,
            rect.x, rect.y, rect.width, rect.height
        );
        if let Some(element) = document.summary(summary.id) {
            if !element.title.trim().is_empty() {
                let _ = writeln!(
                    svg,
                    r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" dominant-baseline="central" font-size="14" fill='#295a73' font-family="{SVG_FONT_FAMILY}">{}</text>"#,
                    rect.center_x(),
                    rect.center_y(),
                    escape_xml(&element.title)
                );
            }
        }
    }

    // 父子连线
    for edge in &layout.edges {
        let _ = writeln!(
            svg,
            r#"<path d="{}" fill="none" stroke='#6d949e' stroke-width="2"/>"#,
            svg_path(edge.start, &edge.geometry())
        );
    }
    // 联系线（虚线 + 中点标签）
    for element in &layout.relationships {
        let path = format!(
            "M {:.1} {:.1} C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
            element.start[0],
            element.start[1],
            element.control_1[0],
            element.control_1[1],
            element.control_2[0],
            element.control_2[1],
            element.end[0],
            element.end[1]
        );
        // 独立样式（批9）：颜色/线宽/线型
        let style = document
            .relationship(element.id)
            .map(|relationship| relationship.style.clone())
            .unwrap_or_default();
        let stroke = style.color.clone().unwrap_or_else(|| "#cc7a3d".to_owned());
        let width = style.width.unwrap_or(1.8).clamp(0.5, 8.0);
        let dash = match style.dash.and_then(|dash| dash.pattern()) {
            Some(pattern) => format!(
                r#" stroke-dasharray="{:.1} {:.1}""#,
                pattern[0] * width,
                pattern[1] * width
            ),
            None if style.dash.is_some() => String::new(),
            None => r#" stroke-dasharray="7 5""#.to_owned(),
        };
        let _ = writeln!(
            svg,
            r#"<path d="{path}" fill="none" stroke='{stroke}' stroke-width="{width:.2}"{dash}/>"#
        );
        if let Some(relationship) = document.relationship(element.id) {
            if !relationship.label.trim().is_empty() {
                let _ = writeln!(
                    svg,
                    r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="12" fill='#9a5a28' font-family="{SVG_FONT_FAMILY}">{}</text>"#,
                    element.label_anchor[0],
                    element.label_anchor[1],
                    escape_xml(&relationship.label)
                );
            }
        }
    }

    // 节点渐变（批9）：先收集需要渐变的节点，defs 里的 id 与节点一一对应
    let mut gradient_defs = String::new();
    let mut gradient_ids = HashMap::new();
    for node in layout.nodes.values() {
        let Some(topic) = document.topic(node.id) else {
            continue;
        };
        let Some(end) = topic.style.gradient.as_deref().and_then(hex_to_rgb01) else {
            continue;
        };
        let start = topic
            .style
            .fill
            .as_deref()
            .and_then(hex_to_rgb01)
            .unwrap_or_else(|| {
                if node.id == document.root() {
                    ROOT_FILL
                } else {
                    NODE_FILL
                }
            });
        let id = format!("omgrad{}", gradient_ids.len());
        let _ = writeln!(
            gradient_defs,
            r#"<linearGradient id="{id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient>"#,
            rgb01_to_hex(start),
            rgb01_to_hex(end)
        );
        gradient_ids.insert(node.id, id);
    }
    if !gradient_defs.is_empty() {
        let _ = writeln!(svg, "<defs>{gradient_defs}</defs>");
    }

    // 节点
    for node in layout.nodes.values() {
        let Some(topic) = document.topic(node.id) else {
            continue;
        };
        let rect = node.rect;
        let is_root = node.id == document.root();
        let base_fill = topic
            .style
            .fill
            .as_deref()
            .map(str::to_owned)
            .unwrap_or_else(|| if is_root { "#1f6179" } else { "#ffffff" }.to_owned());
        let fill = gradient_ids
            .get(&node.id)
            .map(|id| format!("url(#{id})"))
            .unwrap_or(base_fill);
        let stroke = if is_root {
            "none"
        } else {
            "stroke=\"#c3cfd2\" stroke-width=\"1\""
        };
        match topic.shape {
            NodeShape::Ellipse => {
                let _ = writeln!(
                    svg,
                    r#"<ellipse cx="{:.1}" cy="{:.1}" rx="{:.1}" ry="{:.1}" fill="{fill}" {stroke}/>"#,
                    rect.center_x(),
                    rect.center_y(),
                    rect.width * 0.5,
                    rect.height * 0.5
                );
            }
            NodeShape::Diamond => {
                let _ = writeln!(
                    svg,
                    r#"<polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="{fill}" {stroke}/>"#,
                    rect.center_x(),
                    rect.y,
                    rect.right(),
                    rect.center_y(),
                    rect.center_x(),
                    rect.bottom(),
                    rect.x,
                    rect.center_y()
                );
            }
            NodeShape::Underline => {
                let _ = writeln!(
                    svg,
                    r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke='#6d949e' stroke-width="3"/>"#,
                    rect.x,
                    rect.bottom(),
                    rect.right(),
                    rect.bottom()
                );
            }
            NodeShape::Capsule => {
                let radius = rect.height * 0.5;
                let _ = writeln!(
                    svg,
                    r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{radius:.1}" fill="{fill}" {stroke}/>"#,
                    rect.x, rect.y, rect.width, rect.height
                );
            }
            NodeShape::Rect | NodeShape::RoundedRect => {
                let radius = if topic.shape == NodeShape::RoundedRect {
                    NODE_RADIUS
                } else {
                    0.0
                };
                let _ = writeln!(
                    svg,
                    r#"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" rx="{radius:.1}" fill="{fill}" {stroke}/>"#,
                    rect.x, rect.y, rect.width, rect.height
                );
            }
        }
        // 节点图片（M13-04）：data URI 直接内嵌，跟 .omind 一样自包含
        if let Some(image) = blocks.get(&node.id).and_then(|block| block.image) {
            if let Some(asset) = topic.image.as_ref() {
                let _ = writeln!(
                    svg,
                    r#"<image x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" preserveAspectRatio="none" href="data:{};base64,{}"/>"#,
                    image.x, image.y, image.width, image.height, asset.mime, asset.data
                );
            }
        }
        // 表格（批13）：表头浅色带 + 行列细线 + 单元格文字
        if let (Some(table_top), Some(table)) = (
            blocks.get(&node.id).and_then(|block| block.table_top),
            topic.table.as_ref().filter(|table| !table.is_empty()),
        ) {
            let (widths, heights) = table_metrics(table, &mut measure);
            let total_width: f32 = widths.iter().sum();
            let table_x = node.rect.x + LayoutConfig::default().horizontal_padding;
            if let Some(first) = heights.first() {
                let _ = writeln!(
                    svg,
                    r##"<rect x="{table_x:.1}" y="{table_top:.1}" width="{total_width:.1}" height="{first:.1}" fill="#f0f4fa"/>"##
                );
            }
            let mut top = table_top;
            for (row_index, row) in table.rows.iter().enumerate() {
                let row_height = heights.get(row_index).copied().unwrap_or(0.0);
                let _ = writeln!(
                    svg,
                    r##"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="#b8c4d0" stroke-width="0.8"/>"##,
                    table_x,
                    top,
                    table_x + total_width,
                    top
                );
                let mut left = table_x;
                for (col_index, cell) in row.iter().enumerate() {
                    let width = widths.get(col_index).copied().unwrap_or(0.0);
                    if !cell.is_empty() {
                        let fill = if row_index == 0 { "#283a4d" } else { "#42525f" };
                        let _ = writeln!(
                            svg,
                            r#"<text x="{:.1}" y="{:.1}" text-anchor="start" dominant-baseline="central" font-size="12" fill="{fill}" font-family="{SVG_FONT_FAMILY}">{}</text>"#,
                            left + 8.0,
                            top + row_height * 0.5,
                            escape_xml(cell)
                        );
                    }
                    left += width;
                    let _ = writeln!(
                        svg,
                        r##"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="#b8c4d0" stroke-width="0.8"/>"##,
                        left,
                        top,
                        left,
                        top + row_height
                    );
                }
                top += row_height;
            }
            let _ = writeln!(
                svg,
                r##"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="#b8c4d0" stroke-width="0.8"/>"##,
                table_x,
                top,
                table_x + total_width,
                top
            );
        }
        // 检查清单（批12）：勾选框 + 文本 + 已完成删除线
        if let Some(rows) = blocks
            .get(&node.id)
            .and_then(|block| block.checklist.as_ref())
        {
            for row in &rows.rows {
                let top = row.center_y - 6.5;
                if row.done {
                    let _ = writeln!(
                        svg,
                        r##"<rect x="{:.1}" y="{top:.1}" width="13" height="13" rx="2" fill="#2e8f5c"/>"##,
                        row.x
                    );
                } else {
                    let _ = writeln!(
                        svg,
                        r##"<rect x="{:.1}" y="{top:.1}" width="13" height="13" rx="2" fill="#ffffff" stroke="#8c9eb3" stroke-width="1"/>"##,
                        row.x
                    );
                }
                let fill = if row.done { "#8c99a8" } else { "#475669" };
                let _ = writeln!(
                    svg,
                    r##"<text x="{:.1}" y="{:.1}" text-anchor="start" dominant-baseline="central" font-size="12" fill="{fill}" font-family="{SVG_FONT_FAMILY}">{}</text>"##,
                    row.x + 20.0,
                    row.center_y,
                    escape_xml(&row.text)
                );
                if row.done && row.width > 0.0 {
                    let _ = writeln!(
                        svg,
                        r##"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="#8c99a8" stroke-width="1"/>"##,
                        row.x + 20.0,
                        row.center_y,
                        row.x + 20.0 + row.width,
                        row.center_y
                    );
                }
            }
        }
        let text_fill = if is_root { "#ffffff" } else { "#1a262e" };
        let title_y = blocks.get(&node.id).map_or(rect.center_y(), |block| {
            block.top + block.title_height * 0.5
        });
        let _ = writeln!(
            svg,
            r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" dominant-baseline="central" font-size="15" fill="{text_fill}" font-family="{SVG_FONT_FAMILY}">{}</text>"#,
            rect.center_x(),
            title_y,
            escape_xml(&topic.title)
        );
        if !topic.labels.is_empty() {
            let _ = writeln!(
                svg,
                r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" font-size="12" fill='#5a738c' font-family="{SVG_FONT_FAMILY}">{}</text>"#,
                rect.center_x(),
                rect.bottom() - 10.0,
                escape_xml(&topic.labels.join(" · "))
            );
        }
        // 标记画成右侧小圆点，与屏幕配色一致
        for (index, marker) in topic.markers.iter().enumerate() {
            let cx = rect.right() - 12.0 - index as f32 * 14.0;
            let _ = writeln!(
                svg,
                r#"<circle cx="{cx:.1}" cy="{:.1}" r="4" fill="{}"/>"#,
                rect.center_y(),
                marker_color_hex(marker)
            );
        }
        if let Some(badge) = layout.collapse_badge(document, node.id) {
            let collapsed = document.topic(node.id).is_some_and(|topic| topic.collapsed);
            let color = if collapsed { "#1c4ec4" } else { "#9bb5bf" };
            let _ = writeln!(
                svg,
                r#"<circle cx="{:.1}" cy="{:.1}" r="{:.1}" fill="{color}"/>"#,
                badge.center_x(),
                badge.center_y(),
                badge.width * 0.5
            );
        }
    }

    if appendix_height > 0.0 {
        let top = view_y + base_height;
        let _ = writeln!(
            svg,
            r#"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke='#c9d5dc' stroke-width="1"/>"#,
            view_x + margin,
            top + 6.0,
            view_x + width - margin,
            top + 6.0
        );
        let _ = writeln!(
            svg,
            r#"<text x="{:.1}" y="{:.1}" font-size="14" fill='#2f3f4a' font-family="{SVG_FONT_FAMILY}">{}</text>"#,
            view_x + margin,
            top + 26.0,
            escape_xml(&format!("附件清单（{}）", appendix.len()))
        );
        for (index, entry) in appendix.iter().enumerate() {
            let _ = writeln!(
                svg,
                r#"<text x="{:.1}" y="{:.1}" font-size="11" fill='#4a606d' font-family="{SVG_FONT_FAMILY}">{}</text>"#,
                view_x + margin,
                top + 46.0 + index as f32 * 17.0,
                escape_xml(entry)
            );
        }
    }

    let _ = writeln!(svg, "</svg>");
    svg
}

/// 附件一行：`节点路径：文件名（体积）`；节点路径按父子关系用 `›` 连接。
fn svg_attachment_lines(document: &Document) -> Vec<String> {
    let mut entries = Vec::new();
    collect_svg_attachments(document, document.root(), &mut String::new(), &mut entries);
    let floating: Vec<_> = document.floating_roots().map(|topic| topic.id).collect();
    for id in floating {
        collect_svg_attachments(document, id, &mut String::new(), &mut entries);
    }
    entries
}

fn collect_svg_attachments(
    document: &Document,
    id: om_core::TopicId,
    path: &mut String,
    entries: &mut Vec<String>,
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
        entries.push(format!(
            "{}：{}（{}）",
            path,
            asset.name,
            svg_human_size(asset.byte_len())
        ));
    }
    for child in &topic.children {
        collect_svg_attachments(document, *child, path, entries);
    }
    path.truncate(previous);
}

fn svg_appendix_height(entries: &[String]) -> f32 {
    if entries.is_empty() {
        return 0.0;
    }
    let rows = entries.len() as f32;
    12.0 + 24.0 + 20.0 + rows * 17.0 + 10.0
}

fn svg_human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// 导出 SVG 到文件。
pub fn export_svg_file(
    path: impl AsRef<Path>,
    document: &Document,
    layout: &Layout,
) -> Result<usize, String> {
    let svg = export_svg(document, layout);
    std::fs::write(path.as_ref(), svg.as_bytes())
        .map_err(|error| format!("写入 {} 失败: {error}", path.as_ref().display()))?;
    Ok(svg.len())
}

fn svg_path(start: [f32; 2], geometry: &om_layout::EdgeGeometry) -> String {
    match geometry {
        om_layout::EdgeGeometry::Cubic {
            control_1,
            control_2,
            end,
        } => format!(
            "M {:.1} {:.1} C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
            start[0],
            start[1],
            control_1[0],
            control_1[1],
            control_2[0],
            control_2[1],
            end[0],
            end[1]
        ),
        om_layout::EdgeGeometry::Polyline(points) => {
            let mut path = format!("M {:.1} {:.1}", start[0], start[1]);
            for point in points {
                let _ = write!(path, " L {:.1} {:.1}", point[0], point[1]);
            }
            path
        }
    }
}

fn marker_color_hex(marker: &str) -> &'static str {
    match marker {
        "priority-1" => "#d93838",
        "priority-2" => "#f2991f",
        "priority-3" => "#e6cc33",
        "progress-0" => "#99a6b3",
        "progress-50" => "#4d99d9",
        "progress-100" => "#40b366",
        "flag" => "#9959cc",
        "star" => "#f2b326",
        _ => "#808080",
    }
}

fn escape_xml(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}
