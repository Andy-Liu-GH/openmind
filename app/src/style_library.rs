//! 自制主题库：把当前外观存成命名主题，下次直接一键套用。
//!
//! 落盘到 `%APPDATA%\OpenMind\themes.json`，与 `panels.json` 同一目录、同样的
//! "先写临时文件再替换"写法。默认只有 om-core 的四套内置预设，这里是增量：
//! 用户自己调出来的配色不必每次重调。
//!
//! 名字按去空白、忽略大小写去重，同名保存即覆盖；条数封顶 [`MAX_THEMES`]，
//! 到顶后新增直接挤掉最旧的一条，避免文件无限长大。

use crate::paths::config_directory;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// 名字长度上限：面板里一行放得下，也不至于撑破按钮。
pub(crate) const MAX_NAME_CHARS: usize = 24;
/// 最多保存多少套自制主题。
pub(crate) const MAX_THEMES: usize = 20;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub(crate) struct SavedTheme {
    pub(crate) name: String,
    pub(crate) style: om_core::DocumentStyle,
}

fn themes_path() -> PathBuf {
    config_directory().join("themes.json")
}

/// 读磁盘上的主题库；文件不存在、坏掉、或读到脏数据时退回空列表。
pub(crate) fn load() -> Vec<SavedTheme> {
    read_from(&themes_path())
}

pub(crate) fn save(themes: &[SavedTheme]) {
    write_to(&themes_path(), themes);
}

pub(crate) fn read_from(path: &Path) -> Vec<SavedTheme> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(mut list) = serde_json::from_slice::<Vec<SavedTheme>>(&bytes) else {
        return Vec::new();
    };
    list.retain(|theme| clean_name(&theme.name).is_some());
    list.truncate(MAX_THEMES);
    list
}

pub(crate) fn write_to(path: &Path, themes: &[SavedTheme]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(bytes) = serde_json::to_vec_pretty(themes) else {
        return;
    };
    let temporary = path.with_extension("json.tmp");
    if std::fs::write(&temporary, bytes).is_ok() {
        let _ = std::fs::rename(&temporary, path);
    }
}

/// 名字收口：去掉首尾空白，空名不可用，超长截断到 [`MAX_NAME_CHARS`] 个字符。
pub(crate) fn clean_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(MAX_NAME_CHARS).collect())
}

/// 保存一套主题：同名（忽略大小写）覆盖，超出上限时丢最旧的一条。
/// 返回是否真的写入了列表。
pub(crate) fn upsert(
    list: &mut Vec<SavedTheme>,
    raw_name: &str,
    style: &om_core::DocumentStyle,
) -> bool {
    let Some(name) = clean_name(raw_name) else {
        return false;
    };
    let existing = list
        .iter()
        .position(|theme| theme.name.eq_ignore_ascii_case(&name));
    if let Some(index) = existing {
        list[index].name = name;
        list[index].style = style.clone();
        return true;
    }
    if list.len() >= MAX_THEMES {
        list.remove(0);
    }
    list.push(SavedTheme {
        name,
        style: style.clone(),
    });
    true
}

/// 删掉一条，返回是否命中。
pub(crate) fn remove(list: &mut Vec<SavedTheme>, name: &str) -> bool {
    let Some(index) = list
        .iter()
        .position(|theme| theme.name.eq_ignore_ascii_case(name.trim()))
    else {
        return false;
    };
    list.remove(index);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str, color: &str) -> SavedTheme {
        let mut style = om_core::DocumentStyle::modern();
        style.node.fill = Some(color.to_owned());
        SavedTheme {
            name: name.to_owned(),
            style,
        }
    }

    #[test]
    fn upsert_overwrites_same_name_case_insensitively() {
        let mut list = Vec::new();
        assert!(upsert(
            &mut list,
            "  夜航  ",
            &om_core::DocumentStyle::midnight()
        ));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "夜航");
        // 同名不同大小写、带空白：覆盖而不是追加
        assert!(upsert(&mut list, "夜航 ", &om_core::DocumentStyle::paper()));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].style, om_core::DocumentStyle::paper());
    }

    #[test]
    fn empty_and_overlong_names_are_handled() {
        let mut list = Vec::new();
        assert!(!upsert(&mut list, "   ", &om_core::DocumentStyle::modern()));
        assert!(list.is_empty());
        let long = "长".repeat(MAX_NAME_CHARS + 8);
        assert!(upsert(&mut list, &long, &om_core::DocumentStyle::modern()));
        assert_eq!(list[0].name.chars().count(), MAX_NAME_CHARS);
    }

    #[test]
    fn list_is_capped_and_oldest_theme_is_dropped() {
        let mut list = Vec::new();
        for index in 0..(MAX_THEMES + 3) {
            upsert(
                &mut list,
                &format!("主题{index}"),
                &om_core::DocumentStyle::modern(),
            );
        }
        assert_eq!(list.len(), MAX_THEMES);
        assert_eq!(list[0].name, "主题3");
        assert_eq!(list[MAX_THEMES - 1].name, format!("主题{}", MAX_THEMES + 2));
    }

    #[test]
    fn remove_hits_by_name_and_ignores_case() {
        let mut list = vec![sample("Aurora", "#111111"), sample("Paper", "#222222")];
        assert!(remove(&mut list, " aurora "));
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Paper");
        assert!(!remove(&mut list, "不存在"));
    }

    #[test]
    fn round_trip_through_file_preserves_styles() {
        let dir = std::env::temp_dir().join(format!("om-theme-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("themes.json");
        let list = vec![
            sample("夜航", "#0B1220"),
            SavedTheme {
                name: "纸感".to_owned(),
                style: om_core::DocumentStyle::paper(),
            },
        ];
        write_to(&path, &list);
        let back = read_from(&path);
        assert_eq!(back, list);
        // 坏文件：整库退回空列表，不让面板崩
        std::fs::write(&path, b"not json").unwrap();
        assert!(read_from(&path).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
