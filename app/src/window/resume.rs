//! 首帧初始化：建 winit 窗口、装 wgpu 表面与 egui 上下文，再把 `Shell` 状态挂上。

use super::*;

/// `resumed` 的实体。`winit` 每个进程只回调一次，这里只做"从无到有"，重复回调直接返回。
pub(crate) fn initialize(shell: &mut Shell, event_loop: &ActiveEventLoop) {
    if shell.state.is_some() {
        return;
    }
    om_platform::logging::log("窗口初始化：创建系统窗口");
    let saved = load_placement().unwrap_or_default();
    let mut attributes = Window::default_attributes()
        .with_title("OpenMind")
        .with_window_icon(window_icon())
        .with_inner_size(PhysicalSize::new(
            saved.width.max(MIN_RESTORED_WIDTH),
            saved.height.max(MIN_RESTORED_HEIGHT),
        ));
    if placement_on_screen(&saved, event_loop) {
        attributes = attributes.with_position(PhysicalPosition::new(saved.x, saved.y));
    }
    let window = match event_loop.create_window(attributes) {
        Ok(window) => Arc::new(window),
        Err(error) => {
            om_platform::logging::log(format!("创建窗口失败: {error}"));
            eprintln!("创建窗口失败: {error}");
            event_loop.exit();
            return;
        }
    };
    om_platform::logging::log("窗口初始化：系统窗口已创建，准备图形设备");
    if saved.maximized {
        window.set_maximized(true);
    }
    window.set_ime_allowed(true);

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        flags: wgpu::InstanceFlags::default(),
        memory_budget_thresholds: Default::default(),
        backend_options: Default::default(),
        display: Default::default(),
    });
    let surface = match instance.create_surface(window.clone()) {
        Ok(surface) => surface,
        Err(error) => {
            om_platform::logging::log(format!("创建表面失败: {error}"));
            eprintln!("创建表面失败: {error}");
            event_loop.exit();
            return;
        }
    };
    let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    })) {
        Ok(adapter) => adapter,
        Err(error) => {
            om_platform::logging::log(format!("适配器获取失败: {error}"));
            eprintln!("适配器获取失败: {error}");
            event_loop.exit();
            return;
        }
    };
    let (device, queue) =
        match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("openmind"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        })) {
            Ok(pair) => pair,
            Err(error) => {
                om_platform::logging::log(format!("设备创建失败: {error}"));
                eprintln!("设备创建失败: {error}");
                event_loop.exit();
                return;
            }
        };

    let size = window.inner_size();
    let width = size.width.max(MIN_WINDOW_SIZE);
    let height = size.height.max(MIN_WINDOW_SIZE);
    let Some(mut config) = surface.get_default_config(&adapter, width, height) else {
        om_platform::logging::log("表面不支持默认配置");
        eprintln!("表面不支持默认配置");
        event_loop.exit();
        return;
    };
    config.present_mode = wgpu::PresentMode::AutoVsync;
    surface.configure(&device, &config);

    let renderer = match Renderer::from_device(device.clone(), queue.clone()) {
        Ok(renderer) => renderer,
        Err(error) => {
            om_platform::logging::log(format!("渲染器初始化失败: {error}"));
            eprintln!("渲染器初始化失败: {error}");
            event_loop.exit();
            return;
        }
    };
    let (egui_ctx, egui_winit, egui_renderer) =
        create_egui(window.as_ref(), config.format, &device);

    // 启动入口：命令行给了文件就打开它，否则尝试恢复上次崩溃前的未命名文档
    let mut app = MindMapApp::new("中心主题");
    match shell.initial.take() {
        Some(path) => {
            match app.open(&path) {
                Ok(_) => {
                    if let Err(error) = shell.recent.record(&path) {
                        eprintln!("记录最近文件失败: {error}");
                    }
                }
                Err(error) => eprintln!("打开 {} 失败: {error}", path.display()),
            }
            app.enable_autosave(
                autosave_directory(),
                &autosave_key(app.current_path()),
                AUTOSAVE_INTERVAL,
            );
            app.enable_history(history_directory(), &autosave_key(app.current_path()));
        }
        None => {
            app.enable_autosave(
                autosave_directory(),
                AUTOSAVE_KEY_UNTITLED,
                AUTOSAVE_INTERVAL,
            );
            app.enable_history(history_directory(), AUTOSAVE_KEY_UNTITLED);
            match app.recover_autosave() {
                Ok(Some(loaded)) => {
                    let topics = loaded.document.topic_count();
                    app = MindMapApp::from_document(loaded.document);
                    app.enable_autosave(
                        autosave_directory(),
                        AUTOSAVE_KEY_UNTITLED,
                        AUTOSAVE_INTERVAL,
                    );
                    app.enable_history(history_directory(), AUTOSAVE_KEY_UNTITLED);
                    // 恢复出来的内容没有文件路径，保持脏标记以便继续受自动保存保护
                    app.mark_dirty();
                    println!("已恢复上次未保存的文档（{topics} 节点）");
                }
                Ok(None) => {}
                Err(error) => eprintln!("读取自动保存失败: {error}"),
            }
        }
    }
    let layout = match app.layout() {
        Ok(layout) => layout,
        Err(error) => {
            om_platform::logging::log(format!("初始布局失败: {error}"));
            eprintln!("初始布局失败: {error}");
            event_loop.exit();
            return;
        }
    };
    shell.view = fit_view(
        layout.bounds,
        [config.width as f32, config.height as f32],
        window.scale_factor(),
        shell.outline_points(),
        shell.appearance_points(),
    );
    shell.state = Some(WindowState {
        window: window.clone(),
        surface,
        config,
        device,
        queue,
        renderer,
        app,
        layout,
        next_autosave: Instant::now() + AUTOSAVE_INTERVAL,
        egui_ctx,
        egui_winit,
        egui_renderer,
        outline: OutlineState::default(),
        placement: saved,
        startup: Instant::now(),
        first_frame_logged: false,
    });
    shell.update_ime_area();
    shell.update_title();
    // 窗口确实建好了才对外宣布就绪，避免崩溃/卡住时把后续请求吞掉
    if let Some(ready) = shell.ready.as_ref() {
        ready.mark_ready();
    }
    om_platform::logging::log(format!(
        "窗口就绪：{width}x{height}，{} 节点",
        shell
            .state
            .as_ref()
            .map(|state| state.app.document().topic_count())
            .unwrap_or(0)
    ));
    window.request_redraw();
}
