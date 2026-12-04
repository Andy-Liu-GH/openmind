//! 外壳配色守护：浅色是默认，深色可选；两套都要看得清字与悬停。

use super::*;

fn luminance(color: Color32) -> f32 {
    (0.299 * f32::from(color.r()) + 0.587 * f32::from(color.g()) + 0.114 * f32::from(color.b()))
        / 255.0
}

#[test]
fn shell_stays_light_by_default() {
    let ctx = egui::Context::default();
    apply_mode(&ctx, false);
    let visuals = ctx.style_of(egui::Theme::Light).visuals.clone();
    assert!(!visuals.dark_mode, "外壳默认必须是浅色");
    assert!(
        luminance(visuals.panel_fill) > 0.9,
        "面板底色应接近白，实际 {:?}",
        visuals.panel_fill
    );
    assert!(
        luminance(visuals.window_fill) > 0.9,
        "窗口底色应接近白，实际 {:?}",
        visuals.window_fill
    );
    // 深字配浅底：正文与弱化文字都必须比底色暗足够多
    assert!(
        luminance(LIGHT.text) < 0.25,
        "正文颜色过亮，深色底才有这种亮度"
    );
    assert!(luminance(LIGHT.muted) < 0.6, "次要文字颜色过亮");
    assert!(
        luminance(visuals.panel_fill) - luminance(LIGHT.text) > 0.6,
        "正文与面板底色的亮度差太小"
    );
}

#[test]
fn dark_shell_is_near_black_with_readable_text() {
    let ctx = egui::Context::default();
    apply_mode(&ctx, true);
    let visuals = ctx.style_of(egui::Theme::Dark).visuals.clone();
    assert!(visuals.dark_mode, "深色外壳必须走 Dark 视觉");
    assert!(
        luminance(DARK.chrome_bg) < 0.12,
        "深色面板底色不够暗，实际 {:?}",
        DARK.chrome_bg
    );
    // 亮字压暗底：亮度差同样要 > 0.6，否则和浅色一样糊
    assert!(
        luminance(DARK.text) - luminance(DARK.chrome_bg) > 0.6,
        "深色主题下正文与底色的亮度差太小"
    );
    assert!(
        luminance(DARK.muted) - luminance(DARK.chrome_bg) > 0.25,
        "深色主题下次要文字太暗"
    );
    // 深色里强调色要更亮，白字才压得住
    assert!(luminance(DARK.accent) > luminance(LIGHT.accent));
    assert_eq!(visuals.widgets.hovered.weak_bg_fill, DARK.menu_hover_bg);
}

#[test]
fn menu_hover_is_clearly_visible_in_both_themes() {
    for (name, p, dark_theme) in [("浅色", LIGHT, false), ("深色", DARK, true)] {
        // 悬停底色与三种底色的亮度差都要 > 0.06
        for base in [p.surface, p.bar_bg, p.chrome_bg] {
            let delta = (luminance(base) - luminance(p.menu_hover_bg)).abs();
            assert!(
                delta > 0.06,
                "{name}：菜单悬停底色与底色的亮度差只有 {delta:.3}"
            );
        }
        // 悬停文字与悬停底的亮度差 > 0.45
        let text_delta = (luminance(p.menu_hover_bg) - luminance(p.menu_hover_text)).abs();
        assert!(
            text_delta > 0.45,
            "{name}：悬停文字与悬停底色的亮度差 {text_delta:.3} 太小"
        );
        // 强调竖条要比悬停底更"跳"：浅色里更深，深色里更亮
        let edge_delta = luminance(p.menu_hover_edge) - luminance(p.menu_hover_bg);
        assert!(
            if dark_theme {
                edge_delta > 0.15
            } else {
                edge_delta < -0.2
            },
            "{name}：竖条与悬停底色的对比不够，实际 {edge_delta:.3}"
        );
        // 通用悬停要够厚：浅色与深色都靠 alpha ≥ 30
        assert!(
            p.hover_bg.a() >= 30,
            "{name}：通用悬停底色太淡（alpha={}）",
            p.hover_bg.a()
        );
    }
}

#[test]
fn apply_wires_hover_and_open_states_to_the_menu_colour() {
    for (dark_theme, palette) in [(false, LIGHT), (true, DARK)] {
        let ctx = egui::Context::default();
        apply_mode(&ctx, dark_theme);
        let theme = if dark_theme {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        let visuals = ctx.style_of(theme).visuals.clone();
        assert_eq!(visuals.widgets.hovered.weak_bg_fill, palette.menu_hover_bg);
        assert_eq!(visuals.widgets.open.weak_bg_fill, palette.menu_hover_bg);
        assert_eq!(
            visuals.widgets.hovered.fg_stroke.color,
            palette.menu_hover_text
        );
    }
}

#[test]
fn dark_mode_switch_only_touches_the_global_flag() {
    let _lock = theme_test_lock();
    // 全局开关默认是浅色；set_dark 只翻标志，不碰任何 egui 状态
    let before = dark();
    set_dark(true);
    assert!(dark());
    set_dark(before);
    assert_eq!(dark(), before);
}

#[test]
fn default_document_style_is_light() {
    let style = om_core::DocumentStyle::modern();
    let background = style
        .background
        .color
        .as_deref()
        .expect("默认外观必须有背景色");
    let fill = style.node.fill.as_deref().expect("默认外观必须有节点底色");
    assert_eq!(background.to_ascii_uppercase(), "#F6F8FB");
    assert_eq!(fill.to_ascii_uppercase(), "#FFFFFF");
    // 预设首项必须是浅色，深色玻璃仍可选
    let presets = om_core::DocumentStyle::presets();
    assert_eq!(presets[0].1, style);
    assert_eq!(presets[1].0, "深色玻璃");
    assert_eq!(
        presets[1].1.background.color.as_deref(),
        Some("#0D1117"),
        "深色玻璃预设应保留暗底"
    );
}
