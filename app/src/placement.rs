//! 窗口位置记忆：启动恢复、关闭落盘，坐标不在屏幕上时丢弃位置只恢复大小。

use crate::paths::config_directory;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use winit::event_loop::ActiveEventLoop;
/// 窗口位置/大小/最大化状态，启动时恢复，关闭时落盘。
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub(crate) struct WindowPlacement {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) maximized: bool,
}

impl Default for WindowPlacement {
    fn default() -> Self {
        Self {
            x: 120,
            y: 80,
            width: 1400,
            height: 900,
            maximized: false,
        }
    }
}

pub(crate) fn placement_path() -> PathBuf {
    config_directory().join("window.json")
}

pub(crate) fn load_placement() -> Option<WindowPlacement> {
    let bytes = std::fs::read(placement_path()).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub(crate) fn save_placement(placement: &WindowPlacement) {
    let path = placement_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let Ok(bytes) = serde_json::to_vec_pretty(placement) else {
        return;
    };
    // 先写临时文件再替换，避免进程在写一半时被杀导致下次启动读不到
    let temporary = path.with_extension("json.tmp");
    if std::fs::write(&temporary, bytes).is_ok() {
        let _ = std::fs::rename(&temporary, &path);
    }
}

/// 存的坐标必须在某块屏幕里露出来，否则丢弃位置只恢复大小。
pub(crate) fn placement_on_screen(
    placement: &WindowPlacement,
    event_loop: &ActiveEventLoop,
) -> bool {
    event_loop.available_monitors().any(|monitor| {
        let origin = monitor.position();
        let size = monitor.size();
        let right = origin.x + size.width as i32;
        let bottom = origin.y + size.height as i32;
        placement.x + 80 > origin.x
            && placement.x < right - 80
            && placement.y + 40 > origin.y
            && placement.y < bottom - 40
    })
}
