//! PDF 基础件：文本串编码、内容流拼装、路径与字形轮廓。

use crate::{KAPPA, NODE_RADIUS};
use om_core::NodeShape;
use om_text::TextEngine;
use std::collections::HashMap;
use std::fmt::Write as _;
use ttf_parser::{Face, GlyphId, OutlineBuilder};
/// PDF 文本串：ASCII 走字面量并转义括号，非 ASCII 用 UTF-16BE 十六进制串。
pub(crate) fn pdf_text_string(value: &str) -> String {
    if value.is_ascii() {
        let mut output = String::with_capacity(value.len() + 2);
        output.push('(');
        for ch in value.chars() {
            if matches!(ch, '(' | ')' | '\\') {
                output.push('\\');
            }
            output.push(ch);
        }
        output.push(')');
        output
    } else {
        let mut output = String::from("<FEFF");
        for unit in value.encode_utf16() {
            let _ = write!(output, "{unit:04X}");
        }
        output.push('>');
        output
    }
}

/// 按字节拼装 PDF：图像流是二进制，不能再走字符串。
pub(crate) fn assemble_bytes(objects: Vec<Vec<u8>>) -> Vec<u8> {
    let mut output = Vec::from("%PDF-1.4\n".as_bytes());
    let mut offsets = Vec::with_capacity(objects.len());
    for (index, body) in objects.iter().enumerate() {
        offsets.push(output.len());
        output.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
        output.extend_from_slice(body);
        output.extend_from_slice(b"\nendobj\n");
    }
    let xref_offset = output.len();
    output.extend_from_slice(
        format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes(),
    );
    for offset in offsets {
        output.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    output.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    output
}

pub(crate) fn write_color(content: &mut String, operator: &str, color: [f32; 3]) {
    let _ = writeln!(
        content,
        "{:.3} {:.3} {:.3} {operator}",
        color[0], color[1], color[2]
    );
}

/// 把一段文字写成字形轮廓路径；`center_x`/`center_y` 控制锚点是中心还是左上角。
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_text(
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
    write_text_scaled(
        content,
        face,
        units_per_em,
        text_engine,
        outlines,
        value,
        anchor,
        max_width,
        color,
        center_x,
        center_y,
        map_x,
        map_y,
        glyph_count,
        curve_count,
        1.0,
    );
}

/// 同 `write_text`，额外按 `scale` 放大字号（幻灯片用大字号标题）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_text_scaled(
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
    scale: f32,
) {
    if value.trim().is_empty() {
        return;
    }
    let text_layout = text_engine.layout_scaled(value, max_width, scale);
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
        let pen_x = text_x + glyph.x;
        let baseline = text_y + glyph.y;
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
pub(crate) fn shape_path(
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

pub(crate) fn ellipse(content: &mut String, x: f32, y: f32, width: f32, height: f32) {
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

pub(crate) fn rounded_rect(
    content: &mut String,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
) {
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

pub(crate) fn circle(content: &mut String, center_x: f32, center_y: f32, radius: f32) {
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
pub(crate) enum GlyphOp {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
    Close,
}

pub(crate) struct OutlineCollector {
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

pub(crate) fn collect_outline(face: &Face<'_>, glyph_id: u16) -> Vec<GlyphOp> {
    let mut collector = OutlineCollector::new();
    if face
        .outline_glyph(GlyphId(glyph_id), &mut collector)
        .is_none()
    {
        return Vec::new();
    }
    collector.ops
}
