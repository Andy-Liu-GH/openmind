//! 平台相关能力。整个 workspace 里只有这个 crate 允许按目标系统分支，
//! 其余 crate 保持与平台无关。
//!
//! 当前提供原生文件对话框（M07-01/M07-03）、单实例互斥/传参（M12-02）、
//! 文件类型关联（M12-05）与启动日志。

pub mod associations;
pub mod dialogs;
pub mod logging;
pub mod single_instance;

pub use dialogs::FileFilter;
