//! 双击默认进入窗口；离屏冒烟需显式传 `--smoke`，导出走 `--export-png`。
//! 发布构建不弹控制台窗口；smoke 与导出仍可通过管道拿到 stdout。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
// 冒烟报告是一个几十项的 json!，默认 128 层宏展开不够用
#![recursion_limit = "512"]

use om_app::{Key, MindMapApp};
use om_core::{CoreError, DocumentEditor};
use om_render::{RenderOptions, Renderer};
use om_text::spawn_system_font_loader;
use serde_json::json;
use std::error::Error;
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

mod cli;
mod instance;

use cli::*;
use instance::*;

/// 单实例名；监听端口由它哈希得到。
const INSTANCE_NAME: &str = "OpenMind.Desktop";
/// 旧实例超过这个时间还没有窗口，视为卡死，收到新进程请求后让位。
const STALE_INSTANCE: Duration = Duration::from_secs(15);
/// 等待已有实例就绪的上限；超时则自己开窗，不阻塞用户。
const FORWARD_TIMEOUT: Duration = Duration::from_secs(2);

fn main() {
    install_panic_log();
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    om_platform::logging::log(format!("启动参数: {arguments:?}"));
    // MCP 服务：stdout 被客户端占用，不能开窗、不能被单实例通道接管
    if arguments.iter().any(|argument| argument == "--mcp") {
        if let Err(error) = om_mcp::run_stdio() {
            eprintln!("MCP 服务失败: {error}");
            std::process::exit(1);
        }
        return;
    }
    if arguments
        .iter()
        .any(|argument| argument == "--register-association")
    {
        register_association(false);
        return;
    }
    if arguments
        .iter()
        .any(|argument| argument == "--unregister-association")
    {
        register_association(true);
        return;
    }
    if let Some(position) = arguments.iter().position(|argument| argument == "--window") {
        // `om-app --window [文件]`：带文件时直接打开，作为文件关联与命令行入口
        let initial = arguments[position + 1..]
            .iter()
            .find(|argument| !argument.starts_with("--"))
            .map(PathBuf::from);
        launch_window(initial);
        return;
    }
    if let Some(position) = arguments
        .iter()
        .position(|argument| argument == "--export-png")
    {
        if let Err(error) = export_png(&arguments[position + 1..]) {
            eprintln!("导出 PNG 失败: {error}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(position) = arguments
        .iter()
        .position(|argument| argument == "--export-pdf")
    {
        if let Err(error) = export_pdf(&arguments[position + 1..]) {
            eprintln!("导出 PDF 失败: {error}");
            std::process::exit(1);
        }
        return;
    }
    // 离屏自检只在显式传参时运行，避免双击 exe 只跑冒烟看不到界面
    if arguments.iter().any(|argument| argument == "--smoke") {
        if let Err(error) = run() {
            eprintln!("B1 smoke 失败: {error}");
            std::process::exit(1);
        }
        return;
    }
    // 大文档压测：构建 N 个节点并测量布局/渲染/存取耗时，只在显式传参时运行
    if let Some(position) = arguments.iter().position(|argument| argument == "--stress") {
        let nodes = arguments
            .get(position + 1)
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(20_000);
        let gate = arguments.iter().any(|argument| argument == "--stress-gate");
        if let Err(error) = stress(nodes, gate) {
            eprintln!("压测失败: {error}");
            std::process::exit(1);
        }
        return;
    }
    // 双击 / 无参数：直接进窗口；带文件路径时按「用 OpenMind 打开」处理
    let initial = arguments
        .iter()
        .find(|argument| !argument.starts_with("--"))
        .map(PathBuf::from);
    launch_window(initial);
}
