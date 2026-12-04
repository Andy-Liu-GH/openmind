//! Shell 的装配与几何：事件循环入口、首帧状态建立、chrome 占位与小地图命中、重排入口。

use super::*;

pub fn run(
    initial: Option<PathBuf>,
    instance: Option<Instance>,
) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    crate::i18n::load_preference();
    let mut shell = Shell::new(initial);
    if let Some(instance) = instance {
        let (requests, guard, ready) = instance.split();
        let proxy = event_loop.create_proxy();
        // 阻塞等请求，收到就唤醒事件循环，避免定时轮询
        std::thread::spawn(move || {
            while let Ok(path) = requests.recv() {
                if proxy.send_event(UserEvent::Open(path)).is_err() {
                    break;
                }
            }
        });
        shell._instance = Some(guard);
        shell.ready = Some(ready);
    }
    event_loop.run_app(&mut shell)?;
    Ok(())
}

impl Shell {
    fn new(initial: Option<PathBuf>) -> Self {
        let mut recent = RecentList::new(config_directory().join("recent.json"));
        match recent.load() {
            Ok(_) => {
                if let Err(error) = recent.prune_missing() {
                    eprintln!("清理最近文件失败: {error}");
                }
            }
            Err(error) => {
                eprintln!("最近文件列表损坏，已重置: {error}");
                let _ = recent.clear();
            }
        }
        let prefs = crate::panel_prefs::load_prefs();
        Self {
            state: None,
            initial,
            recent,
            _instance: None,
            ready: None,
            next_repaint: None,
            title: String::new(),
            recovered: false,
            view: ViewState::new(1.0, [0.0, 0.0]),
            preedit: String::new(),
            modifiers: ModifiersState::empty(),
            cursor: [0.0, 0.0],
            pointer: Pointer::Idle,
            last_click_at: None,
            last_clicked_topic: None,
            last_blank_click: None,
            outline_visible: true,
            outline_width: prefs.outline_width,
            appearance_width: prefs.appearance_width,
            minimap_visible: true,
            zen_mode: false,
            minimap_rect: None,
            minimap_cache: crate::minimap::MinimapCache::new(),
            about_open: false,
            diagnostics_open: false,
            diagnostics_text: String::new(),
            pending_layout: None,
            quit_requested: false,
            context_menu: None,
            search_open: false,
            view_panel_open: false,
            table_view_open: false,
            gantt_view_open: false,
            calendar_open: false,
            calendar_view: crate::calendar::month_of(crate::today_iso_day()),
            task_editor: None,
            language: crate::i18n::language(),
            png_options_open: false,
            png_scale: 2.0,
            png_transparent: false,
            search_query: String::new(),
            reminders: Vec::new(),
            reminders_open: false,
            bookmark_open: false,
            search_replace: String::new(),
            search_replace_active: false,
            search_replace_note: String::new(),
            search_hits: Vec::new(),
            search_index: 0,
            search_highlight: None,
            tabs: Tabs::new(),
            untitled_seq: 0,
            element_editor: None,
            node_meta_editor: None,
            presentation: None,
            export_scope: crate::ExportScope::Whole,
            theme_index: 0,
            rich_text_editor: None,
            formula_editor: None,
            shortcuts_path: config_directory().join("shortcuts.json"),
            shortcuts: Shortcuts::load(&config_directory().join("shortcuts.json")),
            shortcuts_open: false,
            appearance_open: false,
            format_brush: None,
            eyedropper: false,
            format_scope: FormatScope::All,
            appearance_draft: om_core::DocumentStyle::modern(),
            appearance_snapshot: om_core::DocumentStyle::modern(),
            appearance_origin: None,
            password_dialog: None,
            history_open: false,
            compare: None,
            compare_width: 320.0,
            shortcut_recording: None,
            typing_topic: None,
            layout_key: None,
        }
    }
}

pub(crate) struct WindowState {
    pub(crate) window: Arc<Window>,
    pub(crate) surface: wgpu::Surface<'static>,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) renderer: Renderer,
    pub(crate) app: MindMapApp,
    pub(crate) layout: Layout,
    pub(crate) next_autosave: Instant,
    pub(crate) egui_ctx: egui::Context,
    pub(crate) egui_winit: egui_winit::State,
    pub(crate) egui_renderer: egui_wgpu::Renderer,
    pub(crate) outline: OutlineState,
    /// 最近一次非最大化时的窗口位置/大小，关闭时落盘
    pub(crate) placement: WindowPlacement,
    /// 启动时刻与首帧是否已记录（批7 启动基准）
    pub(crate) startup: Instant,
    pub(crate) first_frame_logged: bool,
}

impl Shell {
    pub(crate) fn viewport(&self) -> Option<[f32; 2]> {
        self.state
            .as_ref()
            .map(|state| [state.config.width as f32, state.config.height as f32])
    }

    /// 菜单栏与（可见时的）大纲侧栏占用的物理像素，画布居中与命中测试都要扣掉。
    pub(crate) fn chrome_pixels(&self, scale: f64) -> [f32; 2] {
        // 演示模式隐藏全部外壳，画布占满整屏（M09-01）
        if self.presentation.is_some() {
            return [0.0, 0.0];
        }
        [self.outline_pixels(scale), CHROME_HEIGHT * scale as f32]
    }

    /// 大纲侧栏的逻辑宽度（点）；隐藏、演示或专注模式下一律按 0 处理。
    pub(crate) fn outline_points(&self) -> f32 {
        if self.outline_visible && self.presentation.is_none() && !self.zen_mode {
            self.outline_width
        } else {
            0.0
        }
    }

    /// 大纲侧栏占用的物理像素，与 `outline_points()` 同一口径。
    pub(crate) fn outline_pixels(&self, scale: f64) -> f32 {
        sidebar_pixels(self.outline_points(), scale)
    }

    /// 样式面板（右侧停靠）的逻辑宽度；未打开、演示或专注模式下一律按 0 处理。
    pub(crate) fn appearance_points(&self) -> f32 {
        if self.appearance_open && self.presentation.is_none() && !self.zen_mode {
            self.appearance_width
        } else {
            0.0
        }
    }

    /// 指针是否落在顶部菜单栏、左侧侧栏或小地图内：这些区域交给 egui，不触发画布手势。
    pub(crate) fn pointer_in_chrome(&self) -> bool {
        if let Some(rect) = self.minimap_rect {
            if self.cursor[0] >= rect[0]
                && self.cursor[0] <= rect[2]
                && self.cursor[1] >= rect[1]
                && self.cursor[1] <= rect[3]
            {
                return true;
            }
        }
        self.state.as_ref().is_some_and(|state| {
            let scale = state.window.scale_factor();
            let chrome = self.chrome_pixels(scale);
            // 样式面板停靠右侧后，那块区域同样归 egui，画布手势不能伸到面板底下
            let right =
                if self.appearance_points() > 0.0 {
                    sidebar_pixels(self.appearance_points(), scale)
                } else {
                    0.0
                } + if self.compare.is_some() && self.presentation.is_none() && !self.zen_mode {
                    sidebar_pixels(self.compare_width, scale)
                } else {
                    0.0
                };
            self.cursor[0] < chrome[0]
                || self.cursor[1] < chrome[1]
                || (right > 0.0 && self.cursor[0] > state.config.width as f32 - right)
        })
    }

    /// 重排入口：同一份文档、同一套视图设置的重排请求直接略过。
    ///
    /// 十二个处理器会在选中、开关面板这类"不改文档"的动作后也调这个方法；20k 节点
    /// 上一次全量重排 20 ms 起，点一下就掉帧。判据是两个版本号：文档内容号
    /// （`DocumentEditor::revision`，全局唯一、编辑/撤销/外观预览都会换）与视图号
    /// （筛选、聚焦、骨架切换会换），两者都没动就说明现有几何仍然有效。
    pub(crate) fn rebuild_layout(&mut self) {
        // 任何编辑后的重排都以当前文档为准，后台结果直接作废
        self.pending_layout = None;
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let key = (state.app.documents().revision(), state.app.view_epoch());
        if self.layout_key == Some(key) {
            return;
        }
        match visible_layout(&mut state.app) {
            Ok(layout) => {
                state.layout = layout;
                // 排版会提交进行中的编辑，内容号可能在这次调用里又换了一次，记排版之后的号
                self.layout_key = Some((state.app.documents().revision(), state.app.view_epoch()));
            }
            Err(error) => eprintln!("布局失败: {error}"),
        }
    }
}
