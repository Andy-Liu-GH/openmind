//! 连线层：父子连线、脊柱线、概要引线与联系线（含联系线标签）。
//!
//! 从 `prepare` 里拆出来只为可读性：输入输出都是纯数据（顶点与字形），
//! 不碰 GPU 句柄，也不改变每帧的裁剪与采样策略。

use super::*;

/// 连线层需要的全部输入输出；字段一一对应调用方的局部变量。
pub(super) struct EdgeLayer<'a> {
    pub(super) atlas: &'a mut GlyphAtlas,
    pub(super) text: &'a mut TextEngine,
    pub(super) document: &'a Document,
    pub(super) layout: &'a Layout,
    pub(super) edge_style: &'a om_core::EdgeStyle,
    pub(super) theme: &'a Theme,
    pub(super) visible: Rect,
    pub(super) max_text_width: f32,
    pub(super) scale: f32,
    pub(super) text_raster: f32,
    pub(super) glyphs: &'a mut Vec<GlyphInstance>,
}

pub(super) fn push_edges(layer: &mut EdgeLayer<'_>, edges: &mut Vec<EdgeVertex>) {
    let visible_world = layer.visible;
    let document = layer.document;
    let layout = layer.layout;
    let scale = layer.scale;
    let text_raster = layer.text_raster;
    // 连线外观（M14-02）：颜色/线宽/线型/箭头都来自文档样式
    let edge_style = layer.edge_style;
    let edge_paint = EdgePaint {
        color: edge_style
            .color
            .as_deref()
            .and_then(parse_hex_color)
            .unwrap_or(layer.theme.edge),
        width: edge_style.width.unwrap_or(2.0).clamp(0.5, 12.0) * scale,
        dash: edge_style.dash.and_then(om_core::EdgeDash::pattern),
    };
    let arrow_ends = match edge_style.arrow.unwrap_or(om_core::EdgeArrow::None) {
        om_core::EdgeArrow::None => (false, false),
        om_core::EdgeArrow::End => (false, true),
        om_core::EdgeArrow::Both => (true, true),
    };
    for edge in &layout.edges {
        let start = edge.start;
        let geometry = edge.geometry();
        // 端点包围盒完全在视口外就跳过：纵向长文档里绝大多数连线都不可见，
        // 不裁剪会把几十万条线段都塞进 GPU（2 万节点压测里是主要耗时来源）
        let (mut min_x, mut max_x) = (start[0], start[0]);
        let (mut min_y, mut max_y) = (start[1], start[1]);
        let mut grow = |point: [f32; 2]| {
            min_x = min_x.min(point[0]);
            max_x = max_x.max(point[0]);
            min_y = min_y.min(point[1]);
            max_y = max_y.max(point[1]);
        };
        match &geometry {
            om_layout::EdgeGeometry::Cubic {
                control_1,
                control_2,
                end,
            } => {
                grow(*control_1);
                grow(*control_2);
                grow(*end);
            }
            om_layout::EdgeGeometry::Polyline(points) => {
                for point in points {
                    grow(*point);
                }
            }
        }
        if max_x < visible_world.x
            || min_x > visible_world.right()
            || max_y < visible_world.y
            || min_y > visible_world.bottom()
        {
            continue;
        }
        let mut sampled: Vec<[f32; 2]> = vec![start];
        match geometry {
            om_layout::EdgeGeometry::Cubic {
                control_1,
                control_2,
                end,
            } => {
                for step in 1..=16 {
                    let t = step as f32 / 16.0;
                    sampled.push(cubic(start, control_1, control_2, end, t));
                }
            }
            om_layout::EdgeGeometry::Polyline(points) => {
                sampled.extend(points.iter().copied());
            }
        }
        // 层级越深连线越细（批4），底宽与文档样式保持一致
        let depth = document.depth(edge.to).unwrap_or(1).max(1) as i32;
        let mut paint = edge_paint;
        paint.width = (edge_paint.width * 0.86f32.powi(depth - 1)).clamp(0.5 * scale, 12.0 * scale);
        push_path(edges, &sampled, &paint);
        // 箭头方向由布线走向决定：父 → 子
        if arrow_ends.1 {
            if let (Some(tip), Some(prev)) =
                (sampled.last(), sampled.get(sampled.len().saturating_sub(2)))
            {
                push_arrow(
                    edges,
                    *tip,
                    [tip[0] - prev[0], tip[1] - prev[1]],
                    paint.width,
                    paint.color,
                );
            }
        }
        if arrow_ends.0 {
            if let (Some(tip), Some(after)) = (sampled.first(), sampled.get(1)) {
                push_arrow(
                    edges,
                    *tip,
                    [tip[0] - after[0], tip[1] - after[1]],
                    paint.width,
                    paint.color,
                );
            }
        }
    }
    if let Some(spine) = layout.spine {
        push_path(edges, &[spine.start, spine.end], &edge_paint);
    }
    // 概要引线与联系线：几何全部来自布局 PostProcess
    for summary in &layout.summaries {
        for stem in &summary.stems {
            push_path(edges, stem, &edge_paint);
        }
    }
    for relationship in &layout.relationships {
        // 独立样式（批9）：单条联系线的颜色/线宽/线型，未设置时沿用默认橙线
        let style = document
            .relationship(relationship.id)
            .map(|element| element.style.clone())
            .unwrap_or_default();
        let color = style
            .color
            .as_deref()
            .and_then(parse_hex_color)
            .unwrap_or([0.80, 0.48, 0.24, 1.0]);
        let width = style.width.unwrap_or(2.0).clamp(0.5, 8.0) * scale;
        let paint = EdgePaint {
            color,
            width,
            dash: style.dash.and_then(om_core::EdgeDash::pattern),
        };
        let mut sampled = vec![relationship.start];
        for step in 1..=20 {
            let t = step as f32 / 20.0;
            sampled.push(cubic(
                relationship.start,
                relationship.control_1,
                relationship.control_2,
                relationship.end,
                t,
            ));
        }
        push_path(edges, &sampled, &paint);
        if let Some(element) = document.relationship(relationship.id) {
            if !element.label.trim().is_empty() {
                push_text_glyphs(
                    layer.atlas,
                    layer.text,
                    &element.label,
                    relationship.label_anchor,
                    layer.max_text_width,
                    scale,
                    text_raster,
                    [0.62, 0.34, 0.14, 1.0],
                    true,
                    layer.glyphs,
                );
            }
        }
    }
}
