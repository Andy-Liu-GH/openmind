//! 背景层：文档背景图案、外框底与概要底，属于最先画的一层。
//!
//! 从 `prepare` 里拆出来只为可读性：输入输出都是纯数据（实例与字形），
//! 不碰渲染器状态，也不影响每帧热路径的分配策略。

use super::*;

/// 背景层需要的全部输入输出；字段一一对应调用方的局部变量。
pub(super) struct BackLayer<'a> {
    pub(super) atlas: &'a mut GlyphAtlas,
    pub(super) text: &'a mut TextEngine,
    pub(super) document: &'a Document,
    pub(super) layout: &'a Layout,
    pub(super) visible: Rect,
    pub(super) options: &'a RenderOptions,
    pub(super) scale: f32,
    pub(super) text_raster: f32,
    pub(super) nodes: &'a mut Vec<NodeInstance>,
    pub(super) glyphs: &'a mut Vec<GlyphInstance>,
}

pub(super) fn push_back_layer(scene: &mut BackLayer<'_>) {
    let options = scene.options;
    let scale = scene.scale;
    let text_raster = scene.text_raster;
    let visible_world = scene.visible;
    // 第 2 层：外框与概要底，先于连线绘制
    // 文档外观（M14）：背景图案铺在最底层，透明导出时不画
    if !options.transparent {
        let background = scene.document.style().background.clone();
        push_background_pattern(scene.nodes, visible_world, &background, scale);
    }
    for boundary in &scene.layout.boundaries {
        if !boundary.rect.intersects(visible_world) {
            continue;
        }
        push_rounded_rect(
            scene.nodes,
            boundary.rect,
            [0.36, 0.55, 0.78, 0.10],
            10.0 * scale,
        );
        push_outline(
            scene.nodes,
            boundary.rect,
            1.5 * scale,
            [0.36, 0.55, 0.78, 0.45],
        );
        if let Some(element) = scene.document.boundary(boundary.id) {
            if !element.title.trim().is_empty() {
                push_text_glyphs(
                    scene.atlas,
                    scene.text,
                    &element.title,
                    [boundary.rect.x + 8.0 * scale, boundary.rect.y + 3.0 * scale],
                    options.layout.max_text_width,
                    scale,
                    text_raster,
                    [0.18, 0.34, 0.56, 1.0],
                    false,
                    scene.glyphs,
                );
            }
        }
    }
    for summary in &scene.layout.summaries {
        if !summary.rect.intersects(visible_world) {
            continue;
        }
        let mut summary_fill = options.theme.node_fill;
        summary_fill[3] = 0.92;
        push_rounded_rect(scene.nodes, summary.rect, summary_fill, 8.0 * scale);
        let mut summary_edge = options.theme.edge;
        summary_edge[3] = 0.70;
        push_outline(scene.nodes, summary.rect, 1.5 * scale, summary_edge);
        let heading = scene
            .document
            .summary(summary.id)
            .map(|element| element.title.trim().to_owned())
            .unwrap_or_default();
        if !heading.is_empty() {
            push_text_glyphs(
                scene.atlas,
                scene.text,
                &heading,
                [summary.rect.center_x(), summary.rect.center_y()],
                options.layout.max_text_width,
                scale,
                text_raster,
                [0.16, 0.36, 0.45, 1.0],
                true,
                scene.glyphs,
            );
        }
    }
}
