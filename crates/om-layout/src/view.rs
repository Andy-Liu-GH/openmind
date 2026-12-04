//! 视图状态与小地图换算：缩放/平移只改这里，不污染布局结果。

use crate::{Rect, FIT_MARGIN, MAX_ZOOM, MIN_ZOOM};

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
