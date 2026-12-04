use super::*;

/// 取某个归一化坐标的像素（RGBA）。
fn pixel(pixels: &[u8], size: u32, u: f32, v: f32) -> [u8; 4] {
    let x = ((u * size as f32) as usize).min(size as usize - 1);
    let y = ((v * size as f32) as usize).min(size as usize - 1);
    let at = (y * size as usize + x) * 4;
    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
}

#[test]
fn ico_carries_every_size_with_png_for_256() {
    let bytes = ico();
    assert_eq!(&bytes[0..4], &[0, 0, 1, 0]);
    let count = ICO_SIZES.len();
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]) as usize, count);
    let entries: Vec<(u8, u32)> = (0..count)
        .map(|index| {
            let at = 6 + index * 16;
            (
                bytes[at],
                u32::from_le_bytes([bytes[at + 8], bytes[at + 9], bytes[at + 10], bytes[at + 11]]),
            )
        })
        .collect();
    // 目录里的边长按顺序等于声明尺寸，256 记 0（ICO 规范用 0 表示 256）
    let expected: Vec<u8> = ICO_SIZES
        .iter()
        .map(|size| if *size >= 256 { 0 } else { *size as u8 })
        .collect();
    let actual: Vec<u8> = entries.iter().map(|(side, _)| *side).collect();
    assert_eq!(actual, expected);
    // 每张图的字节数都不为 0，且 256 那张是 PNG（避免裸位图）
    assert!(entries.iter().all(|(_, length)| *length > 0));
    let last = count - 1;
    let last_offset = {
        let at = 6 + last * 16;
        u32::from_le_bytes([
            bytes[at + 12],
            bytes[at + 13],
            bytes[at + 14],
            bytes[at + 15],
        ]) as usize
    };
    assert_eq!(&bytes[last_offset..last_offset + 4], b"\x89PNG");
}

#[test]
fn window_bitmap_is_fully_opaque_inside_and_transparent_in_corners() {
    let pixels = rgba();
    let side = SIZE as usize;
    assert_eq!(pixels.len(), side * side * 4);
    // 四角在圆角之外，必须透明
    for (x, y) in [(0, 0), (side - 1, 0), (0, side - 1), (side - 1, side - 1)] {
        assert_eq!(pixels[(y * side + x) * 4 + 3], 0, "圆角外应透明");
    }
    // 中心必须是底板颜色（不透明）
    let center = ((side / 2) * side + side / 2) * 4;
    assert_eq!(pixels[center + 3], 255);
}

#[test]
fn root_is_white_and_children_are_three_distinct_hues() {
    let size = 256;
    let pixels = rgba_at(size);
    // 根节点：纯白，三通道都接近 255
    let root = pixel(&pixels, size, ROOT.0, ROOT.1);
    assert_eq!(root[3], 255);
    assert!(
        root[0] > 240 && root[1] > 240 && root[2] > 240,
        "根节点应为纯白，实际 {root:?}"
    );
    // 三个子节点各取中心色，两两必须不同（否则"分支配色"就白做了）
    let children: Vec<[u8; 4]> = ROWS
        .iter()
        .map(|row| pixel(&pixels, size, CHILD_X, *row))
        .collect();
    for (index, child) in children.iter().enumerate() {
        assert_eq!(child[3], 255, "第 {index} 个子节点应不透明");
    }
    for left in 0..children.len() {
        for right in left + 1..children.len() {
            let (a, b) = (children[left], children[right]);
            let diff = (a[0] as i32 - b[0] as i32).abs()
                + (a[1] as i32 - b[1] as i32).abs()
                + (a[2] as i32 - b[2] as i32).abs();
            assert!(diff > 30, "两个子节点颜色太接近：{a:?} 与 {b:?}");
        }
    }
    // 青在最上（红低绿高）、淡紫在最下（绿最低），顺序别写反
    assert!(
        children[0][0] < 160 && children[0][1] > 210,
        "{:?}",
        children[0]
    );
    assert!(children[2][1] < 205, "{:?}", children[2]);
}

#[test]
fn outer_lines_curve_but_middle_one_stays_straight() {
    let size = 256;
    let pixels = rgba_at(size);
    let line_like = |rgba: [u8; 4]| rgba[0] > 200 && rgba[1] > 200 && rgba[2] > 200;
    // 直弦上的 y（连线若走直线会经过这里）
    let chord_y =
        |to_y: f32, at: f32| 0.5 + (to_y - 0.5) * (at - LINE_FROM_X) / (LINE_TO_X - LINE_FROM_X);
    for to_y in [ROWS[0], ROWS[2]] {
        let from = (LINE_FROM_X, 0.5);
        let to = (LINE_TO_X, to_y);
        let (control1, control2) = curve_points(from, to);
        let mid = bezier(from, control1, control2, to, 0.5);
        let on_curve = pixel(&pixels, size, mid.0, mid.1);
        assert!(
            line_like(on_curve),
            "连线应经过弯曲后的位置 {mid:?}，实际 {on_curve:?}"
        );
        // 弧度要看得见：曲线中点必须离开直弦 >0.03（归一化）
        let straight = chord_y(to_y, mid.0);
        assert!(
            (straight - mid.1).abs() > 0.03,
            "弧度太小：曲线中点 {mid:?} 与直弦 {straight} 几乎重合"
        );
        let on_chord = pixel(&pixels, size, mid.0, straight);
        assert!(
            !line_like(on_chord),
            "连线不该压着直弦走，实际 {on_chord:?}"
        );
    }
    // 中线仍然水平笔直：中点处必须在 0.5 上
    let mid_x = (LINE_FROM_X + LINE_TO_X) * 0.5;
    assert!(line_like(pixel(&pixels, size, mid_x, 0.5)));
    assert!(!line_like(pixel(&pixels, size, mid_x, 0.47)));
    assert!(line_like(pixel(&pixels, size, mid_x, 0.5)));
    assert!(!line_like(pixel(&pixels, size, mid_x, 0.47)));
}

#[test]
fn small_sizes_use_two_branch_compact_layout() {
    let size = 16;
    let pixels = rgba_at(size);
    // 16 px 走简化构图：根节点纯白、上下两枚子节点分别是青与紫
    let root = pixel(&pixels, size, 0.33, 0.5);
    assert!(root[0] > 230 && root[1] > 230 && root[2] > 230, "{root:?}");
    let top = pixel(&pixels, size, 0.76, 0.30);
    assert!(top[0] < 170 && top[1] > 200, "上子节点应为青，实际 {top:?}");
    let bottom = pixel(&pixels, size, 0.76, 0.70);
    assert!(
        bottom[1] < 210 && bottom[0] > 170,
        "下子节点应为紫，实际 {bottom:?}"
    );
    // 中间那条分支被去掉，中线位置不该有节点色（线与背景都算通过）
    let middle = pixel(&pixels, size, 0.76, 0.5);
    assert!(middle[0] < 170, "小尺寸不该保留中间子节点，实际 {middle:?}");
    // 24 也走简化构图，32 回到全尺寸三条分支
    assert!(rgba_at(24).len() == 24 * 24 * 4);
    let full = rgba_at(32);
    let middle_32 = pixel(&full, 32, CHILD_X, 0.5);
    assert!(
        middle_32[0] > 150 && middle_32[2] > 230,
        "32 px 应保留中间子节点（浅蓝），实际 {middle_32:?}"
    );
}

/// 改了绘制代码之后：`cargo test -p om-app --lib write_assets_icon -- --ignored`
#[test]
#[ignore = "手工重生成 assets/OpenMind.ico 时运行"]
fn write_assets_icon() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/OpenMind.ico");
    std::fs::write(&path, ico()).expect("写 ico");
    println!("已写出 {}", path.display());
}

#[test]
fn assets_icon_matches_generator() {
    // exe 里嵌的 ICO 是构建时读的 assets/OpenMind.ico；这里守住它和生成器同步
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/OpenMind.ico");
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(
        bytes,
        crate::icon::ico(),
        "assets/OpenMind.ico 与 icon.rs 生成结果不一致，请重新导出"
    );
}
