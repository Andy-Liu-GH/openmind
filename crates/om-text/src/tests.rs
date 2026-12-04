use super::*;

#[test]
fn embedded_font_shapes_chinese_without_system_scan() {
    let mut text = TextEngine::new_embedded();
    assert_eq!(text.font_face_count(), 1);
    let layout = text.layout("思维导图", 240.0);
    assert!(layout.size.width > 0.0);
    assert_eq!(layout.glyphs.len(), 4);
    let glyphs = text.rasterize(&layout);
    assert_eq!(glyphs.len(), 4);
    assert!(glyphs.iter().all(|glyph| !glyph.alpha.is_empty()));
}

#[test]
fn measurement_cache_is_reused() {
    let mut text = TextEngine::new_embedded();
    let first = text.layout("缓存", 240.0);
    let second = text.layout("缓存", 240.0);
    assert_eq!(text.cached_layout_count(), 1);
    assert_eq!(first.size, second.size);
    text.layout("缓存", 120.0);
    assert_eq!(text.cached_layout_count(), 2);
}

#[test]
fn scaled_layout_enlarges_font_without_losing_glyphs() {
    let mut text = TextEngine::new_embedded();
    let normal = text.layout("导出", 240.0);
    let scaled = text.layout_scaled("导出", 480.0, 2.0);
    assert_eq!(normal.glyphs.len(), scaled.glyphs.len());
    assert!((scaled.size.height - normal.size.height * 2.0).abs() < 0.5);
    assert!(scaled.size.width > normal.size.width * 1.5);
    // 倍率不同不能命中同一份排版缓存
    assert_eq!(text.cached_layout_count(), 2);
}

#[test]
fn replacing_font_system_invalidates_text_and_glyph_caches() {
    let mut text = TextEngine::new_embedded();
    let layout = text.layout("字体切换", 240.0);
    text.rasterize(&layout);
    assert_eq!(text.cached_layout_count(), 1);
    assert!(text.cached_glyph_count() > 0);

    text.install_font_system(embedded_font_system());
    assert_eq!(text.generation(), 1);
    assert_eq!(text.cached_layout_count(), 0);
    assert_eq!(text.cached_glyph_count(), 0);
    assert!(text.layout("字体切换", 240.0).size.width > 0.0);
}

#[test]
fn cosmic_editor_handles_chinese_cursor_and_backspace() {
    let mut text = TextEngine::new_embedded();
    let mut editor = text.create_editor("根", 240.0);
    text.edit(&mut editor, TextInput::Insert('中'));
    text.edit(&mut editor, TextInput::Insert('文'));
    text.edit(&mut editor, TextInput::Left);
    text.edit(&mut editor, TextInput::Backspace);
    assert_eq!(editor.text(), "根文");
    text.edit(&mut editor, TextInput::Right);
    text.edit(&mut editor, TextInput::Newline);
    text.edit(&mut editor, TextInput::Insert('支'));
    assert_eq!(editor.text(), "根文\n支");
}

#[test]
fn high_resolution_layout_keeps_logical_size_but_doubles_glyph_pixels() {
    let mut text = TextEngine::new_embedded();
    let base = text.layout_hi("清晰", 240.0, 1.0, 1.0);
    let crisp = text.layout_hi("清晰", 240.0, 1.0, 2.0);
    assert_eq!(crisp.raster, 2.0);
    // 逻辑尺寸不变：高分辨率只影响贴图像素数，不影响排版占位
    assert!((crisp.size.height - base.size.height).abs() < 0.01);
    // 宽度只差在栅格取整的半像素，视觉上仍是一行对齐的
    assert!((crisp.size.width - base.size.width).abs() < 0.01);
    assert_eq!(crisp.glyphs.len(), base.glyphs.len());
    let base_px = text.rasterize(&base);
    let crisp_px = text.rasterize(&crisp);
    assert_eq!(crisp_px[0].raster, 2.0);
    assert!(crisp_px[0].width as f32 > base_px[0].width as f32 * 1.5);
    // 高分辨率只该加密贴图，不该把字面位置也放大：两档的世界坐标必须基本重合
    assert!(
        (crisp_px[0].x - base_px[0].x).abs() < 1.2,
        "放大后字形横向错位：{} vs {}",
        crisp_px[0].x,
        base_px[0].x
    );
    assert!(
        (crisp_px[0].y - base_px[0].y).abs() < 1.2,
        "放大后字形纵向错位：{} vs {}",
        crisp_px[0].y,
        base_px[0].y
    );
}

#[test]
fn layout_cache_is_bounded_and_keeps_recent_entries() {
    let mut text = TextEngine::new_embedded();
    // 正常上限是 4096 条，这里压到 4 条来逼出淘汰路径
    text.layout_limit = 4;
    text.glyph_limit = 4;
    for index in 0..40 {
        text.layout(&format!("节点{index}"), 240.0);
    }
    assert!(
        text.cached_layout_count() <= 4,
        "排版缓存必须有界，实际 {} 条",
        text.cached_layout_count()
    );
    assert!(text.layout_eviction_count() > 0);
    // 刚用过的那条不能被立刻挤掉：再取一次不应该新增条目
    let before = text.cached_layout_count();
    let reused = text.layout("节点39", 240.0);
    assert_eq!(
        text.cached_layout_count(),
        before,
        "热条目的命中不应新增缓存"
    );
    assert!(reused.size.width > 0.0);
}

#[test]
fn glyph_cache_is_bounded_and_still_returns_pixels() {
    let mut text = TextEngine::new_embedded();
    text.glyph_limit = 3;
    let layout = text.layout("思维导图排版缓存压测", 480.0);
    let glyphs = text.rasterize(&layout);
    assert_eq!(glyphs.len(), layout.glyphs.len());
    assert!(glyphs.iter().all(|glyph| !glyph.alpha.is_empty()));
    assert!(text.cached_glyph_count() <= 3);
}
