//! 导出用的背景图案栅格：把文档背景样式展开成圆点/网格单元。

use crate::PAPER;
use om_core::{BackgroundPattern, Document};

pub(crate) enum BackgroundCell {
    Circle { cx: f32, cy: f32, r: f32 },
    Rect { x: f32, y: f32, w: f32, h: f32 },
}

pub(crate) struct BackgroundPaint {
    pub(crate) base: [f32; 3],
    pub(crate) pattern: Option<BackgroundPattern>,
    pub(crate) pattern_color: [f32; 3],
    spacing: f32,
}

pub(crate) fn hex_to_rgb01(hex: &str) -> Option<[f32; 3]> {
    let body = hex.trim().trim_start_matches('#');
    if body.len() != 6 {
        return None;
    }
    let channel = |range: std::ops::Range<usize>| {
        u8::from_str_radix(&body[range], 16)
            .ok()
            .map(|value| value as f32 / 255.0)
    };
    Some([channel(0..2)?, channel(2..4)?, channel(4..6)?])
}

pub(crate) fn rgb01_to_hex(color: [f32; 3]) -> String {
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02X}{:02X}{:02X}",
        byte(color[0]),
        byte(color[1]),
        byte(color[2])
    )
}

/// 从文档外观提取背景信息；输出端没有透明度 ExtGState，图案色与底色预混合。
pub(crate) fn background_paint(document: &Document) -> BackgroundPaint {
    let background = &document.style().background;
    let base = background
        .color
        .as_deref()
        .and_then(hex_to_rgb01)
        .unwrap_or(PAPER);
    let opacity = background.opacity.unwrap_or(0.55).clamp(0.0, 1.0);
    let raw = background
        .pattern_color
        .as_deref()
        .and_then(hex_to_rgb01)
        .unwrap_or([0.86, 0.90, 0.87]);
    let pattern_color = [
        raw[0] * opacity + base[0] * (1.0 - opacity),
        raw[1] * opacity + base[1] * (1.0 - opacity),
        raw[2] * opacity + base[2] * (1.0 - opacity),
    ];
    let pattern = background
        .pattern
        .filter(|kind| *kind != BackgroundPattern::None);
    BackgroundPaint {
        base,
        pattern,
        pattern_color,
        spacing: background.spacing.unwrap_or(26.0).clamp(8.0, 120.0),
    }
}

/// 在世界坐标下生成轴对齐的背景图案单元格，PDF 与 SVG 共用同一套几何。
pub(crate) fn background_cells(
    paint: &BackgroundPaint,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
) -> Vec<BackgroundCell> {
    let Some(pattern) = paint.pattern else {
        return Vec::new();
    };
    let mut spacing = paint.spacing;
    // 面积预算：超大画布或超密间距时自动放大，避免 PDF/SVG 体量爆炸
    let budget = 20_000.0f32;
    let min_step = (width.max(1.0) * height.max(1.0) / budget).sqrt();
    spacing = spacing.max(min_step);
    let mut cells = Vec::new();
    let first_x = (x / spacing).floor() * spacing;
    let first_y = (y / spacing).floor() * spacing;
    let columns = (width / spacing).ceil() as i32 + 2;
    let rows = (height / spacing).ceil() as i32 + 2;
    match pattern {
        BackgroundPattern::Dots | BackgroundPattern::Diagonal => {
            let dot = (spacing * 0.09).clamp(1.4, 4.0);
            let stagger = pattern == BackgroundPattern::Diagonal;
            for row in 0..rows {
                let cy = first_y + row as f32 * spacing;
                let offset = if stagger && row % 2 == 0 {
                    spacing * 0.5
                } else {
                    0.0
                };
                for column in 0..columns {
                    let cx = first_x + column as f32 * spacing + offset;
                    cells.push(BackgroundCell::Circle {
                        cx,
                        cy,
                        r: dot * 0.5,
                    });
                }
            }
        }
        BackgroundPattern::Grid | BackgroundPattern::Crosshatch => {
            let thin = (spacing * 0.035).clamp(1.0, 2.2);
            for row in 0..rows {
                let gy = first_y + row as f32 * spacing;
                cells.push(BackgroundCell::Rect {
                    x,
                    y: gy,
                    w: width,
                    h: thin,
                });
            }
            for column in 0..columns {
                let gx = first_x + column as f32 * spacing;
                cells.push(BackgroundCell::Rect {
                    x: gx,
                    y,
                    w: thin,
                    h: height,
                });
            }
            if pattern == BackgroundPattern::Crosshatch {
                let bleed = spacing * 0.22;
                for row in 0..rows {
                    let cy = first_y + row as f32 * spacing;
                    for column in 0..columns {
                        let cx = first_x + column as f32 * spacing + spacing * 0.5;
                        cells.push(BackgroundCell::Circle {
                            cx,
                            cy,
                            r: bleed * 0.5,
                        });
                    }
                }
            }
        }
        BackgroundPattern::Stripes => {
            let thick = (spacing * 0.12).clamp(1.5, 6.0);
            for row in 0..rows {
                let sy = first_y + row as f32 * spacing;
                cells.push(BackgroundCell::Rect {
                    x,
                    y: sy,
                    w: width,
                    h: thick,
                });
            }
        }
        BackgroundPattern::Checker => {
            let cell = spacing * 0.5;
            for row in 0..rows {
                let cy = first_y + row as f32 * spacing;
                for column in 0..columns {
                    if (row + column) % 2 != 0 {
                        continue;
                    }
                    let cx = first_x + column as f32 * spacing;
                    cells.push(BackgroundCell::Rect {
                        x: cx,
                        y: cy,
                        w: cell,
                        h: cell,
                    });
                }
            }
        }
        BackgroundPattern::None => {}
    }
    cells
}
