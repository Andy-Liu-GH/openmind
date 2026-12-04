//! 目录约定与文件对话框过滤器：自动保存、历史快照、最近文件、首次保存路径。

use crate::i18n::t;
use crate::window::AUTOSAVE_KEY_UNTITLED;
use om_platform::FileFilter;
use std::path::{Path, PathBuf};
/// 默认自动保存目录：`%LOCALAPPDATA%\OpenMind\autosave`，取不到时退回当前目录。
pub(crate) fn autosave_directory() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(|base| {
            std::path::PathBuf::from(base)
                .join("OpenMind")
                .join("autosave")
        })
        .unwrap_or_else(|| std::path::PathBuf::from("autosave"))
}

/// 版本历史快照目录（批5）：`%APPDATA%\OpenMind\history\<文档键>`。
pub(crate) fn history_directory() -> PathBuf {
    config_directory().join("history")
}

/// 今天的日期串 `YYYY-MM-DD`（UTC，用于到期提醒比较）。
pub(crate) fn today_string() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|delta| delta.as_millis() as u64)
        .unwrap_or(0);
    format_unix_ms(now)[..10].to_owned()
}

/// unix 毫秒转 UTC 日历串 `YYYY-MM-DD HH:MM:SS`（不引时间依赖）。
pub(crate) fn format_unix_ms(ms: u64) -> String {
    let secs = (ms / 1000) as i64;
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400) as u32;
    let hour = tod / 3600;
    let minute = tod % 3600 / 60;
    let second = tod % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// Hinnant 公历算法的逆运算：`(年, 月, 日)` → 距 1970-01-01 的天数。
pub(crate) fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year } as i64;
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Hinnant 公历算法：从 1970-01-01 的天数还原 (年, 月, 日)。
pub(crate) fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let h = if z >= 0 { z } else { z - 146096 } / 146097;
    let ddo = z - h * 146097;
    let yno = (ddo - ddo / 1460 + ddo / 36524 - ddo / 146096) / 365;
    let y = yno + h * 400;
    let doy = ddo - (365 * yno + yno / 4 - yno / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

/// 配置目录（最近文件等）：`%APPDATA%\OpenMind`，退回 `%LOCALAPPDATA%` 或当前目录。
pub(crate) fn config_directory() -> PathBuf {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(|base| PathBuf::from(base).join("OpenMind"))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 首次保存的默认目录：`<用户>\Documents\OpenMind`。
pub(crate) fn documents_directory() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(|base| PathBuf::from(base).join("Documents").join("OpenMind"))
        .unwrap_or_else(config_directory)
}

/// 自动保存键：有保存路径时按文件名区分，未命名文档固定为 `untitled`。
pub(crate) fn autosave_key(path: Option<&Path>) -> String {
    path.and_then(|path| path.file_stem())
        .map(|stem| om_io::sanitize_file_stem(&stem.to_string_lossy()))
        .unwrap_or_else(|| AUTOSAVE_KEY_UNTITLED.to_owned())
}

pub(crate) fn document_filters() -> Vec<FileFilter> {
    vec![
        FileFilter::new(t("OpenMind 文档 (*.omd)"), "*.omd"),
        FileFilter::new(t("OpenMind 旧版文档 (*.omind)"), "*.omind"),
        FileFilter::new("JSON (*.json)", "*.json"),
        FileFilter::new(t("所有文件 (*.*)"), "*.*"),
    ]
}

/// 导入支持的外部格式（M07-05/07/08，M13-06）。
pub(crate) fn import_filters() -> Vec<FileFilter> {
    vec![
        FileFilter::new(
            t("可导入文件 (*.md;*.markdown;*.opml;*.xmind;*.mm;*.mmd)"),
            "*.md;*.markdown;*.opml;*.xmind;*.mm;*.mmd",
        ),
        FileFilter::new("Markdown (*.md;*.markdown)", "*.md;*.markdown"),
        FileFilter::new("OPML (*.opml)", "*.opml"),
        FileFilter::new("XMind (*.xmind)", "*.xmind"),
        FileFilter::new("FreeMind (*.mm;*.mmd)", "*.mm;*.mmd"),
        FileFilter::new(t("所有文件 (*.*)"), "*.*"),
    ]
}
