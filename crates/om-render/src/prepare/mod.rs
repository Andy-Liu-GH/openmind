//! 一帧的准备：把文档、布局、视图与文本引擎摊成实例缓冲、顶点缓冲与绑定组，供 `record` 直接下命令。

use super::*;

mod back;
mod edges;

impl Renderer {
    pub(crate) fn prepare(
        &mut self,
        document: &Document,
        layout: &Layout,
        text: &mut TextEngine,
        options: RenderOptions,
        view: ViewState,
    ) -> Result<Prepared, String> {
        let build_start = Instant::now();
        let scale = if options.scale > 0.0 {
            options.scale
        } else {
            1.0
        };
        let viewport = [options.width as f32, options.height as f32];
        let camera = view_to_camera(view, viewport);
        let visible_world = view.visible_world(viewport);
        // 放大视图时字形按更高像素密度栅格化，否则贴图被拉伸成糊块
        let text_raster = text_raster_scale(view.zoom);

        // 第 2 层：文档背景 + 外框 + 概要底，先于连线绘制（单独成篇，见 back.rs）
        let doc_style = document.style();
        let mut back_nodes = Vec::new();
        let mut back_glyphs = Vec::new();
        let mut back_scene = back::BackLayer {
            atlas: &mut self.atlas,
            text,
            document,
            layout,
            visible: visible_world,
            options: &options,
            scale,
            text_raster,
            nodes: &mut back_nodes,
            glyphs: &mut back_glyphs,
        };
        back::push_back_layer(&mut back_scene);
        let visible = layout
            .nodes
            .values()
            .filter(|node| node.rect.intersects(visible_world))
            .collect::<Vec<_>>();

        let mut nodes = Vec::with_capacity(visible.len());
        // 节点图标是矢量笔画，节点底色会盖住它们，所以单独攒起来放到连线之后
        // 追一段「节点之上」的描边（record 里分两次 draw）。
        let mut icon_strokes: Vec<EdgeVertex> = Vec::new();
        // 每节点平均十来个字形实例，先按上限放宽预分配，避免大文档每帧多次扩容
        let mut glyph_instances =
            Vec::with_capacity(back_glyphs.len() + visible.len().saturating_mul(12));
        glyph_instances.extend(back_glyphs);
        // 图片按纹理分组累积，最后统一建缓冲与绑定组（M13-04）
        let mut image_instances: std::collections::BTreeMap<u64, Vec<GlyphInstance>> =
            std::collections::BTreeMap::new();
        for node in &visible {
            let topic = document.topic(node.id).expect("layout topic exists");
            let is_root = node.id == document.root();
            let is_selected = options.selected == Some(node.id);
            // 多选里的其余节点：主选中画粗环 + 外发光，多选同伴画细一档的环
            let is_secondary = !is_selected && options.extra_selected.contains(&node.id);
            let is_highlighted = options.highlight == Some(node.id);
            let theme = options.theme;
            // 文档外观优先级：节点自身 style > 文档默认节点样式 > 主题
            let node_style = &doc_style.node;
            let effective_shape = match (topic.shape, node_style.shape) {
                // Rect 是历史默认值，等于「没设置」，这时用文档默认形状
                (NodeShape::Rect, Some(shape)) => shape,
                (shape, _) => shape,
            };
            let shape = shape_code(effective_shape);
            let custom_fill = topic.style.fill.as_deref().and_then(parse_hex_color);
            let doc_fill = node_style.fill.as_deref().and_then(parse_hex_color);
            let doc_root_fill = node_style.root_fill.as_deref().and_then(parse_hex_color);
            let fill = if is_highlighted {
                [0.72, 0.92, 0.76, 1.0]
            } else if shape == shape_code(NodeShape::Underline) {
                // 下划线没有底色，只画一条线
                doc_fill
                    .or_else(|| node_style.border_color.as_deref().and_then(parse_hex_color))
                    .unwrap_or(theme.edge)
            } else if let Some(color) = custom_fill {
                color
            } else if is_root {
                doc_root_fill.unwrap_or(theme.root_fill)
            } else {
                doc_fill.unwrap_or(theme.node_fill)
            };
            let default_radius = node_style.corner_radius.unwrap_or(9.0);
            let radius = match effective_shape {
                NodeShape::Rect | NodeShape::Ellipse | NodeShape::Capsule | NodeShape::Diamond => {
                    0.0
                }
                NodeShape::RoundedRect => default_radius.max(0.0) * scale,
                NodeShape::Underline => 3.0 * scale,
            };
            // 选中态：不换底色（换底色会盖掉节点自己的配色），改用一圈强调色描边；
            // 主选中额外加两层外发光，浅色画布上也能一眼认出来。
            if is_selected || is_secondary {
                let halo = !node_style.selection_outline.unwrap_or(false);
                for (ring_rect, ring_color, ring_radius, ring_shape) in
                    selection_rings(node.rect, radius, scale, is_selected, halo, effective_shape)
                {
                    nodes.push(NodeInstance {
                        rect: [ring_rect.x, ring_rect.y, ring_rect.width, ring_rect.height],
                        color: ring_color,
                        radius: ring_radius,
                        shape: shape_code(ring_shape),
                        color2: [0.0; 4],
                        gradient: 0.0,
                        _padding: 0.0,
                    });
                }
            }
            // 节点投影（批4）：两层落影——近处略实、远处更淡，比单层更接近卡片浮起的观感
            if effective_shape != NodeShape::Underline {
                let shadows: [(f32, f32); 2] = [(5.5 * scale, 0.05), (2.0 * scale, 0.10)];
                for (offset, alpha) in shadows {
                    nodes.push(NodeInstance {
                        rect: [
                            node.rect.x + offset,
                            node.rect.y + offset,
                            node.rect.width,
                            node.rect.height,
                        ],
                        color: [0.0, 0.0, 0.0, alpha],
                        radius: radius + offset * 0.5,
                        shape,
                        color2: [0.0; 4],
                        gradient: 0.0,
                        _padding: 0.0,
                    });
                }
            }
            // 文档描边：先画一层与节点同形状、外扩一个线宽的底色，再由节点填充盖住内侧，
            // 只留下轮廓外圈。这样椭圆/菱形/胶囊的描边也是同形状，不会再出现灰色直角矩形。
            if let (Some(border), Some(width)) = (
                node_style.border_color.as_deref().and_then(parse_hex_color),
                node_style.border_width,
            ) {
                if width > 0.01 && effective_shape != NodeShape::Underline {
                    push_shape_border(
                        &mut nodes,
                        node.rect,
                        radius,
                        width.max(0.5) * scale,
                        effective_shape,
                        border,
                    );
                }
            }
            // 节点渐变（批9）：有终点色且不是选中/高亮/下划线时生效
            let gradient_end = if is_highlighted || shape == shape_code(NodeShape::Underline) {
                None
            } else {
                topic.style.gradient.as_deref().and_then(parse_hex_color)
            };
            nodes.push(NodeInstance {
                rect: [node.rect.x, node.rect.y, node.rect.width, node.rect.height],
                color: fill,
                radius,
                shape,
                color2: gradient_end.unwrap_or([0.0; 4]),
                gradient: if gradient_end.is_some() { 1.0 } else { 0.0 },
                _padding: 0.0,
            });

            // 自定义字号（M04-03）：布局已按同一倍率放大节点
            let font_scale = topic.style.font_scale.unwrap_or(1.0).clamp(0.5, 3.0);
            let text_layout = text.layout_hi(
                &topic.title,
                options.layout.max_text_width * scale * font_scale,
                scale * font_scale,
                text_raster,
            );
            // 标签在标题下方单独一行（M06-05），布局层为它预留了高度
            let label_text = topic.labels.join(" · ");
            let label_height = if label_text.is_empty() {
                0.0
            } else {
                text.layout_hi(
                    &label_text,
                    options.layout.max_text_width * scale,
                    scale,
                    text_raster,
                )
                .size
                .height
            };
            let text_x = node.rect.x + options.layout.horizontal_padding * scale;
            // 公式与图片（M13-03/04）跟标题一起竖排成内容块，标签固定在节点底部
            let formula_text = topic
                .formula
                .as_deref()
                .map(om_core::formula_display)
                .filter(|value| !value.is_empty());
            let formula_layout = formula_text.as_ref().map(|value| {
                text.layout_hi(
                    value,
                    options.layout.max_text_width * scale,
                    scale,
                    text_raster,
                )
            });
            let image_size = topic
                .image
                .as_ref()
                .and_then(|asset| {
                    asset.display_size(om_layout::IMAGE_MAX_WIDTH, om_layout::IMAGE_MAX_HEIGHT)
                })
                .map(|[width, height]| [width * scale, height * scale]);
            let formula_height = formula_layout
                .as_ref()
                .map(|layout| layout.size.height + om_layout::FORMULA_GAP * scale)
                .unwrap_or(0.0);
            let image_height = image_size
                .map(|size| size[1] + om_layout::IMAGE_GAP * scale)
                .unwrap_or(0.0);
            // 检查清单（批12）：标题下方逐行排，整块内容和公式/图片一起竖直居中
            let mut checklist_height: f32 = 0.0;
            for item in &topic.checklist {
                checklist_height += check_row_height(
                    text,
                    &item.text,
                    options.layout.max_text_width,
                    scale,
                    text_raster,
                ) + om_layout::CHECK_ROW_GAP * scale;
            }
            // 表格（批13）：列宽按内容量、行高按行内最高单元格
            let table_height = topic
                .table
                .as_ref()
                .filter(|table| !table.is_empty())
                .map(|table| {
                    table_row_heights(
                        table,
                        text,
                        options.layout.max_text_width,
                        scale,
                        text_raster,
                    )
                    .into_iter()
                    .sum::<f32>()
                })
                .unwrap_or(0.0)
                + if topic.table.as_ref().is_some_and(|table| !table.is_empty()) {
                    om_layout::TABLE_GAP * scale
                } else {
                    0.0
                };
            let block_height = text_layout.size.height
                + formula_height
                + image_height
                + checklist_height
                + table_height;
            let block_top = node.rect.y + (node.rect.height - label_height - block_height) * 0.5;
            // 下划线形状没有深色底，根节点文字也不能再画白色
            let base_color =
                if let Some(custom) = topic.style.text.as_deref().and_then(parse_hex_color) {
                    custom
                } else if is_root && shape != shape_code(NodeShape::Underline) {
                    node_style
                        .root_text
                        .as_deref()
                        .and_then(parse_hex_color)
                        .unwrap_or(theme.root_text)
                } else {
                    node_style
                        .text
                        .as_deref()
                        .and_then(parse_hex_color)
                        .unwrap_or(theme.text)
                };
            let glyphs = text.rasterize(&text_layout);
            self.atlas.insert_glyphs(&glyphs);
            for glyph in &glyphs {
                if glyph.width == 0 || glyph.height == 0 {
                    continue;
                }
                let Some(uv) = self.atlas.uv((glyph.generation, glyph.cache_key)) else {
                    continue;
                };
                let run = run_at(&topic.runs, glyph.start);
                let color = run
                    .and_then(|run| run.color.as_deref())
                    .and_then(parse_hex_color)
                    .unwrap_or(base_color);
                let rect = [
                    text_x + glyph.x,
                    block_top + glyph.y,
                    glyph.width as f32 / glyph.raster,
                    glyph.height as f32 / glyph.raster,
                ];
                glyph_instances.push(GlyphInstance { rect, uv, color });
                // 加粗用横向重描一次模拟，不改排版宽度（M13-02）
                if run.is_some_and(|run| run.bold) {
                    glyph_instances.push(GlyphInstance {
                        rect: [rect[0] + 0.7 * scale, rect[1], rect[2], rect[3]],
                        uv,
                        color,
                    });
                }
            }
            // 清单行：前面画勾选框（已完成填实心绿并加删除线），文字用弱化色
            let checklist_top = block_top + text_layout.size.height;
            if !topic.checklist.is_empty() {
                let mut top = checklist_top;
                let box_slot = om_layout::CHECK_BOX_SLOT * scale;
                let box_size = 13.0 * scale;
                for item in &topic.checklist {
                    let row_height = check_row_height(
                        text,
                        &item.text,
                        options.layout.max_text_width,
                        scale,
                        text_raster,
                    );
                    let by = top + (row_height - box_size) * 0.5;
                    let box_rect = Rect {
                        x: text_x,
                        y: by,
                        width: box_size,
                        height: box_size,
                    };
                    if item.done {
                        push_rounded_rect(
                            &mut nodes,
                            box_rect,
                            [0.18, 0.56, 0.36, 1.0],
                            2.5 * scale,
                        );
                    } else {
                        push_rounded_rect(&mut nodes, box_rect, [1.0, 1.0, 1.0, 0.95], 2.5 * scale);
                        push_outline(&mut nodes, box_rect, 1.0 * scale, [0.55, 0.62, 0.70, 1.0]);
                    }
                    let text_height = text
                        .layout_hi(
                            &item.text,
                            (options.layout.max_text_width - om_layout::CHECK_BOX_SLOT).max(40.0)
                                * scale,
                            scale,
                            text_raster,
                        )
                        .size
                        .height;
                    let text_top = top + (row_height - text_height) * 0.5;
                    let text_color = if item.done {
                        [0.55, 0.60, 0.66, 1.0]
                    } else {
                        [0.28, 0.34, 0.42, 1.0]
                    };
                    push_text_glyphs(
                        &mut self.atlas,
                        text,
                        &item.text,
                        [text_x + box_slot, text_top],
                        (options.layout.max_text_width - om_layout::CHECK_BOX_SLOT).max(40.0),
                        scale,
                        text_raster,
                        text_color,
                        false,
                        &mut glyph_instances,
                    );
                    if item.done {
                        // 删除线：一条居中细条，长度按文字宽度估
                        let width = check_text_width(
                            text,
                            &item.text,
                            options.layout.max_text_width,
                            scale,
                            text_raster,
                        );
                        push_rounded_rect(
                            &mut nodes,
                            Rect {
                                x: text_x + box_slot,
                                y: text_top + text_height * 0.5 - 0.5 * scale,
                                width,
                                height: 1.0 * scale,
                            },
                            [0.55, 0.60, 0.66, 0.9],
                            0.5 * scale,
                        );
                    }
                    top += row_height + om_layout::CHECK_ROW_GAP * scale;
                }
            }
            // 表格：表头一条浅色带，行列用细线分隔，单元格文字左上对齐
            if let Some(table) = topic.table.as_ref().filter(|table| !table.is_empty()) {
                let col_widths = table_col_widths(
                    table,
                    text,
                    options.layout.max_text_width,
                    scale,
                    text_raster,
                );
                let row_heights = table_row_heights(
                    table,
                    text,
                    options.layout.max_text_width,
                    scale,
                    text_raster,
                );
                let total_width: f32 = col_widths.iter().sum();
                let mut top = checklist_top + checklist_height + om_layout::TABLE_GAP * scale;
                let line_color = [0.72, 0.77, 0.83, 1.0];
                // 表头底色
                if let Some(first) = row_heights.first() {
                    push_rounded_rect(
                        &mut nodes,
                        Rect {
                            x: text_x,
                            y: top,
                            width: total_width,
                            height: *first,
                        },
                        [0.94, 0.96, 0.99, 1.0],
                        3.0 * scale,
                    );
                }
                for (row_index, row) in table.rows.iter().enumerate() {
                    let row_height = row_heights.get(row_index).copied().unwrap_or(0.0);
                    let mut left = text_x;
                    let text_height_scale = scale;
                    for (col_index, cell) in row.iter().enumerate() {
                        let width = col_widths.get(col_index).copied().unwrap_or(0.0);
                        if cell.is_empty() {
                            push_text_glyphs(
                                &mut self.atlas,
                                text,
                                "",
                                [left, top],
                                0.0,
                                text_height_scale,
                                text_raster,
                                [0.34, 0.40, 0.48, 1.0],
                                false,
                                &mut glyph_instances,
                            );
                        } else {
                            push_text_glyphs(
                                &mut self.atlas,
                                text,
                                cell,
                                [
                                    left + om_layout::TABLE_CELL_PADDING * scale,
                                    top + om_layout::TABLE_CELL_PADDING * 0.5 * scale,
                                ],
                                (width - om_layout::TABLE_CELL_PADDING * 2.0).max(8.0),
                                text_height_scale,
                                text_raster,
                                if row_index == 0 {
                                    [0.16, 0.24, 0.34, 1.0]
                                } else {
                                    [0.26, 0.32, 0.40, 1.0]
                                },
                                false,
                                &mut glyph_instances,
                            );
                        }
                        // 列分隔线
                        left += width;
                        push_rounded_rect(
                            &mut nodes,
                            Rect {
                                x: left - 0.5 * scale,
                                y: top,
                                width: 1.0 * scale,
                                height: row_height,
                            },
                            line_color,
                            0.0,
                        );
                    }
                    top += row_height;
                    // 行分隔线
                    push_rounded_rect(
                        &mut nodes,
                        Rect {
                            x: text_x,
                            y: top - 0.5 * scale,
                            width: total_width,
                            height: 1.0 * scale,
                        },
                        line_color,
                        0.0,
                    );
                }
            }
            if let Some(layout) = formula_layout {
                let top = checklist_top
                    + checklist_height
                    + table_height
                    + om_layout::FORMULA_GAP * scale;
                // 淡色底框把公式行与标题分开
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: text_x - 4.0 * scale,
                        y: top - 2.0 * scale,
                        width: layout.size.width + 8.0 * scale,
                        height: layout.size.height + 4.0 * scale,
                    },
                    [0.90, 0.92, 0.95, 0.95],
                    4.0 * scale,
                );
                let formula_glyphs = text.rasterize(&layout);
                self.atlas.insert_glyphs(&formula_glyphs);
                for glyph in &formula_glyphs {
                    if glyph.width == 0 || glyph.height == 0 {
                        continue;
                    }
                    let Some(uv) = self.atlas.uv((glyph.generation, glyph.cache_key)) else {
                        continue;
                    };
                    glyph_instances.push(GlyphInstance {
                        rect: [
                            text_x + glyph.x,
                            top + glyph.y,
                            glyph.width as f32 / glyph.raster,
                            glyph.height as f32 / glyph.raster,
                        ],
                        uv,
                        color: [0.22, 0.30, 0.42, 1.0],
                    });
                }
            }
            if let (Some(asset), Some(size)) = (topic.image.as_ref(), image_size) {
                let key = image_key(&asset.data);
                if self.ensure_image(key, asset).is_ok() {
                    let top = block_top
                        + text_layout.size.height
                        + checklist_height
                        + table_height
                        + formula_height
                        + om_layout::IMAGE_GAP * scale;
                    // 图片留白边，避免和节点边框粘在一起
                    push_rounded_rect(
                        &mut nodes,
                        Rect {
                            x: text_x - 2.0 * scale,
                            y: top - 2.0 * scale,
                            width: size[0] + 4.0 * scale,
                            height: size[1] + 4.0 * scale,
                        },
                        [1.0, 1.0, 1.0, 0.85],
                        3.0 * scale,
                    );
                    image_instances.entry(key).or_default().push(GlyphInstance {
                        rect: [text_x, top, size[0], size[1]],
                        uv: [0.0, 0.0, 1.0, 1.0],
                        color: [1.0, 1.0, 1.0, 1.0],
                    });
                }
            }

            if !label_text.is_empty() {
                push_text_glyphs(
                    &mut self.atlas,
                    text,
                    &label_text,
                    [
                        node.rect.center_x(),
                        node.rect.bottom()
                            - options.layout.vertical_padding * scale
                            - label_height * 0.5,
                    ],
                    options.layout.max_text_width,
                    scale,
                    text_raster,
                    [0.35, 0.45, 0.55, 1.0],
                    true,
                    &mut glyph_instances,
                );
            }

            // 标记/备注/超链接图标贴在节点右侧预留区（M06-04/03/06）
            let mut cursor = node.rect.right() - options.layout.horizontal_padding * scale;
            if topic.hyperlink.is_some() {
                let slot = om_layout::LINK_ICON_SLOT * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: cursor - slot + 3.0 * scale,
                        y: node.rect.y + options.layout.vertical_padding * scale,
                        width: 6.0 * scale,
                        height: 6.0 * scale,
                    },
                    [0.20, 0.45, 0.80, 1.0],
                    2.0 * scale,
                );
                cursor -= slot;
            }
            if !topic.notes.is_empty() {
                let slot = om_layout::NOTE_ICON_SLOT * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: cursor - slot + 3.0 * scale,
                        y: node.rect.y + options.layout.vertical_padding * scale,
                        width: 7.0 * scale,
                        height: 7.0 * scale,
                    },
                    [0.45, 0.45, 0.45, 1.0],
                    1.0 * scale,
                );
                cursor -= slot;
            }
            for marker in topic.markers.iter().rev() {
                let slot = om_layout::MARKER_SLOT * scale;
                let size = 9.0 * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: cursor - slot * 0.5 - size * 0.5,
                        y: node.rect.y + (node.rect.height - size) * 0.5,
                        width: size,
                        height: size,
                    },
                    marker_color(marker),
                    size * 0.5,
                );
                cursor -= slot;
            }
            // 附件回形针（M13-04）
            if !topic.attachments.is_empty() {
                let slot = om_layout::ATTACH_SLOT * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: cursor - slot + 2.0 * scale,
                        y: node.rect.y + options.layout.vertical_padding * scale,
                        width: 8.0 * scale,
                        height: 4.0 * scale,
                    },
                    [0.55, 0.40, 0.24, 1.0],
                    2.0 * scale,
                );
                cursor -= slot;
            }
            // 图标库（M13-01）：每个图标一个圆底加矢量笔画，未知键画灰点兜底
            for icon in topic.icons.iter().rev() {
                let slot = om_layout::ICON_SLOT * scale;
                let center_x = cursor - slot * 0.5;
                let center_y = node.rect.y + node.rect.height * 0.5;
                let radius = 7.5 * scale;
                push_rounded_rect(
                    &mut nodes,
                    Rect {
                        x: center_x - radius,
                        y: center_y - radius,
                        width: radius * 2.0,
                        height: radius * 2.0,
                    },
                    [0.94, 0.95, 0.93, 1.0],
                    radius,
                );
                let tint = icon_color(icon);
                let half = radius * 1.15;
                match om_core::icon_glyph(icon) {
                    Some(glyph) => {
                        for prim in glyph.prims() {
                            match prim {
                                om_core::IconPrim::Disc { center, radius } => {
                                    let r = radius * half;
                                    push_rounded_rect(
                                        &mut nodes,
                                        Rect {
                                            x: center_x + center.0 * half - r,
                                            y: center_y + center.1 * half - r,
                                            width: r * 2.0,
                                            height: r * 2.0,
                                        },
                                        tint,
                                        r,
                                    );
                                }
                                om_core::IconPrim::Box {
                                    center,
                                    half: extent,
                                    radius,
                                } => {
                                    let hw = extent.0 * half;
                                    let hh = extent.1 * half;
                                    push_rounded_rect(
                                        &mut nodes,
                                        Rect {
                                            x: center_x + center.0 * half - hw,
                                            y: center_y + center.1 * half - hh,
                                            width: hw * 2.0,
                                            height: hh * 2.0,
                                        },
                                        tint,
                                        radius * half,
                                    );
                                }
                                om_core::IconPrim::Stroke { points, width } => {
                                    let sampled: Vec<[f32; 2]> = points
                                        .iter()
                                        .map(|point| {
                                            [center_x + point.0 * half, center_y + point.1 * half]
                                        })
                                        .collect();
                                    push_path(
                                        &mut icon_strokes,
                                        &sampled,
                                        &EdgePaint {
                                            color: tint,
                                            width: (width * half).max(1.0),
                                            dash: None,
                                        },
                                    );
                                }
                            }
                        }
                    }
                    None => push_rounded_rect(
                        &mut nodes,
                        Rect {
                            x: center_x - 3.0 * scale,
                            y: center_y - 3.0 * scale,
                            width: 6.0 * scale,
                            height: 6.0 * scale,
                        },
                        [0.55, 0.58, 0.60, 1.0],
                        3.0 * scale,
                    ),
                }
                cursor -= slot;
            }
        }

        // 折叠徽标：贴在节点右边缘，只有有子节点的节点才画，点击可收起/展开
        for node in &visible {
            let Some(badge) = layout.collapse_badge(document, node.id) else {
                continue;
            };
            let collapsed = document.topic(node.id).is_some_and(|topic| topic.collapsed);
            // 徽标尺寸由布局层固定，导出放大时以中心为基准同步放大
            let center_x = badge.x + badge.width * 0.5;
            let center_y = badge.y + badge.height * 0.5;
            let badge_width = badge.width * scale;
            let badge_height = badge.height * scale;
            nodes.push(NodeInstance {
                rect: [
                    center_x - badge_width * 0.5,
                    center_y - badge_height * 0.5,
                    badge_width,
                    badge_height,
                ],
                color: if collapsed {
                    [0.16, 0.36, 0.78, 1.0]
                } else {
                    [0.62, 0.72, 0.76, 1.0]
                },
                radius: badge_width * 0.5,
                shape: shape_code(NodeShape::RoundedRect),
                color2: [0.0; 4],
                gradient: 0.0,
                _padding: 0.0,
            });
        }

        if let Some(preedit) = options.preedit.as_ref() {
            if !preedit.text.is_empty() {
                let preedit_layout = text.layout_hi(
                    &preedit.text,
                    options.layout.max_text_width * scale,
                    scale,
                    text_raster,
                );
                let glyphs = text.rasterize(&preedit_layout);
                self.atlas.insert_glyphs(&glyphs);
                for glyph in &glyphs {
                    if glyph.width == 0 || glyph.height == 0 {
                        continue;
                    }
                    let Some(uv) = self.atlas.uv((glyph.generation, glyph.cache_key)) else {
                        continue;
                    };
                    glyph_instances.push(GlyphInstance {
                        rect: [
                            preedit.world_anchor[0] + glyph.x,
                            preedit.world_anchor[1] + glyph.y,
                            glyph.width as f32 / glyph.raster,
                            glyph.height as f32 / glyph.raster,
                        ],
                        uv,
                        color: [0.16, 0.36, 0.78, 1.0],
                    });
                }
            }
        }

        if let Some(region) = options.selection_box {
            nodes.push(NodeInstance {
                rect: [region.x, region.y, region.width, region.height],
                color: [0.16, 0.36, 0.78, 0.16],
                radius: 0.0,
                shape: shape_code(NodeShape::Rect),
                color2: [0.0; 4],
                gradient: 0.0,
                _padding: 0.0,
            });
        }

        let mut edges = Vec::new();
        // 连线层单独成篇（见 edges.rs）：只吃文档样式、布局与可见区，产出顶点与标签字形
        {
            let mut layer = edges::EdgeLayer {
                atlas: &mut self.atlas,
                text,
                document,
                layout,
                edge_style: &doc_style.edge,
                theme: &options.theme,
                visible: visible_world,
                max_text_width: options.layout.max_text_width,
                scale,
                text_raster,
                glyphs: &mut glyph_instances,
            };
            edges::push_edges(&mut layer, &mut edges);
        }
        // 节点图标的笔画接在连线之后：连线先画、节点后画，图标要落在节点底色之上
        let icon_vertex_first = edges.len() as u32;
        let icon_vertex_count = icon_strokes.len() as u32;
        edges.append(&mut icon_strokes);

        // 先上传本帧新增的字形，再建图集绑定与实例缓冲
        self.atlas.flush(&self.device, &self.queue)?;
        let atlas_bind = self.atlas.bind_group(&self.device, &self.texture_layout)?;

        let camera_buffer = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("camera"),
                contents: bytemuck::bytes_of(&camera),
                usage: wgpu::BufferUsages::UNIFORM,
            });
        let camera_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("camera"),
            layout: &self.camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let node_buffer = storage_buffer(
            &self.device,
            &self.queue,
            "nodes",
            bytemuck::cast_slice(&nodes),
        );
        let back_node_buffer = storage_buffer(
            &self.device,
            &self.queue,
            "backdrop nodes",
            bytemuck::cast_slice(&back_nodes),
        );
        let glyph_buffer = storage_buffer(
            &self.device,
            &self.queue,
            "glyphs",
            bytemuck::cast_slice(&glyph_instances),
        );
        let edge_buffer = vertex_buffer(&self.device, &self.queue, bytemuck::cast_slice(&edges));
        let node_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nodes"),
            layout: &self.instance_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: node_buffer.as_entire_binding(),
            }],
        });
        let back_node_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop nodes"),
            layout: &self.instance_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: back_node_buffer.as_entire_binding(),
            }],
        });
        let glyph_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyphs"),
            layout: &self.instance_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: glyph_buffer.as_entire_binding(),
            }],
        });

        // 图片：每张纹理一批实例，纹理绑定取自缓存
        let mut image_batches = Vec::with_capacity(image_instances.len());
        for (key, instances) in &image_instances {
            let Some(texture) = self.images.get(key) else {
                continue;
            };
            let buffer = storage_buffer(
                &self.device,
                &self.queue,
                "images",
                bytemuck::cast_slice(instances),
            );
            let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("image instances"),
                layout: &self.instance_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            image_batches.push(ImageBatch {
                bind,
                count: instances.len() as u32,
                texture: texture.bind.clone(),
            });
        }

        Ok(Prepared {
            camera_bind,
            node_bind,
            back_node_bind,
            glyph_bind,
            atlas_bind,
            edge_buffer,
            image_batches,
            node_count: nodes.len() as u32,
            back_node_count: back_nodes.len() as u32,
            glyph_count: glyph_instances.len() as u32,
            edge_vertex_count: edges.len() as u32,
            icon_vertex_first,
            icon_vertex_count,
            stats: RenderStats {
                adapter: self.adapter.clone(),
                backend: self.backend.clone(),
                width: options.width,
                height: options.height,
                world_node_count: layout.nodes.len(),
                visible_node_count: visible.len(),
                edge_vertex_count: edges.len(),
                icon_vertex_count: icon_vertex_count as usize,
                glyph_instance_count: glyph_instances.len(),
                image_instance_count: image_instances.values().map(Vec::len).sum(),
                atlas_glyph_count: self.atlas.entry_count(),
                atlas_resets: self.atlas.reset_count(),
                font_generation: text.generation(),
                camera_scale: view.zoom,
                build_ms: build_start.elapsed().as_secs_f64() * 1000.0,
                gpu_wait_ms: 0.0,
                total_ms: 0.0,
            },
            _keep_alive: vec![node_buffer, back_node_buffer, glyph_buffer],
        })
    }
}

/// 视图倍率 → 字形栅格化倍数。按档位量化，避免每帧换一批贴图把图集顶爆。
pub(crate) fn text_raster_scale(zoom: f32) -> f32 {
    if zoom <= 1.25 {
        1.0
    } else if zoom <= 1.75 {
        1.5
    } else if zoom <= 2.6 {
        2.0
    } else if zoom <= 3.6 {
        3.0
    } else {
        4.0
    }
}

/// 清单行高：按文本实际高度量，短文本也至少一个 CHECK_ROW_MIN。
fn check_row_height(
    text: &mut TextEngine,
    value: &str,
    max_width: f32,
    scale: f32,
    raster: f32,
) -> f32 {
    text.layout_hi(
        value,
        (max_width - om_layout::CHECK_BOX_SLOT).max(40.0) * scale,
        scale,
        raster,
    )
    .size
    .height
    .max(om_layout::CHECK_ROW_MIN * scale)
}

/// 清单行文字宽度：给删除线定长度。
fn check_text_width(
    text: &mut TextEngine,
    value: &str,
    max_width: f32,
    scale: f32,
    raster: f32,
) -> f32 {
    text.layout_hi(
        value,
        (max_width - om_layout::CHECK_BOX_SLOT).max(40.0) * scale,
        scale,
        raster,
    )
    .size
    .width
}

/// 表格列宽（批13）：每列按最长单元格量，短列抬到最小宽度，长单元格在
/// `TABLE_CELL_MAX_WIDTH` 以内换行，不吃掉别的列。
fn table_col_widths(
    table: &om_core::Table,
    text: &mut TextEngine,
    max_text_width: f32,
    scale: f32,
    text_raster: f32,
) -> Vec<f32> {
    let cols = table.cols();
    let mut widths = vec![0.0f32; cols];
    for row in &table.rows {
        for (index, cell) in row.iter().enumerate().take(cols) {
            if cell.is_empty() {
                continue;
            }
            let width = text
                .layout_hi(
                    cell,
                    om_layout::TABLE_CELL_MAX_WIDTH * scale,
                    scale,
                    text_raster,
                )
                .size
                .width;
            widths[index] = widths[index].max(width + om_layout::TABLE_CELL_PADDING * 2.0 * scale);
        }
    }
    let _ = max_text_width;
    widths
        .into_iter()
        .map(|width| width.max(om_layout::TABLE_COL_MIN * scale))
        .collect()
}

/// 表格行高（批13）：行内最高单元格决定，短行抬到最小行高。
fn table_row_heights(
    table: &om_core::Table,
    text: &mut TextEngine,
    _max_text_width: f32,
    scale: f32,
    text_raster: f32,
) -> Vec<f32> {
    table
        .rows
        .iter()
        .map(|row| {
            let mut height = 0.0f32;
            for cell in row {
                if cell.is_empty() {
                    continue;
                }
                height = height.max(
                    text.layout_hi(
                        cell,
                        om_layout::TABLE_CELL_MAX_WIDTH * scale,
                        scale,
                        text_raster,
                    )
                    .size
                    .height
                        + om_layout::TABLE_CELL_PADDING * scale,
                );
            }
            height.max(om_layout::TABLE_ROW_MIN * scale)
        })
        .collect()
}
