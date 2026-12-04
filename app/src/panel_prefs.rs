//! 外壳面板尺寸记忆：大纲侧栏的宽度随拖动变化，退出时落盘、下次启动恢复。
//!
//! 只存"用户手动调过"的尺寸，默认值仍由 `outline::SIDEBAR_WIDTH` 提供；
//! 读到的值一律按上下限收口，避免手改配置文件把画布挤没。

use crate::outline::SIDEBAR_WIDTH;
use crate::paths::config_directory;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// 太窄放不下缩进与标题，太宽就只剩一条画布缝。
pub(crate) const OUTLINE_MIN_WIDTH: f32 = 200.0;
pub(crate) const OUTLINE_MAX_WIDTH: f32 = 520.0;

/// 样式面板停靠右侧，收窄了控件会挤成竖排，所以下限比大纲高。
pub(crate) const APPEARANCE_MIN_WIDTH: f32 = 320.0;
pub(crate) const APPEARANCE_MAX_WIDTH: f32 = 640.0;
pub(crate) const APPEARANCE_DEFAULT_WIDTH: f32 = 384.0;

fn default_appearance_width() -> f32 {
    APPEARANCE_DEFAULT_WIDTH
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(crate) struct PanelPrefs {
    pub(crate) outline_width: f32,
    /// 老版本 `panels.json` 里没有这一项，缺省按默认宽度补齐
    #[serde(default = "default_appearance_width")]
    pub(crate) appearance_width: f32,
    /// 深色外壳开关：老版本没有这一项，缺省浅色
    #[serde(default)]
    pub(crate) dark_shell: bool,
    /// 新建文档的画布是否跟随外壳：深色外壳下新文档直接用深色画布
    #[serde(default = "default_true")]
    pub(crate) canvas_follows_shell: bool,
}

impl Default for PanelPrefs {
    fn default() -> Self {
        Self {
            outline_width: SIDEBAR_WIDTH,
            appearance_width: APPEARANCE_DEFAULT_WIDTH,
            dark_shell: false,
            canvas_follows_shell: true,
        }
    }
}

impl PanelPrefs {
    /// 收口到合法区间；顺带挡掉 NaN / 负数这类手改出来的脏值。
    pub(crate) fn clamped(mut self) -> Self {
        self.outline_width = if self.outline_width.is_finite() {
            self.outline_width
                .clamp(OUTLINE_MIN_WIDTH, OUTLINE_MAX_WIDTH)
        } else {
            SIDEBAR_WIDTH
        };
        self.appearance_width = if self.appearance_width.is_finite() {
            self.appearance_width
                .clamp(APPEARANCE_MIN_WIDTH, APPEARANCE_MAX_WIDTH)
        } else {
            APPEARANCE_DEFAULT_WIDTH
        };
        self
    }
}

fn prefs_path() -> PathBuf {
    config_directory().join("panels.json")
}

pub(crate) fn load_prefs() -> PanelPrefs {
    let Some(bytes) = std::fs::read(prefs_path()).ok() else {
        return PanelPrefs::default();
    };
    serde_json::from_slice::<PanelPrefs>(&bytes)
        .map(PanelPrefs::clamped)
        .unwrap_or_default()
}

fn default_true() -> bool {
    true
}

/// 新建文档的画布是否随外壳走（深色外壳 → 深色画布）。
pub(crate) fn canvas_follows_shell() -> bool {
    load_prefs().canvas_follows_shell
}

/// 新文档该用的画布样式：跟随开关打开且外壳是深色时给深色玻璃，否则用默认浅色。
pub(crate) fn shell_canvas_style() -> Option<om_core::DocumentStyle> {
    canvas_style_for(crate::ui_theme::dark(), canvas_follows_shell())
}

/// 纯判定：把"外壳深浅"和"跟随开关"两个输入摊开，方便测试与复用。
pub(crate) fn canvas_style_for(shell_dark: bool, follow: bool) -> Option<om_core::DocumentStyle> {
    (shell_dark && follow).then(om_core::DocumentStyle::glass_dark)
}

pub(crate) fn set_canvas_follows_shell(on: bool) {
    let mut prefs = load_prefs();
    prefs.canvas_follows_shell = on;
    // 顺带把当前主题写进去，免得这次保存把 dark_shell 退回旧值
    prefs.dark_shell = crate::ui_theme::dark();
    save_prefs(&prefs);
}

/// 退出时落盘两个侧栏的宽度；其余浮层尺寸与开关项原样保留。
pub(crate) fn save_panel_widths(outline_width: f32, appearance_width: f32) {
    let mut prefs = load_prefs();
    prefs.outline_width = outline_width;
    prefs.appearance_width = appearance_width;
    prefs.dark_shell = crate::ui_theme::dark();
    save_prefs(&prefs);
}

pub(crate) fn save_prefs(prefs: &PanelPrefs) {
    let path = prefs_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(bytes) = serde_json::to_vec_pretty(&prefs.clamped()) else {
        return;
    };
    // 与窗口位置同样的"先临时文件再替换"，避免写一半被杀读不到
    let temporary = path.with_extension("json.tmp");
    if std::fs::write(&temporary, bytes).is_ok() {
        let _ = std::fs::rename(&temporary, &path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_is_clamped_into_range() {
        let narrow = PanelPrefs {
            outline_width: 40.0,
            ..PanelPrefs::default()
        }
        .clamped();
        assert_eq!(narrow.outline_width, OUTLINE_MIN_WIDTH);
        let wide = PanelPrefs {
            outline_width: 5000.0,
            ..PanelPrefs::default()
        }
        .clamped();
        assert_eq!(wide.outline_width, OUTLINE_MAX_WIDTH);
        let broken = PanelPrefs {
            outline_width: f32::NAN,
            ..PanelPrefs::default()
        }
        .clamped();
        assert_eq!(broken.outline_width, SIDEBAR_WIDTH);
        assert!((PanelPrefs::default().clamped().outline_width - SIDEBAR_WIDTH).abs() < 0.01);
    }

    #[test]
    fn appearance_width_is_clamped_and_defaults_when_missing() {
        let narrow = PanelPrefs {
            appearance_width: 120.0,
            ..PanelPrefs::default()
        }
        .clamped();
        assert_eq!(narrow.appearance_width, APPEARANCE_MIN_WIDTH);
        let wide = PanelPrefs {
            appearance_width: 4000.0,
            ..PanelPrefs::default()
        }
        .clamped();
        assert_eq!(wide.appearance_width, APPEARANCE_MAX_WIDTH);
        let broken = PanelPrefs {
            appearance_width: f32::NAN,
            ..PanelPrefs::default()
        }
        .clamped();
        assert_eq!(broken.appearance_width, APPEARANCE_DEFAULT_WIDTH);
        // 旧版 panels.json 只有大纲宽度：反序列化后样式面板宽度取默认值
        let legacy: PanelPrefs = serde_json::from_str(r#"{"outline_width":300.0}"#).unwrap();
        assert_eq!(legacy.appearance_width, APPEARANCE_DEFAULT_WIDTH);
    }

    #[test]
    fn canvas_follows_shell_defaults_on_and_follows_the_theme() {
        // 老配置文件没有这一项：缺省跟随外壳
        let legacy: PanelPrefs = serde_json::from_str(r#"{"outline_width":300.0}"#).unwrap();
        assert!(legacy.canvas_follows_shell);
        // 浅色外壳 + 跟随 → 新文档不出额外样式，走 om-core 的默认浅色
        assert!(canvas_style_for(false, true).is_none());
        // 深色外壳 + 跟随 → 新文档直接深色玻璃
        assert_eq!(
            canvas_style_for(true, true),
            Some(om_core::DocumentStyle::glass_dark())
        );
        // 关掉跟随：外壳再怎么变，画布都还是文档自己的浅色默认
        assert!(canvas_style_for(true, false).is_none());
    }
}
