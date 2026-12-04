//! 布局的基础数值与线型：尺寸、矩形、文本测量接口、配置、节点/边、边路由与几何、骨架线。

use om_core::{LayoutKind, NodeShape, TopicId};
use serde::{Deserialize, Serialize};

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
    /// 清单每行的点击区（绝对坐标），画布上直接点一行就切换完成状态。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checklist_rows: Vec<Rect>,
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
    /// 避让后的折线拐点（不含终点）；有值时优先于 `routing`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<[f32; 2]>>,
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
        if let Some(points) = &self.points {
            let mut path = points.clone();
            path.push(self.end);
            return EdgeGeometry::Polyline(path);
        }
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
