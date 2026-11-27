use om_core::{Document, ElementId, NodeShape, TopicId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub fn right(self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(self) -> f32 {
        self.y + self.height
    }

    pub fn center_x(self) -> f32 {
        self.x + self.width * 0.5
    }

    pub fn center_y(self) -> f32 {
        self.y + self.height * 0.5
    }

    pub fn union(self, other: Self) -> Self {
        let left = self.x.min(other.x);
        let top = self.y.min(other.y);
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        }
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }

    /// 由两个对角点构造矩形（框选）。
    pub fn from_points(start: [f32; 2], end: [f32; 2]) -> Self {
        Self {
            x: start[0].min(end[0]),
            y: start[1].min(end[1]),
            width: (end[0] - start[0]).abs(),
            height: (end[1] - start[1]).abs(),
        }
    }
}

pub trait TextMeasure {
    fn measure(&mut self, text: &str, max_width: f32) -> Size;
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutConfig {
    pub max_text_width: f32,
    pub horizontal_padding: f32,
    pub vertical_padding: f32,
    pub sibling_gap: f32,
    pub level_gap: f32,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            max_text_width: 240.0,
            horizontal_padding: 14.0,
            vertical_padding: 10.0,
            sibling_gap: 18.0,
            level_gap: 64.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutNode {
    pub id: TopicId,
    pub rect: Rect,
    pub subtree_bounds: Rect,
    /// 该节点子树实际使用的骨架（自身 layout 覆盖后的结果），落点与徽标据此定向。
    #[serde(default)]
    pub children_layout: LayoutKind,
    /// 节点外观形状，渲染与导出按它选轮廓（M04-05）。
    #[serde(default)]
    pub shape: NodeShape,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutEdge {
    pub from: TopicId,
    pub to: TopicId,
    pub start: [f32; 2],
    pub end: [f32; 2],
    /// 连线走法；缺省按水平贝塞尔，兼容旧快照。
    #[serde(default)]
    pub routing: EdgeRouting,
}

/// 连线走法：决定控制点外扩方向或折线拐点。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeRouting {
    /// 控制点水平外扩（左右生长的树）
    #[default]
    Horizontal,
    /// 控制点垂直外扩（上下生长的树）
    Vertical,
    /// 中途水平折返（逻辑图）
    ElbowHorizontal,
    /// 中途垂直折返（组织架构图）
    ElbowVertical,
    /// 直线（鱼骨图支干、时间轴）
    Straight,
}

/// 连线几何：贝塞尔控制点或折线拐点，屏幕渲染与 PDF 导出共用同一份路径计算。
#[derive(Clone, Debug, PartialEq)]
pub enum EdgeGeometry {
    Cubic {
        control_1: [f32; 2],
        control_2: [f32; 2],
        end: [f32; 2],
    },
    /// 从起点依次经过的点，最后一个是终点。
    Polyline(Vec<[f32; 2]>),
}

impl LayoutEdge {
    pub fn geometry(&self) -> EdgeGeometry {
        let [sx, sy] = self.start;
        let [ex, ey] = self.end;
        match self.routing {
            EdgeRouting::Horizontal => EdgeGeometry::Cubic {
                control_1: [(sx + ex) * 0.5, sy],
                control_2: [(sx + ex) * 0.5, ey],
                end: self.end,
            },
            EdgeRouting::Vertical => EdgeGeometry::Cubic {
                control_1: [sx, (sy + ey) * 0.5],
                control_2: [ex, (sy + ey) * 0.5],
                end: self.end,
            },
            EdgeRouting::ElbowHorizontal => {
                EdgeGeometry::Polyline(vec![[(sx + ex) * 0.5, sy], [(sx + ex) * 0.5, ey], self.end])
            }
            EdgeRouting::ElbowVertical => {
                EdgeGeometry::Polyline(vec![[sx, (sy + ey) * 0.5], [ex, (sy + ey) * 0.5], self.end])
            }
            EdgeRouting::Straight => EdgeGeometry::Polyline(vec![self.end]),
        }
    }
}

/// 主干线（鱼骨图/时间轴）：与具体父子关系无关的装饰线段。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spine {
    pub start: [f32; 2],
    pub end: [f32; 2],
}

/// 布局骨架类型已下沉到 om-core（节点可按分支覆盖，M03-16），这里重新导出保持调用方不变。
pub use om_core::LayoutKind;

/// 轴向配置；鱼骨图与时间轴有独立排布，返回 None。
fn orientation(kind: LayoutKind) -> Option<Orientation> {
    let (axis_y, sign, routing) = match kind {
        LayoutKind::Right => (false, 1.0, EdgeRouting::Horizontal),
        LayoutKind::Left => (false, -1.0, EdgeRouting::Horizontal),
        LayoutKind::Down => (true, 1.0, EdgeRouting::Vertical),
        LayoutKind::Up => (true, -1.0, EdgeRouting::Vertical),
        LayoutKind::LogicRight => (false, 1.0, EdgeRouting::ElbowHorizontal),
        LayoutKind::LogicLeft => (false, -1.0, EdgeRouting::ElbowHorizontal),
        LayoutKind::OrgDown => (true, 1.0, EdgeRouting::ElbowVertical),
        LayoutKind::OrgUp => (true, -1.0, EdgeRouting::ElbowVertical),
        LayoutKind::Fishbone | LayoutKind::TimelineHorizontal | LayoutKind::TimelineVertical => {
            return None
        }
    };
    Some(Orientation {
        axis_y,
        sign,
        routing,
    })
}

/// 自由主题子树沿用的骨架：鱼骨图/时间轴没有独立子树形态，退回向右树。
fn floating_kind(kind: LayoutKind) -> LayoutKind {
    match kind {
        LayoutKind::Fishbone | LayoutKind::TimelineHorizontal | LayoutKind::TimelineVertical => {
            LayoutKind::Right
        }
        other => other,
    }
}

/// 分支节点自己的布局覆盖：只有树形骨架能覆盖，鱼骨图/时间轴在分支上继续继承。
fn branch_kind(own: Option<LayoutKind>, inherited: LayoutKind) -> LayoutKind {
    match own {
        Some(kind) if orientation(kind).is_some() => kind,
        _ => inherited,
    }
}

/// 树形布局的轴向：主轴（子节点生长方向）与次级轴（兄弟排开方向）。
#[derive(Clone, Copy)]
struct Orientation {
    /// true = 主轴为 Y（向下/向上树），false = 主轴为 X
    axis_y: bool,
    /// +1 = 子节点朝右/下，-1 = 朝左/上
    sign: f32,
    routing: EdgeRouting,
}

impl Orientation {
    /// 不带轴向信息的骨架（鱼骨图/时间轴）按向右树处理落点与徽标。
    fn fallback() -> Self {
        Self {
            axis_y: false,
            sign: 1.0,
            routing: EdgeRouting::Horizontal,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub nodes: BTreeMap<TopicId, LayoutNode>,
    pub edges: Vec<LayoutEdge>,
    pub bounds: Rect,
    /// 生成这份布局用的骨架：拖拽落点判定与折叠徽标需要知道子节点朝哪边。
    #[serde(default)]
    pub kind: LayoutKind,
    /// 鱼骨图主干等装饰线段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spine: Option<Spine>,
    /// 外框（M11-02）：包裹节点及其子树的矩形。
    #[serde(default)]
    pub boundaries: Vec<LayoutBoundary>,
    /// 联系线（M11-01）：任意两节点之间的三次贝塞尔。
    #[serde(default)]
    pub relationships: Vec<LayoutRelationship>,
    /// 概要（M11-03）：概要节点与引向它的折线。
    #[serde(default)]
    pub summaries: Vec<LayoutSummary>,
}

/// 外框几何：直接取节点子树包围盒并留出边距。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutBoundary {
    pub id: ElementId,
    pub topic: TopicId,
    pub rect: Rect,
}

/// 联系线几何：控制点与标签锚点都由布局层算好，渲染与导出共用。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutRelationship {
    pub id: ElementId,
    pub from: TopicId,
    pub to: TopicId,
    pub start: [f32; 2],
    pub end: [f32; 2],
    pub control_1: [f32; 2],
    pub control_2: [f32; 2],
    /// 标签落点（曲线中点）。
    pub label_anchor: [f32; 2],
}

/// 概要几何：概要节点矩形 + 每个子节点到概要节点的引线。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutSummary {
    pub id: ElementId,
    pub parent: TopicId,
    pub children: Vec<TopicId>,
    pub rect: Rect,
    pub stems: Vec<[[f32; 2]; 2]>,
}

impl Layout {
    pub fn node(&self, id: TopicId) -> Option<&LayoutNode> {
        self.nodes.get(&id)
    }

    /// 世界坐标命中测试；节点重叠时返回面积最小的那个（视觉上更靠前）。
    pub fn hit_test(&self, point: [f32; 2]) -> Option<TopicId> {
        self.nodes
            .values()
            .filter(|node| {
                point[0] >= node.rect.x
                    && point[0] <= node.rect.right()
                    && point[1] >= node.rect.y
                    && point[1] <= node.rect.bottom()
            })
            .min_by(|left, right| {
                let left_area = left.rect.width * left.rect.height;
                let right_area = right.rect.width * right.rect.height;
                left_area
                    .partial_cmp(&right_area)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|node| node.id)
    }

    /// 节点子树的排布方向；鱼骨图/时间轴等没有轴向的骨架退回向右树。
    fn node_orientation(&self, id: TopicId) -> Orientation {
        self.nodes
            .get(&id)
            .and_then(|node| orientation(node.children_layout))
            .unwrap_or_else(Orientation::fallback)
    }

    /// 只保留给定节点（M10-03/04 筛选与聚焦）。
    ///
    /// 连线、外框、联系线、概要都跟着裁剪；只要有一个端点被隐藏就整条丢掉，
    /// 避免画布上留下悬空的线。包围盒按剩下的节点重算。
    pub fn retain_topics(&mut self, keep: &BTreeSet<TopicId>) {
        self.nodes.retain(|id, _| keep.contains(id));
        self.edges
            .retain(|edge| keep.contains(&edge.from) && keep.contains(&edge.to));
        self.boundaries
            .retain(|boundary| keep.contains(&boundary.topic));
        self.relationships
            .retain(|element| keep.contains(&element.from) && keep.contains(&element.to));
        // 概要涉及隐藏节点时不完整，整体不画，避免引线指向空白
        self.summaries.retain(|summary| {
            keep.contains(&summary.parent)
                && summary.children.iter().all(|child| keep.contains(child))
        });
        self.bounds = self
            .nodes
            .values()
            .map(|node| node.rect)
            .reduce(Rect::union)
            .unwrap_or_default();
    }

    /// 节点在屏幕上的矩形，供 IME 候选框定位。
    pub fn screen_rect(&self, id: TopicId, view: &ViewState, viewport: [f32; 2]) -> Option<Rect> {
        let node = self.nodes.get(&id)?;
        let top_left = view.world_to_screen([node.rect.x, node.rect.y], viewport);
        Some(Rect {
            x: top_left[0],
            y: top_left[1],
            width: node.rect.width * view.zoom,
            height: node.rect.height * view.zoom,
        })
    }
}

pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 8.0;
const FIT_MARGIN: f32 = 48.0;

/// 拖拽落点：把节点插到 `parent` 的第 `index` 个位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropTarget {
    pub parent: TopicId,
    pub index: usize,
}

impl Layout {
    /// 根据世界坐标判定拖拽落点。
    ///
    /// 规则（与 XMind 手感一致，方向随布局骨架变化）：
    /// - 落在节点靠近子节点一侧的 40% 或折叠节点上 → 成为该节点的最后一个子节点；
    /// - 落在另一侧 → 作为同级插入，以中线决定插到前面还是后面；
    /// - 落在空白处、落在自己或自己的后代上 → 不接受（返回 None）。
    pub fn resolve_drop(
        &self,
        document: &Document,
        dragged: TopicId,
        world: [f32; 2],
    ) -> Option<DropTarget> {
        let target = self.hit_test(world)?;
        if target == dragged || is_descendant(document, dragged, target) {
            return None;
        }
        let node = self.nodes.get(&target)?;
        let topic = document.topic(target)?;
        let orientation = self.node_orientation(target);
        let child_side = if orientation.axis_y {
            let threshold = if orientation.sign > 0.0 {
                node.rect.y + node.rect.height * 0.6
            } else {
                node.rect.y + node.rect.height * 0.4
            };
            if orientation.sign > 0.0 {
                world[1] >= threshold
            } else {
                world[1] <= threshold
            }
        } else {
            let threshold = if orientation.sign > 0.0 {
                node.rect.x + node.rect.width * 0.6
            } else {
                node.rect.x + node.rect.width * 0.4
            };
            if orientation.sign > 0.0 {
                world[0] >= threshold
            } else {
                world[0] <= threshold
            }
        };
        if child_side || topic.collapsed {
            return Some(DropTarget {
                parent: target,
                index: topic.children.len(),
            });
        }
        let parent = topic.parent?;
        let siblings = &document.topic(parent)?.children;
        let position = siblings.iter().position(|child| *child == target)?;
        // 同级插入按父节点排布兄弟的方向判断前后
        let sibling_orientation = self.node_orientation(parent);
        let insert_after = if sibling_orientation.axis_y {
            world[0] > node.rect.center_x()
        } else {
            world[1] > node.rect.center_y()
        };
        Some(DropTarget {
            parent,
            index: position + usize::from(insert_after),
        })
    }

    /// 视口矩形内的节点（框选）。
    pub fn topics_in(&self, region: Rect) -> Vec<TopicId> {
        self.nodes
            .values()
            .filter(|node| node.rect.intersects(region))
            .map(|node| node.id)
            .collect()
    }

    /// 折叠徽标矩形（世界坐标）：贴在节点朝子节点一侧的边缘，只有存在子节点的节点才有。
    pub fn collapse_badge(&self, document: &Document, id: TopicId) -> Option<Rect> {
        let node = self.nodes.get(&id)?;
        if document.topic(id)?.children.is_empty() {
            return None;
        }
        let orientation = self.node_orientation(id);
        let half = BADGE_SIZE * 0.5;
        let (x, y) = if orientation.axis_y {
            let y = if orientation.sign > 0.0 {
                node.rect.bottom() - half
            } else {
                node.rect.y - half
            };
            (node.rect.center_x() - half, y)
        } else {
            let x = if orientation.sign > 0.0 {
                node.rect.right() - half
            } else {
                node.rect.x - half
            };
            (x, node.rect.center_y() - half)
        };
        Some(Rect {
            x,
            y,
            width: BADGE_SIZE,
            height: BADGE_SIZE,
        })
    }

    /// 命中折叠徽标；`tolerance` 为世界坐标下的额外宽容度。
    pub fn collapse_badge_hit(
        &self,
        document: &Document,
        world: [f32; 2],
        tolerance: f32,
    ) -> Option<TopicId> {
        let inside = |badge: Rect| {
            world[0] >= badge.x - tolerance
                && world[0] <= badge.right() + tolerance
                && world[1] >= badge.y - tolerance
                && world[1] <= badge.bottom() + tolerance
        };
        self.nodes
            .keys()
            .filter_map(|id| self.collapse_badge(document, *id).map(|badge| (*id, badge)))
            .find(|(_, badge)| inside(*badge))
            .map(|(id, _)| id)
    }
}

/// 折叠徽标的直径与命中/绘制区域，单位是世界坐标。
pub const BADGE_SIZE: f32 = 14.0;

fn is_descendant(document: &Document, ancestor: TopicId, candidate: TopicId) -> bool {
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

/// 视图状态：缩放倍率 + 视口中心的世界坐标。
/// 平移只改 `center`，视图操作不会污染布局结果。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewState {
    pub zoom: f32,
    pub center: [f32; 2],
}

impl ViewState {
    pub fn new(zoom: f32, center: [f32; 2]) -> Self {
        Self {
            zoom: zoom.clamp(MIN_ZOOM, MAX_ZOOM),
            center,
        }
    }

    /// 让整张图带边距地放进视口，缩放不超过 100%。
    pub fn fit(bounds: Rect, viewport: [f32; 2]) -> Self {
        let available_width = (viewport[0] - FIT_MARGIN * 2.0).max(1.0);
        let available_height = (viewport[1] - FIT_MARGIN * 2.0).max(1.0);
        let zoom = (available_width / bounds.width.max(1.0))
            .min(available_height / bounds.height.max(1.0))
            .clamp(MIN_ZOOM, 1.0);
        Self::new(
            zoom,
            [
                bounds.x + bounds.width * 0.5,
                bounds.y + bounds.height * 0.5,
            ],
        )
    }

    pub fn world_to_screen(&self, world: [f32; 2], viewport: [f32; 2]) -> [f32; 2] {
        [
            (world[0] - self.center[0]) * self.zoom + viewport[0] * 0.5,
            (world[1] - self.center[1]) * self.zoom + viewport[1] * 0.5,
        ]
    }

    pub fn screen_to_world(&self, screen: [f32; 2], viewport: [f32; 2]) -> [f32; 2] {
        [
            (screen[0] - viewport[0] * 0.5) / self.zoom + self.center[0],
            (screen[1] - viewport[1] * 0.5) / self.zoom + self.center[1],
        ]
    }

    /// 以光标下的世界点为锚点缩放，锚点保持在同一屏幕位置。
    pub fn zoom_at(&mut self, factor: f32, anchor_world: [f32; 2]) {
        let old_zoom = self.zoom;
        let new_zoom = (old_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if (new_zoom - old_zoom).abs() < f32::EPSILON {
            return;
        }
        let ratio = old_zoom / new_zoom;
        self.center = [
            anchor_world[0] - (anchor_world[0] - self.center[0]) * ratio,
            anchor_world[1] - (anchor_world[1] - self.center[1]) * ratio,
        ];
        self.zoom = new_zoom;
    }

    /// 按屏幕像素位移平移，内容跟随指针移动。
    pub fn pan_by_screen(&mut self, delta: [f32; 2]) {
        self.center[0] -= delta[0] / self.zoom;
        self.center[1] -= delta[1] / self.zoom;
    }

    pub fn visible_world(&self, viewport: [f32; 2]) -> Rect {
        let top_left = self.screen_to_world([0.0, 0.0], viewport);
        Rect {
            x: top_left[0],
            y: top_left[1],
            width: viewport[0] / self.zoom,
            height: viewport[1] / self.zoom,
        }
    }
}

/// 小地图坐标映射：把世界包围盒等比压进给定矩形（上下或左右居中留白）。
///
/// 只做纯数学换算，不关心单位是逻辑点还是物理像素，便于脱离窗口单测。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Minimap {
    /// 世界包围盒
    world: Rect,
    /// 已扣除内边距的可用区域
    content: Rect,
    /// 世界坐标 → 可用区域的等比系数
    scale: f32,
    /// 世界包围盒左上角映射到可用区域的位置
    origin: [f32; 2],
}

impl Minimap {
    /// 包围盒或可用区域退化（空文档、窗口过小）时返回 None，调用方直接不画。
    pub fn new(world: Rect, area: Rect, padding: f32) -> Option<Self> {
        if world.width <= 0.0 || world.height <= 0.0 || area.width <= 0.0 || area.height <= 0.0 {
            return None;
        }
        let padding = padding.max(0.0);
        let content = Rect {
            x: area.x + padding,
            y: area.y + padding,
            width: (area.width - padding * 2.0).max(1.0),
            height: (area.height - padding * 2.0).max(1.0),
        };
        let scale = (content.width / world.width).min(content.height / world.height);
        let drawn = [world.width * scale, world.height * scale];
        let origin = [
            content.x + (content.width - drawn[0]) * 0.5,
            content.y + (content.height - drawn[1]) * 0.5,
        ];
        Some(Self {
            world,
            content,
            scale,
            origin,
        })
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn world_to_map(&self, world: [f32; 2]) -> [f32; 2] {
        [
            self.origin[0] + (world[0] - self.world.x) * self.scale,
            self.origin[1] + (world[1] - self.world.y) * self.scale,
        ]
    }

    /// 小地图上的点反推世界坐标；落在留白处时会外推到包围盒之外。
    pub fn map_to_world(&self, point: [f32; 2]) -> [f32; 2] {
        [
            (point[0] - self.origin[0]) / self.scale + self.world.x,
            (point[1] - self.origin[1]) / self.scale + self.world.y,
        ]
    }

    /// 世界矩形 → 小地图矩形，供当前视口指示框使用。
    pub fn world_rect_to_map(&self, rect: Rect) -> Rect {
        let top_left = self.world_to_map([rect.x, rect.y]);
        let bottom_right = self.world_to_map([rect.right(), rect.bottom()]);
        Rect {
            x: top_left[0],
            y: top_left[1],
            width: bottom_right[0] - top_left[0],
            height: bottom_right[1] - top_left[1],
        }
    }

    /// 可用区域，绘制时用于裁剪。
    pub fn content(&self) -> Rect {
        self.content
    }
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
    let (mut nodes, mut edges, spine) =
        build_tree(document, measure, config, document.root(), kind);
    for floating in document.floating_roots() {
        let Some(center) = floating.position else {
            continue;
        };
        let (mut sub_nodes, mut sub_edges, _) =
            build_tree(document, measure, config, floating.id, floating_kind(kind));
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
    // 外框/概要/联系线依赖最终坐标，必须放在 Arrange 之后单独一遍（方案 3.3）
    let (boundaries, relationships, summaries) = post_process(document, measure, config, &nodes);
    let bounds = boundaries
        .iter()
        .map(|boundary| boundary.rect)
        .chain(summaries.iter().map(|summary| summary.rect))
        .fold(bounds, Rect::union);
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
fn post_process(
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

fn expand_rect(rect: Rect, padding: f32) -> Rect {
    Rect {
        x: rect.x - padding,
        y: rect.y - padding,
        width: rect.width + padding * 2.0,
        height: rect.height + padding * 2.0,
    }
}

/// 从矩形中心朝 `toward` 方向射出，落在矩形边框上的点。
fn border_point(rect: Rect, toward: [f32; 2]) -> [f32; 2] {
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

fn cubic_point(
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

fn translate_layout(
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
fn measure_node(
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
            size.width = size
                .width
                .max(width + config.horizontal_padding * 2.0);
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
/// 图片与上方内容之间的间距。
pub const IMAGE_GAP: f32 = 6.0;
/// 节点内文字块的顶部留白（公式/图片按它往下排），渲染层复用同一常量。
pub const CONTENT_TOP_PADDING: f32 = 10.0;

fn measure_text_node(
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
fn build_tree(
    document: &Document,
    measure: &mut impl TextMeasure,
    config: LayoutConfig,
    root: TopicId,
    kind: LayoutKind,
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
                sizes: BTreeMap::new(),
                boxes: BTreeMap::new(),
                offsets: BTreeMap::new(),
                nodes: BTreeMap::new(),
                edges: Vec::new(),
            };
            engine.measure_box(root, kind);
            engine.place_box(root, [0.0, 0.0], kind);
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
struct TreeBuilder<'a, M> {
    document: &'a Document,
    measure: &'a mut M,
    config: LayoutConfig,
    sizes: BTreeMap<TopicId, Size>,
    /// 每棵子树的包围盒尺寸（含后代），父节点按它给子树分槽。
    boxes: BTreeMap<TopicId, Size>,
    /// 节点在子树包围盒内的左上角偏移，随自身骨架方向变化。
    offsets: BTreeMap<TopicId, [f32; 2]>,
    nodes: BTreeMap<TopicId, LayoutNode>,
    edges: Vec<LayoutEdge>,
}

impl<M: TextMeasure> TreeBuilder<'_, M> {
    /// 测量子树包围盒；`incoming` 是父级传给这个子树的骨架，节点可用自身 layout 覆盖。
    fn measure_box(&mut self, id: TopicId, incoming: LayoutKind) -> Size {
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
                .map(|child| self.measure_box(*child, outgoing))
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

/// 鱼骨图：根节点当鱼头，一级分支上下交替挂在主干上，支干子树向右生长。
fn build_fishbone(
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
    let mut nodes = BTreeMap::from([(
        root,
        LayoutNode {
            id: root,
            rect: root_rect,
            subtree_bounds: root_rect,
            children_layout: LayoutKind::Right,
            shape: topic.shape,
        },
    )]);
    let mut edges = Vec::new();
    if topic.collapsed || topic.children.is_empty() {
        return (nodes, edges, None);
    }

    let spine_y = 0.0;
    let mut cursor = root_rect.right() + config.level_gap;
    let mut spine_end = root_rect.right();
    for (index, child) in topic.children.iter().enumerate() {
        let (mut sub_nodes, mut sub_edges, _) =
            build_tree(document, measure, config, *child, LayoutKind::Right);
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
fn build_timeline(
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
    let mut nodes = BTreeMap::from([(
        root,
        LayoutNode {
            id: root,
            rect: root_rect,
            subtree_bounds: root_rect,
            children_layout: LayoutKind::Right,
            shape: topic.shape,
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
    for child in &topic.children {
        let (mut sub_nodes, mut sub_edges, _) =
            build_tree(document, measure, config, *child, sub_kind);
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

#[cfg(test)]
mod tests {
    use super::*;
    use om_core::DocumentEditor;

    struct FixedMeasure {
        calls: usize,
    }

    impl TextMeasure for FixedMeasure {
        fn measure(&mut self, text: &str, _max_width: f32) -> Size {
            self.calls += 1;
            Size {
                width: text.chars().count() as f32 * 10.0,
                height: 20.0,
            }
        }
    }

    #[test]
    fn right_tree_centers_parent_and_orders_siblings() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let first = editor.insert_topic(root, "甲").unwrap();
        let second = editor.insert_topic(root, "乙").unwrap();
        editor.insert_topic(first, "子").unwrap();
        let mut measure = FixedMeasure { calls: 0 };

        let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        assert_eq!(layout.nodes.len(), 4);
        assert_eq!(layout.edges.len(), 3);
        assert!(layout.node(first).unwrap().rect.y < layout.node(second).unwrap().rect.y);
        assert!(layout.node(root).unwrap().rect.center_y() > layout.node(first).unwrap().rect.y);
        assert_eq!(layout.node(root).unwrap().subtree_bounds, layout.bounds);
    }

    #[test]
    fn node_shape_grows_outer_box_and_is_recorded() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "分支").unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let base = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let base_rect = base.node(child).unwrap().rect;
        assert_eq!(base.node(child).unwrap().shape, NodeShape::Rect);

        editor.set_shape(child, NodeShape::Diamond).unwrap();
        let diamond = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let diamond_rect = diamond.node(child).unwrap().rect;
        assert_eq!(diamond.node(child).unwrap().shape, NodeShape::Diamond);
        assert!(diamond_rect.width > base_rect.width * 1.4);
        assert!(diamond_rect.height > base_rect.height * 1.4);

        // 下划线只加高，宽度不变
        editor.set_shape(child, NodeShape::Underline).unwrap();
        let underline = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let underline_rect = underline.node(child).unwrap().rect;
        assert!(underline_rect.height > base_rect.height);
        assert_eq!(underline_rect.width, base_rect.width);
    }

    #[test]
    fn markers_labels_notes_and_links_reserve_space() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "分支").unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let base = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let base_rect = base.node(child).unwrap().rect;

        editor
            .set_markers(child, vec!["priority-1".into(), "star".into()])
            .unwrap();
        editor.set_notes(child, "备注".into()).unwrap();
        editor
            .set_hyperlink(child, Some("https://example.com".into()))
            .unwrap();
        let decorated = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let decorated_rect = decorated.node(child).unwrap().rect;
        assert_eq!(
            decorated_rect.width,
            base_rect.width + 2.0 * MARKER_SLOT + NOTE_ICON_SLOT + LINK_ICON_SLOT
        );
        assert_eq!(decorated_rect.height, base_rect.height);

        // 标签多占一行高度，宽度按标签文本撑开
        editor.set_labels(child, vec!["重要".into()]).unwrap();
        let labeled = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let labeled_rect = labeled.node(child).unwrap().rect;
        assert_eq!(labeled_rect.height, decorated_rect.height + 20.0);
        assert!(labeled_rect.width >= decorated_rect.width);
    }

    #[test]
    fn retain_topics_drops_hidden_edges_and_recomputes_bounds() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let first = editor.insert_topic(root, "甲").unwrap();
        let second = editor.insert_topic(root, "乙").unwrap();
        editor.insert_topic(first, "甲子").unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let mut layout =
            layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());

        let keep = BTreeSet::from([root, first]);
        layout.retain_topics(&keep);
        assert_eq!(layout.nodes.len(), 2);
        assert!(layout.node(second).is_none());
        assert_eq!(layout.edges.len(), 1);
        assert_eq!(layout.edges[0].to, first);
        let expected = layout
            .node(root)
            .unwrap()
            .rect
            .union(layout.node(first).unwrap().rect);
        assert_eq!(layout.bounds, expected);
    }

    #[test]
    fn font_scale_grows_node_box() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "分支").unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let base = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let base_rect = base.node(child).unwrap().rect;
        editor
            .set_style(
                child,
                om_core::TopicStyle {
                    font_scale: Some(1.5),
                    ..om_core::TopicStyle::default()
                },
            )
            .unwrap();
        let scaled = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let scaled_rect = scaled.node(child).unwrap().rect;
        assert!(scaled_rect.width > base_rect.width);
        assert!(scaled_rect.height > base_rect.height);
    }

    #[test]
    fn collapsed_subtrees_are_not_measured_or_placed() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "分支").unwrap();
        let leaf = editor.insert_topic(child, "叶子").unwrap();
        editor.set_collapsed(child, true).unwrap();
        let mut measure = FixedMeasure { calls: 0 };

        let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        assert_eq!(measure.calls, 2);
        assert!(layout.node(leaf).is_none());
        assert_eq!(layout.edges.len(), 1);
        assert_eq!(layout.edges[0].to, child);
        assert_eq!(
            layout.node(child).unwrap().subtree_bounds,
            layout.node(child).unwrap().rect
        );
    }

    #[test]
    fn layout_is_deterministic() {
        let mut editor = DocumentEditor::new("确定性");
        let root = editor.document().root();
        for title in ["甲", "乙", "丙"] {
            let branch = editor.insert_topic(root, title).unwrap();
            editor.insert_topic(branch, "叶子").unwrap();
        }
        let mut first_measure = FixedMeasure { calls: 0 };
        let mut second_measure = FixedMeasure { calls: 0 };
        let first = layout_right_tree(
            editor.document(),
            &mut first_measure,
            LayoutConfig::default(),
        );
        let second = layout_right_tree(
            editor.document(),
            &mut second_measure,
            LayoutConfig::default(),
        );
        assert_eq!(first, second);
    }

    #[test]
    fn hit_test_finds_node_under_pointer_and_rejects_empty_space() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "子").unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());

        let rect = layout.node(child).unwrap().rect;
        let inside = [rect.x + rect.width * 0.5, rect.y + rect.height * 0.5];
        assert_eq!(layout.hit_test(inside), Some(child));
        assert_eq!(layout.hit_test([rect.right() + 10_000.0, rect.y]), None);
    }

    #[test]
    fn screen_and_world_transforms_are_inverse() {
        let view = ViewState::new(2.0, [100.0, 50.0]);
        let viewport = [800.0, 600.0];
        let screen = view.world_to_screen([100.0, 50.0], viewport);
        assert_eq!(screen, [400.0, 300.0]);
        let back = view.screen_to_world([612.0, 44.0], viewport);
        let again = view.world_to_screen(back, viewport);
        assert!((again[0] - 612.0).abs() < 0.001);
        assert!((again[1] - 44.0).abs() < 0.001);
    }

    #[test]
    fn minimap_fits_bounds_into_area_with_letterbox() {
        let map = Minimap::new(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 200.0,
                height: 100.0,
            },
            Rect {
                x: 10.0,
                y: 20.0,
                width: 100.0,
                height: 100.0,
            },
            0.0,
        )
        .expect("非退化包围盒");
        assert!((map.scale() - 0.5).abs() < 1e-6);
        // 图形高 50，在 100 高的区域里上下各留 25
        assert_eq!(map.world_to_map([0.0, 0.0]), [10.0, 45.0]);
        assert_eq!(map.world_to_map([200.0, 100.0]), [110.0, 95.0]);
        let center = map.world_to_map([100.0, 50.0]);
        assert!((center[0] - 60.0).abs() < 1e-4);
        assert!((center[1] - 70.0).abs() < 1e-4);
    }

    #[test]
    fn minimap_map_point_round_trips_and_guards_empty_input() {
        let map = Minimap::new(
            Rect {
                x: -120.0,
                y: 40.0,
                width: 640.0,
                height: 360.0,
            },
            Rect {
                x: 0.0,
                y: 0.0,
                width: 180.0,
                height: 130.0,
            },
            8.0,
        )
        .expect("非退化包围盒");
        let world = [37.5, -12.25];
        let back = map.map_to_world(map.world_to_map(world));
        assert!((back[0] - world[0]).abs() < 1e-3);
        assert!((back[1] - world[1]).abs() < 1e-3);

        let viewport = Rect {
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 180.0,
        };
        let mapped = map.world_rect_to_map(viewport);
        assert!(mapped.width > 0.0 && mapped.height > 0.0);
        assert!((mapped.x - map.world_to_map([0.0, 0.0])[0]).abs() < 1e-4);

        // 空文档包围盒 / 未布局的窗口都不该画小地图
        assert!(Minimap::new(Rect::default(), viewport, 0.0).is_none());
        assert!(Minimap::new(viewport, Rect::default(), 0.0).is_none());
    }

    fn three_siblings() -> (Document, Layout, TopicId, TopicId, TopicId) {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let a = editor.insert_topic(root, "甲").unwrap();
        let b = editor.insert_topic(root, "乙").unwrap();
        let c = editor.insert_topic(root, "丙").unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        (editor.document().clone(), layout, a, b, c)
    }

    #[test]
    fn drop_on_right_half_appends_as_child() {
        let (document, layout, a, b, _c) = three_siblings();
        let rect = layout.node(b).unwrap().rect;
        let point = [rect.x + rect.width * 0.8, rect.center_y()];
        assert_eq!(
            layout.resolve_drop(&document, a, point),
            Some(DropTarget {
                parent: b,
                index: 0
            })
        );
    }

    #[test]
    fn drop_on_left_half_inserts_before_or_after_by_midline() {
        let (document, layout, a, b, _c) = three_siblings();
        let rect = layout.node(b).unwrap().rect;
        let above = [rect.x + rect.width * 0.2, rect.y + 1.0];
        let below = [rect.x + rect.width * 0.2, rect.bottom() - 1.0];
        assert_eq!(
            layout.resolve_drop(&document, a, above),
            Some(DropTarget {
                parent: document.root(),
                index: 1
            })
        );
        assert_eq!(
            layout.resolve_drop(&document, a, below),
            Some(DropTarget {
                parent: document.root(),
                index: 2
            })
        );
    }

    #[test]
    fn drop_on_self_descendant_or_empty_space_is_rejected() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let parent = editor.insert_topic(root, "父").unwrap();
        let leaf = editor.insert_topic(parent, "子").unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let document = editor.document().clone();

        let own = layout.node(parent).unwrap().rect;
        assert_eq!(
            layout.resolve_drop(&document, parent, [own.x + 2.0, own.center_y()]),
            None
        );
        let child = layout.node(leaf).unwrap().rect;
        assert_eq!(
            layout.resolve_drop(&document, parent, [child.x + 2.0, child.center_y()]),
            None,
            "不能把父节点拖进自己的子树"
        );
        assert_eq!(
            layout.resolve_drop(&document, leaf, [90_000.0, 90_000.0]),
            None
        );
    }

    #[test]
    fn floating_topics_are_placed_at_stored_center_with_their_subtree() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let branch = editor.insert_topic(root, "分支").unwrap();
        let floating = editor.insert_floating("浮动", [600.0, 300.0]).unwrap();
        let leaf = editor.insert_topic(floating, "浮动子").unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());

        assert_eq!(layout.nodes.len(), 4);
        let rect = layout.node(floating).unwrap().rect;
        assert!((rect.x + rect.width * 0.5 - 600.0).abs() < 0.01);
        assert!((rect.y + rect.height * 0.5 - 300.0).abs() < 0.01);
        // 浮动子树自己连线，树上的连线不受影响
        assert!(layout
            .edges
            .iter()
            .any(|edge| edge.from == floating && edge.to == leaf));
        assert!(layout
            .edges
            .iter()
            .any(|edge| edge.from == root && edge.to == branch));
        assert!(layout.bounds.right() >= rect.right());
        assert!(layout.bounds.y <= rect.y);
    }

    #[test]
    fn topics_in_returns_intersecting_nodes_only() {
        let (document, layout, a, b, _c) = three_siblings();
        let a_rect = layout.node(a).unwrap().rect;
        let b_rect = layout.node(b).unwrap().rect;
        let region = Rect {
            x: a_rect.x - 1.0,
            y: a_rect.y - 1.0,
            width: a_rect.width + 2.0,
            height: b_rect.bottom() - a_rect.y + 2.0,
        };
        let mut ids = layout.topics_in(region);
        ids.sort();
        assert_eq!(ids, vec![a, b]);
        assert_eq!(document.topic_count(), 4);
    }

    #[test]
    fn from_points_normalizes_drag_direction() {
        let rect = Rect::from_points([30.0, 50.0], [10.0, 20.0]);
        assert_eq!(
            rect,
            Rect {
                x: 10.0,
                y: 20.0,
                width: 20.0,
                height: 30.0,
            }
        );
    }

    #[test]
    fn collapse_badge_only_exists_for_nodes_with_children() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let branch = editor.insert_topic(root, "分支").unwrap();
        let leaf = editor.insert_topic(branch, "叶子").unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let document = editor.document().clone();

        assert!(layout.collapse_badge(&document, root).is_some());
        assert!(layout.collapse_badge(&document, leaf).is_none());

        let badge = layout
            .collapse_badge(&document, branch)
            .expect("分支有子节点");
        let node = layout.node(branch).unwrap().rect;
        assert!((badge.center_y() - node.center_y()).abs() < 0.01);
        assert_eq!(
            layout.collapse_badge_hit(&document, [badge.x + 1.0, badge.y + 1.0], 0.0),
            Some(branch)
        );
        assert_eq!(
            layout.collapse_badge_hit(&document, [badge.x - 40.0, badge.y], 0.0),
            None
        );
    }

    fn branch_document() -> Document {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let first = editor.insert_topic(root, "甲").unwrap();
        let second = editor.insert_topic(root, "乙").unwrap();
        editor.insert_topic(first, "甲子").unwrap();
        editor.insert_topic(second, "乙子").unwrap();
        editor.document().clone()
    }

    #[test]
    fn left_tree_mirrors_children_to_the_left() {
        let document = branch_document();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::Left,
        );
        let root = layout.node(document.root()).expect("根节点已排布").rect;
        assert!((layout.bounds.x).abs() < 0.01, "向左树也要平移到原点");
        let children = document.topic(document.root()).unwrap().children.clone();
        for child in children {
            let rect = layout.node(child).unwrap().rect;
            assert!(rect.right() < root.x, "子节点应位于父节点左侧");
        }
        assert!(layout.edges.iter().all(|edge| edge.start[0] >= edge.end[0]));
    }

    #[test]
    fn down_tree_stacks_children_under_a_centered_root() {
        let document = branch_document();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::Down,
        );
        let root = layout.node(document.root()).unwrap().rect;
        let children = document.topic(document.root()).unwrap().children.clone();
        let mut left = f32::MAX;
        let mut right = f32::MIN;
        for child in &children {
            let rect = layout.node(*child).unwrap().rect;
            assert!(rect.y > root.bottom(), "子节点应位于父节点下方");
            left = left.min(rect.x);
            right = right.max(rect.right());
        }
        // 父节点在子节点块中水平居中
        assert!((root.center_x() - (left + right) * 0.5).abs() < 0.01);
        assert!(layout.edges.iter().all(|edge| edge.start[1] < edge.end[1]));
    }

    #[test]
    fn up_tree_grows_upwards_and_keeps_badges_on_top() {
        let document = branch_document();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::Up,
        );
        let root = layout.node(document.root()).unwrap().rect;
        let child = document.topic(document.root()).unwrap().children[0];
        assert!(layout.node(child).unwrap().rect.bottom() < root.y);
        let badge = layout
            .collapse_badge(&document, document.root())
            .expect("根节点有子节点");
        assert!((badge.center_x() - root.center_x()).abs() < 0.01);
        assert!(
            (badge.center_y() - root.y).abs() < 0.01,
            "向上树的徽标应贴在上边缘"
        );
    }

    #[test]
    fn logic_and_org_charts_use_elbow_routing() {
        let document = branch_document();
        let mut measure = FixedMeasure { calls: 0 };
        let logic = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::LogicRight,
        );
        assert!(logic
            .edges
            .iter()
            .all(|edge| edge.routing == EdgeRouting::ElbowHorizontal));
        match logic.edges[0].geometry() {
            EdgeGeometry::Polyline(points) => assert_eq!(points.len(), 3),
            other => panic!("逻辑图应为折线，实际 {other:?}"),
        }

        let mut measure = FixedMeasure { calls: 0 };
        let org = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::OrgDown,
        );
        assert!(org
            .edges
            .iter()
            .all(|edge| edge.routing == EdgeRouting::ElbowVertical));
    }

    #[test]
    fn fishbone_alternates_branches_and_exposes_spine() {
        let mut editor = DocumentEditor::new("鱼头");
        let root = editor.document().root();
        let above = editor.insert_topic(root, "上支").unwrap();
        let below = editor.insert_topic(root, "下支").unwrap();
        editor.insert_topic(above, "上支子").unwrap();
        let document = editor.document().clone();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::Fishbone,
        );
        let root_rect = layout.node(root).unwrap().rect;
        let above_rect = layout.node(above).unwrap().rect;
        let below_rect = layout.node(below).unwrap().rect;
        assert!(above_rect.center_y() < root_rect.center_y());
        assert!(below_rect.center_y() > root_rect.center_y());
        assert!(above_rect.x > root_rect.right());
        let spine = layout.spine.expect("鱼骨图应有主干");
        assert!((spine.start[1] - root_rect.center_y()).abs() < 0.01);
        assert!(spine.end[0] > root_rect.right());
        assert!(layout
            .edges
            .iter()
            .filter(|edge| edge.from == root)
            .all(|edge| edge.routing == EdgeRouting::Straight));
    }

    #[test]
    fn timeline_places_items_along_the_axis() {
        let mut editor = DocumentEditor::new("项目");
        let root = editor.document().root();
        let first = editor.insert_topic(root, "阶段一").unwrap();
        let second = editor.insert_topic(root, "阶段二").unwrap();
        editor.insert_topic(first, "阶段一子").unwrap();
        editor.insert_topic(second, "阶段二子").unwrap();
        let document = editor.document().clone();

        let mut measure = FixedMeasure { calls: 0 };
        let horizontal = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::TimelineHorizontal,
        );
        let axis_y = horizontal.node(root).unwrap().rect.center_y();
        let first_rect = horizontal.node(first).unwrap().rect;
        let second_rect = horizontal.node(second).unwrap().rect;
        assert!((first_rect.center_y() - axis_y).abs() < 0.01);
        assert!((second_rect.center_y() - axis_y).abs() < 0.01);
        assert!(second_rect.x > first_rect.x);
        assert!(horizontal
            .edges
            .iter()
            .filter(|edge| edge.from == root)
            .all(|edge| edge.routing == EdgeRouting::Straight));

        let mut measure = FixedMeasure { calls: 0 };
        let vertical = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::TimelineVertical,
        );
        let axis_x = vertical.node(root).unwrap().rect.center_x();
        let first_rect = vertical.node(first).unwrap().rect;
        let second_rect = vertical.node(second).unwrap().rect;
        assert!((first_rect.center_x() - axis_x).abs() < 0.01);
        assert!(second_rect.y > first_rect.y);
    }

    #[test]
    fn every_layout_kind_is_deterministic() {
        let document = branch_document();
        for kind in LayoutKind::ALL {
            let mut first_measure = FixedMeasure { calls: 0 };
            let first = layout(&document, &mut first_measure, LayoutConfig::default(), kind);
            let mut second_measure = FixedMeasure { calls: 0 };
            let second = layout(
                &document,
                &mut second_measure,
                LayoutConfig::default(),
                kind,
            );
            assert_eq!(first, second, "{} 应可重复", kind.label());
            assert_eq!(first.kind, kind);
            assert!(first.bounds.width > 0.0 && first.bounds.height > 0.0);
        }
    }

    #[test]
    fn drop_target_follows_layout_direction() {
        let document = branch_document();
        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::Down,
        );
        let children = document.topic(document.root()).unwrap().children.clone();
        let target = children[1];
        let dragged = children[0];
        let rect = layout.node(target).unwrap().rect;
        let into_child = [rect.center_x(), rect.bottom() - 1.0];
        assert_eq!(
            layout.resolve_drop(&document, dragged, into_child),
            Some(DropTarget {
                parent: target,
                index: 1
            })
        );
        let before = [rect.x + 1.0, rect.y + 1.0];
        assert_eq!(
            layout.resolve_drop(&document, dragged, before),
            Some(DropTarget {
                parent: document.root(),
                index: 1
            })
        );
    }

    #[test]
    fn branch_layout_override_changes_only_that_subtree() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let down_branch = editor.insert_topic(root, "向下分支").unwrap();
        let right_branch = editor.insert_topic(root, "向右分支").unwrap();
        let down_leaf = editor.insert_topic(down_branch, "向下子").unwrap();
        let right_leaf = editor.insert_topic(right_branch, "向右子").unwrap();
        editor
            .set_layout(down_branch, Some(LayoutKind::Down))
            .unwrap();
        let document = editor.document().clone();

        let mut measure = FixedMeasure { calls: 0 };
        let mixed = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::Right,
        );

        let down = mixed.node(down_branch).unwrap().rect;
        let down_child = mixed.node(down_leaf).unwrap().rect;
        assert!(
            down_child.y > down.bottom(),
            "覆盖为向下树的分支子节点在下方"
        );
        assert!((down_child.center_x() - down.center_x()).abs() < 0.01);

        let right = mixed.node(right_branch).unwrap().rect;
        let right_child = mixed.node(right_leaf).unwrap().rect;
        assert!(right_child.x > right.right(), "未覆盖的分支继续继承向右树");
        assert!((right_child.center_y() - right.center_y()).abs() < 0.01);

        assert_eq!(
            mixed.node(down_branch).unwrap().children_layout,
            LayoutKind::Down
        );
        assert_eq!(
            mixed.node(right_branch).unwrap().children_layout,
            LayoutKind::Right
        );
        assert_eq!(
            mixed.node(document.root()).unwrap().children_layout,
            LayoutKind::Right
        );

        // 同一父节点下的两棵子树不能互相压住
        assert!(!down.intersects(right_child));
        assert!(!right.intersects(down_child));

        // 徽标跟着分支自己的方向走
        let badge = mixed
            .collapse_badge(&document, down_branch)
            .expect("向下分支有子节点");
        assert!((badge.center_y() - down.bottom()).abs() < 0.01);

        // 混合结构同样可重复
        let mut measure = FixedMeasure { calls: 0 };
        let again = layout(
            &document,
            &mut measure,
            LayoutConfig::default(),
            LayoutKind::Right,
        );
        assert_eq!(mixed, again);
    }

    #[test]
    fn post_process_builds_boundary_relationship_and_summary_geometry() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let first = editor.insert_topic(root, "甲").unwrap();
        let second = editor.insert_topic(root, "乙").unwrap();
        editor.insert_topic(first, "甲子").unwrap();
        editor.add_relationship(first, second, "关联").unwrap();
        editor.add_boundary(first, "分组").unwrap();
        editor
            .add_summary(root, vec![first, second], "概要")
            .unwrap();

        let mut measure = FixedMeasure { calls: 0 };
        let layout = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());

        assert_eq!(layout.boundaries.len(), 1);
        let boundary = &layout.boundaries[0];
        let node = layout.node(first).unwrap();
        assert!(boundary.rect.x < node.rect.x);
        assert!(boundary.rect.right() > node.subtree_bounds.right());
        assert!(boundary.rect.bottom() > node.subtree_bounds.bottom());

        assert_eq!(layout.relationships.len(), 1);
        let relationship = &layout.relationships[0];
        assert!(relationship.start[0] >= node.rect.x);
        assert!(relationship.end[0] <= layout.node(second).unwrap().rect.right());
        let low = relationship.start[0].min(relationship.end[0]);
        let high = relationship.start[0].max(relationship.end[0]);
        assert!(relationship.label_anchor[0] >= low);
        assert!(relationship.label_anchor[0] <= high);

        assert_eq!(layout.summaries.len(), 1);
        let summary = &layout.summaries[0];
        assert_eq!(summary.children, vec![first, second]);
        assert!(summary.rect.x > layout.node(first).unwrap().rect.right());
        assert_eq!(summary.stems.len(), 2);
        assert!(summary.rect.right() <= layout.bounds.right());

        // 节点移动后外框与联系线需跟着重算
        editor.move_topic(second, first, 0).unwrap();
        let mut measure = FixedMeasure { calls: 0 };
        let relaid = layout_right_tree(editor.document(), &mut measure, LayoutConfig::default());
        let new_boundary = &relaid.boundaries[0];
        assert!(new_boundary.rect.bottom() >= relaid.node(second).unwrap().rect.bottom());
    }
}
