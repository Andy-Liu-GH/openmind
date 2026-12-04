use om_core::{Document, ElementId, NodeShape, TopicId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

mod types;
mod view;

pub use solver::*;
pub use types::*;
pub use view::*;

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

mod solver;

#[cfg(test)]
mod tests;
