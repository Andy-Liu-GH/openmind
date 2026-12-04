//! 启动日志：发布版窗口进程没有控制台，双击后如果窗口没起来，
//! 只能在本地文件里留下「走到哪一步、失败原因」的痕迹。
//!
//! 路径固定为 `%LOCALAPPDATA%\OpenMind\openmind.log`，取不到时退回临时目录。
//! 写盘失败一律忽略：日志不能反过来影响启动。

use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn log_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("OpenMind")
        .join("openmind.log")
}

/// 单文件上限 2 MB；超过后改名成 `openmind.log.1`，只保留一份旧的。
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;

/// 追加一行带时间戳（Unix 秒）的日志。
pub fn log(message: impl AsRef<str>) {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    let path = log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(metadata) = std::fs::metadata(&path) {
        if metadata.len() > MAX_LOG_BYTES {
            let _ = std::fs::rename(&path, path.with_extension("log.1"));
        }
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "[{seconds}] {}", message.as_ref());
    }
}
