//! 双击默认进入窗口；离屏冒烟需显式传 `--smoke`，导出走 `--export-png`。
//! 发布构建不弹控制台窗口；smoke 与导出仍可通过管道拿到 stdout。
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use om_app::{Key, MindMapApp};
use om_core::{CoreError, DocumentEditor};
use om_render::{RenderOptions, Renderer};
use om_text::spawn_system_font_loader;
use serde_json::json;
use std::error::Error;
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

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
        if let Err(error) = stress(nodes) {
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

/// 发布版没有控制台，panic 默认只会消失；先把 panic 记进启动日志，再走默认处理。
fn install_panic_log() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        om_platform::logging::log(format!("panic: {info}"));
        default_hook(info);
    }));
}

/// `om-app --register-association` / `--unregister-association`：
/// 在当前用户下把 `.omind` 挂到本程序，无需管理员权限。
fn register_association(remove: bool) {
    let extension = ".omind";
    let prog_id = "OpenMind.Document";
    if remove {
        match om_platform::associations::unregister(extension, prog_id) {
            Ok(()) => println!("已移除 {extension} 文件关联"),
            Err(error) => eprintln!("移除文件关联失败: {error}"),
        }
        return;
    }
    let exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("取不到程序路径: {error}");
            return;
        }
    };
    let directory = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(|base| PathBuf::from(base).join("OpenMind"))
        .unwrap_or_else(|| PathBuf::from("."));
    if let Err(error) = std::fs::create_dir_all(&directory) {
        eprintln!("创建配置目录失败: {error}");
        return;
    }
    let icon = directory.join("openmind.ico");
    if let Err(error) = std::fs::write(&icon, om_app::icon::ico()) {
        eprintln!("写入图标失败: {error}");
        return;
    }
    let command = format!("\"{}\" --window \"%1\"", exe.display());
    let association = om_platform::associations::Association {
        extension,
        prog_id,
        description: "OpenMind 思维导图",
        command: &command,
        icon: &icon.to_string_lossy(),
    };
    match om_platform::associations::register(&association) {
        Ok(()) => println!("已注册 {extension} 文件关联（双击打开）"),
        Err(error) => eprintln!("注册文件关联失败: {error}"),
    }
}

/// `om-app --export-png <输入> [输出] [--width 1600] [--height 1000] [--scale 2] [--transparent]`
fn export_png(arguments: &[String]) -> Result<(), Box<dyn Error>> {
    let mut transparent = false;
    let mut width = 1600u32;
    let mut height = 1000u32;
    let mut scale = 1.0f32;
    let mut positional = Vec::new();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--transparent" => transparent = true,
            "--width" => {
                width = arguments
                    .next()
                    .ok_or("--width 缺少数值")?
                    .parse()
                    .map_err(|_| "--width 需要正整数")?;
            }
            "--height" => {
                height = arguments
                    .next()
                    .ok_or("--height 缺少数值")?
                    .parse()
                    .map_err(|_| "--height 需要正整数")?;
            }
            "--scale" => {
                scale = arguments
                    .next()
                    .ok_or("--scale 缺少数值")?
                    .parse()
                    .map_err(|_| "--scale 需要正数")?;
            }
            other if other.starts_with("--") => return Err(format!("未知参数 {other}").into()),
            _ => positional.push(argument.as_str()),
        }
    }
    if scale <= 0.0 {
        return Err("--scale 需要正数".into());
    }
    let input = positional
        .first()
        .ok_or("用法: om-app --export-png <输入.omind> [输出.png]")?;
    let output = positional
        .get(1)
        .map(|value| value.to_string())
        .unwrap_or_else(|| format!("{}.png", input.trim_end_matches(".omind")));

    let loaded = om_io::load_document(input)?;
    let mut text = om_text::TextEngine::new_embedded();
    let layout = om_layout::layout_right_tree(
        &loaded.document,
        &mut text,
        om_layout::LayoutConfig::default(),
    );
    let mut renderer = Renderer::new()?;
    let rendered = renderer.render_scaled(
        &loaded.document,
        &layout,
        &mut text,
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: None,
            width,
            height,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent,
            scale,
            theme: om_render::Theme::default(),
        },
        scale,
    )?;
    rendered.save_png(&output)?;
    let opaque = rendered
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 200)
        .count();
    println!(
        "已导出 {output}（{}x{}，{} 节点，不透明像素 {opaque}，透明背景={transparent}，倍率 {scale}x）",
        rendered.width,
        rendered.height,
        loaded.document.topic_count()
    );
    Ok(())
}

/// `om-app --export-pdf <输入> [输出.pdf]`
fn export_pdf(arguments: &[String]) -> Result<(), Box<dyn Error>> {
    let positional: Vec<&str> = arguments
        .iter()
        .map(String::as_str)
        .filter(|argument| !argument.starts_with("--"))
        .collect();
    let input = positional
        .first()
        .ok_or("用法: om-app --export-pdf <输入.omind> [输出.pdf]")?;
    let output = positional
        .get(1)
        .map(|value| value.to_string())
        .unwrap_or_else(|| format!("{}.pdf", input.trim_end_matches(".omind")));

    let loaded = om_io::load_document(input)?;
    let mut text = om_text::TextEngine::new_embedded();
    let layout = om_layout::layout_right_tree(
        &loaded.document,
        &mut text,
        om_layout::LayoutConfig::default(),
    );
    let export = om_export::export_pdf_file(
        &output,
        &loaded.document,
        &layout,
        &mut text,
        om_export::PdfOptions::default(),
    )?;
    println!(
        "已导出 {output}（页面 {:.0}x{:.0}，{} 节点，{} 字形 / {} 曲线，{} 字节）",
        export.page_width,
        export.page_height,
        loaded.document.topic_count(),
        export.glyph_count,
        export.curve_count,
        export.bytes.len()
    );
    Ok(())
}

/// 启动窗口。已有实例在运行时把文件转发过去并退出（M12-02）。
fn launch_window(initial: Option<PathBuf>) {
    match om_platform::single_instance::Instance::acquire_with_takeover(
        INSTANCE_NAME,
        STALE_INSTANCE,
    ) {
        Ok(Some(instance)) => {
            om_platform::logging::log("获得实例名，作为主实例开窗");
            run_window(initial, Some(instance));
        }
        Ok(None) => wait_for_existing_instance(initial),
        Err(error) => {
            om_platform::logging::log(format!("单实例检查失败，按独立实例启动: {error}"));
            eprintln!("单实例检查失败，按独立实例启动: {error}");
            run_window(initial, None);
        }
    }
}

/// 实例名已被占用：窗口就绪就转发请求，正在启动就稍等，
/// 无窗口或长时间无响应则接管并自己开窗，避免「双击没反应」。
fn wait_for_existing_instance(initial: Option<PathBuf>) {
    use om_platform::single_instance::{
        forward_open_request_detailed, has_visible_window_with_title_containing,
        process_has_visible_window, ForwardOutcome, Instance,
    };
    om_platform::logging::log("实例名已被占用，尝试把打开请求转交给已有窗口");
    let deadline = Instant::now() + FORWARD_TIMEOUT;
    loop {
        match forward_open_request_detailed(INSTANCE_NAME, initial.as_deref()) {
            Ok((ForwardOutcome::Delivered, peer)) => {
                // 对端回了「就绪」但实际没有可见窗口（窗口已销毁、只剩监听线程）：
                // 不能再把启动请求交给它，直接开一个独立窗口。
                // 旧版回执没有 PID 时，用「本机是否存在 OpenMind 窗口」兜底判断。
                let windowless = match peer {
                    Some(pid) => !process_has_visible_window(pid),
                    None => !has_visible_window_with_title_containing("— OpenMind"),
                };
                if windowless {
                    om_platform::logging::log("对端无可见窗口，按独立窗口启动");
                    run_window(initial, None);
                    return;
                }
                om_platform::logging::log("请求已转交给正在运行的窗口，本进程退出");
                println!("已转交给正在运行的 OpenMind 窗口");
                return;
            }
            Ok((ForwardOutcome::Pending, _)) => {}
            Ok((ForwardOutcome::Absent, _)) | Err(_) => {
                // 旧实例已失效或根本没在监听：尝试重新拿到实例名
                if let Ok(Some(instance)) =
                    Instance::acquire_with_takeover(INSTANCE_NAME, STALE_INSTANCE)
                {
                    om_platform::logging::log("旧实例已让位，接管实例名并开窗");
                    run_window(initial, Some(instance));
                    return;
                }
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    // 实例名仍被占用：不阻塞用户，直接开一个独立窗口
    om_platform::logging::log("已有实例无响应，按独立窗口启动");
    run_window(initial, None);
}

fn run_window(initial: Option<PathBuf>, instance: Option<om_platform::single_instance::Instance>) {
    om_platform::logging::log(format!(
        "进入窗口模式（主实例={}，初始文件={:?}）",
        instance.is_some(),
        initial
    ));
    if let Err(error) = om_app::window::run(initial, instance) {
        om_platform::logging::log(format!("窗口模式失败: {error}"));
        eprintln!("窗口模式失败: {error}");
        std::process::exit(1);
    }
}

/// 大文档压测（M13-07）：构建 N 节点文档，测量布局、GPU 渲染、存盘与读取耗时。
///
/// 只在 `--stress [节点数]` 时运行，默认 2 万节点；结果以 JSON 打到 stdout，
/// 便于和 CI/交付说明里的数据对齐。
fn stress(nodes: usize) -> Result<(), Box<dyn Error>> {
    let nodes = nodes.max(2);
    let branches = 200usize.min(nodes - 1);
    let per_branch = (nodes - 1) / branches;

    let build_start = Instant::now();
    let mut editor = DocumentEditor::new("压测根节点");
    let root = editor.document().root();
    let mut made = 1usize;
    for branch in 0..branches {
        if made >= nodes {
            break;
        }
        let branch_id = editor.insert_topic(root, format!("分支 {branch}"))?;
        made += 1;
        for leaf in 0..per_branch {
            if made >= nodes {
                break;
            }
            editor.insert_topic(branch_id, format!("子节点 {branch}-{leaf} 的中文标题"))?;
            made += 1;
        }
    }
    let build_ms = build_start.elapsed().as_secs_f64() * 1000.0;
    let document = editor.document().clone();
    let topic_count = document.topic_count();

    let mut app = MindMapApp::from_document(document.clone());
    let layout_start = Instant::now();
    let layout = app.layout()?;
    let layout_ms = layout_start.elapsed().as_secs_f64() * 1000.0;

    let mut renderer = Renderer::new()?;
    let render_start = Instant::now();
    let output = renderer.render(
        &document,
        &layout,
        app.text_mut(),
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: None,
            width: 1600,
            height: 1000,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: false,
            scale: 1.0,
            theme: om_render::Theme::default(),
        },
    )?;
    let render_ms = render_start.elapsed().as_secs_f64() * 1000.0;

    let directory = std::env::temp_dir().join("openmind-stress");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(format!("stress-{nodes}.omind"));
    let save_start = Instant::now();
    let report = om_io::save_document(&path, &document)?;
    let save_ms = save_start.elapsed().as_secs_f64() * 1000.0;
    let load_start = Instant::now();
    let loaded = om_io::load_document(&path)?;
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
    let round_trip = loaded.document.topic_count() == topic_count;
    let _ = std::fs::remove_file(&path);

    let report = json!({
        "schema": "openmind.stress.v1",
        "requested_nodes": nodes,
        "topic_count": topic_count,
        "build_ms": build_ms,
        "layout_ms": layout_ms,
        "render_ms": render_ms,
        "render_internal_ms": output.stats.total_ms,
        "glyph_count": output.stats.glyph_instance_count,
        "image_instance_count": output.stats.image_instance_count,
        "node_instance_count": output.stats.visible_node_count,
        "edge_vertex_count": output.stats.edge_vertex_count,
        "bounds": [layout.bounds.x, layout.bounds.y, layout.bounds.width, layout.bounds.height],
        "file_bytes": report.bytes,
        "save_ms": save_ms,
        "load_ms": load_ms,
        "round_trip": round_trip,
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    println!(
        "压测: {} 节点，布局 {layout_ms:.1} ms，渲染 {render_ms:.1} ms，保存 {save_ms:.1} ms，读取 {load_ms:.1} ms",
        topic_count
    );
    if !round_trip {
        return Err("存盘往返节点数不一致".into());
    }
    Ok(())
}

fn run() -> Result<(), Box<dyn Error>> {
    let output_dir = std::env::args()
        .skip_while(|argument| argument != "--output-dir")
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/b1-smoke"));
    std::fs::create_dir_all(&output_dir)?;

    let started = Instant::now();
    let system_fonts = spawn_system_font_loader();
    let app_start = Instant::now();
    let mut app = MindMapApp::new("中心主题");
    let embedded_init_ms = app_start.elapsed().as_secs_f64() * 1000.0;
    let first_text_start = Instant::now();
    let first_text = app.text_mut().layout("首屏中文可用", 240.0);
    let first_text_ms = first_text_start.elapsed().as_secs_f64() * 1000.0;
    let first_text_ready_ms = started.elapsed().as_secs_f64() * 1000.0;
    if first_text.glyphs.is_empty() {
        return Err("embedded font produced no glyphs".into());
    }

    let mut key_samples = Vec::new();
    input(&mut app, "OpenMind 产品规划", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    press(&mut app, Key::Tab, &mut key_samples)?;
    input(&mut app, "目标", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    press(&mut app, Key::Tab, &mut key_samples)?;
    input(&mut app, "5000 节点流畅编辑", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    input(&mut app, "内置字体快速启动", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    press(&mut app, Key::FocusParent, &mut key_samples)?;
    press(&mut app, Key::Tab, &mut key_samples)?;
    input(&mut app, "离线与数据自主", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;

    let restored_topic = app.selected();
    let restored_title = app
        .document()
        .topic(restored_topic)
        .expect("selected exists")
        .title
        .clone();
    let count_before_delete = app.document().topic_count();
    press(&mut app, Key::Delete, &mut key_samples)?;
    let delete_removed_topic = app.document().topic(restored_topic).is_none();
    press(&mut app, Key::Undo, &mut key_samples)?;
    let undo_restored_topic = app
        .document()
        .topic(restored_topic)
        .is_some_and(|topic| topic.title == restored_title);

    let layout_start = Instant::now();
    let layout = app.layout()?;
    let layout_ms = layout_start.elapsed().as_secs_f64() * 1000.0;
    let document = app.document().clone();
    let renderer_start = Instant::now();
    let mut renderer = Renderer::new()?;
    let renderer_init_ms = renderer_start.elapsed().as_secs_f64() * 1000.0;
    let selected = app.selected();
    let output = renderer.render(
        &document,
        &layout,
        app.text_mut(),
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: Some(selected),
            width: 1400,
            height: 900,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: false,
            scale: 1.0,
            theme: om_render::Theme::default(),
        },
    )?;
    let png_path = output_dir.join("b1_smoke.png");
    output.save_png(&png_path)?;
    let non_background_ratio = output.non_background_pixel_ratio();

    // 透明背景导出（M08-01）：角落 alpha 归零，内容仍清晰可见
    let transparent = renderer.render(
        &document,
        &layout,
        app.text_mut(),
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: Some(selected),
            width: 1200,
            height: 800,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: true,
            scale: 1.0,
            theme: om_render::Theme::default(),
        },
    )?;
    let transparent_path = output_dir.join("b1_export_transparent.png");
    transparent.save_png(&transparent_path)?;
    let corner_clear = transparent.rgba[3] == 0;
    let transparent_opaque_pixels = transparent
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 200)
        .count();

    // 高倍率导出（M08-01）：3x 下 900x700 → 2700x2100，超过单瓦片 2048，必须分块拼接
    // 视图放大到 2 倍，让内容跨过瓦片边界，才能真正验证第二块也画了东西
    let export_view = om_layout::ViewState::new(
        2.0,
        [
            layout.bounds.x * 3.0 + layout.bounds.width * 1.5,
            layout.bounds.y * 3.0 + layout.bounds.height * 1.5,
        ],
    );
    let export_3x = renderer.render_scaled(
        &document,
        &layout,
        app.text_mut(),
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: None,
            width: 900,
            height: 700,
            view: Some(export_view),
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: false,
            scale: 3.0,
            theme: om_render::Theme::default(),
        },
        3.0,
    )?;
    let export_3x_path = output_dir.join("b1_export_3x.png");
    export_3x.save_png(&export_3x_path)?;
    let export_3x_size_ok = export_3x.width == 2700 && export_3x.height == 2100;
    let export_3x_content_ok = export_3x.non_background_pixel_ratio() > 0.001;
    // 右侧瓦片（x >= 2048）必须真的有非纸色像素，证明拼接不是只画了第一块
    let right_tile_content = export_3x
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            *index % export_3x.width as usize >= 2048
                && (pixel[0] as i32 - 243).abs()
                    + (pixel[1] as i32 - 246).abs()
                    + (pixel[2] as i32 - 241).abs()
                    > 12
        })
        .count();

    // PDF 导出（M08-02）：同一份布局 → 矢量图形 + 中文字形轮廓
    let pdf_export = om_export::export_pdf(
        &document,
        &layout,
        app.text_mut(),
        om_export::PdfOptions::default(),
    )?;
    let pdf_path = output_dir.join("b1_export.pdf");
    std::fs::write(&pdf_path, &pdf_export.bytes)?;
    let pdf_text = String::from_utf8_lossy(&pdf_export.bytes);
    let pdf_header_ok = pdf_text.starts_with("%PDF-1.4") && pdf_text.contains("%%EOF");
    let pdf_curves_ok = pdf_export.glyph_count > 0 && pdf_export.curve_count > 100;
    let pdf_page_ok = pdf_export.page_width > 0.0 && pdf_export.page_height > 0.0;

    // 鼠标交互闭环：落点判定 → 改父提交 → 撤销、框选、折叠徽标、拖拽反馈
    // 用独立的三兄弟文档，避免依赖上面脚本产生的形状
    let mut mouse = MindMapApp::new("根");
    let mut mouse_keys = Vec::new();
    press(&mut mouse, Key::Tab, &mut mouse_keys)?;
    input(&mut mouse, "甲", &mut mouse_keys)?;
    mouse.commit_edit()?;
    let drag_source = mouse.selected();
    press(&mut mouse, Key::Enter, &mut mouse_keys)?;
    input(&mut mouse, "乙", &mut mouse_keys)?;
    mouse.commit_edit()?;
    let marquee_peer = mouse.selected();
    press(&mut mouse, Key::Enter, &mut mouse_keys)?;
    input(&mut mouse, "丙", &mut mouse_keys)?;
    mouse.commit_edit()?;
    let drag_target = mouse.selected();

    let mouse_layout = mouse.layout()?;
    // 落在目标右 40% → 成为目标的子节点
    let target_rect = mouse_layout
        .node(drag_target)
        .expect("target laid out")
        .rect;
    let point = [
        target_rect.x + target_rect.width * 0.8,
        target_rect.center_y(),
    ];
    let drop = mouse_layout.resolve_drop(mouse.document(), drag_source, point);
    let mut drag_drop_ok = false;
    let mut drag_undo_ok = false;
    if let Some(drop) = drop {
        mouse.select(drag_source)?;
        mouse.move_selected_to(drop.parent, drop.index)?;
        drag_drop_ok = mouse
            .document()
            .topic(drag_source)
            .and_then(|topic| topic.parent)
            == Some(drag_target);
        press(&mut mouse, Key::Undo, &mut mouse_keys)?;
        drag_undo_ok = mouse
            .document()
            .topic(drag_source)
            .and_then(|topic| topic.parent)
            == Some(mouse.document().root());
    }

    // 框选：覆盖甲、乙两个节点的矩形
    let region = mouse_layout
        .node(drag_source)
        .expect("source laid out")
        .rect
        .union(mouse_layout.node(marquee_peer).expect("peer laid out").rect);
    let marquee_ids = mouse_layout.topics_in(region);
    mouse.select_many(&marquee_ids);
    let marquee_count = mouse.selection().len();

    // 拖拽视觉反馈：目标节点绿色高亮 + 半透明框选矩形
    let feedback_layout = mouse.layout()?;
    let view = om_layout::ViewState::fit(feedback_layout.bounds, [1400.0, 900.0]);
    let feedback_selected = mouse.selected();
    let feedback_box = feedback_layout
        .node(drag_source)
        .map(|node| om_layout::Rect {
            x: node.rect.x - 8.0,
            y: node.rect.y - 8.0,
            width: node.rect.width + 16.0,
            height: node.rect.height + 16.0,
        });
    let feedback = {
        let (feedback_document, feedback_text) = mouse.document_and_text();
        renderer.render(
            feedback_document,
            &feedback_layout,
            feedback_text,
            RenderOptions {
                layout: om_layout::LayoutConfig::default(),
                selected: Some(feedback_selected),
                width: 1400,
                height: 900,
                view: Some(view),
                preedit: None,
                highlight: Some(drag_source),
                selection_box: feedback_box,
                transparent: false,
                scale: 1.0,
                theme: om_render::Theme::default(),
            },
        )?
    };
    let feedback_path = output_dir.join("b1_drag_feedback.png");
    feedback.save_png(&feedback_path)?;
    let feedback_diff = output
        .rgba
        .iter()
        .zip(feedback.rgba.iter())
        .filter(|(before, after)| before != after)
        .count();
    let drop_highlight_visible = feedback_layout
        .screen_rect(drag_source, &view, [1400.0, 900.0])
        .is_some_and(|rect| {
            let mut greenish = 0usize;
            let left = rect.x.max(0.0) as u32;
            let right = rect.right().min(1400.0) as u32;
            let top = rect.y.max(0.0) as u32;
            let bottom = rect.bottom().min(900.0) as u32;
            for y in top..bottom {
                for x in left..right {
                    let index = ((y * 1400 + x) * 4) as usize;
                    let pixel = &feedback.rgba[index..index + 4];
                    if pixel[1] > pixel[0] + 6 && pixel[1] > pixel[2] + 6 {
                        greenish += 1;
                    }
                }
            }
            greenish > 100
        });

    // 折叠徽标：根节点一定有子节点，点击徽标应把它收起
    let badge_node = mouse.document().root();
    let badge_hit = feedback_layout
        .collapse_badge(mouse.document(), badge_node)
        .and_then(|rect| {
            feedback_layout.collapse_badge_hit(
                mouse.document(),
                [rect.x + rect.width * 0.5, rect.center_y()],
                0.0,
            )
        });
    let mut badge_click_ok = false;
    if badge_hit == Some(badge_node) {
        mouse.select(badge_node)?;
        mouse.toggle_collapsed_selection()?;
        badge_click_ok = mouse
            .document()
            .topic(badge_node)
            .is_some_and(|topic| topic.collapsed);
    }

    // .omind 存取闭环：保存 → 重新打开 → 与内存文档逐字段一致
    let omind_path = output_dir.join("b1_smoke.omind");
    let plain_path = output_dir.join("b1_smoke.plain.json");
    let save_start = Instant::now();
    let omind_save = om_io::save_document(&omind_path, &document)?;
    let save_ms = save_start.elapsed().as_secs_f64() * 1000.0;
    let load_start = Instant::now();
    let loaded = om_io::load_document(&omind_path)?;
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
    let omind_round_trip = loaded.document == document;
    let manifest_ok = loaded
        .manifest
        .as_ref()
        .is_some_and(|manifest| manifest.format_version == om_io::FORMAT_VERSION);
    let plain_save = om_io::save_json_document(&plain_path, &document)?;
    let plain_round_trip = om_io::load_document(&plain_path)?.document == document;

    // 重新打开后还能正常布局与选中根节点
    let mut reopened = MindMapApp::from_document(loaded.document.clone());
    let reopened_layout = reopened.layout()?;
    let reopen_ok = reopened.document().topic_count() == document.topic_count()
        && reopened_layout.nodes.len() == layout.nodes.len()
        && reopened_layout.edges.len() == layout.edges.len()
        && reopened.selected() == document.root();

    // 自动保存与崩溃恢复（M07-02）：改动 → 到点写盘 → 模拟重启后读回
    let autosave_dir = output_dir.join("autosave");
    let autosave_interval = Duration::from_secs(30);
    let mut crashing = MindMapApp::from_document(document.clone());
    crashing.enable_autosave(&autosave_dir, "smoke", autosave_interval);
    crashing.handle_key(Key::Tab)?;
    crashing.input_text("崩溃前未保存的分支")?;
    crashing.commit_edit()?;
    let autosaved = crashing
        .tick_autosave(Instant::now() + autosave_interval)
        .map_err(|error| error.to_string())?;
    let autosave_written = autosaved.as_ref().is_some_and(|path| path.exists());
    let crashing_document = crashing.document().clone();

    let mut restarted = MindMapApp::new("空文档");
    restarted.enable_autosave(&autosave_dir, "smoke", autosave_interval);
    let recovered = restarted
        .recover_autosave()
        .map_err(|error| error.to_string())?;
    let autosave_recovered = recovered
        .as_ref()
        .is_some_and(|loaded| loaded.document == crashing_document);
    let recovered_topics = recovered
        .as_ref()
        .map(|loaded| loaded.document.topic_count())
        .unwrap_or(0);
    restarted
        .clear_autosave()
        .map_err(|error| error.to_string())?;
    let autosave_cleared = restarted
        .recover_autosave()
        .map_err(|error| error.to_string())?
        .is_none();
    let autosave_path = autosaved
        .map(|path| path.display().to_string())
        .unwrap_or_default();

    // 外部格式互转（M07-07/08）：Markdown / OPML 导出后再导入，节点数应一致
    let interop_markdown_path = output_dir.join("b1_smoke.md");
    let interop_opml_path = output_dir.join("b1_smoke.opml");
    let mut interop = MindMapApp::from_document(document.clone());
    interop.export_markdown(&interop_markdown_path)?;
    interop.export_opml(&interop_opml_path)?;
    let markdown_imported = om_io::interop::import_document(&interop_markdown_path)?;
    let opml_imported = om_io::interop::import_document(&interop_opml_path)?;
    let markdown_round_trip_ok = markdown_imported.topic_count() == document.topic_count();
    let opml_round_trip_ok = opml_imported.topic_count() == document.topic_count();

    let system_font = match system_fonts.try_recv() {
        Ok(font_system) => {
            let faces = font_system.db().len();
            let old_generation = app.text().generation();
            app.text_mut().install_font_system(font_system);
            let caches_cleared = app.text().cached_layout_count() == 0
                && app.text().cached_glyph_count() == 0
                && app.text().generation() == old_generation + 1;
            let switch_start = Instant::now();
            let switched_layout = app.layout()?;
            json!({
                "status": "ready_and_installed",
                "faces": faces,
                "caches_cleared": caches_cleared,
                "generation": app.text().generation(),
                "relayout_ms": switch_start.elapsed().as_secs_f64() * 1000.0,
                "relaid_out_nodes": switched_layout.nodes.len(),
            })
        }
        Err(TryRecvError::Empty) => json!({"status": "background_scan_pending_nonblocking"}),
        Err(TryRecvError::Disconnected) => json!({"status": "loader_disconnected"}),
    };

    let average_key_ms = if key_samples.is_empty() {
        0.0
    } else {
        key_samples.iter().sum::<f64>() / key_samples.len() as f64
    };
    let checks = json!({
        "keyboard_created_three_levels": document.depth(restored_topic) == Some(3),
        "delete_removed_topic": delete_removed_topic,
        "undo_restored_topic": undo_restored_topic,
        "all_nodes_laid_out": layout.nodes.len() == count_before_delete,
        "all_edges_present": layout.edges.len() + 1 == count_before_delete,
        "real_glyphs_rendered": output.stats.glyph_instance_count > 0,
        "png_has_visible_content": non_background_ratio > 0.001,
        "omind_round_trip": omind_round_trip,
        "omind_manifest_ok": manifest_ok,
        "plain_json_round_trip": plain_round_trip,
        "reopen_lays_out_again": reopen_ok,
        "autosave_written": autosave_written,
        "autosave_recovered": autosave_recovered,
        "autosave_cleared": autosave_cleared,
        "markdown_round_trip": markdown_round_trip_ok,
        "opml_round_trip": opml_round_trip_ok,
        "drag_drop_reparents": drag_drop_ok,
        "drag_undo_restores_parent": drag_undo_ok,
        "marquee_selects_multiple": marquee_count >= 2,
        "badge_click_collapses": badge_click_ok,
        "drag_feedback_rendered": feedback_diff > 1000,
        "drop_highlight_visible": drop_highlight_visible,
        "transparent_png_corner_clear": corner_clear,
        "transparent_png_has_content": transparent_opaque_pixels > 1000,
        "png_3x_dimensions": export_3x_size_ok,
        "png_3x_has_content": export_3x_content_ok,
        "png_3x_right_tile_rendered": right_tile_content > 1000,
        "pdf_header_ok": pdf_header_ok,
        "pdf_chinese_curves": pdf_curves_ok,
        "pdf_page_size_ok": pdf_page_ok,
    });
    let passed = checks
        .as_object()
        .expect("checks object")
        .values()
        .all(|value| value.as_bool() == Some(true));
    let report = json!({
        "schema": "openmind.b1-smoke.v1",
        "status": if passed { "PASS" } else { "FAIL" },
        "document": document,
        "layout": layout,
        "keyboard": {
            "key_events": key_samples.len(),
            "average_key_ms": average_key_ms,
            "max_key_ms": key_samples.into_iter().fold(0.0_f64, f64::max),
            "script": [
                "type root title", "Enter", "Tab", "type branch", "Enter",
                "Tab", "type leaf", "Enter", "Enter", "type sibling", "Enter",
                "Shift+Tab", "Tab", "type sibling", "Enter", "Delete", "Ctrl+Z"
            ]
        },
        "font": {
            "embedded_faces": 1,
            "embedded_init_ms": embedded_init_ms,
            "first_text_shape_ms": first_text_ms,
            "startup_to_first_text_ms": first_text_ready_ms,
            "system_fallback": system_font,
        },
        "layout_ms": layout_ms,
        "renderer_init_ms": renderer_init_ms,
        "render": output.stats,
        "storage": {
            "omind_path": omind_path.display().to_string(),
            "omind_bytes": omind_save.bytes,
            "omind_topic_count": omind_save.topic_count,
            "save_ms": save_ms,
            "load_ms": load_ms,
            "loaded_bytes": loaded.bytes,
            "container": format!("{:?}", loaded.container),
            "plain_bytes": plain_save.bytes,
            "format_version": om_io::FORMAT_VERSION,
        },
        "autosave": {
            "path": autosave_path,
            "interval_seconds": autosave_interval.as_secs(),
            "recovered_topic_count": recovered_topics,
        },
        "interop": {
            "markdown_path": interop_markdown_path.display().to_string(),
            "markdown_topics": markdown_imported.topic_count(),
            "opml_path": interop_opml_path.display().to_string(),
            "opml_topics": opml_imported.topic_count(),
        },
        "mouse": {
            "drag_source": drag_source.0,
            "drag_target": drag_target.0,
            "marquee_peer": marquee_peer.0,
            "marquee_selected": marquee_count,
            "badge_node": badge_node.0,
            "feedback_png": feedback_path.display().to_string(),
            "feedback_changed_pixels": feedback_diff,
        },
        "png_non_background_pixel_ratio": non_background_ratio,
        "transparent_png": {
            "path": transparent_path.display().to_string(),
            "corner_alpha_zero": corner_clear,
            "opaque_pixels": transparent_opaque_pixels,
        },
        "export": {
            "png_3x_path": export_3x_path.display().to_string(),
            "png_3x_width": export_3x.width,
            "png_3x_height": export_3x.height,
            "png_3x_right_tile_pixels": right_tile_content,
            "pdf_path": pdf_path.display().to_string(),
            "pdf_bytes": pdf_export.bytes.len(),
            "pdf_page": [pdf_export.page_width, pdf_export.page_height],
            "pdf_glyphs": pdf_export.glyph_count,
            "pdf_curves": pdf_export.curve_count,
        },
        "checks": checks,
        "unverified": [
            "mouse drag hand-feel in the real window",
            "native Chinese IME preedit and candidate window",
            "idle CPU and high-DPI behavior"
        ]
    });
    let json_path = output_dir.join("b1_smoke.json");
    std::fs::write(&json_path, serde_json::to_vec_pretty(&report)?)?;

    println!("B1 smoke: {}", if passed { "PASS" } else { "FAIL" });
    println!(
        "节点 {}，连线 {}，三级深度校验通过",
        document.topic_count(),
        layout.edges.len()
    );
    println!("内置字体首屏文字: {first_text_ready_ms:.3} ms");
    println!("平均语义按键处理: {average_key_ms:.3} ms");
    println!(
        "布局: {layout_ms:.3} ms；GPU 渲染+回读: {:.3} ms",
        output.stats.total_ms
    );
    println!("PNG: {}", png_path.display());
    println!(
        "透明导出: {}（角点全透明={corner_clear}，不透明像素 {transparent_opaque_pixels}）",
        transparent_path.display()
    );
    println!("拖拽反馈 PNG: {}", feedback_path.display());
    println!(
        "3x 导出: {}（{}x{}，右侧瓦片像素 {}）",
        export_3x_path.display(),
        export_3x.width,
        export_3x.height,
        right_tile_content
    );
    println!(
        "PDF 导出: {}（页面 {:.0}x{:.0}，{} 字形 / {} 曲线）",
        pdf_path.display(),
        pdf_export.page_width,
        pdf_export.page_height,
        pdf_export.glyph_count,
        pdf_export.curve_count
    );
    println!(
        "存盘: {} 字节 / 保存 {save_ms:.3} ms / 读取 {load_ms:.3} ms（往返一致={omind_round_trip}）",
        omind_save.bytes
    );
    println!("JSON: {}", json_path.display());
    if !passed {
        return Err(format!(
            "one or more smoke checks failed; see {}",
            json_path.display()
        )
        .into());
    }
    Ok(())
}

fn press(app: &mut MindMapApp, key: Key, samples: &mut Vec<f64>) -> Result<(), CoreError> {
    let started = Instant::now();
    app.handle_key(key)?;
    samples.push(started.elapsed().as_secs_f64() * 1000.0);
    Ok(())
}

fn input(app: &mut MindMapApp, text: &str, samples: &mut Vec<f64>) -> Result<(), CoreError> {
    for character in text.chars() {
        press(app, Key::Character(character), samples)?;
    }
    Ok(())
}
