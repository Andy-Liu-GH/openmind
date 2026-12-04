//! MCP 服务的运行日志。
//!
//! 客户端拉起的 stdio 子进程看不到输出，出问题时只能靠文件：写到
//! `%LOCALAPPDATA%\OpenMind\mcp.log`，单文件超过 4 MB 轮转一次 `.1`。
//! 只记方法名、耗时、结果状态，**不记参数内容**——工具参数里有文件路径和口令。

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 4 * 1024 * 1024;

static WRITER: Mutex<()> = Mutex::new(());

fn log_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("OpenMind").join("mcp.log"))
}

fn timestamp() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    millis.to_string()
}

fn rotate(path: &PathBuf) {
    let oversized = std::fs::metadata(path)
        .map(|meta| meta.len() > MAX_BYTES)
        .unwrap_or(false);
    if oversized {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
}

/// 追加一行日志。任何失败都吞掉——日志不能影响服务本身。
pub fn record(kind: &str, detail: &str) {
    let Some(path) = log_path() else {
        return;
    };
    let Ok(_guard) = WRITER.lock() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    rotate(&path);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{}] {kind}: {detail}", timestamp());
    }
}

/// 日志文件的绝对路径，供 `openmind_info` / 说明文档提示用户去哪儿找。
pub fn location() -> String {
    log_path()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "（无法确定日志目录）".to_owned())
}
