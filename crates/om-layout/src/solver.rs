//! 布局求解：从文档树到坐标——树/鱼骨/时间轴三种骨架，节点测量，外框、概要与联系线的几何产物。
//!
//! 入口是 `layout` 与 `layout_right_tree`；所有尺寸常量（徽标、图标、附件、图片、公式与内容块留白）也在这里。

use super::*;
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

pub const BADGE_SIZE: f32 = 14.0;

/// 增量布局缓存：按「根的一级分支」缓存子树的测量结果。
///
/// 内容签名没变的分支直接复用上次的尺寸与偏移，跳过文字排版；只有改动过的分支重算。
/// 三种非树骨架（鱼骨/横竖时间轴）不走缓存，退化成整图重排。
#[derive(Default)]
pub struct LayoutCache {
    blocks: BTreeMap<TopicId, CachedBlock>,
}

struct CachedBlock {
    /// 子树内容签名，签名变化才重算
    sig: u64,
    /// 该分支展开后的节点（第一条是分支根，顺序为先序遍历）
    nodes: Vec<CachedNode>,
}

#[derive(Clone, Copy)]
struct CachedNode {
    id: TopicId,
    size: Size,
    boxed: Size,
    offset: [f32; 2],
}

impl LayoutCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// 字体库或测量口径变了要清空，否则会复用旧尺寸。
    pub fn clear(&mut self) {
        self.blocks.clear();
    }

    /// 已缓存的分支块数。
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// 已缓存的分支节点总数。
    pub fn cached_topic_count(&self) -> usize {
        self.blocks.values().map(|block| block.nodes.len()).sum()
    }

    /// 合并另一个缓存里的分支块：冷启动多线程各测一段后并回主缓存。
    pub fn absorb(&mut self, other: Self) {
        for (branch, block) in other.blocks {
            self.blocks.insert(branch, block);
        }
    }

    fn retain(&mut self, document: &Document) {
        self.blocks.retain(|root, _| {
            document
                .topic(*root)
                .is_some_and(|topic| topic.parent.is_some())
        });
    }
}

pub(crate) fn is_descendant(document: &Document, ancestor: TopicId, candidate: TopicId) -> bool {
    let mut current = document.topic(candidate).and_then(|topic| topic.parent);
    let mut guard = 0usize;
    while let Some(id) = current {
        if id == ancestor {
            return true;
        }
        guard += 1;
        if guard > document.topic_count() {
            break;
        }
        current = document.topic(id).and_then(|topic| topic.parent);
    }
    false
}

/// 向右树（默认骨架），保留旧入口。
pub fn layout_right_tree(
    document: &Document,
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
) -> Layout {
    layout(document, measure, config, LayoutKind::Right)
}

/// 按指定骨架排版。
///
/// 自由主题不参与树排布：各自按存下的中心点摆放，子树沿用同一套骨架
/// （鱼骨图/时间轴没有独立子树形态，浮动子树退回向右树）。
pub fn layout(
    document: &Document,
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    kind: LayoutKind,
) -> Layout {
    let mut cache = LayoutCache::new();
    layout_cached(document, measure, config, kind, &mut cache)
}

/// 带缓存排版：跨次调用复用未改动分支的测量结果。
pub fn layout_cached(
    document: &Document,
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    kind: LayoutKind,
    cache: &mut LayoutCache,
) -> Layout {
    // 分段计时：`OM_LAYOUT_TRACE=1` 时输出各阶段耗时，用于查布局瓶颈（默认零成本）
    let tracing = std::env::var_os("OM_LAYOUT_TRACE").is_some();
    let stage = std::time::Instant::now();
    let (mut nodes, mut edges, spine) =
        build_tree(document, measure, config, document.root(), kind, cache);
    let build_ms = stage.elapsed().as_secs_f64() * 1000.0;
    for floating in document.floating_roots() {
        let Some(center) = floating.position else {
            continue;
        };
        let (mut sub_nodes, mut sub_edges, _) = build_tree(
            document,
            measure,
            config,
            floating.id,
            floating_kind(kind),
            cache,
        );
        let Some(node) = sub_nodes.get(&floating.id) else {
            continue;
        };
        let offset = [
            center[0] - node.rect.center_x(),
            center[1] - node.rect.center_y(),
        ];
        translate_layout(&mut sub_nodes, &mut sub_edges, offset[0], offset[1]);
        nodes.extend(sub_nodes);
        edges.extend(sub_edges);
    }
    let bounds = nodes
        .values()
        .map(|node| node.rect)
        .reduce(Rect::union)
        .unwrap_or_default();
    let avoid_start = std::time::Instant::now();
    // 连线避让：穿过别的节点的曲线改成绕行折线，避免压在文字上
    avoid_node_crossings(&nodes, &mut edges);
    let avoid_ms = avoid_start.elapsed().as_secs_f64() * 1000.0;
    // 外框/概要/联系线依赖最终坐标，必须放在 Arrange 之后单独一遍（方案 3.3）
    let post_start = std::time::Instant::now();
    let (boundaries, relationships, summaries) = post_process(document, measure, config, &nodes);
    let post_ms = post_start.elapsed().as_secs_f64() * 1000.0;
    if tracing {
        eprintln!(
            "布局分段: build {build_ms:.1} ms / avoid {avoid_ms:.1} ms / post {post_ms:.1} ms / 节点 {}",
            nodes.len()
        );
    }
    let bounds = boundaries
        .iter()
        .map(|boundary| boundary.rect)
        .chain(summaries.iter().map(|summary| summary.rect))
        .fold(bounds, Rect::union);
    cache.retain(document);
    Layout {
        nodes,
        edges,
        bounds,
        kind,
        spine,
        boundaries,
        relationships,
        summaries,
    }
}

/// PostProcess：计算外框、概要、联系线几何。
///
/// 这一步不改变节点坐标，只读取最终布局；任何骨架新增时都不必重复实现外框贴合。
pub(crate) fn post_process(
    document: &Document,
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    nodes: &BTreeMap<TopicId, LayoutNode>,
) -> (
    Vec<LayoutBoundary>,
    Vec<LayoutRelationship>,
    Vec<LayoutSummary>,
) {
    let boundaries = document
        .boundaries()
        .iter()
        .filter_map(|boundary| {
            let node = nodes.get(&boundary.topic)?;
            Some(LayoutBoundary {
                id: boundary.id,
                topic: boundary.topic,
                rect: expand_rect(node.subtree_bounds, BOUNDARY_PADDING),
            })
        })
        .collect();

    let relationships = document
        .relationships()
        .iter()
        .filter_map(|relationship| {
            let from = nodes.get(&relationship.from)?.rect;
            let to = nodes.get(&relationship.to)?.rect;
            let from_center = [from.center_x(), from.center_y()];
            let to_center = [to.center_x(), to.center_y()];
            let start = border_point(from, to_center);
            let end = border_point(to, from_center);
            // 与水平树连线一致的 S 形：控制点在中线水平外扩
            let control_1 = [(start[0] + end[0]) * 0.5, start[1]];
            let control_2 = [(start[0] + end[0]) * 0.5, end[1]];
            Some(LayoutRelationship {
                id: relationship.id,
                from: relationship.from,
                to: relationship.to,
                start,
                end,
                control_1,
                control_2,
                label_anchor: cubic_point(start, control_1, control_2, end, 0.5),
            })
        })
        .collect();

    let summaries = document
        .summaries()
        .iter()
        .filter_map(|summary| {
            let parent = nodes.get(&summary.parent)?;
            let children = summary
                .children
                .iter()
                .filter(|child| nodes.contains_key(child))
                .copied()
                .collect::<Vec<_>>();
            if children.len() < 2 {
                return None;
            }
            let union = children
                .iter()
                .filter_map(|child| nodes.get(child).map(|node| node.rect))
                .reduce(Rect::union)?;
            let heading = if summary.title.trim().is_empty() {
                "概要"
            } else {
                summary.title.as_str()
            };
            let size = measure_text_node(measure, config, heading, NodeShape::RoundedRect);
            let width = size.width.max(56.0);
            let height = size.height;
            let orientation =
                orientation(parent.children_layout).unwrap_or_else(Orientation::fallback);
            let rect = if orientation.axis_y {
                let y = if orientation.sign > 0.0 {
                    union.bottom() + SUMMARY_GAP
                } else {
                    union.y - height - SUMMARY_GAP
                };
                Rect {
                    x: union.center_x() - width * 0.5,
                    y,
                    width,
                    height,
                }
            } else {
                let x = if orientation.sign > 0.0 {
                    union.right() + SUMMARY_GAP
                } else {
                    union.x - width - SUMMARY_GAP
                };
                Rect {
                    x,
                    y: union.center_y() - height * 0.5,
                    width,
                    height,
                }
            };
            let stems = children
                .iter()
                .filter_map(|child| {
                    let child_rect = nodes.get(child)?.subtree_bounds;
                    Some([
                        border_point(child_rect, [rect.center_x(), rect.center_y()]),
                        border_point(rect, [child_rect.center_x(), child_rect.center_y()]),
                    ])
                })
                .collect();
            Some(LayoutSummary {
                id: summary.id,
                parent: summary.parent,
                children,
                rect,
                stems,
            })
        })
        .collect();

    (boundaries, relationships, summaries)
}

/// 外框与子树的间距。
const BOUNDARY_PADDING: f32 = 16.0;
/// 概要节点与子节点块的间距。
const SUMMARY_GAP: f32 = 32.0;

pub(crate) fn expand_rect(rect: Rect, padding: f32) -> Rect {
    Rect {
        x: rect.x - padding,
        y: rect.y - padding,
        width: rect.width + padding * 2.0,
        height: rect.height + padding * 2.0,
    }
}

/// 从矩形中心朝 `toward` 方向射出，落在矩形边框上的点。
pub(crate) fn border_point(rect: Rect, toward: [f32; 2]) -> [f32; 2] {
    let center = [rect.center_x(), rect.center_y()];
    let dx = toward[0] - center[0];
    let dy = toward[1] - center[1];
    if dx.abs() < f32::EPSILON && dy.abs() < f32::EPSILON {
        return center;
    }
    let half_width = rect.width * 0.5;
    let half_height = rect.height * 0.5;
    let scale_x = if dx.abs() > f32::EPSILON {
        half_width / dx.abs()
    } else {
        f32::INFINITY
    };
    let scale_y = if dy.abs() > f32::EPSILON {
        half_height / dy.abs()
    } else {
        f32::INFINITY
    };
    let scale = scale_x.min(scale_y);
    [center[0] + dx * scale, center[1] + dy * scale]
}

pub(crate) fn cubic_point(
    start: [f32; 2],
    control_1: [f32; 2],
    control_2: [f32; 2],
    end: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    [
        start[0] * a + control_1[0] * b + control_2[0] * c + end[0] * d,
        start[1] * a + control_1[1] * b + control_2[1] * c + end[1] * d,
    ]
}

pub(crate) fn translate_layout(
    nodes: &mut BTreeMap<TopicId, LayoutNode>,
    edges: &mut [LayoutEdge],
    dx: f32,
    dy: f32,
) {
    for node in nodes.values_mut() {
        node.rect.x += dx;
        node.rect.y += dy;
        node.subtree_bounds.x += dx;
        node.subtree_bounds.y += dy;
        for row in &mut node.checklist_rows {
            row.x += dx;
            row.y += dy;
        }
    }
    for edge in edges {
        edge.start = [edge.start[0] + dx, edge.start[1] + dy];
        edge.end = [edge.end[0] + dx, edge.end[1] + dy];
    }
}

/// 节点尺寸：文本排版尺寸 + 内边距，再按形状修正外接框。
///
/// 椭圆和菱形的文字要落在轮廓内，外接框必须比文本矩形大一圈；
/// 胶囊补足两端圆弧占掉的宽度，下划线在文字下方留出画线的空间。
pub(crate) fn measure_node(
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    topic: &om_core::Topic,
) -> Size {
    let mut size = measure_text_node(measure, config, &topic.title, topic.shape);
    // 自定义字号（M04-03）：节点随文字一起放大，文字不会压出边框
    if let Some(scale) = topic.style.font_scale {
        let factor = scale.clamp(0.5, 3.0);
        size.width *= factor;
        size.height *= factor;
    }
    // 标记在节点内单独占一条竖带（M06-04），避免盖住标题
    if !topic.markers.is_empty() {
        size.width += topic.markers.len() as f32 * MARKER_SLOT;
    }
    // 图标与附件标记同样占竖带（M13-01/04）
    if !topic.icons.is_empty() {
        size.width += topic.icons.len() as f32 * ICON_SLOT;
    }
    if !topic.attachments.is_empty() {
        size.width += ATTACH_SLOT;
    }
    // 公式（M13-03）在标题下方占一行，宽度按转换成 Unicode 后的文本量
    if let Some(formula) = topic.formula.as_deref() {
        let display = om_core::formula_display(formula);
        if !display.is_empty() {
            let measured = measure.measure(&display, config.max_text_width);
            size.width = size
                .width
                .max(measured.width + config.horizontal_padding * 2.0);
            size.height += measured.height + FORMULA_GAP;
        }
    }
    // 图片（M13-04）按像素比例缩到最大展示尺寸后单独占一块
    if let Some(image) = topic.image.as_ref() {
        if let Some([width, height]) = image.display_size(IMAGE_MAX_WIDTH, IMAGE_MAX_HEIGHT) {
            size.width = size.width.max(width + config.horizontal_padding * 2.0);
            size.height += height + IMAGE_GAP;
        }
    }
    // 备注与超链接用小图标提示，同样预留位置
    if !topic.notes.is_empty() {
        size.width += NOTE_ICON_SLOT;
    }
    if topic.hyperlink.is_some() {
        size.width += LINK_ICON_SLOT;
    }
    // 检查清单（批12）：标题下方逐行，每行一个勾选框 + 文本，参与节点高度测量
    if !topic.checklist.is_empty() {
        let mut rows_height = 0.0;
        let mut rows_width: f32 = 0.0;
        for item in &topic.checklist {
            let line = measure.measure(
                &item.text,
                (config.max_text_width - CHECK_BOX_SLOT).max(40.0),
            );
            rows_width = rows_width.max(line.width);
            rows_height += line.height.max(CHECK_ROW_MIN) + CHECK_ROW_GAP;
        }
        size.width = size
            .width
            .max(rows_width + config.horizontal_padding * 2.0 + CHECK_BOX_SLOT);
        size.height += rows_height;
    }
    // 表格（批13）：标题下方一张等宽网格，列宽按各列最长单元格量，行高按行内最高
    if let Some(table) = topic.table.as_ref().filter(|table| !table.is_empty()) {
        let cols = table.cols();
        let mut col_widths = vec![0.0f32; cols];
        let mut rows_height = 0.0f32;
        for row in &table.rows {
            let mut row_height = 0.0f32;
            for (index, cell) in row.iter().enumerate().take(cols) {
                let line = measure.measure(cell, TABLE_CELL_MAX_WIDTH);
                col_widths[index] = col_widths[index].max(line.width + TABLE_CELL_PADDING * 2.0);
                row_height = row_height.max(line.height);
            }
            rows_height += row_height.max(TABLE_ROW_MIN) + TABLE_ROW_GAP;
        }
        let total_width: f32 = col_widths
            .iter()
            .map(|width| width.max(TABLE_COL_MIN))
            .sum();
        size.width = size
            .width
            .max(total_width + config.horizontal_padding * 2.0);
        size.height += rows_height + TABLE_GAP;
    }
    // 标签在标题下方单独一行（M06-05），高度与宽度都按实际文本量出来
    if !topic.labels.is_empty() {
        let joined = topic.labels.join(" · ");
        let label = measure.measure(&joined, config.max_text_width);
        size.width = size
            .width
            .max(label.width + config.horizontal_padding * 2.0);
        size.height += label.height;
    }
    size
}

/// 节点内每个标记占的宽度；渲染层用同一个值定位标记点。
pub const MARKER_SLOT: f32 = 16.0;
/// 备注图标的预留宽度。
pub const NOTE_ICON_SLOT: f32 = 14.0;
/// 超链接图标的预留宽度。
pub const LINK_ICON_SLOT: f32 = 12.0;
/// 每个节点图标占的宽度（M13-01）。
pub const ICON_SLOT: f32 = 18.0;
/// 附件回形针占的宽度（M13-04）。
pub const ATTACH_SLOT: f32 = 14.0;
/// 图片在画布上的最大显示尺寸（M13-04），按原始比例缩进来。
pub const IMAGE_MAX_WIDTH: f32 = 220.0;
pub const IMAGE_MAX_HEIGHT: f32 = 160.0;
/// 公式行与标题之间的间距。
pub const FORMULA_GAP: f32 = 2.0;
/// 检查清单每行左侧勾选框占的宽度（批12）。
pub const CHECK_BOX_SLOT: f32 = 20.0;
/// 检查清单行间距。
pub const CHECK_ROW_GAP: f32 = 3.0;
/// 单行清单的最小高度，短文本也不会挤在一起。
pub const CHECK_ROW_MIN: f32 = 16.0;
/// 表格单元格测量时的最大宽度（批13）：超长单元格内部换行，不把节点拉爆。
pub const TABLE_CELL_MAX_WIDTH: f32 = 120.0;
/// 表格单元格左右内边距（渲染与导出一致）。
pub const TABLE_CELL_PADDING: f32 = 8.0;
/// 表格单行最小高度。
pub const TABLE_ROW_MIN: f32 = 24.0;
/// 表格行间距（画成网格线，留一点呼吸位）。
pub const TABLE_ROW_GAP: f32 = 0.0;
/// 表格列的最小宽度。
pub const TABLE_COL_MIN: f32 = 44.0;
/// 表格与上方内容之间的间距。
pub const TABLE_GAP: f32 = 6.0;
/// 图片与上方内容之间的间距。
pub const IMAGE_GAP: f32 = 6.0;
/// 节点内文字块的顶部留白（公式/图片按它往下排），渲染层复用同一常量。
pub const CONTENT_TOP_PADDING: f32 = 10.0;

/// 清单每行的点击矩形：从节点顶部内边距起，标题下方逐行排；行高与渲染
/// 层使用同一组常量，返回绝对坐标，供画布直接点击切换完成状态。
pub(crate) fn checklist_hit_rows(
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    topic: &om_core::Topic,
    rect: Rect,
) -> Vec<Rect> {
    if topic.checklist.is_empty() {
        return Vec::new();
    }
    let title = measure.measure(&topic.title, config.max_text_width).height;
    let mut rows = Vec::with_capacity(topic.checklist.len());
    let mut y = rect.y + config.vertical_padding + title;
    let x = rect.x + config.horizontal_padding;
    let width = (rect.width - config.horizontal_padding * 2.0).max(0.0);
    for item in &topic.checklist {
        let height = measure
            .measure(
                &item.text,
                (config.max_text_width - CHECK_BOX_SLOT).max(40.0),
            )
            .height
            .max(CHECK_ROW_MIN);
        rows.push(Rect {
            x,
            y,
            width,
            height,
        });
        y += height + CHECK_ROW_GAP;
    }
    rows
}

pub(crate) fn measure_text_node(
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    title: &str,
    shape: NodeShape,
) -> Size {
    let text = measure.measure(title, config.max_text_width);
    let mut size = Size {
        width: text.width + config.horizontal_padding * 2.0,
        height: text.height + config.vertical_padding * 2.0,
    };
    match shape {
        NodeShape::Ellipse => {
            size.width *= 1.35;
            size.height *= 1.35;
        }
        NodeShape::Diamond => {
            size.width *= 1.6;
            size.height *= 1.6;
        }
        NodeShape::Capsule => {
            size.width = (size.width + 10.0).max(size.height + 10.0);
        }
        NodeShape::Underline => {
            size.height += 8.0;
        }
        NodeShape::Rect | NodeShape::RoundedRect => {}
    }
    size
}

/// 以 `root` 为顶部构建一棵树，坐标从 (0, 0) 起算。
pub(crate) fn build_tree(
    document: &Document,
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    root: TopicId,
    kind: LayoutKind,
    cache: &mut LayoutCache,
) -> (
    BTreeMap<TopicId, LayoutNode>,
    Vec<LayoutEdge>,
    Option<Spine>,
) {
    match kind {
        LayoutKind::Fishbone => build_fishbone(document, measure, config, root),
        LayoutKind::TimelineHorizontal => build_timeline(document, measure, config, root, true),
        LayoutKind::TimelineVertical => build_timeline(document, measure, config, root, false),
        _ => {
            let mut engine = TreeBuilder {
                document,
                measure,
                config,
                sizes: HashMap::new(),
                boxes: HashMap::new(),
                offsets: HashMap::new(),
                nodes: BTreeMap::new(),
                edges: Vec::new(),
                cache,
            };
            let trace = std::env::var_os("OM_LAYOUT_TRACE").is_some();
            let measure_start = std::time::Instant::now();
            // 根节点自身不缓存，一级分支各自成块：改一支只需重排这一支
            engine.measure_box(root, kind, true);
            let measure_ms = measure_start.elapsed().as_secs_f64() * 1000.0;
            let place_start = std::time::Instant::now();
            engine.place_box(root, [0.0, 0.0], kind);
            let place_ms = place_start.elapsed().as_secs_f64() * 1000.0;
            if trace {
                eprintln!("树内分段: measure {measure_ms:.1} ms / place {place_ms:.1} ms");
            }
            let mut nodes = engine.nodes;
            let mut edges = engine.edges;
            // 向左/向上生长会落到负坐标，平移到原点，和向右/向下布局保持同一基准
            let bounds = nodes
                .values()
                .map(|node| node.rect)
                .reduce(Rect::union)
                .unwrap_or_default();
            translate_layout(&mut nodes, &mut edges, -bounds.x, -bounds.y);
            (nodes, edges, None)
        }
    }
}

/// 方向可变的树形骨架：主轴决定子节点生长方向，次级轴决定兄弟排开方向。
/// 向右/向左/向下/向上树，以及逻辑图、组织架构图都复用这一套 Measure/Arrange。
pub(crate) struct TreeBuilder<'a, M> {
    document: &'a Document,
    measure: &'a mut M,
    config: LayoutConfig,
    /// 三张测量表只按 id 取用、从不按顺序遍历，用 HashMap 而不是 BTreeMap：
    /// 2 万节点时每轮省下的比较与下沉约 3~6 ms。
    sizes: HashMap<TopicId, Size>,
    /// 每棵子树的包围盒尺寸（含后代），父节点按它给子树分槽。
    boxes: HashMap<TopicId, Size>,
    /// 节点在子树包围盒内的左上角偏移，随自身骨架方向变化。
    offsets: HashMap<TopicId, [f32; 2]>,
    nodes: BTreeMap<TopicId, LayoutNode>,
    edges: Vec<LayoutEdge>,
    /// 一级分支的测量缓存，命中就跳过整棵分支的文字排版
    cache: &'a mut LayoutCache,
}

/// `cache_children` 为真时，子节点走「分支缓存」入口，整棵分支可整体复用。
impl<M: TextMeasure> TreeBuilder<'_, M> {
    /// 测量子树包围盒；`incoming` 是父级传给这个子树的骨架，节点可用自身 layout 覆盖。
    fn measure_box(&mut self, id: TopicId, incoming: LayoutKind, cache_children: bool) -> Size {
        let topic = self.document.topic(id).expect("valid document topic");
        let size = measure_node(self.measure, self.config, topic);
        self.sizes.insert(id, size);
        let outgoing = branch_kind(topic.layout, incoming);
        let orient = orientation(outgoing).unwrap_or_else(Orientation::fallback);
        let mut boxed = size;
        if !topic.collapsed && !topic.children.is_empty() {
            let children = topic.children.clone();
            let child_boxes: Vec<Size> = children
                .iter()
                .map(|child| {
                    if cache_children {
                        self.measure_branch(*child, outgoing)
                    } else {
                        self.measure_box(*child, outgoing, false)
                    }
                })
                .collect();
            let gap = self.config.sibling_gap * (children.len() - 1) as f32;
            // 子树沿 secondary 轴排开子节点，父节点按这个轴给整棵子树分槽
            let cross: f32 = child_boxes
                .iter()
                .map(|child| {
                    if orient.axis_y {
                        child.width
                    } else {
                        child.height
                    }
                })
                .sum::<f32>()
                + gap;
            let depth = child_boxes
                .iter()
                .map(|child| {
                    if orient.axis_y {
                        child.height
                    } else {
                        child.width
                    }
                })
                .fold(0.0, f32::max);
            if orient.axis_y {
                boxed.width = size.width.max(cross);
                boxed.height = size.height + self.config.level_gap + depth;
            } else {
                boxed.height = size.height.max(cross);
                boxed.width = size.width + self.config.level_gap + depth;
            }
        }
        self.boxes.insert(id, boxed);
        // 节点贴着自己生长方向的那一边：朝右/下贴左上，朝左/上贴右下
        let offset = if orient.axis_y {
            [
                (boxed.width - size.width) * 0.5,
                if orient.sign > 0.0 {
                    0.0
                } else {
                    boxed.height - size.height
                },
            ]
        } else {
            [
                if orient.sign > 0.0 {
                    0.0
                } else {
                    boxed.width - size.width
                },
                (boxed.height - size.height) * 0.5,
            ]
        };
        self.offsets.insert(id, offset);
        boxed
    }

    /// 把子树包围盒放到 `origin`（左上角）；`incoming` 决定节点用哪套骨架排子节点。
    /// 分支缓存入口：签名命中就整块复用，否则重测并把结果存回去。
    fn measure_branch(&mut self, id: TopicId, incoming: LayoutKind) -> Size {
        let sig = subtree_signature(self.document, self.config, id, incoming);
        if let Some(block) = self.cache.blocks.get(&id) {
            if block.sig == sig {
                for node in &block.nodes {
                    self.sizes.insert(node.id, node.size);
                    self.boxes.insert(node.id, node.boxed);
                    self.offsets.insert(node.id, node.offset);
                }
                let root_boxed = block.nodes[0].boxed;
                return root_boxed;
            }
        }
        let boxed = self.measure_box(id, incoming, false);
        let mut nodes = Vec::new();
        self.collect_block(id, &mut nodes);
        self.cache.blocks.insert(id, CachedBlock { sig, nodes });
        boxed
    }

    /// 把刚测完的分支拍平成「节点 → 尺寸/包围盒/偏移」，供下次直接回填。
    fn collect_block(&self, id: TopicId, out: &mut Vec<CachedNode>) {
        out.push(CachedNode {
            id,
            size: self.sizes[&id],
            boxed: self.boxes[&id],
            offset: self.offsets[&id],
        });
        let topic = self.document.topic(id).expect("valid document topic");
        if topic.collapsed {
            return;
        }
        for child in &topic.children {
            self.collect_block(*child, out);
        }
    }

    fn place_box(&mut self, id: TopicId, origin: [f32; 2], incoming: LayoutKind) {
        let topic = self.document.topic(id).expect("valid document topic");
        let size = self.sizes[&id];
        let boxed = self.boxes[&id];
        let offset = self.offsets[&id];
        let rect = Rect {
            x: origin[0] + offset[0],
            y: origin[1] + offset[1],
            width: size.width,
            height: size.height,
        };
        let outgoing = branch_kind(topic.layout, incoming);
        let checklist_rows = checklist_hit_rows(self.measure, self.config, topic, rect);
        self.nodes.insert(
            id,
            LayoutNode {
                id,
                rect,
                subtree_bounds: Rect {
                    x: origin[0],
                    y: origin[1],
                    width: boxed.width,
                    height: boxed.height,
                },
                children_layout: outgoing,
                shape: topic.shape,
                checklist_rows,
            },
        );

        if topic.collapsed || topic.children.is_empty() {
            return;
        }
        let children = topic.children.clone();
        let out_orient = orientation(outgoing).unwrap_or_else(Orientation::fallback);
        let child_boxes: Vec<Size> = children.iter().map(|child| self.boxes[child]).collect();
        let total = child_boxes
            .iter()
            .map(|child| {
                if out_orient.axis_y {
                    child.width
                } else {
                    child.height
                }
            })
            .sum::<f32>()
            + self.config.sibling_gap * (children.len() - 1) as f32;
        let mut cursor = if out_orient.axis_y {
            origin[0] + (boxed.width - total) * 0.5
        } else {
            origin[1] + (boxed.height - total) * 0.5
        };
        for (child, child_box) in children.iter().zip(child_boxes) {
            let child_size = self.sizes[child];
            let child_offset = self.offsets[child];
            // 先把子节点摆到父节点这一侧的期望位置，再反推它的子树包围盒原点
            let node_pos = if out_orient.axis_y {
                let x = cursor + child_offset[0];
                let y = if out_orient.sign > 0.0 {
                    rect.bottom() + self.config.level_gap
                } else {
                    rect.y - self.config.level_gap - child_size.height
                };
                [x, y]
            } else {
                let x = if out_orient.sign > 0.0 {
                    rect.right() + self.config.level_gap
                } else {
                    rect.x - self.config.level_gap - child_size.width
                };
                let y = cursor + child_offset[1];
                [x, y]
            };
            self.place_box(
                *child,
                [node_pos[0] - child_offset[0], node_pos[1] - child_offset[1]],
                outgoing,
            );
            let child_rect = self.nodes[child].rect;
            let (start, end) = self.edge_anchors(rect, child_rect, out_orient);
            self.edges.push(LayoutEdge {
                from: id,
                to: *child,
                start,
                end,
                routing: out_orient.routing,
                points: None,
            });
            cursor += (if out_orient.axis_y {
                child_box.width
            } else {
                child_box.height
            }) + self.config.sibling_gap;
        }
    }

    /// 连线端点：父节点朝子节点一侧的边缘中点 → 子节点朝向父节点一侧的边缘中点。
    fn edge_anchors(&self, parent: Rect, child: Rect, orient: Orientation) -> ([f32; 2], [f32; 2]) {
        if orient.axis_y {
            if orient.sign > 0.0 {
                (
                    [parent.center_x(), parent.bottom()],
                    [child.center_x(), child.y],
                )
            } else {
                (
                    [parent.center_x(), parent.y],
                    [child.center_x(), child.bottom()],
                )
            }
        } else if orient.sign > 0.0 {
            (
                [parent.right(), parent.center_y()],
                [child.x, child.center_y()],
            )
        } else {
            (
                [parent.x, parent.center_y()],
                [child.right(), child.center_y()],
            )
        }
    }
}

/// 只测一条一级分支并把块写进 `cache`，供上层把冷启动的测量切到多线程。
///
/// 与整树排版的唯一区别是只碰这一条分支：父级传下来的骨架按根的 layout 推导，
/// 与 `build_tree` 里的分派保持一致；根节点自身、鱼骨/时间轴骨架不适用。
pub fn prime_branch_block(
    document: &Document,
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    kind: LayoutKind,
    branch: TopicId,
    cache: &mut LayoutCache,
) {
    if matches!(
        kind,
        LayoutKind::Fishbone | LayoutKind::TimelineHorizontal | LayoutKind::TimelineVertical
    ) {
        return;
    }
    let Some(root) = document.topic(document.root()) else {
        return;
    };
    if branch == document.root() || document.topic(branch).is_none() {
        return;
    }
    let incoming = branch_kind(root.layout, kind);
    let mut engine = TreeBuilder {
        document,
        measure,
        config,
        sizes: HashMap::new(),
        boxes: HashMap::new(),
        offsets: HashMap::new(),
        nodes: BTreeMap::new(),
        edges: Vec::new(),
        cache,
    };
    engine.measure_branch(branch, incoming);
}

/// 子树内容签名：节点尺寸只取决于标题、形状、样式与后代内容，任一变化都会改签名。
fn subtree_signature(
    document: &Document,
    config: LayoutConfig,
    id: TopicId,
    incoming: LayoutKind,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    for bits in [
        config.max_text_width.to_bits(),
        config.horizontal_padding.to_bits(),
        config.vertical_padding.to_bits(),
        config.sibling_gap.to_bits(),
        config.level_gap.to_bits(),
    ] {
        bits.hash(&mut hasher);
    }
    hash_subtree(document, id, incoming, &mut hasher);
    hasher.finish()
}

fn hash_subtree(
    document: &Document,
    id: TopicId,
    incoming: LayoutKind,
    hasher: &mut DefaultHasher,
) {
    let topic = document.topic(id).expect("valid document topic");
    incoming.hash(hasher);
    id.hash(hasher);
    topic.title.hash(hasher);
    topic.shape.hash(hasher);
    topic.layout.hash(hasher);
    topic.collapsed.hash(hasher);
    topic.style.font_scale.map(f32::to_bits).hash(hasher);
    topic.markers.len().hash(hasher);
    topic.icons.len().hash(hasher);
    topic.attachments.len().hash(hasher);
    topic.notes.is_empty().hash(hasher);
    topic.hyperlink.hash(hasher);
    topic.formula.hash(hasher);
    for label in &topic.labels {
        label.hash(hasher);
    }
    // 图片只按缩放后的展示尺寸参与排版，原图字节不影响尺寸
    topic
        .image
        .as_ref()
        .and_then(|image| image.display_size(IMAGE_MAX_WIDTH, IMAGE_MAX_HEIGHT))
        .map(|size| [size[0].to_bits(), size[1].to_bits()])
        .hash(hasher);
    if topic.collapsed {
        return;
    }
    for child in &topic.children {
        hash_subtree(
            document,
            *child,
            branch_kind(topic.layout, incoming),
            hasher,
        );
    }
}
/// 鱼骨图：根节点当鱼头，一级分支上下交替挂在主干上，支干子树向右生长。
pub(crate) fn build_fishbone(
    document: &Document,
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    root: TopicId,
) -> (
    BTreeMap<TopicId, LayoutNode>,
    Vec<LayoutEdge>,
    Option<Spine>,
) {
    let topic = document.topic(root).expect("valid document topic");
    let size = measure_node(measure, config, topic);
    let root_rect = Rect {
        x: 0.0,
        y: -size.height * 0.5,
        width: size.width,
        height: size.height,
    };
    let root_rows = checklist_hit_rows(measure, config, topic, root_rect);
    let mut nodes = BTreeMap::from([(
        root,
        LayoutNode {
            id: root,
            rect: root_rect,
            subtree_bounds: root_rect,
            children_layout: LayoutKind::Right,
            shape: topic.shape,
            checklist_rows: root_rows,
        },
    )]);
    let mut edges = Vec::new();
    if topic.collapsed || topic.children.is_empty() {
        return (nodes, edges, None);
    }

    let spine_y = 0.0;
    let mut cursor = root_rect.right() + config.level_gap;
    let mut spine_end = root_rect.right();
    // 鱼骨/时间轴不做分支缓存，子干各自用一次性缓存跑向右树
    let mut scratch = LayoutCache::new();
    for (index, child) in topic.children.iter().enumerate() {
        let (mut sub_nodes, mut sub_edges, _) = build_tree(
            document,
            measure,
            config,
            *child,
            LayoutKind::Right,
            &mut scratch,
        );
        let Some(bounds) = sub_nodes.values().map(|node| node.rect).reduce(Rect::union) else {
            continue;
        };
        let half_height = bounds.height * 0.5;
        // 上下交替，整棵子树停在主干同一侧，避免压到主干
        let direction = if index % 2 == 0 { -1.0 } else { 1.0 };
        let target_center = spine_y + direction * (half_height + config.level_gap * 0.5);
        translate_layout(
            &mut sub_nodes,
            &mut sub_edges,
            cursor - bounds.x,
            target_center - (bounds.y + half_height),
        );
        let child_rect = sub_nodes[child].rect;
        let base_x = child_rect.x - config.level_gap * 0.5;
        edges.push(LayoutEdge {
            from: root,
            to: *child,
            start: [base_x, spine_y],
            end: [child_rect.x, child_rect.center_y()],
            routing: EdgeRouting::Straight,
            points: None,
        });
        spine_end = base_x;
        nodes.extend(sub_nodes);
        edges.extend(sub_edges);
        cursor += bounds.width + config.sibling_gap;
    }
    let spine = Spine {
        start: [root_rect.right(), spine_y],
        end: [spine_end, spine_y],
    };
    (nodes, edges, Some(spine))
}

/// 时间轴：根节点在轴的一端，一级节点沿轴顺序排开，各自子树垂在轴的一侧。
pub(crate) fn build_timeline(
    document: &Document,
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    root: TopicId,
    horizontal: bool,
) -> (
    BTreeMap<TopicId, LayoutNode>,
    Vec<LayoutEdge>,
    Option<Spine>,
) {
    let topic = document.topic(root).expect("valid document topic");
    let size = measure_node(measure, config, topic);
    let root_rect = if horizontal {
        Rect {
            x: 0.0,
            y: -size.height * 0.5,
            width: size.width,
            height: size.height,
        }
    } else {
        Rect {
            x: -size.width * 0.5,
            y: 0.0,
            width: size.width,
            height: size.height,
        }
    };
    let root_rows = checklist_hit_rows(measure, config, topic, root_rect);
    let mut nodes = BTreeMap::from([(
        root,
        LayoutNode {
            id: root,
            rect: root_rect,
            subtree_bounds: root_rect,
            children_layout: LayoutKind::Right,
            shape: topic.shape,
            checklist_rows: root_rows,
        },
    )]);
    let mut edges = Vec::new();
    if topic.collapsed || topic.children.is_empty() {
        return (nodes, edges, None);
    }

    let sub_kind = if horizontal {
        LayoutKind::Down
    } else {
        LayoutKind::Right
    };
    let mut cursor = if horizontal {
        root_rect.right() + config.level_gap
    } else {
        root_rect.bottom() + config.level_gap
    };
    // 时间轴子树同样走一次性缓存
    let mut scratch = LayoutCache::new();
    for child in &topic.children {
        let (mut sub_nodes, mut sub_edges, _) =
            build_tree(document, measure, config, *child, sub_kind, &mut scratch);
        let Some(bounds) = sub_nodes.values().map(|node| node.rect).reduce(Rect::union) else {
            continue;
        };
        let sub_root = sub_nodes[child].rect;
        if horizontal {
            // 节点中心压在横轴上，子树垂在轴下方
            translate_layout(
                &mut sub_nodes,
                &mut sub_edges,
                cursor - bounds.x,
                -sub_root.center_y(),
            );
        } else {
            // 节点中心压在竖轴上，子树挂在轴右侧
            translate_layout(
                &mut sub_nodes,
                &mut sub_edges,
                -sub_root.center_x(),
                cursor - bounds.y,
            );
        }
        let child_rect = sub_nodes[child].rect;
        let (start, end) = if horizontal {
            (
                [root_rect.right(), root_rect.center_y()],
                [child_rect.center_x(), root_rect.center_y()],
            )
        } else {
            (
                [root_rect.center_x(), root_rect.bottom()],
                [root_rect.center_x(), child_rect.center_y()],
            )
        };
        edges.push(LayoutEdge {
            from: root,
            to: *child,
            start,
            end,
            routing: EdgeRouting::Straight,
            points: None,
        });
        if horizontal {
            cursor += bounds.width + config.sibling_gap;
        } else {
            cursor += bounds.height + config.sibling_gap;
        }
        nodes.extend(sub_nodes);
        edges.extend(sub_edges);
    }
    (nodes, edges, None)
}

/// 连线避让的留白：绕行时离被挡节点边沿多远。
const DETOUR_GAP: f32 = 8.0;

/// 把穿过第三方节点的连线改成绕行折线。
///
/// 只在节点摆好之后做一次：贝塞尔采样若落进不相干节点的矩形里，就改成
/// 「出点 → 半程竖直挪到节点上方或下方 → 回到子节点」，选上下更近的一侧。
/// 鱼骨/时间轴的直线是有意为之，不参与避让。
///
/// 20k 节点 × 20k 边时逐点扫全部节点是 O(边×采样×节点)，实测 23 秒；
/// 这里先把节点按 128 单位的网格分桶，采样点只查自己所在那一桶。
pub(crate) fn avoid_node_crossings(
    nodes: &BTreeMap<TopicId, LayoutNode>,
    edges: &mut [LayoutEdge],
) {
    if edges.is_empty() || nodes.is_empty() {
        return;
    }
    let grid_start = std::time::Instant::now();
    let grid = NodeGrid::new(nodes);
    let grid_ms = grid_start.elapsed().as_secs_f64() * 1000.0;
    let scan_start = std::time::Instant::now();
    // 每条边的判定互不依赖：边数够多就按核数切片并行，结果与串行逐字节一致
    let workers = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .min(8);
    if edges.len() >= PARALLEL_EDGE_MIN && workers > 1 {
        let chunk = edges.len().div_ceil(workers);
        std::thread::scope(|scope| {
            for slice in edges.chunks_mut(chunk) {
                let grid = &grid;
                scope.spawn(move || {
                    for edge in slice {
                        route_edge(grid, edge);
                    }
                });
            }
        });
    } else {
        for edge in edges.iter_mut() {
            route_edge(&grid, edge);
        }
    }
    if std::env::var_os("OM_LAYOUT_TRACE").is_some() {
        eprintln!(
            "避让分段: 网格 {grid_ms:.1} ms / 扫边 {:.1} ms / 边 {} / 并行 {workers}",
            scan_start.elapsed().as_secs_f64() * 1000.0,
            edges.len()
        );
    }
}

/// 并行扫描起算的边数：小图串行更快，省掉线程调度。
const PARALLEL_EDGE_MIN: usize = 2_000;

/// 单条边的避让判定：命中阻挡节点就把曲线改成绕行折线。
fn route_edge(grid: &NodeGrid, edge: &mut LayoutEdge) {
    if edge.points.is_some() || matches!(edge.routing, EdgeRouting::Straight) {
        return;
    }
    let EdgeGeometry::Cubic {
        control_1,
        control_2,
        end,
    } = edge.geometry()
    else {
        return;
    };
    let mut blocker: Option<Rect> = None;
    for step in 1..16 {
        let t = step as f32 / 16.0;
        let point = cubic_at(edge.start, control_1, control_2, end, t);
        for (id, rect) in grid.near(point) {
            if *id == edge.from || *id == edge.to {
                continue;
            }
            if point[0] > rect.x - 2.0
                && point[0] < rect.right() + 2.0
                && point[1] > rect.y - 2.0
                && point[1] < rect.bottom() + 2.0
            {
                blocker = Some(*rect);
                break;
            }
        }
        if blocker.is_some() {
            break;
        }
    }
    let Some(rect) = blocker else {
        return;
    };
    let [sx, sy] = edge.start;
    let [ex, ey] = edge.end;
    let mid_x = (sx + ex) * 0.5;
    let top = rect.y - DETOUR_GAP;
    let bottom = rect.bottom() + DETOUR_GAP;
    // 上下两侧代价取小：绕行总位移越短越好
    let cost_top = (sy - top).abs() + (ey - top).abs();
    let cost_bottom = (sy - bottom).abs() + (ey - bottom).abs();
    let pass = if cost_top <= cost_bottom { top } else { bottom };
    edge.points = Some(vec![[mid_x, sy], [mid_x, pass], [ex, pass]]);
}

/// 节点矩形网格索引：格子 128 单位，节点按覆盖到的格子重复登记。
/// 高瘦的思维导图里一个格子通常只有几个节点，采样点查桶就够，不需要邻域扩展。
/// 节点索引：只按纵向分带（`GRID_BAND` 一条），横向顺序在边上再筛。
///
/// 早期是二维格：每个节点要往 (宽格 × 高格) 个格子里各写一份，2 万节点下有六万次
/// 哈希写入；而查询只会问"这个点落在哪些节点里"，纵向一带就够——同带的节点数在
/// 2 万节点、百万像素高的图上也才两三个，横向越界交给调用方的矩形判定。
struct NodeGrid {
    bands: HashMap<i32, Vec<(TopicId, Rect)>>,
}

/// 分带高度：节点高多在 26~60，一带容得下几十个节点的纵向范围，查询命中面仍很小。
const GRID_BAND: f32 = 128.0;

impl NodeGrid {
    fn new(nodes: &BTreeMap<TopicId, LayoutNode>) -> Self {
        let mut bands: HashMap<i32, Vec<(TopicId, Rect)>> = HashMap::new();
        for node in nodes.values() {
            let rect = node.rect;
            if !(rect.x.is_finite() && rect.y.is_finite() && rect.width > 0.0 && rect.height > 0.0)
            {
                continue;
            }
            // 与调用方的 ±2 容差对齐，免得点正好落在容差里却落在隔壁带
            let top = Self::band_of(rect.y - 2.0);
            let bottom = Self::band_of(rect.bottom() + 2.0);
            for band in top..=bottom {
                bands.entry(band).or_default().push((node.id, rect));
            }
        }
        Self { bands }
    }

    fn band_of(value: f32) -> i32 {
        (value / GRID_BAND).floor() as i32
    }

    fn near(&self, point: [f32; 2]) -> &[(TopicId, Rect)] {
        let key = Self::band_of(point[1]);
        self.bands.get(&key).map_or(&[], |bucket| bucket.as_slice())
    }
}

/// 三次贝塞尔上的一点。
fn cubic_at(
    start: [f32; 2],
    control_1: [f32; 2],
    control_2: [f32; 2],
    end: [f32; 2],
    t: f32,
) -> [f32; 2] {
    let u = 1.0 - t;
    let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    let points = [start, control_1, control_2, end];
    let mut out = [0.0, 0.0];
    for (weight, point) in weights.iter().zip(points) {
        out[0] += weight * point[0];
        out[1] += weight * point[1];
    }
    out
}
