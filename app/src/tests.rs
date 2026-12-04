//! 应用层行为测试入口：按「结构编辑 / 文件与导出 / 视图与样式」分三组，各自成篇。

use super::*;
use std::path::Path;

mod files;
mod invariants;
mod layout;
mod panels;
mod topics;
mod views;

/// 测试用临时目录：每例一个唯一名字，用完交给系统回收。
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("OpenMindTest-{label}-{stamp}"));
        std::fs::create_dir_all(&path).expect("建临时目录");
        Self { path }
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

// 测试跑完就删：早先没有 Drop，反复跑测试会在 %TEMP% 里留下成百个空目录
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}
