//! `om-render` 的测试：背景样式、虚线、适配与缩放、瓦片拼接。

use super::*;

use om_layout::Rect;

use prepare::text_raster_scale;

#[test]
fn background_pattern_covers_view_and_stays_bounded() {
    let style = om_core::BackgroundStyle {
        color: None,
        pattern: Some(om_core::BackgroundPattern::Dots),
        pattern_color: Some("#DCE6DD".to_owned()),
        spacing: Some(26.0),
        opacity: Some(0.5),
    };
    let view = Rect {
        x: 0.0,
        y: 0.0,
        width: 1400.0,
        height: 900.0,
    };
    let mut instances = Vec::new();
    push_background_pattern(&mut instances, view, &style, 1.0);
    // 26px 间距下，1400x900 视口应有上千个点，且完全覆盖视口
    assert!(instances.len() > 1000, "got {}", instances.len());
    let covered_x = instances
        .iter()
        .any(|node| node.rect[0] > view.width - 40.0);
    let covered_y = instances
        .iter()
        .any(|node| node.rect[1] > view.height - 40.0);
    assert!(covered_x && covered_y);

    // 缩到极远时按面积预算放大间距，实例数必须保持在有界范围
    let far = Rect {
        x: -60000.0,
        y: -60000.0,
        width: 120000.0,
        height: 120000.0,
    };
    let mut far_instances = Vec::new();
    push_background_pattern(&mut far_instances, far, &style, 1.0);
    assert!(far_instances.len() < 20_000, "got {}", far_instances.len());

    // 无图案 / 无颜色时什么都不画
    let plain = om_core::BackgroundStyle {
        pattern: Some(om_core::BackgroundPattern::None),
        ..style.clone()
    };
    let mut plain_instances = Vec::new();
    push_background_pattern(&mut plain_instances, view, &plain, 1.0);
    assert!(plain_instances.is_empty());
}

#[test]
fn dashed_path_leaves_gaps_and_solid_path_does_not() {
    let points = [[0.0f32, 0.0], [400.0, 0.0]];
    let solid = EdgePaint {
        color: [1.0, 1.0, 1.0, 1.0],
        width: 2.0,
        dash: None,
    };
    let mut solid_vertices = Vec::new();
    push_path(&mut solid_vertices, &points, &solid);
    assert_eq!(solid_vertices.len(), 6);

    let dashed = EdgePaint {
        dash: Some([6.0, 3.5, 6.0, 3.5]),
        ..solid
    };
    let mut dashed_vertices = Vec::new();
    push_path(&mut dashed_vertices, &points, &dashed);
    // 400px 内按 19px 一个周期切分，实线覆盖约 60%，段数应明显多于一次
    assert!(dashed_vertices.len() > 6);
    assert!(dashed_vertices.len() < 6 * 30);
}

#[test]
fn fit_centers_bounds_without_exceeding_100_percent() {
    let bounds = Rect {
        x: 0.0,
        y: 0.0,
        width: 400.0,
        height: 200.0,
    };
    let view = ViewState::fit(bounds, [1400.0, 900.0]);
    assert_eq!(view.zoom, 1.0);
    assert_eq!(view.center, [200.0, 100.0]);

    let big = Rect {
        x: 0.0,
        y: 0.0,
        width: 2800.0,
        height: 1800.0,
    };
    let view = ViewState::fit(big, [1400.0, 900.0]);
    assert!(view.zoom < 1.0);
    assert!(view.zoom > 0.4);
}

#[test]
fn zoom_keeps_world_anchor_at_same_screen_position() {
    let viewport = [1200.0, 800.0];
    let mut view = ViewState::new(1.0, [100.0, 100.0]);
    let anchor_screen = [420.0, 260.0];
    let anchor_world = view.screen_to_world(anchor_screen, viewport);

    view.zoom_at(1.75, anchor_world);
    let after = view.world_to_screen(anchor_world, viewport);
    assert!((after[0] - anchor_screen[0]).abs() < 0.01);
    assert!((after[1] - anchor_screen[1]).abs() < 0.01);
    assert!((view.zoom - 1.75).abs() < 0.0001);
}

#[test]
fn zoom_is_clamped_to_supported_range() {
    let mut view = ViewState::new(1.0, [0.0, 0.0]);
    for _ in 0..100 {
        view.zoom_at(2.0, [0.0, 0.0]);
    }
    assert_eq!(view.zoom, MAX_ZOOM);
    for _ in 0..200 {
        view.zoom_at(0.5, [0.0, 0.0]);
    }
    assert_eq!(view.zoom, MIN_ZOOM);
}

#[test]
fn pan_moves_content_with_pointer() {
    let viewport = [1000.0, 600.0];
    let mut view = ViewState::new(2.0, [0.0, 0.0]);
    let world = view.screen_to_world([500.0, 300.0], viewport);
    view.pan_by_screen([50.0, -20.0]);
    let after = view.world_to_screen(world, viewport);
    assert!((after[0] - 550.0).abs() < 0.01);
    assert!((after[1] - 280.0).abs() < 0.01);
}

#[test]
fn hex_colors_and_themes_are_parsed() {
    assert_eq!(parse_hex_color("#ffffff"), Some([1.0, 1.0, 1.0, 1.0]));
    assert!(parse_hex_color("ff").is_none());
    assert!(parse_hex_color("#gggggg").is_none());
    assert_eq!(Theme::THEMES.len(), 10);
    // 默认主题已改为浅色「云白玻璃」，画布接近白
    assert!(Theme::default().canvas[0] > 0.9);
    // 深色组仍保持低亮度，避免整组主题被意外提亮
    assert!(Theme::THEMES[1].1.canvas[0] < 0.02);
    assert!(Theme::THEMES[6].1.canvas[0] < 0.02);
}

#[test]
fn visible_world_matches_viewport_extent() {
    let viewport = [1000.0, 500.0];
    let view = ViewState::new(2.0, [10.0, 20.0]);
    let world = view.visible_world(viewport);
    assert!((world.width - 500.0).abs() < 0.01);
    assert!((world.height - 250.0).abs() < 0.01);
    assert!((world.x - (10.0 - 250.0)).abs() < 0.01);
    assert!((world.y - (20.0 - 125.0)).abs() < 0.01);
}

#[test]
fn stitched_export_matches_single_pass_render() {
    let mut editor = om_core::DocumentEditor::new("根");
    let root = editor.document().root();
    for index in 0..6 {
        editor
            .insert_topic(root, format!("分支 {index}"))
            .expect("插入分支");
    }
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    let Ok(mut renderer) = Renderer::new() else {
        return;
    };
    let center = [
        layout.bounds.x + layout.bounds.width * 0.5,
        layout.bounds.y + layout.bounds.height * 0.5,
    ];
    let view = ViewState::new(1.0, center);
    // 宽度 2400 会跨过 2048 的瓦片边界，与一次性渲染逐像素比对
    let options = RenderOptions {
        layout: LayoutConfig::default(),
        selected: None,
        extra_selected: Vec::new(),
        width: 2400,
        height: 600,
        view: Some(view),
        preedit: None,
        highlight: None,
        selection_box: None,
        transparent: false,
        scale: 1.0,
        theme: Theme::default(),
    };
    let single = renderer
        .render(editor.document(), &layout, &mut text, options.clone())
        .expect("单次渲染");
    let stitched = renderer
        .render_scaled(editor.document(), &layout, &mut text, options, 1.0)
        .expect("分块渲染");
    assert_eq!((stitched.width, stitched.height), (2400, 600));
    let mut worst = 0i32;
    for (left, right) in single.rgba.iter().zip(stitched.rgba.iter()) {
        worst = worst.max((*left as i32 - *right as i32).abs());
    }
    assert!(worst <= 2, "拼接与单次渲染最大差值 {worst}");
}

#[test]
fn scaled_export_stitches_tiles_into_full_size_image() {
    let mut editor = om_core::DocumentEditor::new("根");
    let root = editor.document().root();
    for index in 0..6 {
        editor
            .insert_topic(root, format!("分支 {index}"))
            .expect("插入分支");
    }
    let mut text = TextEngine::new_embedded();
    let layout =
        om_layout::layout_right_tree(editor.document(), &mut text, LayoutConfig::default());
    // 没有 GPU 的环境直接跳过，不把渲染能力差异变成测试失败
    let Ok(mut renderer) = Renderer::new() else {
        return;
    };
    // 放大到 2.5 倍并居中到内容，让内容跨过 2048 的瓦片边界，验证拼接确实发生
    let center = [
        layout.bounds.x + layout.bounds.width * 0.5,
        layout.bounds.y + layout.bounds.height * 0.5,
    ];
    let output = renderer
        .render_scaled(
            editor.document(),
            &layout,
            &mut text,
            RenderOptions {
                layout: LayoutConfig::default(),
                selected: None,
                extra_selected: Vec::new(),
                width: 800,
                height: 300,
                view: Some(ViewState::new(2.5, center)),
                preedit: None,
                highlight: None,
                selection_box: None,
                transparent: false,
                scale: 3.0,
                theme: Theme::default(),
            },
            3.0,
        )
        .expect("分块导出");
    assert_eq!((output.width, output.height), (2400, 900));
    assert!(output.non_background_pixel_ratio() > 0.001);
    // 背景色直接取左上角像素，避免把主题画布色写死在断言里
    let background = [output.rgba[0], output.rgba[1], output.rgba[2]];
    // 第二块瓦片（x >= 2048）必须有内容像素，说明确实拼接了多块
    let right_tile = output
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            *index % output.width as usize >= 2048
                && (pixel[0] as i32 - background[0] as i32).abs()
                    + (pixel[1] as i32 - background[1] as i32).abs()
                    + (pixel[2] as i32 - background[2] as i32).abs()
                    > 12
        })
        .count();
    assert!(right_tile > 100, "right_tile={right_tile}");
}

#[test]
fn selection_ring_shows_primary_halo_and_secondary_ring() {
    let rect = Rect {
        x: 100.0,
        y: 50.0,
        width: 160.0,
        height: 44.0,
    };
    // 主选中：两层外发光 + 一层实环
    let primary = selection_rings(rect, 9.0, 1.0, true, true, NodeShape::RoundedRect);
    assert_eq!(primary.len(), 3);
    let ring = &primary[2];
    assert!((ring.0.x - (rect.x - 2.4)).abs() < 0.01, "环必须在节点外侧");
    assert!((ring.0.width - (rect.width + 4.8)).abs() < 0.01);
    assert_eq!(ring.1[3], 1.0, "主环不透明");
    assert!(primary[0].1[3] < 0.2, "外发光要淡");

    // 用户选了「仅描边」：只留实环，不画外发光
    let outline_only = selection_rings(rect, 9.0, 1.0, true, false, NodeShape::RoundedRect);
    assert_eq!(outline_only.len(), 1);

    // 多选同伴：一圈更细、更淡的环，且比主环窄
    let secondary = selection_rings(rect, 9.0, 1.0, false, true, NodeShape::RoundedRect);
    assert_eq!(secondary.len(), 1);
    let width = (rect.width - secondary[0].0.width).abs();
    assert!(width > 0.0 && width < 4.8, "同伴环应比主环细");

    // 缩放导出：环宽随倍率放大，保证 3x 导出后仍然是同一视觉粗细
    let scaled = selection_rings(rect, 9.0, 3.0, true, true, NodeShape::RoundedRect);
    assert!((rect.width - scaled[2].0.width).abs() > (rect.width - ring.0.width).abs() * 2.0);

    // 圆角节点：环圆角同步外扩，保持与节点边线平行
    assert!((ring.2 - (9.0 + 2.4)).abs() < 0.01);
    // 直角节点：环必须是直角，不能再带圆角，否则四角会与节点边线交叉
    let square = selection_rings(rect, 0.0, 1.0, true, false, NodeShape::Rect);
    assert_eq!(square[0].2, 0.0, "直角节点的选中框必须保持直角");
    assert_eq!(square[0].3, NodeShape::Rect, "选中框必须跟随节点形状");
    // 椭圆节点：选中框也画椭圆，不能再套圆角矩形，否则四角之间会露出蓝色色块
    let ellipse = selection_rings(rect, 0.0, 1.0, true, false, NodeShape::Ellipse);
    assert_eq!(
        ellipse[0].3,
        NodeShape::Ellipse,
        "椭圆节点的选中框必须也是椭圆"
    );
    assert_eq!(ellipse[0].2, 0.0);
}

#[test]
fn node_border_follows_shape_instead_of_four_bars() {
    let rect = Rect {
        x: 100.0,
        y: 50.0,
        width: 160.0,
        height: 44.0,
    };
    // 椭圆描边只能生成一个同形状实例，不能再拼出四条直边把椭圆框成灰色矩形
    let mut nodes = Vec::new();
    push_shape_border(
        &mut nodes,
        rect,
        0.0,
        1.5,
        NodeShape::Ellipse,
        [0.5, 0.5, 0.5, 1.0],
    );
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].shape, shape_code(NodeShape::Ellipse));
    assert!((nodes[0].rect[0] - (rect.x - 1.5)).abs() < 0.01);
    assert!((nodes[0].rect[2] - (rect.width + 3.0)).abs() < 0.01);

    // 圆角矩形的描边圆角同步外扩，直角矩形保持直角
    nodes.clear();
    push_shape_border(
        &mut nodes,
        rect,
        9.0,
        1.5,
        NodeShape::RoundedRect,
        [0.5, 0.5, 0.5, 1.0],
    );
    assert!((nodes[0].radius - 10.5).abs() < 0.01);
    nodes.clear();
    push_shape_border(
        &mut nodes,
        rect,
        0.0,
        1.5,
        NodeShape::RoundedRect,
        [0.5, 0.5, 0.5, 1.0],
    );
    assert_eq!(nodes[0].radius, 0.0);
}

#[test]
fn text_raster_scale_steps_up_with_zoom_and_caps_out() {
    assert_eq!(text_raster_scale(0.5), 1.0);
    assert_eq!(text_raster_scale(1.0), 1.0);
    assert_eq!(text_raster_scale(1.5), 1.5);
    assert_eq!(text_raster_scale(2.0), 2.0);
    assert_eq!(text_raster_scale(3.0), 3.0);
    assert_eq!(text_raster_scale(8.0), 4.0);
    // 单调不减，且永不超过 4（图集只有 2048，档位太高会顶爆）
    let mut last = 0.0_f32;
    let mut zoom = 0.05_f32;
    while zoom <= 8.0 {
        let raster = text_raster_scale(zoom);
        assert!(raster >= last && raster <= 4.0);
        last = raster;
        zoom += 0.05;
    }
}
