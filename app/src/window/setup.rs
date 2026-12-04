//! 启动与兜底：内容落盘/暂存、默认保存路径、侧栏像素、初始视图、窗口图标、egui 上下文。

use super::*;

/// 标签被关闭或应用退出前的内容兜底：
/// 有保存路径就不弹对话框直接保存，未命名的文档落进自动保存。
pub(crate) fn save_or_stash(app: &mut MindMapApp) {
    if let Err(error) = app.commit_edit() {
        eprintln!("提交编辑失败: {error}");
    }
    if !app.is_dirty() {
        return;
    }
    if app.current_path().is_some() {
        match app.save() {
            Ok(report) => {
                println!(
                    "已保存 {}（{} 节点，{} 字节）",
                    report.path.display(),
                    report.topic_count,
                    report.bytes
                );
                return;
            }
            Err(error) => eprintln!("保存标签失败: {error}"),
        }
    }
    if let Err(error) = app.tick_autosave(Instant::now() + AUTOSAVE_INTERVAL) {
        eprintln!("暂存未保存内容失败: {error}");
    }
}

/// 首次保存对话框的预填位置。
pub(crate) fn default_save_path(state: &WindowState) -> PathBuf {
    documents_directory().join(state.app.suggested_file_name())
}

/// 侧栏占用的物理像素宽度（egui 用逻辑点，相机与命中测试用物理像素）。
/// 宽度可由用户拖动改变，所以每次都用当前点数换算，不再读固定常量。
pub(crate) fn sidebar_pixels(points: f32, scale: f64) -> f32 {
    points * scale as f32
}

/// 让内容居中在「菜单栏下方、两侧栏之间」的剩余区域，而不是整窗居中。
/// `left_points` 是左侧大纲的逻辑宽度，`right_points` 是右侧样式面板的宽度；隐藏时都传 0。
pub(crate) fn fit_view(
    bounds: Rect,
    viewport: [f32; 2],
    scale: f64,
    left_points: f32,
    right_points: f32,
) -> ViewState {
    let sidebar = sidebar_pixels(left_points, scale).min(viewport[0] * 0.5);
    let panel = sidebar_pixels(right_points, scale).min(viewport[0] * 0.5);
    let menu = CHROME_HEIGHT * scale as f32;
    let mut view = ViewState::fit(
        bounds,
        [
            (viewport[0] - sidebar - panel).max(1.0),
            (viewport[1] - menu).max(1.0),
        ],
    );
    // 画布按整窗投影，把相机中心左上移半个侧栏/菜单栏，内容才会居中到剩余区域；
    // 右侧有样式面板时再右移半个面板宽度
    view.center[0] -= sidebar * 0.5 / view.zoom;
    view.center[0] += panel * 0.5 / view.zoom;
    view.center[1] -= menu * 0.5 / view.zoom;
    view
}

/// 窗口/任务栏图标：由代码绘制，避免额外维护二进制资源。
pub(crate) fn window_icon() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(icon::rgba(), icon::SIZE, icon::SIZE).ok()
}

/// egui 上下文：浅色主题 + 内置中文字体（默认字体没有中文字形）。
pub(crate) fn create_egui(
    window: &Window,
    format: wgpu::TextureFormat,
    device: &wgpu::Device,
) -> (egui::Context, egui_winit::State, egui_wgpu::Renderer) {
    let ctx = egui::Context::default();
    // 上次退出时的深色外壳开关，在建 egui 上下文时就要生效，否则首帧会闪一下浅色
    crate::ui_theme::set_dark(crate::panel_prefs::load_prefs().dark_shell);
    // 统一外壳视觉：配色、字号、圆角、悬停都在 ui_theme 里（不做输入路由改动）。
    crate::ui_theme::apply(&ctx);
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "openmind_font".to_owned(),
        Arc::new(egui::FontData::from_static(om_text::EMBEDDED_FONT)),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("openmind_font".to_owned());
    }
    ctx.set_fonts(fonts);
    let state = egui_winit::State::new(
        ctx.clone(),
        ViewportId::ROOT,
        window,
        Some(window.scale_factor() as f32),
        window.theme(),
        None,
    );
    let renderer = egui_wgpu::Renderer::new(device, format, egui_wgpu::RendererOptions::default());
    (ctx, state, renderer)
}
