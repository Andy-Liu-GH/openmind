//! 应用图标：代码绘制（SDF 采样抗锯齿），不额外维护二进制资源。
//!
//! 图像语言与界面一致：品牌蓝渐变圆角方块 + 白色思维导图——左边一个根节点，
//! 右边三个子节点，三条细线连出去。同一份绘制函数按尺寸重画，不做位图缩放。
//! 窗口/任务栏用 `SIZE` 的位图，文件关联的 DefaultIcon 用多尺寸 ICO。
//!
//! 配色：底色是深→亮的品牌蓝（与界面 `ACCENT` 同族），根节点纯白压在最前面，
//! 三个子节点依次是青、浅蓝、淡紫——三色只是"分支"的区分，压在白底上仍然读得出
//! 是一张思维导图；连线用近白的淡蓝，和节点连成一体而不抢眼。

pub const SIZE: u32 = 64;

/// 每个像素的采样网格（3×3），用来把圆角和细线做成抗锯齿。
const SAMPLES: u32 = 3;

/// 底色：上深下亮，圆角方块里也有一点体积感。
const BG_TOP: [f32; 3] = [0.106, 0.310, 0.659];
const BG_BOTTOM: [f32; 3] = [0.290, 0.553, 0.937];

/// 根节点：纯白，是整张图的视觉锚点。
const ROOT_INK: [f32; 3] = [1.0, 1.0, 1.0];
/// 三个子节点：青、浅蓝、淡紫，上中下依次。
const CHILD_INK: [[f32; 3]; 3] = [
    [0.435, 0.894, 0.910],
    [0.635, 0.792, 1.000],
    [0.796, 0.706, 1.000],
];
/// 连线：近白淡蓝，比节点弱一档。
const LINE_INK: [f32; 3] = [0.902, 0.945, 1.000];

/// 根节点中心与半宽高。
const ROOT: (f32, f32, f32, f32, f32) = (0.305, 0.5, 0.135, 0.083, 0.055);
/// 子节点中心 x 与半宽高。
const CHILD_X: f32 = 0.755;
const CHILD_HALF: (f32, f32, f32) = (0.095, 0.058, 0.042);
/// 三行子节点的中心 y。
const ROWS: [f32; 3] = [0.205, 0.5, 0.795];
/// 连线起点 x（根节点右边缘外一点）。
const LINE_FROM_X: f32 = 0.44;
/// 全尺寸下的半线宽。
const LINE_HALF: f32 = 0.015;
/// 连线终点 x（子节点左边缘外一点）。
const LINE_TO_X: f32 = 0.655;

/// `SIZE × SIZE` RGBA，透明背景。
pub fn rgba() -> Vec<u8> {
    rgba_at(SIZE)
}

/// ICO 里带的尺寸：小尺寸交给系统选，256 给大图标视图用 PNG（体积小、边缘干净）。
const ICO_SIZES: [u32; 7] = [16, 20, 24, 32, 40, 48, 256];

/// 多尺寸 ICO：16/24/32/48 用 BMP 条目，256 用 PNG 条目。
pub fn ico() -> Vec<u8> {
    let mut images = Vec::with_capacity(ICO_SIZES.len());
    for size in ICO_SIZES {
        let rgba = rgba_at(size);
        let payload = if size >= 256 {
            png(&rgba, size)
        } else {
            bmp_entry(&rgba, size)
        };
        images.push((size, payload));
    }
    let mut out = Vec::new();
    out.extend_from_slice(&[0, 0, 1, 0]);
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, payload) in &images {
        // 256 在目录里写 0，Windows 按 256 解释
        let dimension = if *size >= 256 { 0u8 } else { *size as u8 };
        out.extend_from_slice(&[dimension, dimension, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += payload.len() as u32;
    }
    for (_, payload) in &images {
        out.extend_from_slice(payload);
    }
    out
}

/// 图元：三条连线在下，四枚节点在上，各自带自己的颜色。
#[derive(Clone, Copy)]
enum Shape {
    Line {
        from: (f32, f32),
        to: (f32, f32),
        /// 半线宽（归一化）：小尺寸要更粗才留得住
        half: f32,
    },
    Node {
        cx: f32,
        cy: f32,
        half_w: f32,
        half_h: f32,
        radius: f32,
        /// 0 = 根节点，1..=3 = 上/中/下子节点
        ink: usize,
    },
}

impl Shape {
    fn distance(&self, u: f32, v: f32) -> f32 {
        match *self {
            Shape::Line { from, to, half } => curve_distance(u, v, from, to, half),
            Shape::Node {
                cx,
                cy,
                half_w,
                half_h,
                radius,
                ..
            } => round_box(u, v, cx, cy, half_w, half_h, radius),
        }
    }

    fn ink(&self) -> [f32; 3] {
        match *self {
            Shape::Line { .. } => LINE_INK,
            Shape::Node { ink: 0, .. } => ROOT_INK,
            // 子节点按行取色，行号在 Node 里已归一为 1..=3
            Shape::Node { ink, .. } => CHILD_INK[(ink - 1) % CHILD_INK.len()],
        }
    }
}

/// 小于等于这个边长的位图改用"简化构图"：去掉中间那条分支、线加粗、节点放大。
const COMPACT_LIMIT: u32 = 24;

/// 全尺寸构图：根节点 + 三条分支。
fn shapes() -> Vec<Shape> {
    let mut shapes = Vec::with_capacity(ROWS.len() * 2 + 1);
    for row in ROWS {
        shapes.push(Shape::Line {
            from: (LINE_FROM_X, 0.5),
            to: (LINE_TO_X, row),
            half: LINE_HALF,
        });
    }
    shapes.push(Shape::Node {
        cx: ROOT.0,
        cy: ROOT.1,
        half_w: ROOT.2,
        half_h: ROOT.3,
        radius: ROOT.4,
        ink: 0,
    });
    for (index, row) in ROWS.iter().enumerate() {
        shapes.push(Shape::Node {
            cx: CHILD_X,
            cy: *row,
            half_w: CHILD_HALF.0,
            half_h: CHILD_HALF.1,
            radius: CHILD_HALF.2,
            ink: index + 1,
        });
    }
    shapes
}

/// 小尺寸构图（16/24 px）：根节点 + 两条分支，节点更大、线更粗。
///
/// 三条分支缩到 16 px 时连线只剩一像素宽、三枚小方块糊在一起，所以这里直接换成
/// 两分支版，先保住"思维导图"的辨识度。
fn compact_shapes() -> Vec<Shape> {
    let rows = [0.30f32, 0.70];
    let mut shapes = Vec::with_capacity(rows.len() * 2 + 1);
    for row in rows {
        shapes.push(Shape::Line {
            from: (0.50, 0.5),
            to: (0.645, row),
            half: 0.030,
        });
    }
    shapes.push(Shape::Node {
        cx: 0.33,
        cy: 0.5,
        half_w: 0.17,
        half_h: 0.115,
        radius: 0.055,
        ink: 0,
    });
    for (index, row) in rows.iter().enumerate() {
        shapes.push(Shape::Node {
            cx: 0.76,
            cy: *row,
            half_w: 0.115,
            half_h: 0.078,
            radius: 0.055,
            ink: if index == 0 { 1 } else { 3 },
        });
    }
    shapes
}

fn rgba_at(size: u32) -> Vec<u8> {
    let shapes = if size <= COMPACT_LIMIT {
        compact_shapes()
    } else {
        shapes()
    };
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let total = (SAMPLES * SAMPLES) as f32;
    for y in 0..size {
        for x in 0..size {
            let mut background = 0u32;
            let mut ink = [0u32; 9];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let u = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / size as f32;
                    let v = (y as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / size as f32;
                    if background_distance(u, v) > 0.0 {
                        continue;
                    }
                    background += 1;
                    // 同一子样本里多枚图元重叠时按顺序叠加，取最后一个命中的为准
                    for (index, shape) in shapes.iter().enumerate() {
                        if shape.distance(u, v) <= 0.0 {
                            ink[index] += 1;
                        }
                    }
                }
            }
            let alpha = background as f32 / total;
            if alpha <= 0.0 {
                continue;
            }
            let v = (y as f32 + 0.5) / size as f32;
            // 顶部略亮、底部更深，平面里也有体积感
            let mut color = [
                BG_TOP[0] + (BG_BOTTOM[0] - BG_TOP[0]) * v,
                BG_TOP[1] + (BG_BOTTOM[1] - BG_TOP[1]) * v,
                BG_TOP[2] + (BG_BOTTOM[2] - BG_TOP[2]) * v,
            ];
            for (index, shape) in shapes.iter().enumerate() {
                let coverage = ink[index] as f32 / background as f32;
                if coverage <= 0.0 {
                    continue;
                }
                let shape_ink = shape.ink();
                for channel in 0..3 {
                    color[channel] =
                        color[channel] * (1.0 - coverage) + shape_ink[channel] * coverage;
                }
            }
            let index = ((y * size + x) * 4) as usize;
            for channel in 0..3 {
                pixels[index + channel] = (color[channel] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            pixels[index + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    pixels
}

/// 底板：圆角方块，圆角半径按边长比例走，缩到 16px 也不会变成圆点。
fn background_distance(u: f32, v: f32) -> f32 {
    round_box(u, v, 0.5, 0.5, 0.468, 0.468, 0.185)
}

/// 圆角矩形 SDF（负值在内部）。
fn round_box(u: f32, v: f32, cx: f32, cy: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let qx = (u - cx).abs() - half_w + radius;
    let qy = (v - cy).abs() - half_h + radius;
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - radius
}

/// 三次贝塞尔连接的粗细：沿曲线采点，取到折线段的最近距离。
///
/// 上下两根（`to` 不在中线上）故意把控制点往上/下压：出根节点时先抬一点再滑向
/// 子节点，看起来是"扇开"的弧线，而不是三根直棍；中线 `to.y == 0.5` 时公式退化
/// 成直线，保持中轴干净。
fn curve_distance(u: f32, v: f32, from: (f32, f32), to: (f32, f32), half: f32) -> f32 {
    let (control1, control2) = curve_points(from, to);
    let steps = 12;
    let mut distance = f32::MAX;
    let mut previous = from;
    for step in 1..=steps {
        let t = step as f32 / steps as f32;
        let point = bezier(from, control1, control2, to, t);
        distance = distance.min(segment(previous, point, (u, v)));
        previous = point;
    }
    distance - half
}

fn curve_points(from: (f32, f32), to: (f32, f32)) -> ((f32, f32), (f32, f32)) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    (
        (from.0 + dx * 0.34, from.1 + dy * 0.50),
        (from.0 + dx * 0.74, from.1 + dy * 0.95),
    )
}

fn bezier(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), t: f32) -> (f32, f32) {
    let s = 1.0 - t;
    let w = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    (
        p0.0 * w[0] + p1.0 * w[1] + p2.0 * w[2] + p3.0 * w[3],
        p0.1 * w[0] + p1.1 * w[1] + p2.1 * w[2] + p3.1 * w[3],
    )
}

/// 点到线段的距离。
fn segment(a: (f32, f32), b: (f32, f32), p: (f32, f32)) -> f32 {
    let ab = (b.0 - a.0, b.1 - a.1);
    let ap = (p.0 - a.0, p.1 - a.1);
    let length = ab.0 * ab.0 + ab.1 * ab.1;
    let t = if length <= f32::EPSILON {
        0.0
    } else {
        ((ap.0 * ab.0 + ap.1 * ab.1) / length).clamp(0.0, 1.0)
    };
    let dx = ap.0 - ab.0 * t;
    let dy = ap.1 - ab.1 * t;
    (dx * dx + dy * dy).sqrt()
}

/// BMP 条目：BITMAPINFOHEADER + 自下而上的 BGRA + AND 掩码。
fn bmp_entry(rgba: &[u8], size: u32) -> Vec<u8> {
    let size = size as usize;
    let mask_row = size.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + size * size * 4 + mask_row * size);
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    // ICO 里高度写两倍：XOR 位图与 AND 掩码上下叠放
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((size * size * 4) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    for y in (0..size).rev() {
        for x in 0..size {
            let index = (y * size + x) * 4;
            out.extend_from_slice(&[
                rgba[index + 2],
                rgba[index + 1],
                rgba[index],
                rgba[index + 3],
            ]);
        }
    }
    // 透明度交给 alpha 通道，掩码全 0
    out.extend(std::iter::repeat_n(0u8, mask_row * size));
    out
}

/// 256 尺寸条目用 PNG，避免 ICO 里塞 256KB 的裸位图。
fn png(rgba: &[u8], size: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_raw(size, size, rgba.to_vec()).expect("RGBA 长度与尺寸一致");
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgba8(image)
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .expect("PNG 编码失败");
    bytes
}

#[cfg(test)]
mod tests;
