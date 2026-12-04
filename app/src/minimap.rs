//! 右下角小地图：整图缩略与当前视口指示框；点击或拖拽把视口中心移到对应世界位置。
//!
//! 缩略图不是每帧重画几千个 `egui` 形状，而是先栅格化成一张位图纹理：
//! 文档内容号、选中项、配色或像素尺寸变了才重建，平时只贴一张图。
//! 20k 节点时整棵树的三角化开销就没了。

use om_core::TopicId;
use om_layout::{Layout, Minimap, Rect, ViewState};

/// 小地图的尺寸、距窗口右下角的间距与内部留白（逻辑点）。
pub(crate) const MINIMAP_SIZE: [f32; 2] = [196.0, 148.0];
pub(crate) const MINIMAP_MARGIN: f32 = 12.0;
pub(crate) const MINIMAP_PADDING: f32 = 10.0;

/// 缩略图缓存的键：任一字段变化都要重建。
#[derive(Clone, Copy, PartialEq)]
struct CacheKey {
    revision: u64,
    bounds: [u32; 4],
    pixels: [u32; 2],
    dark: bool,
    selected: Option<TopicId>,
}

/// 缩略图位图缓存：持有纹理句柄，键不变就原样复用。
#[derive(Default)]
pub(crate) struct MinimapCache {
    key: Option<CacheKey>,
    texture: Option<egui::TextureHandle>,
    /// 重建次数，供测试确认「同一状态只栅格化一次」
    pub(crate) builds: u32,
}

impl MinimapCache {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

/// 小地图绘制的产物。
pub(crate) struct MinimapOutput {
    /// 小地图占用的物理像素矩形（左、上、右、下）；用于屏蔽画布手势
    pub(crate) rect: Option<[f32; 4]>,
    /// 点击/拖拽换算出的新视口中心（世界坐标）
    pub(crate) center: Option<[f32; 2]>,
}

/// 小地图左上角：贴在传入区域（画布可视区，已扣掉菜单栏与两侧停靠面板）的右下角。
/// 区域比缩略图还小时按左上角兜底，避免跑到屏幕外。
pub(crate) fn minimap_origin(screen: egui::Rect) -> egui::Pos2 {
    let x = (screen.right() - MINIMAP_SIZE[0] - MINIMAP_MARGIN).max(screen.left() + MINIMAP_MARGIN);
    let y = (screen.bottom() - MINIMAP_SIZE[1] - MINIMAP_MARGIN).max(screen.top() + MINIMAP_MARGIN);
    egui::pos2(x, y)
}

/// 缩略图位图：`width × height` RGBA，背景全透明（圆角底与描边由 `egui` 侧画）。
struct Thumbnail {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Thumbnail {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
        }
    }

    fn fill_row(&mut self, y: i32, from: i32, to: i32, color: egui::Color32) {
        if y < 0 || y >= self.height as i32 {
            return;
        }
        let start = (from.clamp(0, self.width as i32) as u32).min(self.width);
        let end = (to.clamp(0, self.width as i32) as u32).min(self.width);
        if start >= end {
            return;
        }
        for x in start..end {
            let offset = ((y as u32 * self.width + x) * 4) as usize;
            self.pixels[offset..offset + 4].copy_from_slice(&[
                color.r(),
                color.g(),
                color.b(),
                color.a(),
            ]);
        }
    }

    fn into_image(self) -> egui::ColorImage {
        egui::ColorImage::from_rgba_unmultiplied(
            [self.width as usize, self.height as usize],
            &self.pixels,
        )
    }
}

/// 把布局里的连线与节点栅格化成位图。缩略图上一根 1 px 的线足够表达走向。
fn raster(
    layout: &Layout,
    map: &Minimap,
    area: Rect,
    pixels: [u32; 2],
    selected: Option<TopicId>,
) -> Thumbnail {
    let mut thumbnail = Thumbnail::new(pixels[0].max(1), pixels[1].max(1));
    let scale = [
        thumbnail.width as f32 / MINIMAP_SIZE[0],
        thumbnail.height as f32 / MINIMAP_SIZE[1],
    ];

    let to_pixel = |point: [f32; 2]| -> [i32; 2] {
        [
            ((point[0] - area.x) * scale[0]) as i32,
            ((point[1] - area.y) * scale[1]) as i32,
        ]
    };

    // Bresenham：逐点写 1 px，避免几千段线段的三角化
    fn line(thumbnail: &mut Thumbnail, from: [i32; 2], to: [i32; 2], color: egui::Color32) {
        let (dx, dy) = ((to[0] - from[0]).abs(), -(to[1] - from[1]).abs());
        let (sx, sy) = (
            if from[0] < to[0] { 1 } else { -1 },
            if from[1] < to[1] { 1 } else { -1 },
        );
        let (mut x, mut y, mut error) = (from[0], from[1], dx + dy);
        loop {
            thumbnail.fill_row(y, x, x + 1, color);
            if x == to[0] && y == to[1] {
                break;
            }
            let doubled = 2 * error;
            if doubled >= dy {
                error += dy;
                x += sx;
            }
            if doubled <= dx {
                error += dx;
                y += sy;
            }
        }
    }

    let line_color = crate::ui_theme::map_line();
    for edge in &layout.edges {
        line(
            &mut thumbnail,
            to_pixel(edge.start),
            to_pixel(edge.end),
            line_color,
        );
    }
    if let Some(spine) = layout.spine {
        line(
            &mut thumbnail,
            to_pixel(spine.start),
            to_pixel(spine.end),
            line_color,
        );
    }

    let node_color = crate::ui_theme::map_node();
    let selected_color = crate::ui_theme::accent();
    for node in layout.nodes.values() {
        let mapped = map.world_rect_to_map(node.rect);
        let left = (((mapped.x - area.x) * scale[0]) as i32).max(0);
        let top = (((mapped.y - area.y) * scale[1]) as i32).max(0);
        let right =
            ((((mapped.x + mapped.width) - area.x) * scale[0]).round() as i32).max(left + 1);
        let bottom =
            ((((mapped.y + mapped.height) - area.y) * scale[1]).round() as i32).max(top + 1);
        let color = if selected == Some(node.id) {
            selected_color
        } else {
            node_color
        };
        for y in top..bottom {
            thumbnail.fill_row(y, left, right, color);
        }
    }

    thumbnail
}

/// 把视口框收进小地图底板：视口比整图还大时贴住内边缘，跑出画布时也拉回来。
fn viewport_frame(visible: egui::Rect, bounds: egui::Rect) -> egui::Rect {
    let min_x = visible.left().clamp(bounds.left(), bounds.right());
    let max_x = visible.right().clamp(bounds.left(), bounds.right());
    let min_y = visible.top().clamp(bounds.top(), bounds.bottom());
    let max_y = visible.bottom().clamp(bounds.top(), bounds.bottom());
    egui::Rect::from_min_max(
        egui::pos2(min_x.min(max_x), min_y.min(max_y)),
        egui::pos2(min_x.max(max_x), min_y.max(max_y)),
    )
}

/// 右下角小地图：整图缩略、视口指示框；点击或拖拽把视口中心移到对应世界位置。
#[allow(clippy::too_many_arguments)]
pub(crate) fn show_minimap(
    ctx: &egui::Context,
    cache: &mut MinimapCache,
    layout: &Layout,
    revision: u64,
    view: ViewState,
    viewport: [f32; 2],
    chrome: [f32; 2],
    screen: egui::Rect,
    right_inset: f32,
    selected: Option<TopicId>,
) -> MinimapOutput {
    let position = minimap_origin(screen);
    let mut output = MinimapOutput {
        rect: None,
        center: None,
    };
    egui::Area::new(egui::Id::unique("minimap"))
        .fixed_pos(position)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(MINIMAP_SIZE[0], MINIMAP_SIZE[1]),
                egui::Sense::click_and_drag(),
            );
            let points = ui.ctx().pixels_per_point();
            output.rect = Some([
                rect.left() * points,
                rect.top() * points,
                rect.right() * points,
                rect.bottom() * points,
            ]);
            let painter = ui.painter().with_clip_rect(rect);
            // 底板先画圆角与描边：透明底的缩略图贴上去后四角仍是圆的
            painter.rect_filled(rect, 6.0, crate::ui_theme::surface());
            painter.rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.0, crate::ui_theme::border_strong()),
                egui::StrokeKind::Inside,
            );
            let area = Rect {
                x: rect.left(),
                y: rect.top(),
                width: rect.width(),
                height: rect.height(),
            };
            // 空文档或窗口过小时布局退化，只保留底板
            let Some(map) = Minimap::new(layout.bounds, area, MINIMAP_PADDING) else {
                return;
            };

            let pixels = [
                (MINIMAP_SIZE[0] * points).round().max(1.0) as u32,
                (MINIMAP_SIZE[1] * points).round().max(1.0) as u32,
            ];
            let key = CacheKey {
                revision,
                bounds: [
                    layout.bounds.x.to_bits(),
                    layout.bounds.y.to_bits(),
                    layout.bounds.width.to_bits(),
                    layout.bounds.height.to_bits(),
                ],
                pixels,
                dark: crate::ui_theme::dark(),
                selected,
            };
            if cache.key != Some(key) || cache.texture.is_none() {
                let image = raster(layout, &map, area, pixels, selected).into_image();
                match cache.texture.as_mut() {
                    Some(texture) => texture.set(image, egui::TextureOptions::NEAREST),
                    None => {
                        cache.texture = Some(ui.ctx().load_texture(
                            "minimap",
                            image,
                            egui::TextureOptions::NEAREST,
                        ));
                    }
                }
                cache.key = Some(key);
                cache.builds += 1;
            }
            if let Some(texture) = cache.texture.as_ref() {
                painter.image(
                    texture.id(),
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }

            // 当前可见区域按画布真实可用区域换算（扣掉菜单栏与侧栏）
            let top_left = view.screen_to_world([chrome[0], chrome[1]], viewport);
            let bottom_right =
                view.screen_to_world([viewport[0] - right_inset, viewport[1]], viewport);
            let visible = map.world_rect_to_map(Rect::from_points(top_left, bottom_right));
            let visible_rect = egui::Rect::from_min_size(
                egui::pos2(visible.x, visible.y),
                egui::vec2(visible.width.max(2.0), visible.height.max(2.0)),
            );
            // 视口指示只画一圈细边框，不做半透明铺底、也不加四角把手：
            // 放大时视口框可能覆盖整张小地图，铺底会把缩略图里的节点全糊住；
            // 四角把手会从边框上凸出来，反而比缩略图本身更抢眼。
            // 收进底板内 2 px，满图时四边也还看得见。
            let frame = viewport_frame(visible_rect, rect.shrink(2.0));
            painter.rect_stroke(
                frame,
                3.0,
                egui::Stroke::new(1.5, crate::ui_theme::accent()),
                egui::StrokeKind::Inside,
            );
            if response.clicked() || response.dragged() {
                if let Some(pointer) = response.interact_pointer_pos() {
                    let world = map.map_to_world([pointer.x, pointer.y]);
                    // 与「居中选中节点」一致：把中心往右下挪，抵消菜单栏/侧栏遮挡
                    output.center = Some([
                        world[0] - (chrome[0] - right_inset) * 0.5 / view.zoom,
                        world[1] - chrome[1] * 0.5 / view.zoom,
                    ]);
                }
            }
        });
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimap_sticks_to_canvas_corner_not_window() {
        // 画布区 = 窗口扣掉左栏与大纲后剩下的部分
        let canvas = egui::Rect::from_min_size(egui::pos2(286.0, 152.0), egui::vec2(800.0, 600.0));
        let origin = minimap_origin(canvas);
        assert!((origin.x - (canvas.right() - MINIMAP_SIZE[0] - MINIMAP_MARGIN)).abs() < 0.01);
        assert!((origin.y - (canvas.bottom() - MINIMAP_SIZE[1] - MINIMAP_MARGIN)).abs() < 0.01);
        // 属性面板把画布右边界左移后，缩略图跟着左移同样的距离
        let narrower = canvas.with_max_x(canvas.right() - 296.0);
        let origin = minimap_origin(narrower);
        assert!((origin.x - (narrower.right() - MINIMAP_SIZE[0] - MINIMAP_MARGIN)).abs() < 0.01);
    }

    #[test]
    fn tiny_canvas_keeps_minimap_inside() {
        let tiny = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(120.0, 90.0));
        let origin = minimap_origin(tiny);
        assert!(origin.x >= tiny.left() + MINIMAP_MARGIN);
        assert!(origin.y >= tiny.top() + MINIMAP_MARGIN);
    }

    #[test]
    fn viewport_frame_never_covers_the_whole_thumbnail() {
        let bounds = egui::Rect::from_min_max(egui::pos2(10.0, 20.0), egui::pos2(206.0, 168.0));
        // 缩小到整图都可见：视口比底板还大，框必须收在底板内
        let frame = viewport_frame(
            egui::Rect::from_min_max(egui::pos2(-50.0, -40.0), egui::pos2(400.0, 300.0)),
            bounds,
        );
        assert_eq!(frame, bounds);
        // 视口跑到右下角外：同样拉回底板
        let frame = viewport_frame(
            egui::Rect::from_min_max(egui::pos2(180.0, 150.0), egui::pos2(300.0, 260.0)),
            bounds,
        );
        assert_eq!(frame.right(), bounds.right());
        assert_eq!(frame.bottom(), bounds.bottom());
        assert_eq!(frame.left(), 180.0);
        // 正常视口不被改动
        let normal = egui::Rect::from_min_max(egui::pos2(40.0, 50.0), egui::pos2(140.0, 120.0));
        assert_eq!(viewport_frame(normal, bounds), normal);
    }
}

/// 小地图缓存：同一份文档连跑多帧只栅格化一次，形状数不随节点数增长。
#[cfg(test)]
mod cache_tests {
    use super::*;
    use om_core::NodeShape;
    use om_core::TopicId;
    use om_layout::{Layout, LayoutKind, LayoutNode};

    /// 竖向长链布局：2000 个节点排成一条，模拟 20k 文档缩略图的极端形状数。
    fn tall_layout(count: usize) -> Layout {
        let mut nodes = std::collections::BTreeMap::new();
        for index in 0..count {
            let id = TopicId(index as u64 + 1);
            let rect = Rect {
                x: (index % 3) as f32 * 120.0,
                y: index as f32 * 32.0,
                width: 96.0,
                height: 26.0,
            };
            nodes.insert(
                id,
                LayoutNode {
                    id,
                    rect,
                    subtree_bounds: rect,
                    children_layout: LayoutKind::Right,
                    shape: NodeShape::default(),
                    checklist_rows: Vec::new(),
                },
            );
        }
        Layout {
            nodes,
            edges: Vec::new(),
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 360.0,
                height: count as f32 * 32.0,
            },
            kind: LayoutKind::Right,
            spine: None,
            boundaries: Vec::new(),
            relationships: Vec::new(),
            summaries: Vec::new(),
        }
    }

    fn run_frames(
        cache: &mut MinimapCache,
        layout: &Layout,
        revision: u64,
        frames: usize,
    ) -> usize {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1200.0, 800.0));
        let input = egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        };
        let view = ViewState::new(1.0, [180.0, layout.bounds.height * 0.5]);
        let mut last = 0;
        for _ in 0..frames {
            let mut output = ctx.run_pass(input.clone(), |ctx| {
                show_minimap(
                    ctx,
                    cache,
                    layout,
                    revision,
                    view,
                    [1200.0, 800.0],
                    [0.0, 80.0],
                    screen,
                    0.0,
                    Some(TopicId(1)),
                );
            });
            // 没有渲染后端消费纹理增量，不清空会在 debug 构建析构时 panic
            output.textures_delta.clear();
            last = output.shapes.len();
        }
        last
    }

    #[test]
    fn minimap_paints_one_texture_regardless_of_node_count() {
        let layout = tall_layout(2000);
        let mut cache = MinimapCache::new();
        let shapes = run_frames(&mut cache, &layout, 11, 3);
        // 底板 + 纹理 + 视口框约 6 个形状；逐节点画矩形时会是 2000+
        assert!(
            shapes < 30,
            "小地图画了 {shapes} 个形状，说明还在逐节点铺形状"
        );
        assert_eq!(cache.builds, 1, "同一份文档连跑三帧应只栅格化一次");
    }

    #[test]
    fn minimap_rebuilds_when_revision_changes() {
        let layout = tall_layout(200);
        let mut cache = MinimapCache::new();
        run_frames(&mut cache, &layout, 1, 1);
        run_frames(&mut cache, &layout, 1, 1);
        assert_eq!(cache.builds, 1);
        run_frames(&mut cache, &layout, 2, 1);
        assert_eq!(cache.builds, 2, "内容号变了必须重建缩略图");
    }
}
