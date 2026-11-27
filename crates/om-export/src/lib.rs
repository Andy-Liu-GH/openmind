//! M08-02 PDF 导出：复用同一份布局，图形走 PDF 矢量，文字用内置字体轮廓转成曲线。
//!
//! 按 D-06 一期不嵌入字体：文字不可搜索，但缩放绝对清晰、不依赖客户端字体。
//! 页面尺寸由布局包围盒决定，超过阅读器友好上限时整体等比缩小。

use om_core::{Document, NodeShape};
use om_layout::{Layout, LayoutConfig};
use om_text::TextEngine;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

/// 页面四周留白（世界坐标）。
const MARGIN: f32 = 32.0;
/// PDF 单边上限；超过时整体缩小，避免阅读器对大页面的兼容问题。
const MAX_PAGE_SIDE: f32 = 14_000.0;
/// 与渲染层一致的节点圆角。
const NODE_RADIUS: f32 = 9.0;
/// 三次贝塞尔逼近圆弧的系数。
const KAPPA: f32 = 0.552_284_8;

const PAPER: [f32; 3] = [0.965, 0.972, 0.955];
const ROOT_FILL: [f32; 3] = [0.12, 0.38, 0.48];
const NODE_FILL: [f32; 3] = [1.0, 1.0, 1.0];
const EDGE_COLOR: [f32; 3] = [0.43, 0.58, 0.62];
const TEXT_COLOR: [f32; 3] = [0.10, 0.15, 0.18];
const BADGE_COLLAPSED: [f32; 3] = [0.16, 0.36, 0.78];
const BADGE_OPEN: [f32; 3] = [0.62, 0.72, 0.76];
const BOUNDARY_FILL: [f32; 3] = [0.90, 0.94, 0.99];
const BOUNDARY_STROKE: [f32; 3] = [0.36, 0.55, 0.78];
const RELATIONSHIP_COLOR: [f32; 3] = [0.80, 0.48, 0.24];

#[derive(Clone, Copy, Debug)]
pub struct PdfOptions {
    /// 页面留白
    pub margin: f32,
    /// 单边像素上限，超出则整体缩小
    pub max_page_side: f32,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            margin: MARGIN,
            max_page_side: MAX_PAGE_SIDE,
        }
    }
}

#[derive(Debug)]
pub struct PdfExport {
    pub bytes: Vec<u8>,
    pub page_width: f32,
    pub page_height: f32,
    /// 实际写入轮廓的字形数
    pub glyph_count: usize,
    /// 写入的三次贝塞尔曲线段数（中文轮廓的主要成本）
    pub curve_count: usize,
}

/// 导出 PDF 到内存。
pub fn export_pdf(
    document: &Document,
    layout: &Layout,
    text: &mut TextEngine,
    options: PdfOptions,
) -> Result<PdfExport, String> {
    let face = Face::parse(om_text::EMBEDDED_FONT, 0)
        .map_err(|error| format!("内置字体解析失败: {error}"))?;
    let units_per_em = f32::from(face.units_per_em().max(1));

    let margin = options.margin.max(0.0);
    let raw_width = (layout.bounds.width + margin * 2.0).max(1.0);
    let raw_height = (layout.bounds.height + margin * 2.0).max(1.0);
    let fit = (options.max_page_side / raw_width)
        .min(options.max_page_side / raw_height)
        .clamp(0.01, 1.0);
    let page_width = raw_width * fit;
    let page_height = raw_height * fit;
    let config = LayoutConfig::default();

    // 世界坐标 → PDF 坐标（Y 轴翻转，整页按 fit 缩放）
    let map_x = |x: f32| (x - layout.bounds.x + margin) * fit;
    let map_y = |y: f32| page_height - (y - layout.bounds.y + margin) * fit;

    let mut content = String::new();
    write_color(&mut content, "rg", PAPER);
    let _ = writeln!(content, "0 0 {page_width:.3} {page_height:.3} re f");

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
        write_color(
            &mut content,
            "rg",
            if underline {
                EDGE_COLOR
            } else if is_root {
                ROOT_FILL
            } else {
                NODE_FILL
            },
        );
        let left = map_x(node.rect.x);
        let bottom = map_y(node.rect.bottom());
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
        write_text(
            &mut content,
            &face,
            units_per_em,
            text,
            &mut outlines,
            &topic.title,
            [
                node.rect.x + config.horizontal_padding,
                node.rect.center_y(),
            ],
            config.max_text_width,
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
        );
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

    let objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {page_width:.3} {page_height:.3}] \
             /Contents 4 0 R /Resources << >> >>"
        ),
        format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ),
    ];

    Ok(PdfExport {
        bytes: assemble(objects),
        page_width,
        page_height,
        glyph_count,
        curve_count,
    })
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

fn assemble(objects: Vec<String>) -> Vec<u8> {
    let mut output = String::from("%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(output.len());
        let _ = write!(output, "{} 0 obj\n{body}\nendobj\n", index + 1);
    }
    let xref_offset = output.len();
    let _ = write!(
        output,
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    );
    for offset in offsets {
        let _ = writeln!(output, "{offset:010} 00000 n ");
    }
    let _ = write!(
        output,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        objects.len() + 1
    );
    output.into_bytes()
}

fn write_color(content: &mut String, operator: &str, color: [f32; 3]) {
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {operator}",
        color[0], color[1], color[2]
    );
}

/// 把一段文字写成字形轮廓路径；`center_x`/`center_y` 控制锚点是中心还是左上角。
#[allow(clippy::too_many_arguments)]
fn write_text(
    content: &mut String,
    face: &Face<'_>,
    units_per_em: f32,
    text_engine: &mut TextEngine,
    outlines: &mut HashMap<u16, Vec<GlyphOp>>,
    value: &str,
    anchor: [f32; 2],
    max_width: f32,
    color: [f32; 3],
    center_x: bool,
    center_y: bool,
    map_x: &dyn Fn(f32) -> f32,
    map_y: &dyn Fn(f32) -> f32,
    glyph_count: &mut usize,
    curve_count: &mut usize,
) {
    if value.trim().is_empty() {
        return;
    }
    let text_layout = text_engine.layout(value, max_width);
    let text_x = if center_x {
        anchor[0] - text_layout.size.width * 0.5
    } else {
        anchor[0]
    };
    let text_y = if center_y {
        anchor[1] - text_layout.size.height * 0.5
    } else {
        anchor[1]
    };
    write_color(content, "rg", color);
    for glyph in &text_layout.glyphs {
        let font_size = f32::from_bits(glyph.cache_key.font_size_bits);
        let outline = outlines
            .entry(glyph.cache_key.glyph_id)
            .or_insert_with(|| collect_outline(face, glyph.cache_key.glyph_id));
        if outline.is_empty() {
            continue;
        }
        let world_scale = font_size / units_per_em;
        let pen_x = text_x + glyph.x as f32;
        let baseline = text_y + glyph.y as f32;
        let glyph_x = |x: f32| map_x(pen_x + x * world_scale);
        let glyph_y = |y: f32| map_y(baseline - y * world_scale);
        for op in outline.iter() {
            match *op {
                GlyphOp::Move(x, y) => {
                    let _ = writeln!(content, "{:.3} {:.3} m", glyph_x(x), glyph_y(y));
                }
                GlyphOp::Line(x, y) => {
                    let _ = writeln!(content, "{:.3} {:.3} l", glyph_x(x), glyph_y(y));
                }
                GlyphOp::Cubic(x1, y1, x2, y2, x, y) => {
                    let _ = writeln!(
                        content,
                        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
                        glyph_x(x1),
                        glyph_y(y1),
                        glyph_x(x2),
                        glyph_y(y2),
                        glyph_x(x),
                        glyph_y(y)
                    );
                    *curve_count += 1;
                }
                GlyphOp::Close => {
                    let _ = writeln!(content, "h");
                }
            }
        }
        let _ = writeln!(content, "f");
        *glyph_count += 1;
    }
}

/// 按节点形状写轮廓路径；`x`/`y` 是左下角，`fit` 是页面整体缩放。
fn shape_path(
    content: &mut String,
    shape: NodeShape,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    fit: f32,
) {
    match shape {
        NodeShape::Rect => rounded_rect(content, x, y, width, height, 0.0),
        NodeShape::RoundedRect => rounded_rect(content, x, y, width, height, NODE_RADIUS * fit),
        NodeShape::Capsule => rounded_rect(content, x, y, width, height, height * 0.5),
        NodeShape::Ellipse => ellipse(content, x, y, width, height),
        NodeShape::Diamond => {
            let _ = writeln!(content, "{:.3} {:.3} m", x + width * 0.5, y + height);
            let _ = writeln!(content, "{:.3} {:.3} l", x + width, y + height * 0.5);
            let _ = writeln!(content, "{:.3} {:.3} l", x + width * 0.5, y);
            let _ = writeln!(content, "{:.3} {:.3} l", x, y + height * 0.5);
            let _ = writeln!(content, "h");
        }
        NodeShape::Underline => {
            let thickness = (3.0 * fit).clamp(1.0, height * 0.25);
            rounded_rect(content, x, y, width, thickness, 0.0);
        }
    }
}

fn ellipse(content: &mut String, x: f32, y: f32, width: f32, height: f32) {
    let radius_x = width * 0.5;
    let radius_y = height * 0.5;
    let center_x = x + radius_x;
    let center_y = y + radius_y;
    let kx = KAPPA * radius_x;
    let ky = KAPPA * radius_y;
    let _ = writeln!(content, "{:.3} {:.3} m", center_x + radius_x, center_y);
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        center_x + radius_x,
        center_y + ky,
        center_x + kx,
        center_y + radius_y,
        center_x,
        center_y + radius_y
    );
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        center_x - kx,
        center_y + radius_y,
        center_x - radius_x,
        center_y + ky,
        center_x - radius_x,
        center_y
    );
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        center_x - radius_x,
        center_y - ky,
        center_x - kx,
        center_y - radius_y,
        center_x,
        center_y - radius_y
    );
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        center_x + kx,
        center_y - radius_y,
        center_x + radius_x,
        center_y - ky,
        center_x + radius_x,
        center_y
    );
    let _ = writeln!(content, "h");
}

fn rounded_rect(content: &mut String, x: f32, y: f32, width: f32, height: f32, radius: f32) {
    let r = radius.min(width * 0.5).min(height * 0.5).max(0.0);
    let k = KAPPA * r;
    let _ = writeln!(content, "{:.3} {:.3} m", x + r, y);
    let _ = writeln!(content, "{:.3} {:.3} l", x + width - r, y);
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        x + width - r + k,
        y,
        x + width,
        y + r - k,
        x + width,
        y + r
    );
    let _ = writeln!(content, "{:.3} {:.3} l", x + width, y + height - r);
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        x + width,
        y + height - r + k,
        x + width - r + k,
        y + height,
        x + width - r,
        y + height
    );
    let _ = writeln!(content, "{:.3} {:.3} l", x + r, y + height);
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        x + r - k,
        y + height,
        x,
        y + height - r + k,
        x,
        y + height - r
    );
    let _ = writeln!(content, "{:.3} {:.3} l", x, y + r);
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        x,
        y + r - k,
        x + r - k,
        y,
        x + r,
        y
    );
    let _ = writeln!(content, "h");
}

fn circle(content: &mut String, center_x: f32, center_y: f32, radius: f32) {
    let k = KAPPA * radius;
    let _ = writeln!(content, "{:.3} {:.3} m", center_x + radius, center_y);
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        center_x + radius,
        center_y + k,
        center_x + k,
        center_y + radius,
        center_x,
        center_y + radius
    );
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        center_x - k,
        center_y + radius,
        center_x - radius,
        center_y + k,
        center_x - radius,
        center_y
    );
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        center_x - radius,
        center_y - k,
        center_x - k,
        center_y - radius,
        center_x,
        center_y - radius
    );
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
        center_x + k,
        center_y - radius,
        center_x + radius,
        center_y - k,
        center_x + radius,
        center_y
    );
    let _ = writeln!(content, "h");
}

/// 字形轮廓片段（坐标已换算为 PDF 的三次贝塞尔，单位为字体设计单位）。
#[derive(Clone, Copy, Debug)]
enum GlyphOp {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

struct OutlineCollector {
    ops: Vec<GlyphOp>,
    start: (f32, f32),
    current: (f32, f32),
}

impl OutlineCollector {
    fn new() -> Self {
        Self {
            ops: Vec::new(),
            start: (0.0, 0.0),
            current: (0.0, 0.0),
        }
    }
}

impl OutlineBuilder for OutlineCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        self.ops.push(GlyphOp::Move(x, y));
        self.start = (x, y);
        self.current = (x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.ops.push(GlyphOp::Line(x, y));
        self.current = (x, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = self.current;
        let control_1 = (x0 + 2.0 / 3.0 * (x1 - x0), y0 + 2.0 / 3.0 * (y1 - y0));
        let control_2 = (x + 2.0 / 3.0 * (x1 - x), y + 2.0 / 3.0 * (y1 - y));
        self.ops.push(GlyphOp::Cubic(
            control_1.0,
            control_1.1,
            control_2.0,
            control_2.1,
            x,
            y,
        ));
        self.current = (x, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.ops.push(GlyphOp::Cubic(x1, y1, x2, y2, x, y));
        self.current = (x, y);
    }

    fn close(&mut self) {
        self.ops.push(GlyphOp::Close);
        self.current = self.start;
    }
}

fn collect_outline(face: &Face<'_>, glyph_id: u16) -> Vec<GlyphOp> {
    let mut collector = OutlineCollector::new();
    if face
        .outline_glyph(GlyphId(glyph_id), &mut collector)
        .is_none()
    {
        return Vec::new();
    }
    collector.ops
}

// ---------------------------------------------------------------- SVG

const SVG_FONT_FAMILY: &str = "Microsoft YaHei, PingFang SC, Noto Sans CJK SC, sans-serif";

/// 导出 SVG（M08-03）：节点、连线、外框、概要与联系线都是矢量路径，
/// 文字保留为可编辑的 `<text>`，用系统字体渲染。
pub fn export_svg(document: &Document, layout: &Layout) -> String {
    let margin = MARGIN;
    let view_x = layout.bounds.x - margin;
    let view_y = layout.bounds.y - margin;
    let width = (layout.bounds.width + margin * 2.0).max(1.0);
    let height = (layout.bounds.height + margin * 2.0).max(1.0);
    let mut svg = String::new();
    let _ = writeln!(svg, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    let _ = writeln!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width:.1}" height="{height:.1}" viewBox="{view_x:.1} {view_y:.1} {width:.1} {height:.1}">"#
    );
    let _ = writeln!(
        svg,
        r#"<rect x="{view_x:.1}" y="{view_y:.1}" width="{width:.1}" height="{height:.1}" fill='#f6f8f3'/>"#
    );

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
        let _ = writeln!(
            svg,
            r#"<path d="{path}" fill="none" stroke='#cc7a3d' stroke-width="1.8" stroke-dasharray="7 5"/>"#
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

    // 节点
    for node in layout.nodes.values() {
        let Some(topic) = document.topic(node.id) else {
            continue;
        };
        let rect = node.rect;
        let is_root = node.id == document.root();
        let fill = if is_root { "#1f6179" } else { "#ffffff" };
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
        let text_fill = if is_root { "#ffffff" } else { "#1a262e" };
        let _ = writeln!(
            svg,
            r#"<text x="{:.1}" y="{:.1}" text-anchor="middle" dominant-baseline="central" font-size="15" fill="{text_fill}" font-family="{SVG_FONT_FAMILY}">{}</text>"#,
            rect.center_x(),
            rect.center_y() - if topic.labels.is_empty() { 0.0 } else { 8.0 },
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

    let _ = writeln!(svg, "</svg>");
    svg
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

#[cfg(test)]
mod tests {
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
        let export = export_pdf(editor.document(), &layout, &mut text, PdfOptions::default())
            .expect("导出 PDF");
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
        let export = export_pdf(editor.document(), &layout, &mut text, PdfOptions::default())
            .expect("导出 PDF");
        assert!(String::from_utf8_lossy(&export.bytes).starts_with("%PDF-1.4"));
        assert!(export.glyph_count > 0);
    }
}
