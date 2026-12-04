//! 场景装配的纯函数：贝塞尔取样、连线/箭头/外框的顶点生成、背景底纹、节点卡片与字形实例、取色与图标配色。
//!
//! 这里只做"数据进、顶点出"，不碰 GPU 句柄，也不持有任何状态；`lib.rs` 的 `Renderer` 调它们填充实例缓冲。

use super::*;

pub(crate) fn cubic(
    start: [f32; 2],
    c1: [f32; 2],
    c2: [f32; 2],
    end: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let u = 1.0 - t;
    let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    [
        start[0] * weights[0] + c1[0] * weights[1] + c2[0] * weights[2] + end[0] * weights[3],
        start[1] * weights[0] + c1[1] * weights[1] + c2[1] * weights[2] + end[1] * weights[3],
    ]
}

pub(crate) fn push_segment(
    output: &mut Vec<EdgeVertex>,
    start: [f32; 2],
    end: [f32; 2],
    width: f32,
    color: [f32; 4],
) {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let length = (dx * dx + dy * dy).sqrt().max(0.0001);
    let nx = -dy / length * width * 0.5;
    let ny = dx / length * width * 0.5;
    let points = [
        [start[0] + nx, start[1] + ny],
        [start[0] - nx, start[1] - ny],
        [end[0] + nx, end[1] + ny],
        [end[0] - nx, end[1] - ny],
    ];
    for position in [
        points[0], points[1], points[2], points[2], points[1], points[3],
    ] {
        output.push(EdgeVertex { position, color });
    }
}

/// 解析 `#RRGGBB`；格式不对时返回 None，节点退回主题色。
/// 文档里写的是 sRGB 色值，渲染管线按线性空间混合，这里直接换算成线性分量，
/// 否则用户选的颜色会被整体提亮（`#ffcc00` 会显示成偏白的浅黄）。
pub(crate) fn parse_hex_color(value: &str) -> Option<[f32; 4]> {
    let value = value.trim().trim_start_matches('#');
    if value.len() != 6 {
        return None;
    }
    let red = u8::from_str_radix(&value[0..2], 16).ok()?;
    let green = u8::from_str_radix(&value[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&value[4..6], 16).ok()?;
    Some([
        srgb_to_linear(red as f32 / 255.0),
        srgb_to_linear(green as f32 / 255.0),
        srgb_to_linear(blue as f32 / 255.0),
        1.0,
    ])
}

/// sRGB 分量（0..=1）→ 线性分量，供顶点色/清屏色使用。
pub fn srgb_to_linear(component: f32) -> f32 {
    if component <= 0.04045 {
        component / 12.92
    } else {
        ((component + 0.055) / 1.055).powf(2.4)
    }
}

/// 标记颜色（M06-04）：键名由 om-core 的 MARKER_PRESETS 定义，未知键用灰色兜底。
pub(crate) fn marker_color(marker: &str) -> [f32; 4] {
    match marker {
        "priority-1" => [0.85, 0.22, 0.22, 1.0],
        "priority-2" => [0.95, 0.60, 0.12, 1.0],
        "priority-3" => [0.90, 0.80, 0.20, 1.0],
        "progress-0" => [0.60, 0.65, 0.70, 1.0],
        "progress-50" => [0.30, 0.60, 0.85, 1.0],
        "progress-100" => [0.25, 0.70, 0.40, 1.0],
        "flag" => [0.60, 0.35, 0.80, 1.0],
        "star" => [0.95, 0.70, 0.15, 1.0],
        _ => [0.50, 0.50, 0.50, 1.0],
    }
}

pub(crate) fn push_rounded_rect(
    output: &mut Vec<NodeInstance>,
    rect: Rect,
    color: [f32; 4],
    radius: f32,
) {
    output.push(NodeInstance {
        rect: [rect.x, rect.y, rect.width, rect.height],
        color,
        radius,
        shape: shape_code(NodeShape::RoundedRect),
        color2: [0.0; 4],
        gradient: 0.0,
        _padding: 0.0,
    });
}

/// 与节点同形状的描边底层：外扩一个线宽，随后绘制的节点填充会盖住内侧，
/// 只留下轮廓外圈。椭圆/菱形/胶囊因此不会再被四条直边拼出的灰色矩形框住。
pub(crate) fn push_shape_border(
    output: &mut Vec<NodeInstance>,
    rect: Rect,
    radius: f32,
    width: f32,
    shape: NodeShape,
    color: [f32; 4],
) {
    let grow = width.max(0.0);
    let border_radius = match shape {
        NodeShape::RoundedRect if radius > 0.01 => radius + grow,
        NodeShape::Underline => radius + grow,
        _ => 0.0,
    };
    output.push(NodeInstance {
        rect: [
            rect.x - grow,
            rect.y - grow,
            rect.width + grow * 2.0,
            rect.height + grow * 2.0,
        ],
        color,
        radius: border_radius,
        shape: shape_code(shape),
        color2: [0.0; 4],
        gradient: 0.0,
        _padding: 0.0,
    });
}

/// 选中态：柔光 + 一圈贴边强调环。主选中两层外发光、多选同伴细一档。
/// 返回 `(外框, 颜色, 圆角, 形状)`，按"先外发光、后主环"的顺序交给节点实例。
///
/// 强调环沿用节点自己的形状：矩形画矩形、椭圆画椭圆、菱形画菱形，
/// 只把外框按半个带宽外扩，节点底色盖住内侧后正好露出一圈同形描边。
/// 这样不会出现“圆角外框套在直角/椭圆节点外面”的交叉与色块。
pub(crate) fn selection_rings(
    rect: Rect,
    radius: f32,
    scale: f32,
    primary: bool,
    halo: bool,
    shape: NodeShape,
) -> Vec<(Rect, [f32; 4], f32, NodeShape)> {
    let expand = |by: f32, extra_radius: f32| {
        let ring_radius = match shape {
            NodeShape::RoundedRect if radius > 0.01 => radius + extra_radius,
            NodeShape::Underline => radius + extra_radius,
            _ => 0.0,
        };
        (
            Rect {
                x: rect.x - by,
                y: rect.y - by,
                width: rect.width + by * 2.0,
                height: rect.height + by * 2.0,
            },
            ring_radius,
        )
    };
    let mut rings = Vec::with_capacity(3);
    if primary && halo {
        for (spread, alpha) in [(6.5 * scale, 0.14), (4.0 * scale, 0.22)] {
            let (ring_rect, ring_radius) = expand(spread, spread);
            rings.push((
                ring_rect,
                [
                    srgb_to_linear(0.18),
                    srgb_to_linear(0.42),
                    srgb_to_linear(0.85),
                    alpha,
                ],
                ring_radius,
                shape,
            ));
        }
    }
    let width = if primary { 4.8 } else { 3.6 } * scale;
    let offset = width * 0.5;
    let (ring_rect, ring_radius) = expand(offset, offset);
    let color = if primary {
        [
            srgb_to_linear(0.18),
            srgb_to_linear(0.42),
            srgb_to_linear(0.85),
            1.0,
        ]
    } else {
        [
            srgb_to_linear(0.50),
            srgb_to_linear(0.65),
            srgb_to_linear(0.91),
            0.95,
        ]
    };
    rings.push((ring_rect, color, ring_radius, shape));
    rings
}

/// 画布底色：文档外观优先，未设置时跟随主题。
pub(crate) fn canvas_color(document: &om_core::Document, options: &RenderOptions) -> [f32; 4] {
    document
        .style()
        .background
        .color
        .as_deref()
        .and_then(parse_hex_color)
        .unwrap_or(options.theme.canvas)
}

/// 连线外观（M14-02）：颜色、线宽、线型（虚线周期以线宽为基准）。#[derive(Clone, Copy)]
#[derive(Clone, Copy)]
pub(crate) struct EdgePaint {
    pub(crate) color: [f32; 4],
    pub(crate) width: f32,
    /// 画/空/画/空 的相对长度，None 表示实线
    pub(crate) dash: Option<[f32; 4]>,
}

impl EdgePaint {
    fn dash_pattern(&self) -> Option<[f32; 4]> {
        self.dash.map(|pattern| {
            let unit = self.width.max(1.0);
            [
                pattern[0] * unit,
                pattern[1] * unit,
                pattern[2] * unit,
                pattern[3] * unit,
            ]
        })
    }
}

/// 把折线按线型画成三角形条带；虚线按长度切段，拐角处不累计相位。
pub(crate) fn push_path(output: &mut Vec<EdgeVertex>, points: &[[f32; 2]], paint: &EdgePaint) {
    if points.len() < 2 {
        return;
    }
    let Some(pattern) = paint.dash_pattern() else {
        for window in points.windows(2) {
            push_segment(output, window[0], window[1], paint.width, paint.color);
        }
        return;
    };
    let cycle: f32 = pattern.iter().sum();
    if cycle <= 0.01 {
        return;
    }
    let mut travelled = 0.0f32;
    for window in points.windows(2) {
        let start = window[0];
        let end = window[1];
        let dx = end[0] - start[0];
        let dy = end[1] - start[1];
        let length = (dx * dx + dy * dy).sqrt();
        if length <= 0.0001 {
            continue;
        }
        let dir = [dx / length, dy / length];
        let mut walked = 0.0f32;
        while walked < length - 0.01 {
            let cycle_pos = travelled % cycle;
            let mut index = 0;
            let mut edge = pattern[0];
            while index + 1 < pattern.len() && cycle_pos >= edge {
                index += 1;
                edge += pattern[index];
            }
            let remain = edge - cycle_pos;
            let step = remain.min(length - walked).max(0.001);
            // 偶数下标是「画」，奇数是「空」
            if index % 2 == 0 {
                let from = [start[0] + dir[0] * walked, start[1] + dir[1] * walked];
                let to = [
                    start[0] + dir[0] * (walked + step),
                    start[1] + dir[1] * (walked + step),
                ];
                push_segment(output, from, to, paint.width, paint.color);
            }
            walked += step;
            travelled += step;
        }
    }
}

/// 末端箭头：以 `tip` 为尖，沿 `direction` 反推三角形底边。
pub(crate) fn push_arrow(
    output: &mut Vec<EdgeVertex>,
    tip: [f32; 2],
    direction: [f32; 2],
    width: f32,
    color: [f32; 4],
) {
    let length = (direction[0] * direction[0] + direction[1] * direction[1]).sqrt();
    if length <= 0.0001 {
        return;
    }
    let dir = [direction[0] / length, direction[1] / length];
    let size = (width * 3.2).max(9.0);
    let half = size * 0.42;
    let base = [tip[0] - dir[0] * size, tip[1] - dir[1] * size];
    let normal = [-dir[1] * half, dir[0] * half];
    let points = [
        tip,
        [base[0] + normal[0], base[1] + normal[1]],
        [base[0] - normal[0], base[1] - normal[1]],
    ];
    for position in points {
        output.push(EdgeVertex { position, color });
    }
}

/// 背景图案（M14-03）：在可见区域按世界坐标铺轴对齐几何，随画布平移缩放。
///
/// 只用节点管线已有的矩形/椭圆实例，不需要新着色器，导出（含透明底切换）走同一套代码。
pub(crate) fn push_background_pattern(
    output: &mut Vec<NodeInstance>,
    visible: Rect,
    style: &om_core::BackgroundStyle,
    scale: f32,
) {
    use om_core::BackgroundPattern;
    let Some(pattern) = style.pattern else {
        return;
    };
    if pattern == BackgroundPattern::None {
        return;
    }
    let Some(color) = style
        .pattern_color
        .as_deref()
        .and_then(parse_hex_color)
        .map(|mut color| {
            color[3] = style.opacity.unwrap_or(0.6).clamp(0.0, 1.0);
            color
        })
    else {
        return;
    };
    let mut step = (style.spacing.unwrap_or(26.0) * scale).clamp(4.0 * scale, 400.0 * scale);
    // 缩到很远时可见区域很大，按面积预算放大间距，避免几十万个方块涌进实例缓冲
    let budget = 12_000.0f32;
    let min_step = (visible.width.max(1.0) * visible.height.max(1.0) / budget).sqrt();
    step = step.max(min_step);
    if step <= 1.0 {
        return;
    }
    let first_x = (visible.x / step).floor() * step;
    let first_y = (visible.y / step).floor() * step;
    let columns = ((visible.width / step) as i32 + 3).clamp(1, 4000);
    let rows = ((visible.height / step) as i32 + 3).clamp(1, 4000);
    let dot = (step * 0.09).clamp(1.4 * scale, 4.0 * scale);
    match pattern {
        BackgroundPattern::Dots | BackgroundPattern::Diagonal => {
            let stagger = pattern == BackgroundPattern::Diagonal;
            for row in 0..rows {
                let y = first_y + row as f32 * step;
                let x_offset = if stagger && row % 2 == 0 {
                    step * 0.5
                } else {
                    0.0
                };
                for column in 0..columns {
                    let x = first_x + column as f32 * step + x_offset;
                    output.push(NodeInstance {
                        rect: [x - dot * 0.5, y - dot * 0.5, dot, dot],
                        color,
                        radius: dot * 0.5,
                        shape: shape_code(NodeShape::Ellipse),
                        color2: [0.0; 4],
                        gradient: 0.0,
                        _padding: 0.0,
                    });
                }
            }
        }
        BackgroundPattern::Grid | BackgroundPattern::Crosshatch => {
            let thickness = (step * 0.035).clamp(1.0 * scale, 2.2 * scale);
            for row in 0..rows {
                let y = first_y + row as f32 * step;
                output.push(NodeInstance {
                    rect: [visible.x, y, visible.width, thickness],
                    color,
                    radius: 0.0,
                    shape: shape_code(NodeShape::Rect),
                    color2: [0.0; 4],
                    gradient: 0.0,
                    _padding: 0.0,
                });
            }
            for column in 0..columns {
                let x = first_x + column as f32 * step;
                output.push(NodeInstance {
                    rect: [x, visible.y, thickness, visible.height],
                    color,
                    radius: 0.0,
                    shape: shape_code(NodeShape::Rect),
                    color2: [0.0; 4],
                    gradient: 0.0,
                    _padding: 0.0,
                });
            }
            if pattern == BackgroundPattern::Crosshatch {
                let bleed = step * 0.22;
                for row in 0..rows {
                    let y = first_y + row as f32 * step;
                    for column in 0..columns {
                        let x = first_x + column as f32 * step + step * 0.5;
                        output.push(NodeInstance {
                            rect: [x - bleed * 0.5, y, bleed, bleed],
                            color,
                            radius: bleed * 0.5,
                            shape: shape_code(NodeShape::Ellipse),
                            color2: [0.0; 4],
                            gradient: 0.0,
                            _padding: 0.0,
                        });
                    }
                }
            }
        }
        BackgroundPattern::Stripes => {
            let thickness = (step * 0.12).clamp(1.5 * scale, 6.0 * scale);
            for row in 0..rows {
                let y = first_y + row as f32 * step;
                output.push(NodeInstance {
                    rect: [visible.x, y, visible.width, thickness],
                    color,
                    radius: 0.0,
                    shape: shape_code(NodeShape::Rect),
                    color2: [0.0; 4],
                    gradient: 0.0,
                    _padding: 0.0,
                });
            }
        }
        BackgroundPattern::Checker => {
            let cell = step * 0.5;
            for row in 0..rows {
                let y = first_y + row as f32 * step;
                for column in 0..columns {
                    if (row + column) % 2 != 0 {
                        continue;
                    }
                    let x = first_x + column as f32 * step;
                    output.push(NodeInstance {
                        rect: [x, y, cell, cell],
                        color,
                        radius: 0.0,
                        shape: shape_code(NodeShape::Rect),
                        color2: [0.0; 4],
                        gradient: 0.0,
                        _padding: 0.0,
                    });
                }
            }
        }
        BackgroundPattern::None => {}
    }
}

/// 用四条细矩形拼出外框/概要底描边；节点管线没有描边参数。
pub(crate) fn push_outline(
    output: &mut Vec<NodeInstance>,
    rect: Rect,
    thickness: f32,
    color: [f32; 4],
) {
    let bars = [
        Rect {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: thickness,
        },
        Rect {
            x: rect.x,
            y: rect.bottom() - thickness,
            width: rect.width,
            height: thickness,
        },
        Rect {
            x: rect.x,
            y: rect.y,
            width: thickness,
            height: rect.height,
        },
        Rect {
            x: rect.right() - thickness,
            y: rect.y,
            width: thickness,
            height: rect.height,
        },
    ];
    for bar in bars {
        output.push(NodeInstance {
            rect: [bar.x, bar.y, bar.width, bar.height],
            color,
            radius: 0.0,
            shape: shape_code(NodeShape::Rect),
            color2: [0.0; 4],
            gradient: 0.0,
            _padding: 0.0,
        });
    }
}

/// 把一段文字取成字形实例；`centered` 时锚点是文字中心，否则是左上角。
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_text_glyphs(
    atlas: &mut GlyphAtlas,
    text: &mut TextEngine,
    value: &str,
    anchor: [f32; 2],
    max_width: f32,
    scale: f32,
    raster: f32,
    color: [f32; 4],
    centered: bool,
    output: &mut Vec<GlyphInstance>,
) {
    let layout = text.layout_hi(value, max_width * scale, scale, raster);
    let x = if centered {
        anchor[0] - layout.size.width * 0.5
    } else {
        anchor[0]
    };
    let y = if centered {
        anchor[1] - layout.size.height * 0.5
    } else {
        anchor[1]
    };
    let glyphs = text.rasterize(&layout);
    atlas.insert_glyphs(&glyphs);
    for glyph in &glyphs {
        if glyph.width == 0 || glyph.height == 0 {
            continue;
        }
        let Some(uv) = atlas.uv((glyph.generation, glyph.cache_key)) else {
            continue;
        };
        output.push(GlyphInstance {
            rect: [
                x + glyph.x,
                y + glyph.y,
                glyph.width as f32 / glyph.raster,
                glyph.height as f32 / glyph.raster,
            ],
            uv,
            color,
        });
    }
}

/// 图片内容哈希：同一张图被多个节点引用时只上传一次纹理（M13-04）。
pub(crate) fn image_key(data: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    hasher.finish()
}

/// 取富文本 run 在某个字节偏移上的样式；区间不重叠，线性查找足够。
pub(crate) fn run_at(runs: &[om_core::TextRun], offset: usize) -> Option<&om_core::TextRun> {
    runs.iter().find(|run| run.covers(offset))
}

/// 图标颜色：按预设键给固定配色，未知键用灰色。
pub(crate) fn icon_color(key: &str) -> [f32; 4] {
    match key {
        "star" | "pin" => [0.95, 0.68, 0.12, 1.0],
        "check" => [0.18, 0.62, 0.32, 1.0],
        "cross" | "warn" => [0.80, 0.24, 0.20, 1.0],
        "heart" => [0.85, 0.25, 0.42, 1.0],
        "idea" | "flag" => [0.24, 0.45, 0.80, 1.0],
        "clock" | "sun" => [0.90, 0.55, 0.10, 1.0],
        "mail" => [0.30, 0.42, 0.62, 1.0],
        _ => [0.42, 0.46, 0.50, 1.0],
    }
}
