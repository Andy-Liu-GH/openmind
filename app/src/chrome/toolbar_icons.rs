//! 工具条图标：双色矢量小图，形状用墨线，关键部件用语义色点缀。
//!
//! 所有图标都画在 20×20 的逻辑盒里，不依赖字体字形；颜色跟随浅色/深色主题，
//! 语义色只做小面积强调，避免整条工具条变成彩色按钮墙。

use super::*;

/// 图标语义色：文件蓝、结构青、编辑琥珀、删除红、历史紫、视图钢蓝、
/// 任务绿、文字玫瑰、公式靛、格式刷橙。
fn tool_icon_accent(icon: ToolIcon) -> egui::Color32 {
    let dark = crate::ui_theme::dark();
    let rgb = |light: (u8, u8, u8), night: (u8, u8, u8)| {
        let value = if dark { night } else { light };
        egui::Color32::from_rgb(value.0, value.1, value.2)
    };
    match icon {
        ToolIcon::New
        | ToolIcon::Open
        | ToolIcon::Save
        | ToolIcon::ZoomIn
        | ToolIcon::ZoomOut
        | ToolIcon::Meta => rgb((47, 107, 216), (110, 170, 255)),
        ToolIcon::Child | ToolIcon::Sibling => rgb((36, 146, 130), (94, 208, 190)),
        ToolIcon::Rename => rgb((198, 139, 40), (240, 186, 92)),
        ToolIcon::Delete => crate::ui_theme::error(),
        ToolIcon::Undo | ToolIcon::Redo | ToolIcon::Style => rgb((116, 88, 200), (166, 142, 255)),
        ToolIcon::Collapse | ToolIcon::Fit => rgb((76, 124, 180), (132, 178, 235)),
        ToolIcon::Task => rgb((48, 142, 84), (108, 212, 144)),
        ToolIcon::RichText => rgb((190, 86, 122), (244, 154, 188)),
        ToolIcon::Formula => rgb((96, 86, 196), (156, 146, 255)),
        ToolIcon::Format => rgb((206, 104, 40), (248, 166, 96)),
    }
}

/// 带透明度的同色淡底，用来做“半透明实体”，比纯描边更有层次。
fn tint(color: egui::Color32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// 自绘 20×20 的双色图标：线稿保证语义，淡色填充与语义色小块负责质感。
pub(crate) fn draw_tool_icon(
    painter: &egui::Painter,
    rect: egui::Rect,
    icon: ToolIcon,
    color: egui::Color32,
) {
    let inner = egui::Rect::from_center_size(rect.center(), egui::vec2(20.0, 20.0));
    let c = inner.center();
    let ink = color;
    let accent = tool_icon_accent(icon);
    let dark = crate::ui_theme::dark();
    let soft = tint(accent, if dark { 54 } else { 32 });
    let veil = tint(accent, if dark { 110 } else { 78 });
    let paper = crate::ui_theme::surface();
    let stroke = egui::Stroke::new(1.35, ink);
    let hair = egui::Stroke::new(1.0, ink.gamma_multiply(0.82));
    let accent_line = egui::Stroke::new(1.5, accent);
    let at = |x: f32, y: f32| egui::pos2(c.x + x, c.y + y);
    let line_c = |a: (f32, f32), b: (f32, f32), width: egui::Stroke| {
        painter.line_segment([at(a.0, a.1), at(b.0, b.1)], width);
    };
    let dot = |x: f32, y: f32, radius: f32, tint: egui::Color32| {
        painter.circle_filled(at(x, y), radius, tint);
    };
    let panel = |x: f32, y: f32, w: f32, h: f32, radius: f32, fill: egui::Color32| {
        painter.rect_filled(
            egui::Rect::from_center_size(at(x, y), egui::vec2(w, h)),
            radius,
            fill,
        );
    };
    let panel_line = |x: f32, y: f32, w: f32, h: f32, radius: f32, outline: egui::Stroke| {
        painter.rect_stroke(
            egui::Rect::from_center_size(at(x, y), egui::vec2(w, h)),
            radius,
            outline,
            egui::StrokeKind::Inside,
        );
    };
    let poly = |points: &[(f32, f32)], fill: egui::Color32, outline: egui::Stroke| {
        painter.add(egui::Shape::convex_polygon(
            points.iter().map(|(x, y)| at(*x, *y)).collect(),
            fill,
            outline,
        ));
    };
    let text = |x: f32, y: f32, size: f32, value: &str| {
        painter.text(
            at(x, y),
            egui::Align2::CENTER_CENTER,
            value,
            egui::FontId::proportional(size),
            ink,
        );
    };
    let white = egui::Stroke::new(1.4, paper);

    match icon {
        // 新建：折角纸张 + 右下角蓝色加号徽标
        ToolIcon::New => {
            panel(0.0, 0.0, 12.0, 16.0, 2.5, soft);
            panel_line(0.0, 0.0, 12.0, 16.0, 2.5, hair);
            poly(
                &[(2.0, -7.6), (5.8, -3.8), (2.0, -3.8)],
                veil,
                egui::Stroke::new(1.0, accent),
            );
            line_c((2.0, -7.6), (2.0, -3.8), hair);
            line_c((-4.2, -1.2), (1.2, -1.2), hair);
            line_c((-4.2, 1.8), (-0.5, 1.8), hair);
            dot(6.0, 6.0, 4.3, accent);
            line_c((6.0, 3.7), (6.0, 8.3), white);
            line_c((3.7, 6.0), (8.3, 6.0), white);
        }
        // 打开：双色文件夹 + 探出的纸张
        ToolIcon::Open => {
            poly(
                &[
                    (-8.0, -6.0),
                    (-3.2, -6.0),
                    (-1.2, -8.0),
                    (6.4, -8.0),
                    (6.4, -4.8),
                    (-8.0, -4.8),
                ],
                soft,
                hair,
            );
            panel(2.0, -3.4, 6.0, 7.4, 1.0, paper);
            panel_line(2.0, -3.4, 6.0, 7.4, 1.0, hair);
            line_c((0.2, -1.2), (3.8, -1.2), hair);
            panel(0.0, 1.4, 16.0, 9.6, 2.0, veil);
            panel_line(0.0, 1.4, 16.0, 9.6, 2.0, stroke);
            line_c((-7.2, -1.4), (7.2, -1.4), accent_line);
        }
        // 保存：软盘，顶部金属滑盖 + 底部蓝色标签
        ToolIcon::Save => {
            panel(0.0, 0.0, 14.0, 16.0, 2.5, soft);
            panel_line(0.0, 0.0, 14.0, 16.0, 2.5, stroke);
            panel(-3.0, -4.2, 4.8, 5.2, 0.8, ink);
            panel(0.6, 5.0, 8.0, 4.4, 1.0, accent);
            line_c((-2.4, 5.0), (-2.4, 9.2), white);
            line_c((3.6, 5.0), (3.6, 9.2), white);
        }
        // 子节点：父节点 + 两条青色分叉 + 两个子节点
        ToolIcon::Child => {
            line_c((0.0, -3.4), (0.0, 0.6), accent_line);
            line_c((0.0, 0.6), (-5.0, 4.2), accent_line);
            line_c((0.0, 0.6), (5.0, 4.2), accent_line);
            panel(0.0, -6.2, 6.2, 6.2, 1.8, soft);
            panel_line(0.0, -6.2, 6.2, 6.2, 1.8, stroke);
            for x in [-5.0, 5.0] {
                panel(x, 5.0, 6.2, 6.2, 1.8, soft);
                panel_line(x, 5.0, 6.2, 6.2, 1.8, stroke);
                dot(x, 5.0, 1.4, accent);
            }
            dot(0.0, -6.2, 1.4, accent);
        }
        // 同级：两张并排卡片 + 顶部青色加号
        ToolIcon::Sibling => {
            panel(-5.0, 1.8, 7.4, 10.4, 2.0, soft);
            panel_line(-5.0, 1.8, 7.4, 10.4, 2.0, stroke);
            panel(5.0, 1.8, 7.4, 10.4, 2.0, soft);
            panel_line(5.0, 1.8, 7.4, 10.4, 2.0, stroke);
            line_c((-6.2, 4.2), (-3.8, 4.2), hair);
            line_c((3.8, 4.2), (6.2, 4.2), hair);
            dot(0.0, -6.0, 4.0, accent);
            line_c((0.0, -7.9), (0.0, -4.1), white);
            line_c((-1.9, -6.0), (1.9, -6.0), white);
        }
        // 重命名：琥珀笔杆 + 深色笔尖 + 下划线
        ToolIcon::Rename => {
            poly(
                &[
                    (-6.4, 6.4),
                    (-4.2, 1.2),
                    (3.0, -6.2),
                    (6.2, -3.0),
                    (0.8, 3.0),
                ],
                soft,
                hair,
            );
            poly(
                &[(-6.4, 6.4), (-4.2, 1.2), (0.8, 3.0), (-1.2, 5.2)],
                accent,
                egui::Stroke::new(1.0, accent),
            );
            poly(
                &[(3.0, -6.2), (6.2, -3.0), (7.0, -3.8), (3.8, -7.0)],
                veil,
                hair,
            );
            line_c((-7.0, 8.0), (7.0, 8.0), accent_line);
        }
        // 删除：红色垃圾桶，半透明桶身 + 桶盖与竖条
        ToolIcon::Delete => {
            line_c((-6.2, -5.2), (6.2, -5.2), egui::Stroke::new(1.6, accent));
            line_c((-3.0, -7.2), (3.0, -7.2), hair);
            line_c((-3.0, -7.2), (-3.0, -5.2), hair);
            line_c((3.0, -7.2), (3.0, -5.2), hair);
            poly(
                &[(-5.0, -4.2), (5.0, -4.2), (4.0, 7.0), (-4.0, 7.0)],
                soft,
                egui::Stroke::new(1.35, accent),
            );
            line_c((-2.0, -1.6), (-2.0, 4.6), egui::Stroke::new(1.2, accent));
            line_c((2.0, -1.6), (2.0, 4.6), egui::Stroke::new(1.2, accent));
            line_c((0.0, -1.6), (0.0, 4.6), hair);
        }
        // 撤销：紫色回环 + 左向箭头 + 右侧落尾
        ToolIcon::Undo => {
            let arc: Vec<egui::Pos2> = (0..=18)
                .map(|step| {
                    let angle = std::f32::consts::PI + std::f32::consts::PI * step as f32 / 18.0;
                    at(7.0 * angle.cos(), 7.0 * angle.sin())
                })
                .collect();
            painter.add(egui::Shape::line(arc, egui::Stroke::new(1.9, accent)));
            line_c((7.0, 0.0), (7.0, 5.0), hair);
            poly(
                &[(-7.0, 0.0), (-3.4, -2.2), (-4.0, 2.6)],
                accent,
                egui::Stroke::new(1.0, accent),
            );
        }
        // 重做：镜像回环 + 右向箭头
        ToolIcon::Redo => {
            let arc: Vec<egui::Pos2> = (0..=18)
                .map(|step| {
                    let angle = std::f32::consts::PI + std::f32::consts::PI * step as f32 / 18.0;
                    at(7.0 * angle.cos(), 7.0 * angle.sin())
                })
                .collect();
            painter.add(egui::Shape::line(arc, egui::Stroke::new(1.9, accent)));
            line_c((-7.0, 0.0), (-7.0, 5.0), hair);
            poly(
                &[(7.0, 0.0), (3.4, -2.2), (4.0, 2.6)],
                accent,
                egui::Stroke::new(1.0, accent),
            );
        }
        // 折叠：钢蓝方框 + 右下角减号徽标
        ToolIcon::Collapse => {
            panel(0.0, 0.0, 16.0, 14.0, 3.0, soft);
            panel_line(0.0, 0.0, 16.0, 14.0, 3.0, hair);
            line_c((-5.0, -6.2), (5.0, -6.2), accent_line);
            line_c((-4.0, 0.0), (4.0, 0.0), stroke);
            dot(5.0, 3.6, 4.0, accent);
            line_c((3.1, 3.6), (6.9, 3.6), white);
        }
        // 适应窗口：四角框 + 中央钢蓝小窗
        ToolIcon::Fit => {
            line_c((-7.5, -7.5), (-3.4, -7.5), stroke);
            line_c((-7.5, -7.5), (-7.5, -3.4), stroke);
            line_c((7.5, 7.5), (3.4, 7.5), stroke);
            line_c((7.5, 7.5), (7.5, 3.4), stroke);
            line_c((-7.5, 7.5), (-3.4, 7.5), stroke);
            line_c((-7.5, 7.5), (-7.5, 3.4), stroke);
            line_c((7.5, -7.5), (3.4, -7.5), stroke);
            line_c((7.5, -7.5), (7.5, -3.4), stroke);
            panel(0.0, 0.0, 8.2, 6.2, 1.2, soft);
            panel_line(0.0, 0.0, 8.2, 6.2, 1.2, accent_line);
            dot(0.0, 0.0, 1.2, accent);
        }
        // 放大：蓝色镜片 + 加号
        ToolIcon::ZoomIn => {
            dot(-1.0, -1.0, 6.3, soft);
            painter.circle_stroke(at(-1.0, -1.0), 6.3, stroke);
            line_c((3.5, 3.5), (7.4, 7.4), egui::Stroke::new(2.2, accent));
            line_c((-3.8, -1.0), (1.8, -1.0), stroke);
            line_c((-1.0, -3.8), (-1.0, 1.8), stroke);
        }
        // 缩小：蓝色镜片 + 减号
        ToolIcon::ZoomOut => {
            dot(-1.0, -1.0, 6.3, soft);
            painter.circle_stroke(at(-1.0, -1.0), 6.3, stroke);
            line_c((3.5, 3.5), (7.4, 7.4), egui::Stroke::new(2.2, accent));
            line_c((-3.8, -1.0), (1.8, -1.0), stroke);
        }
        // 节点信息：折角卡片 + 蓝色标记点
        ToolIcon::Meta => {
            panel(0.0, 1.0, 13.0, 15.0, 2.2, soft);
            panel_line(0.0, 1.0, 13.0, 15.0, 2.2, hair);
            poly(
                &[(-2.0, -6.5), (4.5, -6.5), (4.5, -0.2)],
                veil,
                egui::Stroke::new(0.9, accent),
            );
            line_c((-4.2, 1.0), (1.2, 1.0), hair);
            line_c((-4.2, 4.2), (-0.4, 4.2), hair);
            dot(6.4, -6.2, 2.6, accent);
        }
        // 任务属性：绿色勾选 + 进度条
        ToolIcon::Task => {
            panel(0.0, 1.0, 14.0, 16.0, 2.4, soft);
            panel_line(0.0, 1.0, 14.0, 16.0, 2.4, stroke);
            panel(0.0, -7.0, 6.2, 3.2, 1.2, accent);
            line_c((0.0, -7.6), (0.0, -9.0), hair);
            poly(
                &[(-4.6, 0.2), (-2.2, 2.6), (2.6, -2.2)],
                egui::Color32::TRANSPARENT,
                egui::Stroke::new(1.7, accent),
            );
            line_c((-4.6, 5.4), (4.6, 5.4), hair);
            line_c((-4.6, 5.4), (0.4, 5.4), egui::Stroke::new(2.0, accent));
        }
        // 局部文字：玫瑰底 A + 强调下划线
        ToolIcon::RichText => {
            panel(0.0, -1.2, 12.0, 11.4, 2.4, soft);
            text(0.0, -1.6, 15.0, "A");
            line_c((-5.4, 6.2), (5.4, 6.2), egui::Stroke::new(2.2, accent));
            dot(-6.6, -7.4, 2.0, accent);
        }
        // 公式：靛色根号线 + x
        ToolIcon::Formula => {
            line_c((-8.0, 0.8), (-5.0, 6.2), egui::Stroke::new(1.8, accent));
            line_c((-5.0, 6.2), (-0.8, -6.2), egui::Stroke::new(1.8, accent));
            line_c((-0.8, -6.2), (8.0, -6.2), egui::Stroke::new(1.8, accent));
            text(3.6, 0.4, 10.0, "x");
        }
        // 格式刷：橙画笔 + 笔头 + 下方刷痕
        ToolIcon::Format => {
            poly(
                &[(-3.2, -4.0), (3.0, -8.0), (6.0, -5.0), (0.0, -1.0)],
                soft,
                hair,
            );
            poly(
                &[
                    (0.0, -1.0),
                    (-3.0, 3.0),
                    (-8.0, 7.0),
                    (-4.0, 8.0),
                    (-1.0, 4.0),
                ],
                accent,
                egui::Stroke::new(1.0, accent),
            );
            line_c(
                (-7.0, 8.4),
                (7.0, 5.6),
                egui::Stroke::new(1.2, tint(accent, 150)),
            );
        }
        // 样式面板：三条滑块，紫色旋钮错位分布
        ToolIcon::Style => {
            panel(0.0, 0.0, 17.0, 15.0, 3.0, soft);
            panel_line(0.0, 0.0, 17.0, 15.0, 3.0, hair);
            for (y, knob) in [(-4.2, -2.4), (0.0, 3.2), (4.2, 0.6)] {
                line_c((-6.2, y), (6.2, y), hair);
                dot(knob, y, 2.2, accent);
            }
        }
    }
}
