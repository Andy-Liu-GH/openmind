//! 窗口外壳：winit 事件循环 + wgpu 表面 + 键盘/滚轮/IME 路由。
//!
//! 设计要点：
//! - 事件驱动重绘（`ControlFlow::Wait`），空闲不烧 CPU；
//! - 视图（缩放/平移）与布局解耦，只影响相机；
//! - 输入法组字串单独画成 preedit 覆盖层，不写进文档，提交时才落盘。

use crate::outline::{self, OutlineAction, OutlineState};
use crate::shortcuts::{ShortcutAction, Shortcuts};
use crate::{icon, ElementEntry, ElementTarget, Key, MindMapApp};
use egui::ViewportId;
use om_core::{BinaryAsset, NodeShape, TextRun, TopicId};
use om_io::RecentList;
use om_layout::{Layout, LayoutConfig, LayoutKind, Minimap, Rect, ViewState};
use om_platform::single_instance::{Instance, InstanceGuard, ReadyHandle};
use om_platform::{dialogs, FileFilter};
use om_render::{Preedit, RenderOptions, Renderer};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);
/// 无保存路径的文档使用固定的自动保存键，启动时按它恢复。
const AUTOSAVE_KEY_UNTITLED: &str = "untitled";
const DOUBLE_CLICK: Duration = Duration::from_millis(400);
const MIN_WINDOW_SIZE: u32 = 64;
/// 顶部菜单栏高度（逻辑像素），相机居中时要把这块从可用区域里扣掉。
const MENU_HEIGHT: f32 = 34.0;
/// 菜单栏下方工具条高度（逻辑像素）。
const TOOLBAR_HEIGHT: f32 = 42.0;
/// 工具条下方标签条高度（逻辑像素）。
const TAB_HEIGHT: f32 = 30.0;
/// 外壳（菜单栏 + 工具条 + 标签条）合计占用的高度，画布居中和命中测试都按它扣。
const CHROME_HEIGHT: f32 = MENU_HEIGHT + TOOLBAR_HEIGHT + TAB_HEIGHT;
/// 窗口位置与大小记忆（逻辑上属于系统集成，不参与文档格式）。
const MIN_RESTORED_WIDTH: u32 = 640;
const MIN_RESTORED_HEIGHT: u32 = 480;
/// 指针移动超过这个屏幕像素才判定为拖拽，避免手抖把点击变成移动节点。
const DRAG_THRESHOLD: f32 = 4.0;
/// 折叠徽标命中宽容度（屏幕像素），低缩放下也能点到。
const BADGE_HIT_PADDING: f32 = 3.0;
/// 小地图的尺寸、距窗口右下角的间距与内部留白（逻辑点）。
const MINIMAP_SIZE: [f32; 2] = [196.0, 148.0];
const MINIMAP_MARGIN: f32 = 12.0;
const MINIMAP_PADDING: f32 = 10.0;

/// 左键按下后的指针状态。同一时刻只会有一种手势。
enum Pointer {
    Idle,
    /// 空白处拖拽 = 平移画布
    Pan {
        last: [f32; 2],
    },
    /// 节点上拖拽 = 改父/调序；自由主题则是移动位置
    Drag {
        topic: TopicId,
        start: [f32; 2],
        /// 上一次指针位置，用来给自由主题算增量位移
        last: [f32; 2],
        moved: bool,
    },
    /// Shift + 空白拖拽 = 框选
    Marquee {
        start_world: [f32; 2],
        current_world: [f32; 2],
    },
}

/// 其它进程通过单实例转发进来的请求。
pub enum UserEvent {
    /// 空路径 = 只把窗口提到前台
    Open(PathBuf),
}

pub fn run(
    initial: Option<PathBuf>,
    instance: Option<Instance>,
) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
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

/// 默认自动保存目录：`%LOCALAPPDATA%\OpenMind\autosave`，取不到时退回当前目录。
fn autosave_directory() -> std::path::PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(|base| {
            std::path::PathBuf::from(base)
                .join("OpenMind")
                .join("autosave")
        })
        .unwrap_or_else(|| std::path::PathBuf::from("autosave"))
}

/// 配置目录（最近文件等）：`%APPDATA%\OpenMind`，退回 `%LOCALAPPDATA%` 或当前目录。
fn config_directory() -> PathBuf {
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(|base| PathBuf::from(base).join("OpenMind"))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 首次保存的默认目录：`<用户>\Documents\OpenMind`。
fn documents_directory() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(|base| PathBuf::from(base).join("Documents").join("OpenMind"))
        .unwrap_or_else(config_directory)
}

/// 自动保存键：有保存路径时按文件名区分，未命名文档固定为 `untitled`。
fn autosave_key(path: Option<&Path>) -> String {
    path.and_then(|path| path.file_stem())
        .map(|stem| om_io::sanitize_file_stem(&stem.to_string_lossy()))
        .unwrap_or_else(|| AUTOSAVE_KEY_UNTITLED.to_owned())
}

fn document_filters() -> Vec<FileFilter> {
    vec![
        FileFilter::new("OpenMind 文档 (*.omind)", "*.omind"),
        FileFilter::new("JSON (*.json)", "*.json"),
        FileFilter::new("所有文件 (*.*)", "*.*"),
    ]
}

/// 导入支持的外部格式（M07-05/07/08，M13-06）。
fn import_filters() -> Vec<FileFilter> {
    vec![
        FileFilter::new(
            "可导入文件 (*.md;*.markdown;*.opml;*.xmind;*.mm;*.mmd)",
            "*.md;*.markdown;*.opml;*.xmind;*.mm;*.mmd",
        ),
        FileFilter::new("Markdown (*.md;*.markdown)", "*.md;*.markdown"),
        FileFilter::new("OPML (*.opml)", "*.opml"),
        FileFilter::new("XMind (*.xmind)", "*.xmind"),
        FileFilter::new("FreeMind (*.mm;*.mmd)", "*.mm;*.mmd"),
        FileFilter::new("所有文件 (*.*)", "*.*"),
    ]
}

/// 导出格式：只决定扩展名、对话框标题与过滤器。
#[derive(Clone, Copy)]
enum InteropExport {
    Markdown,
    Opml,
}

impl InteropExport {
    fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Opml => "opml",
        }
    }

    fn dialog_title(self) -> &'static str {
        match self {
            Self::Markdown => "导出 Markdown",
            Self::Opml => "导出 OPML",
        }
    }

    fn filter(self) -> FileFilter {
        match self {
            Self::Markdown => FileFilter::new("Markdown (*.md)", "*.md"),
            Self::Opml => FileFilter::new("OPML (*.opml)", "*.opml"),
        }
    }
}

/// 位图/PDF 导出：PNG 固定 2x 出图，PDF 直接复用当前布局。
#[derive(Clone, Copy)]
enum ImageExport {
    Png,
    Pdf,
    Svg,
}

impl ImageExport {
    fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Pdf => "pdf",
            Self::Svg => "svg",
        }
    }

    fn dialog_title(self) -> &'static str {
        match self {
            Self::Png => "导出 PNG",
            Self::Pdf => "导出 PDF",
            Self::Svg => "导出 SVG",
        }
    }

    fn filter(self) -> FileFilter {
        match self {
            Self::Png => FileFilter::new("PNG 图片 (*.png)", "*.png"),
            Self::Pdf => FileFilter::new("PDF 文档 (*.pdf)", "*.pdf"),
            Self::Svg => FileFilter::new("SVG 矢量图 (*.svg)", "*.svg"),
        }
    }
}

/// 菜单导出的固定画布与倍率；2x 下会分成多张瓦片渲染再拼接。
const EXPORT_WIDTH: u32 = 1600;
const EXPORT_HEIGHT: u32 = 1000;
const EXPORT_SCALE: f32 = 2.0;

/// 窗口标题：文件名（无路径时「未命名」）+ 未保存标记。
pub fn window_title(path: Option<&Path>, dirty: bool) -> String {
    let name = path
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "未命名".to_owned());
    if dirty {
        format!("{name} * — OpenMind")
    } else {
        format!("{name} — OpenMind")
    }
}

/// 标签被关闭或应用退出前的内容兜底：
/// 有保存路径就不弹对话框直接保存，未命名的文档落进自动保存。
fn save_or_stash(app: &mut MindMapApp) {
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
fn default_save_path(state: &WindowState) -> PathBuf {
    documents_directory().join(state.app.suggested_file_name())
}

/// 窗口位置/大小/最大化状态，启动时恢复，关闭时落盘。
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
struct WindowPlacement {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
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

fn placement_path() -> PathBuf {
    config_directory().join("window.json")
}

fn load_placement() -> Option<WindowPlacement> {
    let bytes = std::fs::read(placement_path()).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn save_placement(placement: &WindowPlacement) {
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
fn placement_on_screen(placement: &WindowPlacement, event_loop: &ActiveEventLoop) -> bool {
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

/// 侧栏占用的物理像素宽度（egui 用逻辑点，相机与命中测试用物理像素）。
fn sidebar_pixels(scale: f64) -> f32 {
    outline::SIDEBAR_WIDTH * scale as f32
}

/// 让内容居中在「菜单栏下方、侧栏右侧」的剩余区域，而不是整窗居中。
fn fit_view(bounds: Rect, viewport: [f32; 2], scale: f64, outline_visible: bool) -> ViewState {
    let sidebar = if outline_visible {
        sidebar_pixels(scale).min(viewport[0] * 0.5)
    } else {
        0.0
    };
    let menu = CHROME_HEIGHT * scale as f32;
    let mut view = ViewState::fit(
        bounds,
        [
            (viewport[0] - sidebar).max(1.0),
            (viewport[1] - menu).max(1.0),
        ],
    );
    // 画布按整窗投影，把相机中心左上移半个侧栏/菜单栏，内容才会居中到剩余区域
    view.center[0] -= sidebar * 0.5 / view.zoom;
    view.center[1] -= menu * 0.5 / view.zoom;
    view
}

/// 窗口/任务栏图标：由代码绘制，避免额外维护二进制资源。
fn window_icon() -> Option<winit::window::Icon> {
    winit::window::Icon::from_rgba(icon::rgba(), icon::SIZE, icon::SIZE).ok()
}

/// egui 上下文：浅色主题 + 内置中文字体（默认字体没有中文字形）。
fn create_egui(
    window: &Window,
    format: wgpu::TextureFormat,
    device: &wgpu::Device,
) -> (egui::Context, egui_winit::State, egui_wgpu::Renderer) {
    let ctx = egui::Context::default();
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

struct Shell {
    state: Option<WindowState>,
    initial: Option<PathBuf>,
    recent: RecentList,
    /// 主实例守卫：进程存活期间保持持有，drop 后其它进程才能启动
    _instance: Option<InstanceGuard>,
    /// 窗口就绪标记：建好窗口后才让其它进程把请求转发给自己
    ready: Option<ReadyHandle>,
    title: String,
    view: ViewState,
    preedit: String,
    modifiers: ModifiersState,
    cursor: [f32; 2],
    pointer: Pointer,
    last_click_at: Option<Instant>,
    last_clicked_topic: Option<om_core::TopicId>,
    /// 空白处上一次点击（时间 + 屏幕位置），双击空白插入自由主题
    last_blank_click: Option<(Instant, [f32; 2])>,
    /// 视图菜单可隐藏大纲侧栏；隐藏后画布占满整窗
    outline_visible: bool,
    /// 右下角小地图；隐藏后画布手势不受其影响
    minimap_visible: bool,
    /// 小地图的物理像素矩形（左、上、右、下），用于屏蔽画布滚轮与点击
    minimap_rect: Option<[f32; 4]>,
    /// 「关于」面板是否打开
    about_open: bool,
    /// 菜单里点了退出：等下一次空闲时统一保存并退出
    quit_requested: bool,
    /// 右键上下文菜单的屏幕位置（物理像素），None 表示未打开
    context_menu: Option<[f32; 2]>,
    /// 全文搜索面板是否打开
    search_open: bool,
    /// 辅助视图面板（筛选/聚焦/统计，M10-03~05）是否打开
    view_panel_open: bool,
    search_query: String,
    search_hits: Vec<crate::SearchHit>,
    search_index: usize,
    /// 当前搜索结果的画布高亮（绿色），关闭搜索时清除
    search_highlight: Option<TopicId>,
    /// 多标签：活动文档放在 WindowState 里，其余标签存在这里
    tabs: Tabs,
    /// 新建的未命名标签用它生成唯一自动保存键，避免互相覆盖
    untitled_seq: usize,
    /// 高级结构元素（联系线/外框/概要）文字编辑弹窗
    element_editor: Option<ElementEditor>,
    /// 节点备注/标记/标签/超链接编辑弹窗（M06）
    node_meta_editor: Option<NodeMetaEditor>,
    /// 演示模式（M09）：全屏、按广度顺序逐节点展开
    presentation: Option<Presentation>,
    /// 导出范围（M08-07）
    export_scope: crate::ExportScope,
    /// 当前主题序号（M04-07/09/10），对应 om_render::Theme::THEMES
    theme_index: usize,
    /// 局部文字样式弹窗（M13-02）
    rich_text_editor: Option<RichTextEditor>,
    /// 公式编辑弹窗（M13-03）
    formula_editor: Option<FormulaEditor>,
    /// 快捷键设置面板与录制状态（M13-05）
    shortcuts: Shortcuts,
    shortcuts_path: PathBuf,
    shortcuts_open: bool,
    shortcut_recording: Option<ShortcutAction>,
    /// 正在连续输入的节点；布局提交编辑后靠它把后续字符接在已有标题后面
    typing_topic: Option<TopicId>,
}

/// 演示状态：已展开的节点顺序、当前进度、进入前的显示开关（退出时恢复）。
struct Presentation {
    order: Vec<TopicId>,
    index: usize,
    outline: bool,
    minimap: bool,
}

/// 节点元信息编辑状态：关闭前每帧把输入框内容写回 Shell。
#[derive(Clone)]
struct NodeMetaEditor {
    id: TopicId,
    notes: String,
    /// 标签用逗号分隔输入，应用时再拆成集合
    labels: String,
    hyperlink: String,
    markers: Vec<String>,
}

/// 元素文字编辑状态：关闭前每帧把输入框内容写回 Shell。
#[derive(Clone)]
struct ElementEditor {
    target: ElementTarget,
    heading: String,
    text: String,
}

/// 局部文字样式弹窗：标题与选区一起编辑，应用时一次写回。
#[derive(Clone)]
struct RichTextEditor {
    topic: TopicId,
    /// 编辑中的标题；只选不改时与原文一致
    title: String,
    /// 打开时的区间，作为新样式的基底
    base_runs: Vec<TextRun>,
    /// 选区（字符下标），start == end 表示未选择、按整条标题处理
    start: usize,
    end: usize,
    bold: bool,
    /// None = 跟随主题文字色
    color: Option<String>,
}

/// 公式弹窗：源码实时预览 Unicode 近似排版。
#[derive(Clone)]
struct FormulaEditor {
    /// 公式所属节点：应用时用于回写该节点的公式属性。
    #[allow(dead_code)]
    topic: TopicId,
    source: String,
}

/// 非活动标签：文档连同自己的布局与视口一起挂起，切回来时原样恢复。
struct Tab {
    app: MindMapApp,
    layout: Layout,
    view: ViewState,
}

/// 标签条上的一项：显示用的短标题与脏标记。
struct TabLabel {
    name: String,
    dirty: bool,
}

impl TabLabel {
    fn of(app: &MindMapApp) -> Self {
        let name = app
            .current_path()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "未命名".to_owned());
        Self {
            name,
            dirty: app.is_dirty(),
        }
    }
}

/// 标签条的一次点击，交给窗口层落实。
enum TabAction {
    Activate(usize),
    Close(usize),
    New,
}

/// 标签容器：活动标签的文档由 `WindowState` 持有，这里用 `None` 占位。
/// 约定 `slots[active]` 始终为 `None`，其余槽位都是挂起的标签。
struct Tabs {
    slots: Vec<Option<Tab>>,
    active: usize,
}

impl Tabs {
    fn new() -> Self {
        Self {
            slots: vec![None],
            active: 0,
        }
    }

    fn len(&self) -> usize {
        self.slots.len()
    }

    fn active(&self) -> usize {
        self.active
    }

    /// 把当前活动文档存进它自己的槽位（新建/切换前调用）。
    fn store(&mut self, index: usize, tab: Tab) {
        if let Some(slot) = self.slots.get_mut(index) {
            *slot = Some(tab);
        }
    }

    /// 取出某个挂起的标签；活动槽位不可取。
    fn take(&mut self, index: usize) -> Option<Tab> {
        if index == self.active {
            return None;
        }
        self.slots.get_mut(index)?.take()
    }

    /// 在当前标签后插一个空槽位作为新活动标签，返回它的下标。
    fn insert_after_active(&mut self) -> usize {
        let index = self.active + 1;
        self.slots.insert(index, None);
        self.active = index;
        index
    }

    fn set_active(&mut self, index: usize) {
        if index < self.slots.len() {
            self.active = index;
        }
    }

    /// 关闭一个非活动标签，返回被关闭的文档供调用方兜底保存。
    fn remove(&mut self, index: usize) -> Option<Tab> {
        if index == self.active || index >= self.slots.len() {
            return None;
        }
        let removed = self.slots.remove(index)?;
        if index < self.active {
            self.active -= 1;
        }
        Some(removed)
    }

    /// 关闭活动标签：容器里还有别的标签时，返回接管窗口的相邻标签。
    fn close_active(&mut self) -> Option<Tab> {
        if self.slots.len() <= 1 {
            return None;
        }
        self.slots.remove(self.active);
        let index = self.active.min(self.slots.len() - 1);
        let tab = self.slots[index].take()?;
        self.active = index;
        Some(tab)
    }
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
        Self {
            state: None,
            initial,
            recent,
            _instance: None,
            ready: None,
            title: String::new(),
            view: ViewState::new(1.0, [0.0, 0.0]),
            preedit: String::new(),
            modifiers: ModifiersState::empty(),
            cursor: [0.0, 0.0],
            pointer: Pointer::Idle,
            last_click_at: None,
            last_clicked_topic: None,
            last_blank_click: None,
            outline_visible: true,
            minimap_visible: true,
            minimap_rect: None,
            about_open: false,
            quit_requested: false,
            context_menu: None,
            search_open: false,
            view_panel_open: false,
            search_query: String::new(),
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
            shortcut_recording: None,
            typing_topic: None,
        }
    }
}

struct WindowState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    app: MindMapApp,
    layout: Layout,
    next_autosave: Instant,
    egui_ctx: egui::Context,
    egui_winit: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    outline: OutlineState,
    /// 最近一次非最大化时的窗口位置/大小，关闭时落盘
    placement: WindowPlacement,
}

impl Shell {
    fn viewport(&self) -> Option<[f32; 2]> {
        self.state
            .as_ref()
            .map(|state| [state.config.width as f32, state.config.height as f32])
    }

    /// 菜单栏与（可见时的）大纲侧栏占用的物理像素，画布居中与命中测试都要扣掉。
    fn chrome_pixels(&self, scale: f64) -> [f32; 2] {
        // 演示模式隐藏全部外壳，画布占满整屏（M09-01）
        if self.presentation.is_some() {
            return [0.0, 0.0];
        }
        [
            if self.outline_visible {
                sidebar_pixels(scale)
            } else {
                0.0
            },
            CHROME_HEIGHT * scale as f32,
        ]
    }

    /// 指针是否落在顶部菜单栏、左侧侧栏或小地图内：这些区域交给 egui，不触发画布手势。
    fn pointer_in_chrome(&self) -> bool {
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
            let chrome = self.chrome_pixels(state.window.scale_factor());
            self.cursor[0] < chrome[0] || self.cursor[1] < chrome[1]
        })
    }

    fn rebuild_layout(&mut self) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match visible_layout(&mut state.app) {
            Ok(layout) => state.layout = layout,
            Err(error) => eprintln!("布局失败: {error}"),
        }
    }

    /// 进入演示模式（M09-01）：全屏、隐藏外壳、只显示根节点，之后逐步展开。
    fn start_presentation(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let order = state.app.presentation_order();
        if order.is_empty() {
            return;
        }
        self.presentation = Some(Presentation {
            order,
            index: 0,
            outline: self.outline_visible,
            minimap: self.minimap_visible,
        });
        self.outline_visible = false;
        self.minimap_visible = false;
        self.search_open = false;
        self.view_panel_open = false;
        self.about_open = false;
        self.element_editor = None;
        self.node_meta_editor = None;
        if let Some(state) = self.state.as_ref() {
            state
                .window
                .set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
        }
        self.apply_presentation_layout();
    }

    /// 按当前进度裁剪布局：只保留已展开的节点，并把视图适配到剩余内容。
    fn apply_presentation_layout(&mut self) {
        let Some(presentation) = self.presentation.as_ref() else {
            return;
        };
        let keep: std::collections::BTreeSet<TopicId> = presentation.order
            [..=presentation.index.min(presentation.order.len() - 1)]
            .iter()
            .copied()
            .collect();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.layout() {
            Ok(mut layout) => {
                layout.retain_topics(&keep);
                let viewport = [state.config.width as f32, state.config.height as f32];
                self.view = fit_view(layout.bounds, viewport, state.window.scale_factor(), false);
                state.layout = layout;
                state.window.request_redraw();
            }
            Err(error) => eprintln!("演示布局失败: {error}"),
        }
    }

    /// 键盘翻页（M09-02）；到头时停在原地。
    fn step_presentation(&mut self, forward: bool) {
        let Some(presentation) = self.presentation.as_mut() else {
            return;
        };
        if forward {
            if presentation.index + 1 >= presentation.order.len() {
                return;
            }
            presentation.index += 1;
        } else if presentation.index > 0 {
            presentation.index -= 1;
        } else {
            return;
        }
        self.apply_presentation_layout();
    }

    /// 退出演示（Esc）：恢复外壳、全屏状态与完整布局。
    fn exit_presentation(&mut self) {
        let Some(presentation) = self.presentation.take() else {
            return;
        };
        self.outline_visible = presentation.outline;
        self.minimap_visible = presentation.minimap;
        if let Some(state) = self.state.as_ref() {
            state.window.set_fullscreen(None);
        }
        self.rebuild_layout();
        self.request_redraw();
    }

    /// 打开元素文字编辑弹窗，当前文字作为初值。
    fn open_element_editor(&mut self, target: ElementTarget) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let text = state.app.element_label(target).unwrap_or_default();
        let heading = match target {
            ElementTarget::Relationship(_) => "联系线",
            ElementTarget::Boundary(_) => "外框",
            ElementTarget::Summary(_) => "概要",
        };
        self.element_editor = Some(ElementEditor {
            target,
            heading: heading.to_owned(),
            text,
        });
        self.request_redraw();
    }

    /// 打开节点元信息编辑弹窗（M06），当前值作为初值。
    fn open_node_meta_editor(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let id = state.app.selected();
        let meta = state.app.node_meta(id);
        self.node_meta_editor = Some(NodeMetaEditor {
            id,
            notes: meta.notes,
            labels: meta.labels.join(", "),
            hyperlink: meta.hyperlink.unwrap_or_default(),
            markers: meta.markers,
        });
        self.request_redraw();
    }

    /// 打开局部文字样式弹窗（M13-02），当前标题与已有区间作为初值。
    fn open_rich_text_editor(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let topic = state.app.selected();
        let title = state.app.selected_title();
        let base_runs = state.app.selected_runs();
        self.rich_text_editor = Some(RichTextEditor {
            topic,
            title,
            base_runs,
            start: 0,
            end: 0,
            bold: false,
            color: None,
        });
        self.request_redraw();
    }

    /// 打开公式弹窗（M13-03），当前源码作为初值。
    fn open_formula_editor(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let topic = state.app.selected();
        let source = state.app.selected_formula().unwrap_or_default();
        self.formula_editor = Some(FormulaEditor { topic, source });
        self.request_redraw();
    }

    /// 选择图片文件并作为内嵌图片挂到选中节点（M13-04）。
    fn insert_image(&mut self) {
        let Some(path) = dialogs::open_file("插入图片", &image_filters()) else {
            return;
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("读取图片失败: {error}");
                return;
            }
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "图片".to_owned());
        let mut asset = BinaryAsset::new(name, image_mime(&path), &bytes);
        // 记录像素尺寸，布局才能按比例预留空间；解码失败时给一个保守尺寸兜底
        match image::image_dimensions(&path) {
            Ok((width, height)) => asset = asset.with_size(width, height),
            Err(_) => asset = asset.with_size(320, 200),
        }
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.set_image_for_selection(Some(asset)) {
                eprintln!("插入图片失败: {error}");
                return;
            }
        }
        self.rebuild_layout();
        self.request_redraw();
    }

    /// 选择任意文件作为附件内嵌进文档（M13-04）。
    fn add_attachment(&mut self) {
        let filters = [FileFilter::new("所有文件 (*.*)", "*.*")];
        let Some(path) = dialogs::open_file("添加附件", &filters) else {
            return;
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("读取附件失败: {error}");
                return;
            }
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "附件".to_owned());
        let asset = BinaryAsset::new(name, "application/octet-stream", &bytes);
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.add_attachment(asset) {
                eprintln!("添加附件失败: {error}");
                return;
            }
        }
        self.request_redraw();
    }

    /// 把选中节点的附件逐个导出到用户选择的位置。
    fn save_attachments(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let attachments = state.app.selected_attachments();
        if attachments.is_empty() {
            return;
        }
        let base = documents_directory();
        let filters = [FileFilter::new("所有文件 (*.*)", "*.*")];
        for asset in attachments {
            let suggested = base.join(&asset.name);
            let Some(path) = dialogs::save_file("导出附件", &suggested, &filters) else {
                break;
            };
            match asset.decode() {
                Ok(bytes) => match std::fs::write(&path, bytes) {
                    Ok(()) => println!("已导出附件 {}", path.display()),
                    Err(error) => eprintln!("写入附件失败: {error}"),
                },
                Err(error) => eprintln!("附件解码失败: {error}"),
            }
        }
    }

    /// 快捷键配置写盘；失败只记日志，不打断操作。
    fn save_shortcuts(&self) {
        if let Err(error) = self.shortcuts.save(&self.shortcuts_path) {
            eprintln!("保存快捷键设置失败: {error}");
        }
    }

    /// 落实一个自定义快捷键动作。
    fn dispatch_shortcut(&mut self, action: ShortcutAction) {
        match action {
            ShortcutAction::Rename => {
                self.typing_topic = None;
                if let Some(state) = self.state.as_mut() {
                    state.app.begin_edit();
                }
                self.update_ime_area();
                self.request_redraw();
            }
            other => self.apply_key(shortcut_key(other)),
        }
    }

    fn request_redraw(&self) {
        if let Some(state) = self.state.as_ref() {
            state.window.request_redraw();
        }
    }

    /// 文件路径与脏标记都反映到标题栏，避免用户不知道当前编辑的是哪份文档。
    fn update_title(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let title = window_title(state.app.current_path(), state.app.is_dirty());
        if title != self.title {
            state.window.set_title(&title);
            self.title = title;
        }
    }

    /// 把节点右下方设为 IME 候选框锚点，避免候选框跑到窗口角落。
    fn update_ime_area(&self) {
        let (Some(state), Some(viewport)) = (self.state.as_ref(), self.viewport()) else {
            return;
        };
        let Some(rect) = state
            .layout
            .screen_rect(state.app.selected(), &self.view, viewport)
        else {
            return;
        };
        // screen_rect 已经是物理像素，winit 的 IME 锚点也用物理像素，不能再乘缩放比
        state.window.set_ime_cursor_area(
            PhysicalPosition::new(rect.right() as f64, rect.bottom() as f64),
            PhysicalSize::new(4, (rect.height as u32).max(8)),
        );
    }

    fn apply_key(&mut self, key: Key) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let Err(error) = state.app.handle_key(key.clone()) {
            eprintln!("按键处理失败: {error}");
            return;
        }
        // 只有继续删改文字时保持「连续输入」会话，其余按键都结束这一轮
        if !matches!(
            key,
            Key::Backspace | Key::Delete | Key::ArrowLeft | Key::ArrowRight
        ) {
            self.typing_topic = None;
        }
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    fn apply_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let Some(state) = self.state.as_mut() else {
            return;
        };
        // 布局每帧都会提交编辑并结束编辑态；同一节点的连续字符要接着已有标题写，
        // 否则每个字符都会从空标题重新开始（中文逐字输入/逐键输入都会中招）
        if !state.app.is_editing() && self.typing_topic == Some(state.app.selected()) {
            state.app.begin_edit();
        }
        if let Err(error) = state.app.input_text(text) {
            eprintln!("输入失败: {error}");
            return;
        }
        self.typing_topic = Some(state.app.selected());
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    fn redraw(&mut self) {
        let Some(frame) = self.acquire_frame() else {
            return;
        };
        let target = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.draw_map(&target);
        let (outline_actions, tab_actions, menu_actions) = self.draw_egui(&target);
        if let Some(state) = self.state.as_ref() {
            state.queue.present(frame);
        }
        self.apply_tab_actions(tab_actions);
        self.apply_menu_actions(menu_actions);
        self.apply_outline_actions(outline_actions);
        self.update_title();
    }

    /// 取当前帧；表面状态异常时就地重配并安排下一帧。
    fn acquire_frame(&mut self) -> Option<wgpu::SurfaceTexture> {
        let state = self.state.as_mut()?;
        match state.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                state.surface.configure(&state.device, &state.config);
                Some(frame)
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => None,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                state.surface.configure(&state.device, &state.config);
                state.window.request_redraw();
                None
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                eprintln!("表面取帧触发校验错误");
                None
            }
        }
    }

    fn draw_map(&mut self, target: &wgpu::TextureView) {
        let theme = self.theme();
        let Some(state) = self.state.as_mut() else {
            return;
        };

        let viewport = [state.config.width as f32, state.config.height as f32];
        let cursor_world = self.view.screen_to_world(self.cursor, viewport);
        // 拖拽时高亮光标下的合法落点目标，框选时画出橡皮筋矩形
        let (highlight, selection_box) = match &self.pointer {
            Pointer::Drag {
                topic, moved: true, ..
            } => {
                let legal = state
                    .layout
                    .resolve_drop(state.app.document(), *topic, cursor_world)
                    .is_some();
                (
                    if legal {
                        state.layout.hit_test(cursor_world)
                    } else {
                        None
                    },
                    None,
                )
            }
            Pointer::Marquee {
                start_world,
                current_world,
            } => (None, Some(Rect::from_points(*start_world, *current_world))),
            // 搜索命中：没有拖拽/框选手势时高亮当前结果
            _ => (self.search_highlight, None),
        };

        let preedit = if self.preedit.is_empty() {
            None
        } else {
            let anchor = state
                .layout
                .node(state.app.selected())
                .map(|node| [node.rect.x, node.rect.bottom() + 6.0])
                .unwrap_or([0.0, 0.0]);
            Some(Preedit {
                text: self.preedit.clone(),
                world_anchor: anchor,
            })
        };

        let options = RenderOptions {
            layout: LayoutConfig::default(),
            selected: Some(state.app.selected()),
            width: state.config.width,
            height: state.config.height,
            view: Some(self.view),
            preedit,
            highlight,
            selection_box,
            transparent: false,
            scale: 1.0,
            theme,
        };
        let (document, text) = state.app.document_and_text();
        if let Err(error) = state.renderer.draw(
            om_render::SurfaceTarget {
                view: target,
                format: state.config.format,
            },
            document,
            &state.layout,
            text,
            options,
            self.view,
        ) {
            eprintln!("绘制失败: {error}");
        }
    }

    /// 在已画好的地图上叠加菜单栏、标签条与侧栏，返回需要落实的操作。
    fn draw_egui(
        &mut self,
        target: &wgpu::TextureView,
    ) -> (Vec<OutlineAction>, Vec<TabAction>, Vec<MenuAction>) {
        let Some(state) = self.state.as_mut() else {
            return (Vec::new(), Vec::new(), Vec::new());
        };
        let raw_input = state.egui_winit.take_egui_input(&state.window);
        let ctx = state.egui_ctx.clone();
        let app = &state.app;
        let outline_state = &mut state.outline;
        let outline_visible = self.outline_visible;
        let minimap_visible = self.minimap_visible;
        let view = self.view;
        let about_open = self.about_open;
        let context_menu = self.context_menu;
        let search_open = self.search_open;
        let search_query = &self.search_query;
        let search_hits = &self.search_hits;
        let search_index = self.search_index;
        let mut outline_actions = Vec::new();
        let mut tab_actions = Vec::new();
        let mut menu_actions = Vec::new();
        let mut context_actions = Vec::new();
        let mut search_actions = Vec::new();
        let mut minimap_rect = None;
        let mut minimap_center = None;
        let mut close_about = false;
        // 小地图与相机都按物理像素算，chrome 用量化的物理像素扣掉菜单栏/侧栏
        let presenting = self.presentation.is_some();
        let viewport = [state.config.width as f32, state.config.height as f32];
        let scale = state.window.scale_factor() as f32;
        let chrome = if presenting {
            [0.0, 0.0]
        } else {
            [
                if outline_visible {
                    sidebar_pixels(scale as f64)
                } else {
                    0.0
                },
                CHROME_HEIGHT * scale,
            ]
        };
        let tabs = &self.tabs;
        let active_tab = self.tabs.active();
        let mut tab_labels = Vec::with_capacity(tabs.len());
        for slot in &tabs.slots {
            match slot {
                Some(tab) => tab_labels.push(TabLabel::of(&tab.app)),
                None => tab_labels.push(TabLabel::of(app)),
            }
        }
        let layout = &state.layout;
        let layout_kind = app.layout_kind();
        let branch_layout = app.branch_layout(app.selected());
        let selected_shape = app.shape(app.selected());
        let elements = app.elements();
        let view_panel_open = self.view_panel_open;
        let presentation_page = self
            .presentation
            .as_ref()
            .map(|presentation| (presentation.index + 1, presentation.order.len()));
        let filter_marker = app.filter().and_then(|filter| filter.marker.clone());
        let filter_label = app.filter().and_then(|filter| filter.label.clone());
        let focus = app.focus();
        let focus_title = focus
            .and_then(|id| app.document().topic(id).map(|topic| topic.title.clone()))
            .unwrap_or_else(|| "无".to_owned());
        let available_markers = app.available_markers();
        let available_labels = app.available_labels();
        let selected_style = app.selected_style();
        let selected_icons = app.selected_icons();
        let selected_image = app.selected_image();
        let attachment_count = app.selected_attachments().len();
        let stats = app.stats();
        let mut view_actions = Vec::new();
        let mut element_editor = self.element_editor.clone();
        let mut element_apply = false;
        let mut element_cancel = false;
        let mut node_meta_editor = self.node_meta_editor.clone();
        let mut node_meta_apply = false;
        let mut node_meta_cancel = false;
        let mut rich_text_editor = self.rich_text_editor.clone();
        let mut rich_text_apply = false;
        let mut rich_text_cancel = false;
        let mut formula_editor = self.formula_editor.clone();
        let mut formula_apply = false;
        let mut formula_cancel = false;
        let shortcuts_open = self.shortcuts_open;
        let shortcuts = self.shortcuts.clone();
        let shortcut_recording = self.shortcut_recording;
        let mut start_shortcut_recording = None;
        let mut shortcut_actions = Vec::new();
        let mut shortcuts_still_open = shortcuts_open;
        let panel_frame = egui::Frame::new()
            .fill(crate::ui_theme::CHROME_BG)
            .stroke(egui::Stroke::NONE)
            .inner_margin(egui::Margin::symmetric(0, 0));
        let menu_frame = egui::Frame::new()
            .fill(crate::ui_theme::CHROME_BG)
            .inner_margin(egui::Margin::symmetric(8, 4));
        let toolbar_frame = egui::Frame::new()
            .fill(crate::ui_theme::BAR_BG)
            .inner_margin(egui::Margin::symmetric(8, 0));
        let tab_frame = egui::Frame::new()
            .fill(crate::ui_theme::CHROME_BG)
            .inner_margin(egui::Margin::symmetric(8, 0));
        let zoom_percent = (view.zoom * 100.0).round() as i32;
        let node_count = stats.nodes;
        let mut full_output = ctx.run_ui(raw_input, |ui| {
            if !presenting {
                egui::Panel::top("menubar")
                    .exact_size(MENU_HEIGHT)
                    .frame(menu_frame)
                    .show(ui, |ui| {
                        menu_actions = menu_bar(
                            ui,
                            MenuToggles {
                                outline: outline_visible,
                                minimap: minimap_visible,
                                view_panel: view_panel_open,
                                theme: self.theme_index,
                            },
                            layout_kind,
                            branch_layout,
                            (selected_shape, &selected_style),
                            &elements,
                            &selected_icons,
                            selected_image.is_some(),
                            attachment_count,
                            self.export_scope,
                        );
                        hairline_bottom(ui);
                    });
                egui::Panel::top("toolbar")
                    .exact_size(TOOLBAR_HEIGHT)
                    .frame(toolbar_frame)
                    .show(ui, |ui| {
                        menu_actions.extend(tool_bar(ui, node_count, zoom_percent));
                        hairline_bottom(ui);
                    });
                egui::Panel::top("tabbar")
                    .exact_size(TAB_HEIGHT)
                    .frame(tab_frame)
                    .show(ui, |ui| {
                        tab_actions = tab_bar(ui, &tab_labels, active_tab);
                        hairline_bottom(ui);
                    });
            }
            if outline_visible && !presenting {
                egui::Panel::left("outline")
                    .resizable(false)
                    .exact_size(outline::SIDEBAR_WIDTH)
                    .frame(panel_frame)
                    .show(ui, |ui| {
                        outline_actions = outline::show(ui, app, outline_state);
                    });
            }
            if minimap_visible && !presenting {
                let output = show_minimap(ui.ctx(), layout, view, viewport, chrome, ui.max_rect());
                minimap_rect = output.rect;
                minimap_center = output.center;
            }
            // 演示进度浮层（M09）：只留一行提示，不遮挡画布
            if let Some((page, total)) = presentation_page {
                egui::Area::new(egui::Id::unique("presentation-hud"))
                    .anchor(egui::Align2::CENTER_TOP, [0.0, 12.0])
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::menu(ui.style()).show(ui, |ui| {
                            ui.label(format!("演示 {page}/{total} · ←/→ 或空格翻页 · Esc 退出"));
                        });
                    });
            }
            if about_open {
                egui::Window::new("关于 OpenMind")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ui.ctx(), |ui| {
                        ui.label(
                            egui::RichText::new(format!("OpenMind {}", env!("CARGO_PKG_VERSION")))
                                .strong(),
                        );
                        ui.label("Rust + wgpu 桌面思维导图");
                        ui.add_space(6.0);
                        ui.label("Tab 子节点 · Enter 同级 · F2 重命名 · 空格折叠");
                        ui.label("Ctrl+N/O/S · Ctrl+W 关标签 · Ctrl+Tab 换标签");
                        ui.label("Shift 框选 · 滚轮缩放 · 空白拖拽平移 · F5 演示");
                        ui.label("双击空白插入自由主题，拖动自由主题可自由定位");
                        ui.add_space(6.0);
                        ui.label("许可证：MIT OR Apache-2.0");
                        ui.label("内置字体：Noto Sans SC（SIL Open Font License 1.1）");
                        ui.weak("插件/依赖许可详见安装目录 licenses 文件夹");
                        ui.add_space(6.0);
                        if crate::ui_theme::secondary_button(ui, "关闭") {
                            close_about = true;
                        }
                    });
            }
            if let Some(editor) = element_editor.as_mut() {
                egui::Window::new(format!("编辑{}文字", editor.heading))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ui.ctx(), |ui| {
                        ui.label("文字（留空表示不显示）");
                        ui.add(egui::TextEdit::singleline(&mut editor.text).desired_width(260.0));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if crate::ui_theme::primary_button(ui, "应用") {
                                element_apply = true;
                            }
                            if crate::ui_theme::secondary_button(ui, "取消") {
                                element_cancel = true;
                            }
                        });
                    });
            }
            if let Some(editor) = node_meta_editor.as_mut() {
                egui::Window::new("节点信息")
                    .collapsible(false)
                    .resizable(true)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ui.ctx(), |ui| {
                        ui.label("备注（支持多行，留空表示无）");
                        ui.add(
                            egui::TextEdit::multiline(&mut editor.notes)
                                .desired_rows(4)
                                .desired_width(320.0),
                        );
                        ui.add_space(6.0);
                        ui.label("标签（用逗号分隔，可填多个）");
                        ui.add(egui::TextEdit::singleline(&mut editor.labels).desired_width(320.0));
                        ui.add_space(6.0);
                        ui.label("标记（可多选）");
                        ui.horizontal_wrapped(|ui| {
                            for (key, label) in om_core::MARKER_PRESETS {
                                let mut checked = editor.markers.iter().any(|item| item == key);
                                if ui.checkbox(&mut checked, label).changed() {
                                    if checked {
                                        editor.markers.push(key.to_owned());
                                    } else {
                                        editor.markers.retain(|item| item != key);
                                    }
                                }
                            }
                        });
                        ui.add_space(6.0);
                        ui.label("超链接（URL 或本地路径，留空表示无）");
                        ui.add(
                            egui::TextEdit::singleline(&mut editor.hyperlink).desired_width(320.0),
                        );
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if crate::ui_theme::primary_button(ui, "应用") {
                                node_meta_apply = true;
                            }
                            if crate::ui_theme::secondary_button(ui, "取消") {
                                node_meta_cancel = true;
                            }
                        });
                    });
            }
            if let Some(editor) = rich_text_editor.as_mut() {
                egui::Window::new("局部文字样式")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ui.ctx(), |ui| {
                        ui.label("在标题里选中一段文字；不选则应用到整条标题");
                        let output = egui::TextEdit::singleline(&mut editor.title)
                            .desired_width(380.0)
                            .id_salt("rich-text-title")
                            .show(ui);
                        if let Some(range) = output.cursor_range {
                            let (primary, secondary) = (range.primary.index.0, range.secondary.index.0);
                            editor.start = primary.min(secondary);
                            editor.end = primary.max(secondary);
                        }
                        let chars = editor.title.chars().count();
                        let hint = if editor.start == editor.end {
                            format!("未选择 · 应用时覆盖整条标题（{chars} 字）")
                        } else {
                            format!(
                                "已选第 {}-{} 个字符 / 共 {chars} 字",
                                editor.start + 1,
                                editor.end
                            )
                        };
                        ui.weak(hint);
                        ui.add_space(6.0);
                        ui.checkbox(&mut editor.bold, "加粗");
                        ui.horizontal_wrapped(|ui| {
                            ui.label("颜色：");
                            let presets: [(&str, Option<&str>); 7] = [
                                ("跟随主题", None),
                                ("深灰", Some("#1a262e")),
                                ("红", Some("#c0392b")),
                                ("蓝", Some("#1f4e9c")),
                                ("绿", Some("#1e7a46")),
                                ("橙", Some("#b5651d")),
                                ("紫", Some("#6b3fa0")),
                            ];
                            for (label, value) in presets {
                                let active = editor.color.as_deref() == value;
                                if ui.selectable_label(active, label).clicked() {
                                    editor.color = value.map(str::to_owned);
                                }
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if crate::ui_theme::primary_button(ui, "应用") {
                                rich_text_apply = true;
                            }
                            if crate::ui_theme::secondary_button(ui, "取消") {
                                rich_text_cancel = true;
                            }
                        });
                    });
            }
            if let Some(editor) = formula_editor.as_mut() {
                egui::Window::new("节点公式")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ui.ctx(), |ui| {
                        ui.label("LaTeX 子集：\\frac{a}{b}、\\alpha、x^2、\\sum 等会转成 Unicode 近似排版");
                        ui.add(
                            egui::TextEdit::singleline(&mut editor.source)
                                .desired_width(380.0)
                                .hint_text("例如 \\frac{a}{b} + \\alpha^2"),
                        );
                        ui.add_space(6.0);
                        let preview = om_core::formula_display(editor.source.trim());
                        if preview.trim().is_empty() {
                            ui.weak("预览：（空，留空保存表示移除公式）");
                        } else {
                            ui.label(format!("预览：{preview}"));
                        }
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if crate::ui_theme::primary_button(ui, "应用") {
                                formula_apply = true;
                            }
                            if crate::ui_theme::secondary_button(ui, "取消") {
                                formula_cancel = true;
                            }
                        });
                    });
            }
            if shortcuts_still_open {
                let mut open = shortcuts_still_open;
                let mut close_clicked = false;
                egui::Window::new("快捷键设置")
                    .open(&mut open)
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .show(ui.ctx(), |ui| {
                        ui.weak("点「修改」后直接按新组合键；Esc 取消。同一按键只归属一个动作。");
                        egui::Grid::new("shortcut-grid")
                            .striped(true)
                            .num_columns(3)
                            .min_col_width(80.0)
                            .show(ui, |ui| {
                                for action in ShortcutAction::ALL {
                                    ui.label(action.label());
                                    let binding = shortcuts
                                        .binding(action)
                                        .unwrap_or_else(|| "（未绑定）".to_owned());
                                    ui.label(egui::RichText::new(binding).monospace());
                                    ui.horizontal(|ui| {
                                        let recording = shortcut_recording == Some(action);
                                        let label = if recording { "按下新键…" } else { "修改" };
                                        if ui.small_button(label).clicked() {
                                            start_shortcut_recording = Some(action);
                                        }
                                        if ui
                                            .add_enabled(
                                                !shortcuts.is_default(action),
                                                egui::Button::new("恢复默认").small(),
                                            )
                                            .clicked()
                                        {
                                            shortcut_actions
                                                .push(MenuAction::ResetShortcut(action));
                                        }
                                    });
                                    ui.end_row();
                                }
                            });
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.button("全部恢复默认").clicked() {
                                shortcut_actions.push(MenuAction::ResetAllShortcuts);
                            }
                            if crate::ui_theme::secondary_button(ui, "关闭") {
                                close_clicked = true;
                            }
                        });
                    });
                shortcuts_still_open = open && !close_clicked;
            }
            if view_panel_open {
                let mut panel_actions = Vec::new();
                egui::Area::new(egui::Id::unique("view-panel"))
                    .fixed_pos(egui::pos2(
                        ui.max_rect().right() - 320.0,
                        CHROME_HEIGHT + 10.0,
                    ))
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::menu(ui.style()).show(ui, |ui| {
                            ui.set_min_width(300.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("辅助视图").strong());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("关闭").clicked() {
                                            panel_actions.push(MenuAction::ToggleViewPanel);
                                        }
                                    },
                                );
                            });
                            ui.separator();
                            ui.label("按标记筛选（M10-03）");
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .selectable_label(filter_marker.is_none(), "全部")
                                    .clicked()
                                {
                                    panel_actions
                                        .push(MenuAction::SetFilter(None, filter_label.clone()));
                                }
                                for marker in &available_markers {
                                    let active = filter_marker.as_deref() == Some(marker.as_str());
                                    if ui.selectable_label(active, marker_label(marker)).clicked() {
                                        panel_actions.push(MenuAction::SetFilter(
                                            Some(marker.clone()),
                                            filter_label.clone(),
                                        ));
                                    }
                                }
                            });
                            ui.label("按标签筛选");
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .selectable_label(filter_label.is_none(), "全部")
                                    .clicked()
                                {
                                    panel_actions
                                        .push(MenuAction::SetFilter(filter_marker.clone(), None));
                                }
                                for label in &available_labels {
                                    let active = filter_label.as_deref() == Some(label.as_str());
                                    if ui.selectable_label(active, label).clicked() {
                                        panel_actions.push(MenuAction::SetFilter(
                                            filter_marker.clone(),
                                            Some(label.clone()),
                                        ));
                                    }
                                }
                            });
                            ui.separator();
                            ui.label(format!("聚焦：{focus_title}"));
                            ui.horizontal(|ui| {
                                if ui.button("聚焦选中分支").clicked() {
                                    panel_actions.push(MenuAction::FocusSelection);
                                }
                                if focus.is_some() && ui.button("退出聚焦").clicked() {
                                    panel_actions.push(MenuAction::ClearFocus);
                                }
                            });
                            ui.separator();
                            ui.label(format!(
                                "统计（M10-05）：节点 {} · 最大层级 {} · 字数 {}",
                                stats.nodes, stats.depth, stats.chars
                            ));
                        });
                    });
                view_actions = panel_actions;
            }
            if search_open {
                let screen = ui.max_rect();
                egui::Area::new(egui::Id::unique("search-panel"))
                    .fixed_pos(egui::pos2(screen.center().x - 210.0, CHROME_HEIGHT + 10.0))
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::menu(ui.style()).show(ui, |ui| {
                            ui.set_min_width(420.0);
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("搜索").strong());
                                let query = if search_query.is_empty() {
                                    "输入关键字后按回车跳转".to_owned()
                                } else {
                                    format!("{search_query}▌")
                                };
                                let color = if search_query.is_empty() {
                                    egui::Color32::from_rgb(126, 138, 130)
                                } else {
                                    egui::Color32::from_rgb(38, 48, 44)
                                };
                                ui.label(egui::RichText::new(query).monospace().color(color));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("关闭").clicked() {
                                            search_actions.push(MenuAction::SearchClose);
                                        }
                                    },
                                );
                            });
                            ui.separator();
                            if search_query.trim().is_empty() {
                                ui.weak("Ctrl+F 打开 · Esc 关闭 · 匹配全部节点标题");
                            } else if search_hits.is_empty() {
                                ui.weak("没有匹配的节点");
                            } else {
                                ui.weak(format!(
                                    "{} 个结果 · ↑↓ 切换 · 回车跳转",
                                    search_hits.len()
                                ));
                                egui::ScrollArea::vertical()
                                    .max_height(260.0)
                                    .show(ui, |ui| {
                                        for (index, hit) in search_hits.iter().enumerate() {
                                            let indent =
                                                "　".repeat(hit.depth.saturating_sub(1).min(6));
                                            let title = if hit.title.trim().is_empty() {
                                                "（空标题）"
                                            } else {
                                                hit.title.as_str()
                                            };
                                            let label = format!("{indent}{title}");
                                            if ui
                                                .selectable_label(index == search_index, label)
                                                .clicked()
                                            {
                                                search_actions.push(MenuAction::SearchJump(hit.id));
                                            }
                                        }
                                    });
                            }
                        });
                    });
            }
            if let Some(position) = context_menu {
                let points_per_pixel = ui.ctx().pixels_per_point();
                let anchor = egui::pos2(
                    position[0] / points_per_pixel,
                    position[1] / points_per_pixel,
                );
                egui::Area::new(egui::Id::unique("context-menu"))
                    .fixed_pos(anchor)
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::menu(ui.style()).show(ui, |ui| {
                            ui.set_min_width(158.0);
                            for (label, action) in [
                                ("重命名", MenuAction::Edit),
                                ("新建子节点      Tab", MenuAction::Key(Key::Tab)),
                                ("新建同级        Enter", MenuAction::Key(Key::Enter)),
                                ("升一级          Shift+Tab", MenuAction::Key(Key::Outdent)),
                                ("折叠 / 展开", MenuAction::Key(Key::ToggleCollapse)),
                                ("删除            Delete", MenuAction::Key(Key::Delete)),
                                ("复制            Ctrl+C", MenuAction::Key(Key::Copy)),
                                ("粘贴            Ctrl+V", MenuAction::Key(Key::Paste)),
                            ] {
                                if ui.button(label).clicked() {
                                    context_actions.push(action);
                                }
                            }
                            ui.menu_button("形状", |ui| {
                                for shape in NodeShape::ALL {
                                    let label = if shape == selected_shape {
                                        format!("✓ {}", shape.label())
                                    } else {
                                        format!("　{}", shape.label())
                                    };
                                    if ui.button(label).clicked() {
                                        context_actions.push(MenuAction::Shape(shape));
                                        ui.close();
                                    }
                                }
                            });
                            if ui.button("节点信息（备注/标记/标签/链接）…").clicked()
                            {
                                context_actions.push(MenuAction::EditNodeMeta);
                                ui.close();
                            }
                            ui.menu_button("高级元素", |ui| {
                                if ui.button("联系线").clicked() {
                                    context_actions.push(MenuAction::AddRelationship);
                                    ui.close();
                                }
                                if ui.button("外框").clicked() {
                                    context_actions.push(MenuAction::AddBoundary);
                                    ui.close();
                                }
                                if ui.button("概要").clicked() {
                                    context_actions.push(MenuAction::AddSummary);
                                    ui.close();
                                }
                                if ui.button("删除关联元素").clicked() {
                                    context_actions.push(MenuAction::RemoveElements);
                                    ui.close();
                                }
                            });
                        });
                    });
            }
        });
        // 小地图点击/拖拽：直接把视口中心移过去，和「居中选中」用同一套遮挡补偿
        if let Some(center) = minimap_center {
            self.view.center = center;
            state.window.request_redraw();
        }
        // 小地图首帧位置可能还没稳定（Area 布局/动画），位置变化时补一帧避免停在错误位置
        if minimap_rect != self.minimap_rect {
            state.window.request_redraw();
        }
        self.minimap_rect = minimap_rect;
        if !context_actions.is_empty() {
            self.context_menu = None;
        }
        menu_actions.extend(context_actions);
        menu_actions.extend(search_actions);
        menu_actions.extend(view_actions);
        self.about_open = about_open && !close_about;
        if element_apply {
            if let Some(editor) = element_editor.as_ref() {
                menu_actions.push(MenuAction::SetElementLabel(
                    editor.target,
                    editor.text.clone(),
                ));
            }
            self.element_editor = None;
        } else if element_cancel {
            self.element_editor = None;
        } else {
            self.element_editor = element_editor;
        }
        if node_meta_apply {
            if let Some(editor) = node_meta_editor.as_ref() {
                let labels = editor
                    .labels
                    .split([',', '，'])
                    .map(|label| label.trim().to_owned())
                    .filter(|label| !label.is_empty())
                    .collect::<Vec<_>>();
                menu_actions.push(MenuAction::SetNodeMeta(
                    editor.id,
                    crate::NodeMeta {
                        notes: editor.notes.clone(),
                        markers: editor.markers.clone(),
                        labels,
                        hyperlink: Some(editor.hyperlink.trim().to_owned())
                            .filter(|link| !link.is_empty()),
                    },
                ));
            }
            self.node_meta_editor = None;
        } else if node_meta_cancel {
            self.node_meta_editor = None;
        } else {
            self.node_meta_editor = node_meta_editor;
        }
        if rich_text_apply {
            if let Some(editor) = rich_text_editor.as_ref() {
                let mut start = char_to_byte(&editor.title, editor.start);
                let mut end = char_to_byte(&editor.title, editor.end);
                if start == end {
                    // 没选择就按整条标题处理，符合「全选后再调样式」的直觉
                    start = 0;
                    end = editor.title.len();
                }
                let runs = apply_run_style(
                    &editor.base_runs,
                    start,
                    end,
                    editor.bold,
                    editor.color.clone(),
                );
                menu_actions.push(MenuAction::SetRichText(
                    editor.topic,
                    editor.title.clone(),
                    runs,
                ));
            }
            self.rich_text_editor = None;
        } else if rich_text_cancel {
            self.rich_text_editor = None;
        } else {
            self.rich_text_editor = rich_text_editor;
        }
        if formula_apply {
            if let Some(editor) = formula_editor.as_ref() {
                let source = editor.source.trim();
                let value = if source.is_empty() {
                    None
                } else {
                    Some(source.to_owned())
                };
                menu_actions.push(MenuAction::SetFormula(value));
            }
            self.formula_editor = None;
        } else if formula_cancel {
            self.formula_editor = None;
        } else {
            self.formula_editor = formula_editor;
        }
        if let Some(action) = start_shortcut_recording {
            self.shortcut_recording = Some(action);
            state.window.request_redraw();
        }
        self.shortcuts_open = shortcuts_still_open;
        menu_actions.extend(shortcut_actions);
        state
            .egui_winit
            .handle_platform_output(&state.window, full_output.platform_output);
        let paint_jobs = ctx.tessellate(full_output.shapes, full_output.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [state.config.width, state.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };
        for (id, deltas) in &full_output.textures_delta.set {
            for delta in deltas {
                state
                    .egui_renderer
                    .update_texture(&state.device, &state.queue, *id, delta);
            }
        }
        let mut encoder = state
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("egui pass"),
            });
        let commands = state.egui_renderer.update_buffers(
            &state.device,
            &state.queue,
            &mut encoder,
            &paint_jobs,
            &screen,
        );
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        // 地图已经画进同一张纹理，侧栏只做叠加
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut pass = pass.forget_lifetime();
            state.egui_renderer.render(&mut pass, &paint_jobs, &screen);
        }
        state.queue.submit(
            commands
                .into_iter()
                .chain(std::iter::once(encoder.finish())),
        );
        for id in &full_output.textures_delta.free {
            state.egui_renderer.free_texture(id);
        }
        // 已全部应用；不清空的话 debug 构建会在 TexturesDelta 析构时 panic
        full_output.textures_delta.clear();
        (outline_actions, tab_actions, menu_actions)
    }

    /// 落实大纲列表的操作：选中并居中，或切换展开状态。
    fn apply_outline_actions(&mut self, actions: Vec<OutlineAction>) {
        if actions.is_empty() {
            return;
        }
        for action in actions {
            match action {
                OutlineAction::Select(id) => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.select(id) {
                            eprintln!("大纲选中失败: {error}");
                            continue;
                        }
                    }
                    self.rebuild_layout();
                    self.center_on(id);
                }
                OutlineAction::Toggle(id) => {
                    if let Some(state) = self.state.as_mut() {
                        match state.app.toggle_collapsed(id) {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(error) => {
                                eprintln!("大纲折叠失败: {error}");
                                continue;
                            }
                        }
                    }
                    self.rebuild_layout();
                }
            }
        }
        self.update_ime_area();
        self.request_redraw();
    }

    /// 落实菜单操作：文件命令、编辑按键与视图变换都复用既有入口。
    fn apply_menu_actions(&mut self, actions: Vec<MenuAction>) {
        for action in actions {
            match action {
                MenuAction::File(command) => self.run_file_command(command),
                MenuAction::Key(key) => self.apply_key(key),
                MenuAction::Edit => {
                    if let Some(state) = self.state.as_mut() {
                        state.app.begin_edit();
                    }
                    self.update_ime_area();
                    self.request_redraw();
                }
                MenuAction::ZoomIn => self.zoom_at_cursor(1.12),
                MenuAction::ZoomOut => self.zoom_at_cursor(1.0 / 1.12),
                MenuAction::Fit => self.fit_all(),
                MenuAction::CenterSelected => {
                    let selected = self
                        .state
                        .as_ref()
                        .map(|state| state.app.selected())
                        .unwrap_or_else(|| TopicId(1));
                    self.center_on(selected);
                    self.request_redraw();
                }
                MenuAction::ToggleOutline => {
                    self.outline_visible = !self.outline_visible;
                    self.fit_all();
                }
                MenuAction::ToggleMinimap => {
                    self.minimap_visible = !self.minimap_visible;
                    if !self.minimap_visible {
                        self.minimap_rect = None;
                    }
                    self.request_redraw();
                }
                MenuAction::Layout(kind) => {
                    if let Some(state) = self.state.as_mut() {
                        if state.app.layout_kind() == kind {
                            continue;
                        }
                        state.app.set_layout_kind(kind);
                    }
                    self.rebuild_layout();
                    self.fit_all();
                }
                MenuAction::BranchLayout(layout) => {
                    let ids = self
                        .state
                        .as_ref()
                        .map(|state| state.app.selection())
                        .unwrap_or_default();
                    if let Some(state) = self.state.as_mut() {
                        for id in ids {
                            if let Err(error) = state.app.set_branch_layout(id, layout) {
                                eprintln!("设置分支布局失败: {error}");
                            }
                        }
                    }
                    self.rebuild_layout();
                    self.fit_all();
                }
                MenuAction::Shape(shape) => {
                    let changed = self
                        .state
                        .as_mut()
                        .map(|state| state.app.set_shape_of_selection(shape))
                        .transpose();
                    match changed {
                        Ok(Some(())) => {
                            self.rebuild_layout();
                            self.update_ime_area();
                            self.request_redraw();
                        }
                        Ok(None) => {}
                        Err(error) => eprintln!("设置节点形状失败: {error}"),
                    }
                }
                MenuAction::AddRelationship => {
                    let created = self
                        .state
                        .as_mut()
                        .map(|state| state.app.add_relationship_for_selection())
                        .transpose()
                        .map(|inner| inner.flatten());
                    match created {
                        Ok(Some(id)) => {
                            self.rebuild_layout();
                            self.open_element_editor(ElementTarget::Relationship(id));
                        }
                        Ok(None) => eprintln!("联系线需要至少选中两个节点"),
                        Err(error) => eprintln!("创建联系线失败: {error}"),
                    }
                }
                MenuAction::AddBoundary => {
                    let created = self
                        .state
                        .as_mut()
                        .map(|state| state.app.add_boundary_for_selection())
                        .transpose()
                        .map(|inner| inner.flatten());
                    match created {
                        Ok(Some(id)) => {
                            self.rebuild_layout();
                            self.open_element_editor(ElementTarget::Boundary(id));
                        }
                        Ok(None) => eprintln!("外框需要先选中节点"),
                        Err(error) => eprintln!("创建外框失败: {error}"),
                    }
                }
                MenuAction::AddSummary => {
                    let created = self
                        .state
                        .as_mut()
                        .map(|state| state.app.add_summary_for_selection())
                        .transpose()
                        .map(|inner| inner.flatten());
                    match created {
                        Ok(Some(id)) => {
                            self.rebuild_layout();
                            self.open_element_editor(ElementTarget::Summary(id));
                        }
                        Ok(None) => eprintln!("概要需要至少选中同一父节点下的两个节点"),
                        Err(error) => eprintln!("创建概要失败: {error}"),
                    }
                }
                MenuAction::EditElement(target) => self.open_element_editor(target),
                MenuAction::DeleteElement(target) => {
                    let deleted = self
                        .state
                        .as_mut()
                        .map(|state| state.app.delete_element(target))
                        .transpose();
                    match deleted {
                        Ok(Some(())) => {
                            self.rebuild_layout();
                            self.request_redraw();
                        }
                        Ok(None) => {}
                        Err(error) => eprintln!("删除元素失败: {error}"),
                    }
                }
                MenuAction::RemoveElements => {
                    let removed = self
                        .state
                        .as_mut()
                        .map(|state| state.app.remove_elements_for_selection())
                        .transpose();
                    match removed {
                        Ok(Some(count)) if count > 0 => {
                            self.rebuild_layout();
                            self.request_redraw();
                        }
                        Ok(_) => {}
                        Err(error) => eprintln!("删除元素失败: {error}"),
                    }
                }
                MenuAction::SetElementLabel(target, text) => {
                    let changed = self
                        .state
                        .as_mut()
                        .map(|state| state.app.set_element_label(target, text))
                        .transpose();
                    match changed {
                        Ok(Some(())) => {
                            self.rebuild_layout();
                            self.request_redraw();
                        }
                        Ok(None) => {}
                        Err(error) => eprintln!("修改元素文字失败: {error}"),
                    }
                }
                MenuAction::EditNodeMeta => self.open_node_meta_editor(),
                MenuAction::SetNodeMeta(id, meta) => {
                    let changed = self
                        .state
                        .as_mut()
                        .map(|state| state.app.set_node_meta(id, meta))
                        .transpose();
                    match changed {
                        Ok(Some(())) => {
                            self.rebuild_layout();
                            self.request_redraw();
                        }
                        Ok(None) => {}
                        Err(error) => eprintln!("保存节点信息失败: {error}"),
                    }
                }
                MenuAction::ToggleViewPanel => {
                    self.view_panel_open = !self.view_panel_open;
                    self.request_redraw();
                }
                MenuAction::SetFilter(marker, label) => {
                    if self.state.is_some() {
                        if let Some(state) = self.state.as_mut() {
                            state.app.set_filter(marker, label);
                        }
                        self.rebuild_layout();
                        self.request_redraw();
                    }
                }
                MenuAction::FocusSelection => {
                    if self.state.is_some() {
                        let id = self.state.as_ref().map(|state| state.app.selected());
                        if let Some(state) = self.state.as_mut() {
                            if let Some(id) = id {
                                if let Err(error) = state.app.set_focus(Some(id)) {
                                    eprintln!("聚焦失败: {error}");
                                }
                            }
                        }
                        self.rebuild_layout();
                        self.request_redraw();
                    }
                }
                MenuAction::ClearFocus => {
                    if self.state.is_some() {
                        if let Some(state) = self.state.as_mut() {
                            let _ = state.app.set_focus(None);
                        }
                        self.rebuild_layout();
                        self.request_redraw();
                    }
                }
                MenuAction::SetFill(fill) => {
                    if self.state.is_some() {
                        if let Some(state) = self.state.as_mut() {
                            if let Err(error) = state.app.set_fill_for_selection(fill) {
                                eprintln!("设置填充色失败: {error}");
                            }
                        }
                        self.request_redraw();
                    }
                }
                MenuAction::SetTextColor(text) => {
                    if self.state.is_some() {
                        if let Some(state) = self.state.as_mut() {
                            if let Err(error) = state.app.set_text_color_for_selection(text) {
                                eprintln!("设置文字色失败: {error}");
                            }
                        }
                        self.request_redraw();
                    }
                }
                MenuAction::SetFontScale(scale) => {
                    if self.state.is_some() {
                        if let Some(state) = self.state.as_mut() {
                            if let Err(error) = state.app.set_font_scale_for_selection(scale) {
                                eprintln!("设置字号失败: {error}");
                            }
                        }
                        self.rebuild_layout();
                        self.request_redraw();
                    }
                }
                MenuAction::SetTheme(index) => {
                    self.theme_index = index;
                    self.request_redraw();
                }
                MenuAction::OpenRichText => self.open_rich_text_editor(),
                MenuAction::SetRichText(id, title, runs) => {
                    let result = self
                        .state
                        .as_mut()
                        .map(|state| state.app.set_title_with_runs(id, title, runs))
                        .transpose();
                    match result {
                        Ok(Some(())) => {
                            self.rebuild_layout();
                            self.update_ime_area();
                            self.request_redraw();
                        }
                        Ok(None) => {}
                        Err(error) => eprintln!("应用局部文字样式失败: {error}"),
                    }
                }
                MenuAction::ToggleIcon(key) => {
                    if self.state.is_some() {
                        let mut icons = self
                            .state
                            .as_ref()
                            .map(|state| state.app.selected_icons())
                            .unwrap_or_default();
                        if let Some(position) = icons.iter().position(|icon| icon == &key) {
                            icons.remove(position);
                        } else {
                            icons.push(key);
                        }
                        if let Some(state) = self.state.as_mut() {
                            if let Err(error) = state.app.set_icons_for_selection(icons) {
                                eprintln!("设置节点图标失败: {error}");
                            }
                        }
                        self.rebuild_layout();
                        self.request_redraw();
                    }
                }
                MenuAction::ClearIcons => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.set_icons_for_selection(Vec::new()) {
                            eprintln!("清除节点图标失败: {error}");
                        }
                    }
                    self.rebuild_layout();
                    self.request_redraw();
                }
                MenuAction::OpenFormula => self.open_formula_editor(),
                MenuAction::SetFormula(source) => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.set_formula_for_selection(source) {
                            eprintln!("设置公式失败: {error}");
                        }
                    }
                    self.rebuild_layout();
                    self.request_redraw();
                }
                MenuAction::InsertImage => self.insert_image(),
                MenuAction::RemoveImage => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.set_image_for_selection(None) {
                            eprintln!("移除图片失败: {error}");
                        }
                    }
                    self.rebuild_layout();
                    self.request_redraw();
                }
                MenuAction::AddAttachment => self.add_attachment(),
                MenuAction::SaveAttachments => self.save_attachments(),
                MenuAction::ClearAttachments => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.clear_attachments() {
                            eprintln!("清空附件失败: {error}");
                        }
                    }
                    self.request_redraw();
                }
                MenuAction::OpenShortcuts => {
                    self.shortcuts_open = true;
                    self.request_redraw();
                }
                MenuAction::ResetShortcut(action) => {
                    self.shortcuts.reset(action);
                    self.save_shortcuts();
                    self.request_redraw();
                }
                MenuAction::ResetAllShortcuts => {
                    self.shortcuts.reset_all();
                    self.save_shortcuts();
                    self.request_redraw();
                }
                MenuAction::RegisterAssociation => match crate::register_document_association() {
                    Ok(()) => println!("已注册 .omind 文件关联（双击打开）"),
                    Err(error) => eprintln!("注册文件关联失败: {error}"),
                },
                MenuAction::SetExportScope(scope) => {
                    self.export_scope = scope;
                    self.request_redraw();
                }
                MenuAction::StartPresentation => self.start_presentation(),
                MenuAction::About => {
                    self.about_open = true;
                    self.request_redraw();
                }
                MenuAction::Quit => {
                    self.quit_requested = true;
                }
                MenuAction::Search => self.toggle_search(),
                MenuAction::SearchJump(id) => self.jump_search_to(id),
                MenuAction::SearchClose => self.close_search(),
                MenuAction::CloseTab => self.close_active_tab(),
                MenuAction::InsertFloating => {
                    if let Some(viewport) = self.viewport() {
                        let world = self
                            .view
                            .screen_to_world([viewport[0] * 0.5, viewport[1] * 0.5], viewport);
                        self.insert_floating_at(world);
                    }
                }
            }
        }
    }

    /// 落实标签条操作：切换、关闭或新建标签。
    fn apply_tab_actions(&mut self, actions: Vec<TabAction>) {
        for action in actions {
            match action {
                TabAction::Activate(index) => self.switch_tab(index),
                TabAction::Close(index) => self.close_tab(index),
                TabAction::New => self.new_tab(),
            }
        }
    }

    /// 切换标签：当前文档存回原槽位，把目标标签连同布局/视口一起装进窗口。
    fn switch_tab(&mut self, index: usize) {
        if index == self.tabs.active() || index >= self.tabs.len() {
            return;
        }
        // 离开前先把活动文档的未保存内容兜底
        self.preserve_unsaved();
        let Some(target) = self.tabs.take(index) else {
            return;
        };
        let active = self.tabs.active();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let Tab { app, layout, view } = target;
        let current = Tab {
            app: std::mem::replace(&mut state.app, app),
            layout: std::mem::replace(&mut state.layout, layout),
            view: std::mem::replace(&mut self.view, view),
        };
        self.tabs.store(active, current);
        self.tabs.set_active(index);
        state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.after_tab_change();
    }

    /// 在当前标签后新开一个空白标签，原标签挂起到容器里。
    fn new_tab(&mut self) {
        self.preserve_unsaved();
        self.untitled_seq += 1;
        let mut app = MindMapApp::new("中心主题");
        app.enable_autosave(
            autosave_directory(),
            &format!("untitled-{}", self.untitled_seq),
            AUTOSAVE_INTERVAL,
        );
        let layout = match app.layout() {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("新建标签布局失败: {error}");
                return;
            }
        };
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let viewport = [state.config.width as f32, state.config.height as f32];
        let view = fit_view(
            layout.bounds,
            viewport,
            state.window.scale_factor(),
            self.outline_visible,
        );
        let current = Tab {
            app: std::mem::replace(&mut state.app, app),
            layout: std::mem::replace(&mut state.layout, layout),
            view: std::mem::replace(&mut self.view, view),
        };
        let active = self.tabs.active();
        self.tabs.store(active, current);
        self.tabs.insert_after_active();
        state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.after_tab_change();
    }

    /// 关闭指定的标签；关掉活动标签时把相邻标签装进窗口。
    fn close_tab(&mut self, index: usize) {
        if self.state.is_none() || index >= self.tabs.len() {
            return;
        }
        if index != self.tabs.active() {
            if let Some(mut tab) = self.tabs.remove(index) {
                save_or_stash(&mut tab.app);
            }
            self.request_redraw();
            return;
        }
        if self.tabs.len() == 1 {
            // 只剩一个标签：不清空窗口，换成新的空白文档
            self.new_document();
            return;
        }
        self.preserve_unsaved();
        let Some(next) = self.tabs.close_active() else {
            return;
        };
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let Tab { app, layout, view } = next;
        state.app = app;
        state.layout = layout;
        self.view = view;
        state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.after_tab_change();
    }

    fn close_active_tab(&mut self) {
        self.close_tab(self.tabs.active());
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab：循环切换标签。
    fn cycle_tab(&mut self, delta: isize) {
        let length = self.tabs.len() as isize;
        if length <= 1 {
            return;
        }
        let next = (self.tabs.active() as isize + delta).rem_euclid(length) as usize;
        self.switch_tab(next);
    }

    /// 切换标签后的公共收尾：清手势、关搜索、刷新标题与 IME 锚点。
    fn after_tab_change(&mut self) {
        self.pointer = Pointer::Idle;
        self.preedit.clear();
        self.close_search();
        self.update_title();
        self.update_ime_area();
        self.request_redraw();
    }

    /// 按当前侧栏/菜单栏占用重新适配整张图。
    fn fit_all(&mut self) {
        let Some((bounds, viewport, scale)) = self.state.as_ref().map(|state| {
            (
                state.layout.bounds,
                [state.config.width as f32, state.config.height as f32],
                state.window.scale_factor(),
            )
        }) else {
            return;
        };
        self.view = fit_view(bounds, viewport, scale, self.outline_visible);
        self.request_redraw();
    }

    /// 把视口中心移到某个节点（大纲点击后跟随）。
    fn center_on(&mut self, topic: TopicId) {
        let Some((center, scale)) = self.state.as_ref().and_then(|state| {
            state.layout.node(topic).map(|node| {
                (
                    [
                        node.rect.x + node.rect.width * 0.5,
                        node.rect.y + node.rect.height * 0.5,
                    ],
                    state.window.scale_factor(),
                )
            })
        }) else {
            return;
        };
        // 侧栏与菜单栏盖住左上角，把节点视觉中心往右下挪，避免贴边
        let chrome = self.chrome_pixels(scale);
        let offset = [
            chrome[0] * 0.5 / self.view.zoom,
            chrome[1] * 0.5 / self.view.zoom,
        ];
        self.view.center = [center[0] - offset[0], center[1] - offset[1]];
    }

    fn zoom_at_cursor(&mut self, factor: f32) {
        let Some(viewport) = self.viewport() else {
            return;
        };
        let anchor = self.view.screen_to_world(self.cursor, viewport);
        self.view.zoom_at(factor, anchor);
        self.request_redraw();
    }
}

impl ApplicationHandler<UserEvent> for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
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
        let adapter =
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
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
        match self.initial.take() {
            Some(path) => {
                match app.open(&path) {
                    Ok(_) => {
                        if let Err(error) = self.recent.record(&path) {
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
            }
            None => {
                app.enable_autosave(
                    autosave_directory(),
                    AUTOSAVE_KEY_UNTITLED,
                    AUTOSAVE_INTERVAL,
                );
                match app.recover_autosave() {
                    Ok(Some(loaded)) => {
                        let topics = loaded.document.topic_count();
                        app = MindMapApp::from_document(loaded.document);
                        app.enable_autosave(
                            autosave_directory(),
                            AUTOSAVE_KEY_UNTITLED,
                            AUTOSAVE_INTERVAL,
                        );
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
        self.view = fit_view(
            layout.bounds,
            [config.width as f32, config.height as f32],
            window.scale_factor(),
            self.outline_visible,
        );
        self.state = Some(WindowState {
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
        });
        self.update_ime_area();
        self.update_title();
        // 窗口确实建好了才对外宣布就绪，避免崩溃/卡住时把后续请求吞掉
        if let Some(ready) = self.ready.as_ref() {
            ready.mark_ready();
        }
        om_platform::logging::log(format!(
            "窗口就绪：{width}x{height}，{} 节点",
            self.state
                .as_ref()
                .map(|state| state.app.document().topic_count())
                .unwrap_or(0)
        ));
        window.request_redraw();
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        // egui 只参与指针类事件；键盘与 IME 始终归自研编辑器，
        // 否则 Tab/Enter 会被 egui 的焦点系统吃掉。
        let mut consumed = false;
        if let Some(state) = self.state.as_mut() {
            // 有 egui 输入框获得焦点（弹窗里的文本框）时，键盘与 IME 交给 egui，
            // 否则汉字和按键会同时落进节点标题。
            // RedrawRequested 不转发给 egui：它返回的 repaint 会让我们在重绘里再
            // 请求一次重绘，形成空闲时的重绘死循环（实测能稳定烧 10%+ CPU）。
            let egui_typing = state.egui_ctx.egui_wants_keyboard_input();
            let forward_to_egui = !matches!(
                &event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::Ime(_)
                    | WindowEvent::RedrawRequested
            );
            if egui_typing || forward_to_egui {
                let response = state.egui_winit.on_window_event(&state.window, &event);
                consumed = response.consumed;
                if response.repaint {
                    state.window.request_redraw();
                }
            }
        }
        match event {
            WindowEvent::CloseRequested => {
                if let Some(ready) = self.ready.as_ref() {
                    ready.mark_stopping();
                }
                if let Some(state) = self.state.as_mut() {
                    // 记住窗口大小、位置与最大化状态，下次启动原样恢复
                    let mut placement = state.placement;
                    placement.maximized = state.window.is_maximized();
                    save_placement(&placement);
                }
                // 所有标签的未保存内容落盘或进自动保存，下次启动可恢复
                self.preserve_all();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                let Some(state) = self.state.as_mut() else {
                    return;
                };
                if size.width == 0 || size.height == 0 {
                    return;
                }
                state.config.width = size.width.max(MIN_WINDOW_SIZE);
                state.config.height = size.height.max(MIN_WINDOW_SIZE);
                state.surface.configure(&state.device, &state.config);
                if !state.window.is_maximized()
                    && size.width >= MIN_RESTORED_WIDTH
                    && size.height >= MIN_RESTORED_HEIGHT
                {
                    state.placement.width = size.width;
                    state.placement.height = size.height;
                }
                state.window.request_redraw();
            }
            WindowEvent::DroppedFile(path) => self.open_dropped(path),
            WindowEvent::Moved(position) => {
                if let Some(state) = self.state.as_mut() {
                    if !state.window.is_maximized() {
                        state.placement.x = position.x;
                        state.placement.y = position.y;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(state) = self.state.as_mut() {
                    let size = state.window.inner_size();
                    state.config.width = size.width.max(MIN_WINDOW_SIZE);
                    state.config.height = size.height.max(MIN_WINDOW_SIZE);
                    state.surface.configure(&state.device, &state.config);
                    state.window.request_redraw();
                }
                self.update_ime_area();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            WindowEvent::Ime(ime) => {
                if consumed {
                    return;
                }
                match ime {
                    Ime::Preedit(text, _cursor) => {
                        self.preedit = text;
                        self.request_redraw();
                    }
                    Ime::Commit(text) => {
                        self.preedit.clear();
                        self.apply_text(&text);
                    }
                    Ime::Enabled | Ime::Disabled => {
                        self.preedit.clear();
                        self.request_redraw();
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed || consumed {
                    return;
                }
                // 快捷键录制：下一组按键直接写进配置，Esc 取消
                if let Some(action) = self.shortcut_recording {
                    if matches!(event.logical_key, WinitKey::Named(NamedKey::Escape)) {
                        self.shortcut_recording = None;
                        self.request_redraw();
                        return;
                    }
                    if let Some(spec) = key_spec(&event, self.modifiers) {
                        self.shortcuts.set(action, spec);
                        self.shortcut_recording = None;
                        self.save_shortcuts();
                        self.request_redraw();
                    }
                    return;
                }
                // 演示模式独占键盘（M09-02）：翻页与退出
                if self.presentation.is_some() {
                    match &event.logical_key {
                        WinitKey::Named(NamedKey::Escape) | WinitKey::Named(NamedKey::F5) => {
                            self.exit_presentation();
                        }
                        WinitKey::Named(NamedKey::ArrowRight)
                        | WinitKey::Named(NamedKey::Space)
                        | WinitKey::Named(NamedKey::PageDown)
                        | WinitKey::Named(NamedKey::Enter) => self.step_presentation(true),
                        WinitKey::Named(NamedKey::ArrowLeft)
                        | WinitKey::Named(NamedKey::PageUp)
                        | WinitKey::Named(NamedKey::Backspace) => self.step_presentation(false),
                        _ => {}
                    }
                    return;
                }
                // F5 开始演示（M09）
                if matches!(event.logical_key, WinitKey::Named(NamedKey::F5)) {
                    self.start_presentation();
                    return;
                }
                // Ctrl+F：打开/关闭全文搜索；面板打开期间键盘优先归搜索框
                if self.modifiers.control_key()
                    && matches!(&event.logical_key, WinitKey::Character(text) if text.eq_ignore_ascii_case("f"))
                {
                    self.toggle_search();
                    return;
                }
                if self.search_open
                    && !self.modifiers.control_key()
                    && self.handle_search_key(&event)
                {
                    return;
                }
                // 自定义快捷键优先于默认键位；搜索面板打开时不抢字符输入
                if !self.search_open {
                    if let Some(spec) = key_spec(&event, self.modifiers) {
                        if let Some(action) = self.shortcuts.action_for(&spec) {
                            let editing = self
                                .state
                                .as_ref()
                                .is_some_and(|state| state.app.is_editing());
                            let plain = !self.modifiers.control_key() && !self.modifiers.alt_key();
                            // 编辑标题时空格仍是正文
                            let is_text = editing && plain && action == ShortcutAction::Collapse;
                            if !is_text {
                                self.dispatch_shortcut(action);
                                return;
                            }
                        }
                    }
                }
                // 拖拽/框选进行中按 Esc 直接放弃本次手势
                if matches!(event.logical_key, WinitKey::Named(NamedKey::Escape))
                    && !matches!(self.pointer, Pointer::Idle)
                {
                    self.pointer = Pointer::Idle;
                    self.request_redraw();
                    return;
                }
                if self.modifiers.control_key() {
                    // 标签快捷键优先于文档键位：Ctrl+Tab 切标签，Ctrl+W 关标签
                    match &event.logical_key {
                        WinitKey::Named(NamedKey::Tab) => {
                            let delta = if self.modifiers.shift_key() { -1 } else { 1 };
                            self.cycle_tab(delta);
                            return;
                        }
                        WinitKey::Character(text) if text.eq_ignore_ascii_case("w") => {
                            self.close_active_tab();
                            return;
                        }
                        _ => {}
                    }
                    if let Some(command) =
                        map_file_command(&event.logical_key, self.modifiers.shift_key())
                    {
                        self.run_file_command(command);
                        return;
                    }
                }
                if let Some(key) = self.map_key(&event) {
                    self.apply_key(key);
                    return;
                }
                // 组字期间不重复插入原始按键，等 Ime::Commit 统一上屏
                if self.preedit.is_empty() && !self.modifiers.control_key() {
                    if let Some(text) = event.text.as_ref() {
                        let text = text.to_string();
                        self.apply_text(&text);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
                // 拖拽/框选一旦开始，越过侧栏也要继续跟手
                if !consumed || !matches!(self.pointer, Pointer::Idle) {
                    self.on_pointer_move();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                match (button, state) {
                    (MouseButton::Left, ElementState::Pressed) => {
                        if consumed {
                            return;
                        }
                        self.on_press();
                    }
                    // 松开不判 consumed：拖拽从画布越到侧栏时仍要正常收尾
                    (MouseButton::Left, ElementState::Released) => self.on_release(),
                    (MouseButton::Right, ElementState::Pressed) => {
                        if consumed {
                            return;
                        }
                        self.on_right_press();
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // 侧栏上的滚轮用于滚动列表，不缩放画布
                if consumed {
                    return;
                }
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(position) => position.y as f32 / 60.0,
                };
                if amount.abs() > f32::EPSILON {
                    self.zoom_at_cursor(if amount > 0.0 { 1.12 } else { 1.0 / 1.12 });
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                if let Some(state) = self.state.as_mut() {
                    if now >= state.next_autosave {
                        if let Err(error) = state.app.tick_autosave(now) {
                            eprintln!("自动保存失败: {error}");
                        }
                        state.next_autosave = now + AUTOSAVE_INTERVAL;
                    }
                }
                self.redraw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // 菜单里的「退出」走与关闭窗口相同的收尾路径
        if self.quit_requested {
            self.quit_requested = false;
            if let Some(ready) = self.ready.as_ref() {
                ready.mark_stopping();
            }
            if let Some(state) = self.state.as_mut() {
                let mut placement = state.placement;
                placement.maximized = state.window.is_maximized();
                save_placement(&placement);
            }
            self.preserve_all();
            event_loop.exit();
            return;
        }
        // 空闲时等到下一次自动保存；到点后补一次重绘，让自动保存真正执行并把
        // 截止时间往后推，避免 WaitUntil 拿到一个已过期的时间而空转
        if let Some(state) = self.state.as_ref() {
            if Instant::now() >= state.next_autosave {
                state.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(state.next_autosave));
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    /// 另一个进程把文件路径转发过来：打开它并把窗口提到前台。
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        let UserEvent::Open(path) = event;
        if !path.as_os_str().is_empty() {
            self.open_path(path);
        }
        if let Some(state) = self.state.as_ref() {
            state.window.focus_window();
        }
    }
}

impl Shell {
    /// 当前主题。
    fn theme(&self) -> om_render::Theme {
        om_render::Theme::THEMES[self.theme_index.min(om_render::Theme::THEMES.len() - 1)].1
    }

    /// 拖入文件（M05-07）：原生文档直接打开，外部格式走导入，不支持的类型忽略。
    fn open_dropped(&mut self, path: PathBuf) {
        match dropped_kind(&path) {
            Some(DroppedKind::Document) => self.open_path(path),
            Some(DroppedKind::Import) => self.import_path(path),
            None => eprintln!("不支持的文件类型: {}", path.display()),
        }
    }

    /// 左键按下：先判折叠徽标，再判节点，最后是空白（框选或平移）。
    fn on_press(&mut self) {
        let Some(viewport) = self.viewport() else {
            return;
        };
        if self.pointer_in_chrome() {
            self.context_menu = None;
            return;
        }
        // 左键落下去先关掉右键菜单，避免菜单盖住画布还继续响应手势
        self.context_menu = None;
        // 画布上点一下视为离开搜索，收起面板与高亮
        if self.search_open {
            self.close_search();
        }
        let world = self.view.screen_to_world(self.cursor, viewport);
        let tolerance = BADGE_HIT_PADDING / self.view.zoom;
        let (badge, hit) = {
            let Some(state) = self.state.as_ref() else {
                return;
            };
            let badge = state
                .layout
                .collapse_badge_hit(state.app.document(), world, tolerance);
            let hit = state.layout.hit_test(world).filter(|id| Some(*id) != badge);
            (badge, hit)
        };

        if let Some(topic) = badge {
            self.toggle_badge(topic);
            return;
        }

        let Some(topic) = hit else {
            let blank_double = self.last_blank_click.is_some_and(|(at, at_cursor)| {
                at.elapsed() <= DOUBLE_CLICK
                    && (at_cursor[0] - self.cursor[0]).abs() <= DRAG_THRESHOLD
                    && (at_cursor[1] - self.cursor[1]).abs() <= DRAG_THRESHOLD
            });
            if blank_double && !self.modifiers.shift_key() {
                self.last_blank_click = None;
                self.insert_floating_at(world);
                return;
            }
            self.last_blank_click = Some((Instant::now(), self.cursor));
            if self.modifiers.shift_key() {
                self.pointer = Pointer::Marquee {
                    start_world: world,
                    current_world: world,
                };
            } else {
                self.pointer = Pointer::Pan { last: self.cursor };
            }
            return;
        };
        self.last_blank_click = None;

        let additive = self.modifiers.control_key() || self.modifiers.shift_key();
        let already_selected = self
            .state
            .as_ref()
            .is_some_and(|state| state.app.selected() == topic);
        if already_selected && !additive {
            // 同一节点上的快速二次点击 = 就地编辑
            let double_click = self
                .last_click_at
                .is_some_and(|at| at.elapsed() <= DOUBLE_CLICK)
                && self.last_clicked_topic == Some(topic);
            if double_click {
                if let Some(state) = self.state.as_mut() {
                    state.app.begin_edit();
                }
                self.last_click_at = None;
                self.update_ime_area();
                self.request_redraw();
                return;
            }
        }

        if let Some(state) = self.state.as_mut() {
            let result = if additive {
                state.app.toggle_select(topic)
            } else {
                state.app.select(topic)
            };
            if let Err(error) = result {
                eprintln!("选中失败: {error}");
                return;
            }
        }
        self.last_click_at = Some(Instant::now());
        self.last_clicked_topic = Some(topic);
        // 先 arm 拖拽，真正位移超过阈值才算移动，否则保留点击语义
        self.pointer = Pointer::Drag {
            topic,
            start: self.cursor,
            last: self.cursor,
            moved: false,
        };
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    /// 左键抬起：提交拖拽落点或框选结果。
    /// 右键：命中节点则选中并打开上下文菜单，空白处只关菜单。
    fn on_right_press(&mut self) {
        let Some(viewport) = self.viewport() else {
            return;
        };
        if self.pointer_in_chrome() {
            self.context_menu = None;
            return;
        }
        if self.search_open {
            self.close_search();
        }
        let world = self.view.screen_to_world(self.cursor, viewport);
        let hit = self
            .state
            .as_ref()
            .and_then(|state| state.layout.hit_test(world));
        let Some(topic) = hit else {
            self.context_menu = None;
            self.request_redraw();
            return;
        };
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.select(topic) {
                eprintln!("右键选中失败: {error}");
                return;
            }
        }
        self.rebuild_layout();
        self.context_menu = Some(self.cursor);
        self.request_redraw();
    }

    fn on_release(&mut self) {
        let pointer = std::mem::replace(&mut self.pointer, Pointer::Idle);
        let Some(viewport) = self.viewport() else {
            return;
        };
        let world = self.view.screen_to_world(self.cursor, viewport);
        match pointer {
            Pointer::Drag {
                topic, moved: true, ..
            } => {
                // 自由主题：落点不看树结构，松手时把当前中心写回文档
                let floating = self
                    .state
                    .as_ref()
                    .is_some_and(|state| state.app.is_floating(topic));
                if floating {
                    let center = self
                        .state
                        .as_ref()
                        .and_then(|state| state.layout.node(topic))
                        .map(|node| {
                            [
                                node.rect.x + node.rect.width * 0.5,
                                node.rect.y + node.rect.height * 0.5,
                            ]
                        });
                    let Some(center) = center else {
                        self.request_redraw();
                        return;
                    };
                    let Some(state) = self.state.as_mut() else {
                        return;
                    };
                    if let Err(error) = state.app.move_floating(topic, center) {
                        eprintln!("移动自由主题失败: {error}");
                        return;
                    }
                    self.rebuild_layout();
                    self.update_ime_area();
                    self.request_redraw();
                    return;
                }
                let target = {
                    let Some(state) = self.state.as_ref() else {
                        return;
                    };
                    state
                        .layout
                        .resolve_drop(state.app.document(), topic, world)
                };
                let Some(target) = target else {
                    self.request_redraw();
                    return;
                };
                let Some(state) = self.state.as_mut() else {
                    return;
                };
                // 拖动节点已在按下时被选中，多选时整批移动
                if let Err(error) = state.app.move_selected_to(target.parent, target.index) {
                    eprintln!("移动失败: {error}");
                    return;
                }
                self.rebuild_layout();
                self.update_ime_area();
                self.request_redraw();
            }
            Pointer::Marquee {
                start_world,
                current_world,
            } => {
                let region = Rect::from_points(start_world, current_world);
                let ids = self
                    .state
                    .as_ref()
                    .map(|state| state.layout.topics_in(region))
                    .unwrap_or_default();
                if ids.is_empty() {
                    self.request_redraw();
                    return;
                }
                if let Some(state) = self.state.as_mut() {
                    state.app.select_many(&ids);
                }
                self.rebuild_layout();
                self.update_ime_area();
                self.request_redraw();
            }
            _ => {}
        }
    }

    /// 指针移动：按当前手势更新平移量、拖拽阈值或橡皮筋矩形。
    fn on_pointer_move(&mut self) {
        let Some(viewport) = self.viewport() else {
            return;
        };
        let cursor = self.cursor;
        let mut dirty = false;
        let mut floating_drag = None;
        match &mut self.pointer {
            Pointer::Idle => {}
            Pointer::Pan { last } => {
                let delta = [cursor[0] - last[0], cursor[1] - last[1]];
                *last = cursor;
                self.view.pan_by_screen(delta);
                dirty = true;
            }
            Pointer::Drag {
                topic,
                start,
                last,
                moved,
            } => {
                if !*moved {
                    let dx = cursor[0] - start[0];
                    let dy = cursor[1] - start[1];
                    *moved = dx * dx + dy * dy >= DRAG_THRESHOLD * DRAG_THRESHOLD;
                }
                if *moved {
                    let delta = [cursor[0] - last[0], cursor[1] - last[1]];
                    *last = cursor;
                    floating_drag = Some((*topic, delta));
                }
                dirty = true;
            }
            Pointer::Marquee { current_world, .. } => {
                *current_world = self.view.screen_to_world(cursor, viewport);
                dirty = true;
            }
        }
        // 自由主题拖动时直接挪布局里的子树，松手才落一次可撤销的位置变更
        if let Some((topic, delta)) = floating_drag {
            if self
                .state
                .as_ref()
                .is_some_and(|state| state.app.is_floating(topic))
            {
                self.shift_floating_layout(topic, delta);
            }
        }
        if dirty {
            self.request_redraw();
        }
    }

    /// 把自由主题及其后代在布局里整体平移，用于拖拽过程的即时反馈。
    fn shift_floating_layout(&mut self, root: TopicId, delta: [f32; 2]) {
        if delta == [0.0, 0.0] {
            return;
        }
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let ids = {
            let document = state.app.documents().document();
            let mut ids = vec![root];
            let mut cursor = 0;
            while cursor < ids.len() {
                if let Some(topic) = document.topic(ids[cursor]) {
                    ids.extend(topic.children.iter().copied());
                }
                cursor += 1;
            }
            ids
        };
        for id in &ids {
            if let Some(node) = state.layout.nodes.get_mut(id) {
                node.rect.x += delta[0];
                node.rect.y += delta[1];
                node.subtree_bounds.x += delta[0];
                node.subtree_bounds.y += delta[1];
            }
        }
        for edge in &mut state.layout.edges {
            if ids.contains(&edge.from) {
                edge.start = [edge.start[0] + delta[0], edge.start[1] + delta[1]];
            }
            if ids.contains(&edge.to) {
                edge.end = [edge.end[0] + delta[0], edge.end[1] + delta[1]];
            }
        }
        let bounds = state
            .layout
            .nodes
            .values()
            .map(|node| node.rect)
            .reduce(Rect::union)
            .unwrap_or_default();
        state.layout.bounds = bounds;
    }

    /// 在指定世界坐标新建自由主题并立即进入编辑（双击空白 / 编辑菜单）。
    fn insert_floating_at(&mut self, world: [f32; 2]) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let Err(error) = state.app.insert_floating(world) {
            eprintln!("插入自由主题失败: {error}");
            return;
        }
        state.app.begin_edit();
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    /// 点击折叠徽标：选中该节点并切换收起状态。
    fn toggle_badge(&mut self, topic: TopicId) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let Err(error) = state.app.select(topic) {
            eprintln!("选中失败: {error}");
            return;
        }
        if let Err(error) = state.app.toggle_collapsed_selection() {
            eprintln!("折叠切换失败: {error}");
            return;
        }
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    /// 打开/关闭全文搜索面板；关闭时清掉高亮，避免画布留着绿色节点。
    fn toggle_search(&mut self) {
        if self.search_open {
            self.close_search();
            return;
        }
        self.search_open = true;
        self.search_query.clear();
        self.search_hits.clear();
        self.search_index = 0;
        self.search_highlight = None;
        self.request_redraw();
    }

    fn close_search(&mut self) {
        if !self.search_open && self.search_highlight.is_none() {
            return;
        }
        self.search_open = false;
        self.search_highlight = None;
        self.request_redraw();
    }

    /// 按当前关键字重算结果；第一条约命中直接高亮，回车/箭头才移动画布。
    fn refresh_search(&mut self) {
        self.search_hits = self
            .state
            .as_ref()
            .map(|state| state.app.search(&self.search_query))
            .unwrap_or_default();
        self.search_index = 0;
        self.search_highlight = self.search_hits.first().map(|hit| hit.id);
        self.request_redraw();
    }

    /// ↑↓ 在结果间循环，选中并居中到该节点。
    fn step_search(&mut self, delta: isize) {
        if self.search_hits.is_empty() {
            return;
        }
        let length = self.search_hits.len() as isize;
        let next = (self.search_index as isize + delta).rem_euclid(length) as usize;
        self.search_index = next;
        let id = self.search_hits[next].id;
        self.jump_search_to(id);
    }

    /// 跳转到某个搜索结果：同步大纲选中、居中并把画布高亮切过去。
    fn jump_search_to(&mut self, id: TopicId) {
        if let Some(index) = self.search_hits.iter().position(|hit| hit.id == id) {
            self.search_index = index;
        }
        self.search_highlight = Some(id);
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let Err(error) = state.app.select(id) {
            eprintln!("搜索跳转失败: {error}");
            return;
        }
        self.rebuild_layout();
        self.center_on(id);
        self.update_ime_area();
        self.request_redraw();
    }

    /// 搜索面板打开时接管键盘；返回 false 表示交给常规快捷键（如 Ctrl+S）。
    fn handle_search_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        match &event.logical_key {
            WinitKey::Named(NamedKey::Escape) => self.close_search(),
            WinitKey::Named(NamedKey::Backspace) => {
                self.search_query.pop();
                self.refresh_search();
            }
            WinitKey::Named(NamedKey::ArrowDown) => self.step_search(1),
            WinitKey::Named(NamedKey::ArrowUp) => self.step_search(-1),
            WinitKey::Named(NamedKey::Enter) => {
                if let Some(hit) = self.search_hits.get(self.search_index) {
                    let id = hit.id;
                    self.jump_search_to(id);
                }
            }
            WinitKey::Named(NamedKey::Space) => {
                self.search_query.push(' ');
                self.refresh_search();
            }
            _ => {
                if let Some(text) = event.text.as_ref() {
                    if !text.is_empty() {
                        self.search_query.push_str(text);
                        self.refresh_search();
                    }
                }
            }
        }
        true
    }

    /// 把当前活动标签的未保存内容兜底：有路径就保存，未命名进自动保存。
    fn preserve_unsaved(&mut self) {
        if let Some(state) = self.state.as_mut() {
            save_or_stash(&mut state.app);
        }
    }

    /// 退出前处理所有标签：活动文档与挂起的标签都走同一套兜底。
    fn preserve_all(&mut self) {
        if let Some(state) = self.state.as_mut() {
            save_or_stash(&mut state.app);
        }
        for slot in &mut self.tabs.slots {
            if let Some(tab) = slot.take() {
                let mut app = tab.app;
                save_or_stash(&mut app);
            }
        }
    }

    fn run_file_command(&mut self, command: FileCommand) {
        match command {
            FileCommand::New => self.new_tab(),
            FileCommand::Open => {
                if let Some(path) = dialogs::open_file("打开思维导图", &document_filters()) {
                    self.open_path(path);
                }
            }
            FileCommand::Save => self.save_current(false),
            FileCommand::SaveAs => self.save_current(true),
            FileCommand::Import => {
                if let Some(path) = dialogs::open_file("导入思维导图", &import_filters()) {
                    self.import_path(path);
                }
            }
            FileCommand::ExportMarkdown => self.export_interop(InteropExport::Markdown),
            FileCommand::ExportOpml => self.export_interop(InteropExport::Opml),
            FileCommand::ExportPng => self.export_image(ImageExport::Png),
            FileCommand::ExportPdf => self.export_image(ImageExport::Pdf),
            FileCommand::ExportSvg => self.export_image(ImageExport::Svg),
        }
    }

    /// 导入外部格式后替换当前文档：没有保存路径，需要另存为 `.omind`。
    fn import_path(&mut self, path: PathBuf) {
        self.preserve_unsaved();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.import(&path) {
            Ok(count) => {
                state.app.enable_autosave(
                    autosave_directory(),
                    AUTOSAVE_KEY_UNTITLED,
                    AUTOSAVE_INTERVAL,
                );
                let viewport = [state.config.width as f32, state.config.height as f32];
                match visible_layout(&mut state.app) {
                    Ok(layout) => {
                        self.view = fit_view(
                            layout.bounds,
                            viewport,
                            state.window.scale_factor(),
                            self.outline_visible,
                        );
                        state.layout = layout;
                    }
                    Err(error) => eprintln!("导入后布局失败: {error}"),
                }
                state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
                self.pointer = Pointer::Idle;
                self.preedit.clear();
                self.close_search();
                self.update_title();
                println!("已导入 {}（{} 节点）", path.display(), count);
                self.update_ime_area();
                self.request_redraw();
            }
            Err(error) => eprintln!("导入 {} 失败: {error}", path.display()),
        }
    }

    fn export_interop(&mut self, format: InteropExport) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let suggested =
            documents_directory().join(state.app.suggested_file_name_with(format.extension()));
        let filters = [format.filter()];
        let Some(path) = dialogs::save_file(format.dialog_title(), &suggested, &filters) else {
            return;
        };
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let result = match format {
            InteropExport::Markdown => state.app.export_markdown(&path),
            InteropExport::Opml => state.app.export_opml(&path),
        };
        match result {
            Ok(count) => println!("已导出 {}（{} 节点）", path.display(), count),
            Err(error) => eprintln!("导出 {} 失败: {error}", path.display()),
        }
        self.request_redraw();
    }

    /// 导出 PNG（2x，分块渲染拼接）或 PDF（矢量 + 字形轮廓），复用当前布局。
    fn export_image(&mut self, format: ImageExport) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let suggested =
            documents_directory().join(state.app.suggested_file_name_with(format.extension()));
        let filters = [format.filter()];
        let Some(path) = dialogs::save_file(format.dialog_title(), &suggested, &filters) else {
            return;
        };
        let theme = self.theme();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        // 按导出范围裁剪布局（M08-07）；整图时与画布一致
        let layout = match export_layout(&mut state.app, self.export_scope) {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("导出布局失败: {error}");
                return;
            }
        };
        let (document, text) = state.app.document_and_text();
        let outcome = match format {
            ImageExport::Png => state
                .renderer
                .render_scaled(
                    document,
                    &layout,
                    text,
                    RenderOptions {
                        layout: LayoutConfig::default(),
                        selected: None,
                        width: EXPORT_WIDTH,
                        height: EXPORT_HEIGHT,
                        view: None,
                        preedit: None,
                        highlight: None,
                        selection_box: None,
                        transparent: false,
                        scale: EXPORT_SCALE,
                        theme,
                    },
                    EXPORT_SCALE,
                )
                .and_then(|output| {
                    output.save_png(&path)?;
                    Ok(format!(
                        "{}x{}，{} 节点",
                        output.width,
                        output.height,
                        layout.nodes.len()
                    ))
                }),
            ImageExport::Pdf => om_export::export_pdf_file(
                &path,
                document,
                &layout,
                text,
                om_export::PdfOptions::default(),
            )
            .map(|export| {
                format!(
                    "页面 {:.0}x{:.0}，{} 字形，{} 字节",
                    export.page_width,
                    export.page_height,
                    export.glyph_count,
                    export.bytes.len()
                )
            }),
            ImageExport::Svg => om_export::export_svg_file(&path, document, &layout)
                .map(|bytes| format!("{bytes} 字节")),
        };
        match outcome {
            Ok(summary) => println!("已导出 {}（{summary}）", path.display()),
            Err(error) => eprintln!("导出 {} 失败: {error}", path.display()),
        }
    }

    fn new_document(&mut self) {
        self.preserve_unsaved();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let mut app = MindMapApp::new("中心主题");
        app.enable_autosave(
            autosave_directory(),
            AUTOSAVE_KEY_UNTITLED,
            AUTOSAVE_INTERVAL,
        );
        let layout = match app.layout() {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("新文档布局失败: {error}");
                return;
            }
        };
        let viewport = [state.config.width as f32, state.config.height as f32];
        self.view = fit_view(
            layout.bounds,
            viewport,
            state.window.scale_factor(),
            self.outline_visible,
        );
        state.layout = layout;
        state.app = app;
        state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.pointer = Pointer::Idle;
        self.preedit.clear();
        self.update_ime_area();
        self.request_redraw();
    }

    fn open_path(&mut self, path: PathBuf) {
        self.preserve_unsaved();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.open(&path) {
            Ok(loaded) => {
                state.app.enable_autosave(
                    autosave_directory(),
                    &autosave_key(state.app.current_path()),
                    AUTOSAVE_INTERVAL,
                );
                if let Err(error) = self.recent.record(&path) {
                    eprintln!("记录最近文件失败: {error}");
                }
                let viewport = [state.config.width as f32, state.config.height as f32];
                match visible_layout(&mut state.app) {
                    Ok(layout) => {
                        self.view = fit_view(
                            layout.bounds,
                            viewport,
                            state.window.scale_factor(),
                            self.outline_visible,
                        );
                        state.layout = layout;
                    }
                    Err(error) => eprintln!("打开后布局失败: {error}"),
                }
                state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
                self.pointer = Pointer::Idle;
                self.preedit.clear();
                println!(
                    "已打开 {}（{} 节点，{} 字节）",
                    path.display(),
                    loaded.document.topic_count(),
                    loaded.bytes
                );
                self.update_ime_area();
                self.request_redraw();
            }
            Err(error) => eprintln!("打开 {} 失败: {error}", path.display()),
        }
    }

    /// 保存当前文档；`force_dialog` 为真时总是询问保存位置（另存为）。
    fn save_current(&mut self, force_dialog: bool) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let existing = if force_dialog {
            None
        } else {
            state.app.current_path().map(Path::to_path_buf)
        };
        let suggested = default_save_path(state);
        let path = match existing {
            Some(path) => path,
            None => match dialogs::save_file("保存思维导图", &suggested, &document_filters())
            {
                Some(path) => path,
                None => return,
            },
        };
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.save_to(&path) {
            Ok(report) => {
                state.app.enable_autosave(
                    autosave_directory(),
                    &autosave_key(state.app.current_path()),
                    AUTOSAVE_INTERVAL,
                );
                if let Err(error) = self.recent.record(&path) {
                    eprintln!("记录最近文件失败: {error}");
                }
                println!(
                    "已保存 {}（{} 节点，{} 字节）",
                    report.path.display(),
                    report.topic_count,
                    report.bytes
                );
                self.update_title();
                self.request_redraw();
            }
            Err(error) => eprintln!("保存 {} 失败: {error}", path.display()),
        }
    }

    fn map_key(&self, event: &winit::event::KeyEvent) -> Option<Key> {
        let editing = self
            .state
            .as_ref()
            .is_some_and(|state| state.app.is_editing());
        let key = map_logical_key(
            &event.logical_key,
            self.modifiers.control_key(),
            self.modifiers.shift_key(),
        )?;
        // 用户改派过默认键位后，原键位不再触发对应动作
        if let Some(action) = shortcut_action_for_key(key.clone()) {
            let spec = key_spec(event, self.modifiers)?;
            if self.shortcuts.binding(action).as_deref() != Some(spec.as_str()) {
                return None;
            }
        }
        // 编辑态下空格是文本，不是折叠开关
        match key {
            Key::ToggleCollapse if editing => None,
            other => Some(other),
        }
    }
}

/// 顶部菜单栏的一次选择，交给窗口层落实。
enum MenuAction {
    File(FileCommand),
    Key(Key),
    /// 进入节点就地编辑（右键菜单/双击同效）
    Edit,
    ZoomIn,
    ZoomOut,
    Fit,
    CenterSelected,
    ToggleOutline,
    /// 显示/隐藏右下角小地图
    ToggleMinimap,
    /// 切换布局骨架（M03-02~08）
    Layout(LayoutKind),
    /// 设置选中分支自己的布局骨架；None = 重新继承（M03-16）
    BranchLayout(Option<LayoutKind>),
    /// 设置选中节点的形状（M04-05）
    Shape(NodeShape),
    About,
    Quit,
    /// 打开/关闭全文搜索
    Search,
    /// 跳到某个搜索结果并高亮
    SearchJump(TopicId),
    SearchClose,
    /// 关闭当前标签
    CloseTab,
    /// 在视口中心插入自由主题
    InsertFloating,
    /// 联系线/外框/概要（M11）
    AddRelationship,
    AddBoundary,
    AddSummary,
    EditElement(ElementTarget),
    DeleteElement(ElementTarget),
    /// 删除选中节点关联的元素
    RemoveElements,
    /// 提交元素文字编辑
    SetElementLabel(ElementTarget, String),
    /// 打开节点信息（备注/标记/标签/超链接）弹窗（M06）
    EditNodeMeta,
    /// 提交节点信息编辑
    SetNodeMeta(TopicId, crate::NodeMeta),
    /// 打开/关闭辅助视图面板（M10）
    ToggleViewPanel,
    /// 按标记/标签筛选（M10-03）
    SetFilter(Option<String>, Option<String>),
    /// 聚焦选中分支（M10-04）
    FocusSelection,
    /// 退出聚焦
    ClearFocus,
    /// 开始演示（M09）
    StartPresentation,
    /// 切换导出范围（M08-07）
    SetExportScope(crate::ExportScope),
    /// 注册 .omind 文件关联（M05-08）
    RegisterAssociation,
    /// 设置选中节点填充色（M04-01）
    SetFill(Option<String>),
    /// 设置选中节点文字色（M04-03）
    SetTextColor(Option<String>),
    /// 设置选中节点字号倍率（M04-03）
    SetFontScale(Option<f32>),
    /// 切换主题（M04-07/09/10）
    SetTheme(usize),
    /// 打开局部文字样式弹窗（M13-02）
    OpenRichText,
    /// 提交标题与富文本区间
    SetRichText(TopicId, String, Vec<TextRun>),
    /// 切换某个节点图标（M13-01）
    ToggleIcon(String),
    /// 清空节点图标
    ClearIcons,
    /// 打开公式弹窗（M13-03）
    OpenFormula,
    /// 提交公式源码
    SetFormula(Option<String>),
    /// 插入图片 / 移除图片（M13-04）
    InsertImage,
    RemoveImage,
    /// 添加 / 导出 / 清空附件（M13-04）
    AddAttachment,
    SaveAttachments,
    ClearAttachments,
    /// 打开快捷键设置（M13-05）
    OpenShortcuts,
    /// 恢复某个动作的默认绑定
    ResetShortcut(ShortcutAction),
    /// 恢复全部默认绑定
    ResetAllShortcuts,
}

/// 拖入文件的处理方式。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DroppedKind {
    /// `.omind` / `.json`：按原生文档打开
    Document,
    /// Markdown / OPML / XMind 等：走导入
    Import,
}

fn dropped_kind(path: &Path) -> Option<DroppedKind> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())?
        .to_ascii_lowercase();
    match extension.as_str() {
        "omind" | "json" => Some(DroppedKind::Document),
        "md" | "markdown" | "opml" | "xmind" | "mm" | "mmd" => Some(DroppedKind::Import),
        _ => None,
    }
}

/// 生成当前应用应显示的布局：筛选与聚焦生效，隐藏的节点不参与绘制与命中测试。
fn visible_layout(app: &mut crate::MindMapApp) -> Result<Layout, om_core::CoreError> {
    let mut layout = app.layout()?;
    if let Some(keep) = app.visible_topics() {
        layout.retain_topics(&keep);
    }
    Ok(layout)
}

/// 导出用布局：按导出范围裁剪（M08-07），不影响画布上的筛选状态。
fn export_layout(
    app: &mut crate::MindMapApp,
    scope: crate::ExportScope,
) -> Result<Layout, om_core::CoreError> {
    let mut layout = app.layout()?;
    if let Some(keep) = app.export_topics(scope) {
        layout.retain_topics(&keep);
    }
    Ok(layout)
}

/// 字符下标换算成字节偏移；越界按末尾处理，避免中文标题里切到半个字符。
fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(offset, _)| offset)
        .unwrap_or(text.len())
}

/// 在已有区间上写入一段样式：与 `[start, end)` 重叠的旧区间被切开，
/// 新样式非空时追加为最后一段（与核心层「后写入覆盖前者」的规则一致）。
fn apply_run_style(
    base: &[TextRun],
    start: usize,
    end: usize,
    bold: bool,
    color: Option<String>,
) -> Vec<TextRun> {
    let mut runs = Vec::new();
    for run in base {
        if run.end <= start || run.start >= end {
            runs.push(run.clone());
            continue;
        }
        if run.start < start {
            runs.push(TextRun {
                end: start,
                ..run.clone()
            });
        }
        if run.end > end {
            runs.push(TextRun {
                start: end,
                ..run.clone()
            });
        }
    }
    if start < end && (bold || color.is_some()) {
        runs.push(TextRun {
            start,
            end,
            bold,
            color,
        });
    }
    runs
}

/// 图片扩展名 → MIME；未知类型交给渲染层判定失败并跳过。
fn image_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    }
}

fn image_filters() -> Vec<FileFilter> {
    vec![
        FileFilter::new(
            "图片 (*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp)",
            "*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp",
        ),
        FileFilter::new("所有文件 (*.*)", "*.*"),
    ]
}

/// 标记键转中文名，未知键原样显示（跨版本文件里的自定义标记）。
fn marker_label(key: &str) -> String {
    om_core::MARKER_PRESETS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, label)| (*label).to_owned())
        .unwrap_or_else(|| key.to_owned())
}

/// 小地图绘制的产物。
struct MinimapOutput {
    /// 小地图占用的物理像素矩形（左、上、右、下）；用于屏蔽画布手势
    rect: Option<[f32; 4]>,
    /// 点击/拖拽换算出的新视口中心（世界坐标）
    center: Option<[f32; 2]>,
}

/// 右下角小地图：整图缩略、缩略连线与当前视口指示框。
/// 点击或拖拽把视口中心移到对应世界位置。
fn show_minimap(
    ctx: &egui::Context,
    layout: &Layout,
    view: ViewState,
    viewport: [f32; 2],
    chrome: [f32; 2],
    screen: egui::Rect,
) -> MinimapOutput {
    let position = egui::pos2(
        screen.right() - MINIMAP_SIZE[0] - MINIMAP_MARGIN,
        screen.bottom() - MINIMAP_SIZE[1] - MINIMAP_MARGIN,
    );
    let mut output = MinimapOutput {
        rect: None,
        center: None,
    };
    egui::Area::new(egui::Id::unique("minimap"))
        .fixed_pos(position)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(
                egui::vec2(MINIMAP_SIZE[0], MINIMAP_SIZE[1]),
                egui::Sense::click_and_drag(),
            );
            let points = ui.ctx().pixels_per_point();
            output.rect = Some([
                rect.left() * points,
                rect.top() * points,
                rect.right() * points,
                rect.bottom() * points,
            ]);
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, 6.0, crate::ui_theme::SURFACE);
            painter.rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.0, crate::ui_theme::BORDER_STRONG),
                egui::StrokeKind::Inside,
            );
            let area = Rect {
                x: rect.left(),
                y: rect.top(),
                width: rect.width(),
                height: rect.height(),
            };
            // 空文档或窗口过小时布局退化，只保留底板
            let Some(map) = Minimap::new(layout.bounds, area, MINIMAP_PADDING) else {
                return;
            };
            for edge in &layout.edges {
                let from = map.world_to_map(edge.start);
                let to = map.world_to_map(edge.end);
                painter.line_segment(
                    [egui::pos2(from[0], from[1]), egui::pos2(to[0], to[1])],
                    egui::Stroke::new(1.0, egui::Color32::from_rgb(196, 210, 199)),
                );
            }
            if let Some(spine) = layout.spine {
                let from = map.world_to_map(spine.start);
                let to = map.world_to_map(spine.end);
                painter.line_segment(
                    [egui::pos2(from[0], from[1]), egui::pos2(to[0], to[1])],
                    egui::Stroke::new(1.0, egui::Color32::from_rgb(196, 210, 199)),
                );
            }
            for node in layout.nodes.values() {
                let mapped = map.world_rect_to_map(node.rect);
                let node_rect = egui::Rect::from_min_size(
                    egui::pos2(mapped.x, mapped.y),
                    egui::vec2(mapped.width.max(1.5), mapped.height.max(1.5)),
                );
                painter.rect_filled(node_rect, 1.0, egui::Color32::from_rgb(150, 176, 158));
            }
            // 当前可见区域按画布真实可用区域换算（扣掉菜单栏与侧栏）
            let top_left = view.screen_to_world([chrome[0], chrome[1]], viewport);
            let bottom_right = view.screen_to_world(viewport, viewport);
            let visible = map.world_rect_to_map(Rect::from_points(top_left, bottom_right));
            let visible_rect = egui::Rect::from_min_size(
                egui::pos2(visible.x, visible.y),
                egui::vec2(visible.width.max(2.0), visible.height.max(2.0)),
            );
            painter.rect_filled(
                visible_rect,
                2.0,
                egui::Color32::from_rgba_unmultiplied(94, 148, 116, 28),
            );
            painter.rect_stroke(
                visible_rect,
                2.0,
                egui::Stroke::new(1.5, egui::Color32::from_rgb(74, 122, 96)),
                egui::StrokeKind::Inside,
            );
            if response.clicked() || response.dragged() {
                if let Some(pointer) = response.interact_pointer_pos() {
                    let world = map.map_to_world([pointer.x, pointer.y]);
                    // 与「居中选中节点」一致：把中心往右下挪，抵消菜单栏/侧栏遮挡
                    output.center = Some([
                        world[0] - chrome[0] * 0.5 / view.zoom,
                        world[1] - chrome[1] * 0.5 / view.zoom,
                    ]);
                }
            }
        });
    output
}

/// 文件/编辑/视图/帮助 四组菜单；快捷键与键盘路由保持一致。
/// 标签条：每个标签显示文件名与脏标记，右侧「+」新建，点「×」关闭。
/// 顶部栏底部的一条 1px 分隔线（外壳统一用细线分区，不用整框描边）。
fn hairline_bottom(ui: &mut egui::Ui) {
    let rect = ui.max_rect();
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0, crate::ui_theme::BORDER),
    );
}

/// 工具条按钮：自带悬停底色，宽度随文字自适应。
fn tool_button(ui: &mut egui::Ui, label: &str, hint: &str) -> bool {
    let color = crate::ui_theme::TEXT;
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_owned(), egui::FontId::proportional(12.5), color);
    let desired = egui::vec2(galley.size().x + 18.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
    let clicked = response.clicked();
    if response.hovered() {
        ui.painter()
            .rect_filled(rect, 6.0, egui::Color32::from_rgb(230, 238, 229));
    }
    let text_pos = egui::pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, galley, color);
    response.on_hover_text(hint);
    clicked
}

/// 工具条里的分组竖线。
fn tool_separator(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(13.0, 26.0), egui::Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(5.0),
        egui::Stroke::new(1.0, crate::ui_theme::BORDER_STRONG),
    );
}

/// 工具条：把菜单里最常用的动作做成一眼可见的按钮，右侧是节点数与缩放。
fn tool_bar(ui: &mut egui::Ui, node_count: usize, zoom_percent: i32) -> Vec<MenuAction> {
    let mut actions = Vec::new();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if tool_button(ui, "新建", "新建标签（Ctrl+N）") {
            actions.push(MenuAction::File(FileCommand::New));
        }
        if tool_button(ui, "打开", "打开 .omind 文档（Ctrl+O）") {
            actions.push(MenuAction::File(FileCommand::Open));
        }
        if tool_button(ui, "保存", "保存当前文档（Ctrl+S）") {
            actions.push(MenuAction::File(FileCommand::Save));
        }
        tool_separator(ui);
        if tool_button(ui, "子节点", "为选中节点新建子节点（Tab）") {
            actions.push(MenuAction::Key(Key::Tab));
        }
        if tool_button(ui, "同级", "在选中节点后新建同级节点（Enter）") {
            actions.push(MenuAction::Key(Key::Enter));
        }
        if tool_button(ui, "重命名", "就地编辑节点标题（F2 / 双击）") {
            actions.push(MenuAction::Edit);
        }
        if tool_button(ui, "删除", "删除选中节点（Delete）") {
            actions.push(MenuAction::Key(Key::Delete));
        }
        tool_separator(ui);
        if tool_button(ui, "撤销", "撤销上一步（Ctrl+Z）") {
            actions.push(MenuAction::Key(Key::Undo));
        }
        if tool_button(ui, "重做", "重做（Ctrl+Y）") {
            actions.push(MenuAction::Key(Key::Redo));
        }
        tool_separator(ui);
        if tool_button(ui, "折叠", "折叠/展开选中节点（空格）") {
            actions.push(MenuAction::Key(Key::ToggleCollapse));
        }
        if tool_button(ui, "适应窗口", "整图缩放到窗口") {
            actions.push(MenuAction::Fit);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let muted = egui::RichText::new(format!("节点 {node_count}"))
                .size(11.5)
                .color(crate::ui_theme::MUTED);
            ui.label(muted);
            ui.add_space(6.0);
            if tool_button(ui, "＋", "放大（滚轮 / Ctrl+=）") {
                actions.push(MenuAction::ZoomIn);
            }
            let zoom = egui::RichText::new(format!("{zoom_percent}%"))
                .size(11.5)
                .color(crate::ui_theme::MUTED);
            ui.label(zoom);
            if tool_button(ui, "－", "缩小（滚轮 / Ctrl+-）") {
                actions.push(MenuAction::ZoomOut);
            }
        });
    });
    actions
}

fn tab_bar(ui: &mut egui::Ui, labels: &[TabLabel], active: usize) -> Vec<TabAction> {
    let mut actions = Vec::new();
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (index, label) in labels.iter().enumerate() {
            let is_active = index == active;
            let title = if label.dirty {
                format!("{} ●", label.name)
            } else {
                label.name.clone()
            };
            let title = fit_tab_title(ui, &title, TAB_MAX_TEXT);
            let galley = ui.painter().layout_no_wrap(
                title,
                egui::FontId::proportional(12.5),
                crate::ui_theme::TEXT,
            );
            let close_width = 18.0;
            let desired = egui::vec2(
                (galley.size().x + 16.0 + 8.0 + close_width).max(TAB_MIN_WIDTH),
                TAB_HEIGHT - 5.0,
            );
            let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
            let fill = if is_active {
                crate::ui_theme::SURFACE
            } else if response.hovered() {
                egui::Color32::from_rgb(240, 244, 238)
            } else {
                egui::Color32::TRANSPARENT
            };
            if fill != egui::Color32::TRANSPARENT {
                ui.painter().rect(
                    rect,
                    7.0,
                    fill,
                    if is_active {
                        egui::Stroke::new(1.0, crate::ui_theme::BORDER)
                    } else {
                        egui::Stroke::NONE
                    },
                    egui::StrokeKind::Inside,
                );
            }
            if is_active {
                ui.painter().hline(
                    egui::Rangef::new(rect.left() + 8.0, rect.right() - 8.0),
                    rect.bottom() - 1.0,
                    egui::Stroke::new(2.0, crate::ui_theme::ACCENT),
                );
            }
            let text_color = if is_active {
                crate::ui_theme::TEXT
            } else {
                crate::ui_theme::MUTED
            };
            ui.painter().galley(
                egui::pos2(rect.left() + 10.0, rect.center().y - galley.size().y * 0.5),
                galley,
                text_color,
            );
            // 关闭按钮：只在悬停时显形，避免一排 × 抢视线
            let close_rect = egui::Rect::from_center_size(
                egui::pos2(rect.right() - close_width * 0.5 - 2.0, rect.center().y),
                egui::vec2(close_width, close_width),
            );
            let hot = response.hover_pos().is_some_and(|p| close_rect.contains(p));
            if hot || is_active {
                ui.painter().text(
                    close_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "×",
                    egui::FontId::proportional(12.0),
                    if hot {
                        crate::ui_theme::ACCENT_DARK
                    } else {
                        crate::ui_theme::MUTED
                    },
                );
            }
            if response.clicked() {
                let on_close = response
                    .interact_pointer_pos()
                    .is_some_and(|position| close_rect.contains(position));
                if on_close {
                    actions.push(TabAction::Close(index));
                } else {
                    actions.push(TabAction::Activate(index));
                }
            }
            response.on_hover_text(&label.name);
        }
        if tool_button(ui, "＋", "新建标签（Ctrl+N）") {
            actions.push(TabAction::New);
        }
    });
    actions
}

const TAB_MIN_WIDTH: f32 = 92.0;
const TAB_MAX_TEXT: f32 = 168.0;

/// 标签标题过长时按字符截断并补省略号（宽度预算按 12.5px 字号估算）。
fn fit_tab_title(ui: &mut egui::Ui, text: &str, budget: f32) -> String {
    let font = egui::FontId::proportional(12.5);
    let color = crate::ui_theme::TEXT;
    if ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), color)
        .size()
        .x
        <= budget
    {
        return text.to_owned();
    }
    let mut result = String::new();
    for ch in text.chars() {
        let candidate = format!("{result}{ch}");
        let width = ui
            .painter()
            .layout_no_wrap(candidate.clone(), font.clone(), color)
            .size()
            .x;
        if width > budget - 14.0 {
            break;
        }
        result = candidate;
    }
    result.push('…');
    result
}

/// 菜单栏需要回显的状态：显示开关、当前主题、选中节点形状与样式。
#[derive(Clone, Copy)]
struct MenuToggles {
    outline: bool,
    minimap: bool,
    view_panel: bool,
    theme: usize,
}

/// 菜单项统一宽度：左标签 + 右对齐快捷键，勾选项在文字前留出固定栏位。
const MENU_ROW_WIDTH: f32 = 252.0;

/// 一行菜单项：悬停浮出底色，勾选标记与快捷键列对齐。
fn menu_row(
    ui: &mut egui::Ui,
    label: &str,
    shortcut: Option<&str>,
    checked: Option<bool>,
    enabled: bool,
) -> bool {
    let height = 24.0;
    let desired = egui::vec2(MENU_ROW_WIDTH, height);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
    let enabled = enabled && ui.is_enabled();
    let clicked = enabled && response.clicked();
    if enabled && response.hovered() {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(4.0, 1.0)),
            6.0,
            egui::Color32::from_rgb(230, 238, 229),
        );
    }
    let text_x = rect.left() + 26.0;
    if checked == Some(true) {
        ui.painter().text(
            egui::pos2(rect.left() + 12.0, rect.center().y),
            egui::Align2::CENTER_CENTER,
            "✓",
            egui::FontId::proportional(12.0),
            crate::ui_theme::ACCENT,
        );
    }
    let text_color = if enabled {
        crate::ui_theme::TEXT
    } else {
        crate::ui_theme::MUTED
    };
    let allowed = egui::Rect::from_min_max(
        egui::pos2(text_x, rect.top()),
        egui::pos2(rect.right() - 6.0, rect.bottom()),
    );
    let galley = ui.painter().layout(
        label.to_owned(),
        egui::FontId::proportional(13.0),
        text_color,
        allowed.width(),
    );
    ui.painter().with_clip_rect(allowed).galley(
        egui::pos2(text_x, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    if let Some(shortcut) = shortcut {
        ui.painter().text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            shortcut,
            egui::FontId::proportional(10.5),
            crate::ui_theme::MUTED,
        );
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    clicked
}

fn menu_item(ui: &mut egui::Ui, label: &str, shortcut: Option<&str>) -> bool {
    menu_row(ui, label, shortcut, None, true)
}

fn menu_check_item(ui: &mut egui::Ui, label: &str, checked: bool) -> bool {
    menu_row(ui, label, None, Some(checked), true)
}

/// 子菜单统一留白与宽度，滚轮菜单不会一格宽一格窄。
fn menu_panel(ui: &mut egui::Ui) {
    ui.set_min_width(MENU_ROW_WIDTH + 8.0);
    ui.spacing_mut().item_spacing.y = 1.0;
    ui.add_space(2.0);
}

#[allow(clippy::too_many_arguments)]
fn menu_bar(
    ui: &mut egui::Ui,
    toggles: MenuToggles,
    layout_kind: LayoutKind,
    branch_layout: Option<LayoutKind>,
    selected: (NodeShape, &om_core::TopicStyle),
    elements: &[ElementEntry],
    icons: &[String],
    has_image: bool,
    attachment_count: usize,
    export_scope: crate::ExportScope,
) -> Vec<MenuAction> {
    let (selected_shape, selected_style) = selected;
    let mut actions = Vec::new();
    egui::MenuBar::new().ui(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.menu_button("文件", |ui| {
            menu_panel(ui);
            if menu_item(ui, "新建标签", Some("Ctrl+N")) {
                actions.push(MenuAction::File(FileCommand::New));
                ui.close();
            }
            if menu_item(ui, "关闭标签", Some("Ctrl+W")) {
                actions.push(MenuAction::CloseTab);
                ui.close();
            }
            if menu_item(ui, "打开…", Some("Ctrl+O")) {
                actions.push(MenuAction::File(FileCommand::Open));
                ui.close();
            }
            if menu_item(ui, "导入…", None) {
                actions.push(MenuAction::File(FileCommand::Import));
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "保存", Some("Ctrl+S")) {
                actions.push(MenuAction::File(FileCommand::Save));
                ui.close();
            }
            if menu_item(ui, "另存为…", Some("Ctrl+Shift+S")) {
                actions.push(MenuAction::File(FileCommand::SaveAs));
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "导出 Markdown…", None) {
                actions.push(MenuAction::File(FileCommand::ExportMarkdown));
                ui.close();
            }
            if menu_item(ui, "导出 OPML…", None) {
                actions.push(MenuAction::File(FileCommand::ExportOpml));
                ui.close();
            }
            if menu_item(ui, "导出 PNG…（2×）", None) {
                actions.push(MenuAction::File(FileCommand::ExportPng));
                ui.close();
            }
            if menu_item(ui, "导出 PDF…", None) {
                actions.push(MenuAction::File(FileCommand::ExportPdf));
                ui.close();
            }
            if menu_item(ui, "导出 SVG…", None) {
                actions.push(MenuAction::File(FileCommand::ExportSvg));
                ui.close();
            }
            ui.menu_button("导出范围", |ui| {
                menu_panel(ui);
                for scope in [
                    crate::ExportScope::Whole,
                    crate::ExportScope::Branch,
                    crate::ExportScope::Selection,
                ] {
                    if menu_check_item(ui, scope.label(), scope == export_scope) {
                        actions.push(MenuAction::SetExportScope(scope));
                        ui.close();
                    }
                }
            });
            ui.separator();
            if menu_item(ui, "关联 .omind 文件（双击打开）", None) {
                actions.push(MenuAction::RegisterAssociation);
                ui.close();
            }
            if menu_item(ui, "退出", None) {
                actions.push(MenuAction::Quit);
                ui.close();
            }
        });
        ui.menu_button("编辑", |ui| {
            menu_panel(ui);
            if menu_item(ui, "搜索…", Some("Ctrl+F")) {
                actions.push(MenuAction::Search);
                ui.close();
            }
            if menu_item(ui, "插入自由主题（空白双击）", None) {
                actions.push(MenuAction::InsertFloating);
                ui.close();
            }
            ui.menu_button("节点形状", |ui| {
                menu_panel(ui);
                for shape in NodeShape::ALL {
                    if menu_check_item(ui, shape.label(), shape == selected_shape) {
                        actions.push(MenuAction::Shape(shape));
                        ui.close();
                    }
                }
            });
            if menu_item(ui, "节点信息（备注/标记/标签/链接）…", None) {
                actions.push(MenuAction::EditNodeMeta);
                ui.close();
            }
            if menu_item(ui, "局部文字样式（加粗/变色）…", None) {
                actions.push(MenuAction::OpenRichText);
                ui.close();
            }
            ui.menu_button("节点图标", |ui| {
                menu_panel(ui);
                for (key, label, glyph) in om_core::ICON_PRESETS {
                    let active = icons.iter().any(|icon| icon == key);
                    if menu_check_item(ui, &format!("{glyph} {label}"), active) {
                        actions.push(MenuAction::ToggleIcon(key.to_owned()));
                    }
                }
                ui.separator();
                if menu_item(ui, "清除全部图标", None) {
                    actions.push(MenuAction::ClearIcons);
                    ui.close();
                }
            });
            if menu_item(ui, "公式…", None) {
                actions.push(MenuAction::OpenFormula);
                ui.close();
            }
            ui.menu_button("图片", |ui| {
                menu_panel(ui);
                if menu_item(ui, "插入图片…", None) {
                    actions.push(MenuAction::InsertImage);
                    ui.close();
                }
                let remove_label = if has_image {
                    "移除图片"
                } else {
                    "移除图片（当前无图片）"
                };
                if menu_row(ui, remove_label, None, None, has_image) {
                    actions.push(MenuAction::RemoveImage);
                    ui.close();
                }
            });
            ui.menu_button("附件", |ui| {
                menu_panel(ui);
                if menu_item(ui, "添加附件…", None) {
                    actions.push(MenuAction::AddAttachment);
                    ui.close();
                }
                let save_label = format!("导出全部附件…（{attachment_count} 个）");
                if menu_row(ui, &save_label, None, None, attachment_count > 0) {
                    actions.push(MenuAction::SaveAttachments);
                    ui.close();
                }
                if menu_row(ui, "清空附件", None, None, attachment_count > 0) {
                    actions.push(MenuAction::ClearAttachments);
                    ui.close();
                }
            });
            ui.separator();
            if menu_item(ui, "快捷键设置…", None) {
                actions.push(MenuAction::OpenShortcuts);
                ui.close();
            }
            ui.menu_button("节点样式", |ui| {
                menu_panel(ui);
                ui.menu_button("填充色", |ui| {
                    menu_panel(ui);
                    let presets: [(&str, Option<&str>); 6] = [
                        ("跟随主题", None),
                        ("白色", Some("#ffffff")),
                        ("浅黄", Some("#fff3bf")),
                        ("浅绿", Some("#d8f5d0")),
                        ("浅蓝", Some("#d6e9ff")),
                        ("浅粉", Some("#ffd9e6")),
                    ];
                    for (label, value) in presets {
                        let active = selected_style.fill.as_deref() == value;
                        if menu_check_item(ui, label, active) {
                            actions.push(MenuAction::SetFill(value.map(str::to_owned)));
                            ui.close();
                        }
                    }
                });
                ui.menu_button("文字色", |ui| {
                    menu_panel(ui);
                    let presets: [(&str, Option<&str>); 5] = [
                        ("跟随主题", None),
                        ("深灰", Some("#1a262e")),
                        ("红色", Some("#c0392b")),
                        ("蓝色", Some("#1f4e9c")),
                        ("绿色", Some("#1e7a46")),
                    ];
                    for (label, value) in presets {
                        let active = selected_style.text.as_deref() == value;
                        if menu_check_item(ui, label, active) {
                            actions.push(MenuAction::SetTextColor(value.map(str::to_owned)));
                            ui.close();
                        }
                    }
                });
                ui.menu_button("字号", |ui| {
                    menu_panel(ui);
                    let presets: [(&str, Option<f32>); 5] = [
                        ("跟随主题", None),
                        ("小 0.85", Some(0.85)),
                        ("标准 1.0", Some(1.0)),
                        ("大 1.25", Some(1.25)),
                        ("特大 1.5", Some(1.5)),
                    ];
                    for (label, value) in presets {
                        let active = selected_style.font_scale == value;
                        if menu_check_item(ui, label, active) {
                            actions.push(MenuAction::SetFontScale(value));
                            ui.close();
                        }
                    }
                });
            });
            ui.menu_button("高级元素", |ui| {
                menu_panel(ui);
                if menu_item(ui, "联系线（连接选中节点）", None) {
                    actions.push(MenuAction::AddRelationship);
                    ui.close();
                }
                if menu_item(ui, "外框（包裹选中节点及子树）", None) {
                    actions.push(MenuAction::AddBoundary);
                    ui.close();
                }
                if menu_item(ui, "概要（汇总选中兄弟节点）", None) {
                    actions.push(MenuAction::AddSummary);
                    ui.close();
                }
                if menu_item(ui, "删除选中节点上的元素", None) {
                    actions.push(MenuAction::RemoveElements);
                    ui.close();
                }
                if !elements.is_empty() {
                    ui.separator();
                    ui.menu_button("编辑文字", |ui| {
                        menu_panel(ui);
                        for entry in elements {
                            if menu_item(ui, &entry.label, None) {
                                actions.push(MenuAction::EditElement(entry.target));
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("删除元素", |ui| {
                        menu_panel(ui);
                        for entry in elements {
                            if menu_item(ui, &entry.label, None) {
                                actions.push(MenuAction::DeleteElement(entry.target));
                                ui.close();
                            }
                        }
                    });
                }
            });
            ui.separator();
            for (label, key, hint) in [
                ("撤销", Key::Undo, "Ctrl+Z"),
                ("重做", Key::Redo, "Ctrl+Y"),
                ("复制", Key::Copy, "Ctrl+C"),
                ("粘贴", Key::Paste, "Ctrl+V"),
                ("全选", Key::SelectAll, "Ctrl+A"),
                ("删除", Key::Delete, "Delete"),
            ] {
                if menu_item(ui, label, Some(hint)) {
                    actions.push(MenuAction::Key(key));
                    ui.close();
                }
            }
        });
        ui.menu_button("视图", |ui| {
            menu_panel(ui);
            if menu_item(ui, "放大", None) {
                actions.push(MenuAction::ZoomIn);
                ui.close();
            }
            if menu_item(ui, "缩小", None) {
                actions.push(MenuAction::ZoomOut);
                ui.close();
            }
            if menu_item(ui, "适应窗口", None) {
                actions.push(MenuAction::Fit);
                ui.close();
            }
            if menu_item(ui, "居中选中节点", None) {
                actions.push(MenuAction::CenterSelected);
                ui.close();
            }
            ui.separator();
            if menu_check_item(ui, "显示大纲", toggles.outline) {
                actions.push(MenuAction::ToggleOutline);
                ui.close();
            }
            if menu_check_item(ui, "显示小地图", toggles.minimap) {
                actions.push(MenuAction::ToggleMinimap);
                ui.close();
            }
            if menu_check_item(ui, "辅助视图（筛选/聚焦/统计）", toggles.view_panel) {
                actions.push(MenuAction::ToggleViewPanel);
                ui.close();
            }
            ui.separator();
            if menu_item(ui, "开始演示", Some("F5")) {
                actions.push(MenuAction::StartPresentation);
                ui.close();
            }
            ui.menu_button("主题", |ui| {
                menu_panel(ui);
                for (index, (label, _)) in om_render::Theme::THEMES.iter().enumerate() {
                    if menu_check_item(ui, label, index == toggles.theme) {
                        actions.push(MenuAction::SetTheme(index));
                        ui.close();
                    }
                }
            });
        });
        ui.menu_button("布局", |ui| {
            menu_panel(ui);
            for kind in LayoutKind::ALL {
                if menu_check_item(ui, kind.label(), kind == layout_kind) {
                    actions.push(MenuAction::Layout(kind));
                    ui.close();
                }
            }
            ui.separator();
            ui.menu_button("应用到选中分支", |ui| {
                menu_panel(ui);
                if menu_check_item(ui, "继承整图布局", branch_layout.is_none()) {
                    actions.push(MenuAction::BranchLayout(None));
                    ui.close();
                }
                ui.separator();
                for kind in LayoutKind::ALL {
                    if menu_check_item(ui, kind.label(), branch_layout == Some(kind)) {
                        actions.push(MenuAction::BranchLayout(Some(kind)));
                        ui.close();
                    }
                }
            });
        });
        ui.menu_button("帮助", |ui| {
            menu_panel(ui);
            if menu_item(ui, "关于 OpenMind", None) {
                actions.push(MenuAction::About);
                ui.close();
            }
        });
    });
    actions
}

/// 文件级操作不经过文档键位路由：它们需要路径与对话框。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FileCommand {
    New,
    Open,
    Import,
    Save,
    SaveAs,
    ExportMarkdown,
    ExportOpml,
    ExportPng,
    ExportPdf,
    ExportSvg,
}

fn map_file_command(logical: &WinitKey, shift: bool) -> Option<FileCommand> {
    let WinitKey::Character(character) = logical else {
        return None;
    };
    match character.to_lowercase().as_str() {
        "n" => Some(FileCommand::New),
        "o" => Some(FileCommand::Open),
        "s" if shift => Some(FileCommand::SaveAs),
        "s" => Some(FileCommand::Save),
        _ => None,
    }
}

/// 自定义动作 ↔ 文档按键：除了「重命名」都能直接复用既有键位处理。
fn shortcut_key(action: ShortcutAction) -> Key {
    match action {
        ShortcutAction::NewChild => Key::Tab,
        ShortcutAction::NewSibling => Key::Enter,
        ShortcutAction::Rename => Key::Escape,
        ShortcutAction::Delete => Key::Delete,
        ShortcutAction::Collapse => Key::ToggleCollapse,
        ShortcutAction::Outdent => Key::Outdent,
        ShortcutAction::Undo => Key::Undo,
        ShortcutAction::Redo => Key::Redo,
        ShortcutAction::Copy => Key::Copy,
        ShortcutAction::Paste => Key::Paste,
        ShortcutAction::SelectAll => Key::SelectAll,
    }
}

/// 默认键位对应的自定义动作；用于判断某个默认键位是否已被用户改派。
fn shortcut_action_for_key(key: Key) -> Option<ShortcutAction> {
    match key {
        Key::Tab => Some(ShortcutAction::NewChild),
        Key::Enter => Some(ShortcutAction::NewSibling),
        Key::Delete => Some(ShortcutAction::Delete),
        Key::ToggleCollapse => Some(ShortcutAction::Collapse),
        Key::Outdent => Some(ShortcutAction::Outdent),
        Key::Undo => Some(ShortcutAction::Undo),
        Key::Redo => Some(ShortcutAction::Redo),
        Key::Copy => Some(ShortcutAction::Copy),
        Key::Paste => Some(ShortcutAction::Paste),
        Key::SelectAll => Some(ShortcutAction::SelectAll),
        _ => None,
    }
}

/// 键名归一化：只保留能写进配置的常用键，其余返回 None（不参与录制）。
fn named_key_name(key: NamedKey) -> Option<&'static str> {
    Some(match key {
        NamedKey::Tab => "Tab",
        NamedKey::Enter => "Enter",
        NamedKey::Space => "Space",
        NamedKey::Backspace => "Backspace",
        NamedKey::Delete => "Delete",
        NamedKey::Insert => "Insert",
        NamedKey::Home => "Home",
        NamedKey::End => "End",
        NamedKey::PageUp => "PageUp",
        NamedKey::PageDown => "PageDown",
        NamedKey::ArrowLeft => "Left",
        NamedKey::ArrowRight => "Right",
        NamedKey::ArrowUp => "Up",
        NamedKey::ArrowDown => "Down",
        NamedKey::Escape => "Escape",
        NamedKey::F1 => "F1",
        NamedKey::F2 => "F2",
        NamedKey::F3 => "F3",
        NamedKey::F4 => "F4",
        NamedKey::F5 => "F5",
        NamedKey::F6 => "F6",
        NamedKey::F7 => "F7",
        NamedKey::F8 => "F8",
        NamedKey::F9 => "F9",
        NamedKey::F10 => "F10",
        NamedKey::F11 => "F11",
        NamedKey::F12 => "F12",
        _ => return None,
    })
}

/// 把键盘事件归一化成 `Ctrl+Shift+Z` 形式的绑定串；单独按修饰键返回 None。
fn key_spec(event: &winit::event::KeyEvent, modifiers: ModifiersState) -> Option<String> {
    let base = match &event.logical_key {
        WinitKey::Named(named) => named_key_name(*named)?.to_owned(),
        WinitKey::Character(text) => text.to_uppercase(),
        _ => return None,
    };
    if base.is_empty() {
        return None;
    }
    let mut spec = String::new();
    if modifiers.control_key() {
        spec.push_str("Ctrl+");
    }
    if modifiers.alt_key() {
        spec.push_str("Alt+");
    }
    if modifiers.shift_key() {
        spec.push_str("Shift+");
    }
    spec.push_str(&base);
    Some(spec)
}

/// 把 winit 逻辑按键翻译成应用语义按键。
/// 独立成纯函数，便于在没有窗口的环境里单测按键路由。
pub fn map_logical_key(logical: &WinitKey, control: bool, shift: bool) -> Option<Key> {
    match logical {
        WinitKey::Named(NamedKey::Tab) => Some(if shift { Key::Outdent } else { Key::Tab }),
        WinitKey::Named(NamedKey::Enter) => Some(Key::Enter),
        WinitKey::Named(NamedKey::Backspace) => Some(Key::Backspace),
        WinitKey::Named(NamedKey::Delete) => Some(Key::Delete),
        WinitKey::Named(NamedKey::ArrowLeft) => Some(Key::ArrowLeft),
        WinitKey::Named(NamedKey::ArrowRight) => Some(Key::ArrowRight),
        WinitKey::Named(NamedKey::Escape) => Some(Key::Escape),
        WinitKey::Named(NamedKey::Space) => Some(Key::ToggleCollapse),
        WinitKey::Character(character) if control => match character.to_lowercase().as_str() {
            "z" if shift => Some(Key::Redo),
            "z" => Some(Key::Undo),
            "y" => Some(Key::Redo),
            "a" => Some(Key::SelectAll),
            "c" => Some(Key::Copy),
            "v" => Some(Key::Paste),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::keyboard::SmolStr;

    fn named(key: NamedKey) -> WinitKey {
        WinitKey::Named(key)
    }

    #[test]
    fn dropped_files_are_classified_by_extension() {
        assert_eq!(
            dropped_kind(Path::new("D:/笔记/方案.omind")),
            Some(DroppedKind::Document)
        );
        assert_eq!(
            dropped_kind(Path::new("D:/笔记/方案.JSON")),
            Some(DroppedKind::Document)
        );
        assert_eq!(
            dropped_kind(Path::new("D:/笔记/大纲.md")),
            Some(DroppedKind::Import)
        );
        assert_eq!(
            dropped_kind(Path::new("D:/笔记/结构.xmind")),
            Some(DroppedKind::Import)
        );
        assert_eq!(
            dropped_kind(Path::new("D:/笔记/自由.mm")),
            Some(DroppedKind::Import)
        );
        assert_eq!(dropped_kind(Path::new("D:/笔记/图片.png")), None);
        assert_eq!(dropped_kind(Path::new("D:/笔记/无扩展名")), None);
    }

    #[test]
    fn tab_and_shift_tab_map_to_create_and_outdent() {
        assert_eq!(
            map_logical_key(&named(NamedKey::Tab), false, false),
            Some(Key::Tab)
        );
        assert_eq!(
            map_logical_key(&named(NamedKey::Tab), false, true),
            Some(Key::Outdent)
        );
    }

    #[test]
    fn editing_named_keys_are_mapped() {
        for (key, expected) in [
            (NamedKey::Enter, Key::Enter),
            (NamedKey::Backspace, Key::Backspace),
            (NamedKey::Delete, Key::Delete),
            (NamedKey::ArrowLeft, Key::ArrowLeft),
            (NamedKey::ArrowRight, Key::ArrowRight),
            (NamedKey::Escape, Key::Escape),
        ] {
            assert_eq!(map_logical_key(&named(key), false, false), Some(expected));
        }
    }

    #[test]
    fn undo_redo_shortcuts_require_control() {
        let z = WinitKey::Character(SmolStr::new("z"));
        let y = WinitKey::Character(SmolStr::new("y"));
        assert_eq!(map_logical_key(&z, true, false), Some(Key::Undo));
        assert_eq!(map_logical_key(&z, true, true), Some(Key::Redo));
        assert_eq!(map_logical_key(&y, true, false), Some(Key::Redo));
        assert_eq!(map_logical_key(&z, false, false), None);
        assert_eq!(
            map_logical_key(&WinitKey::Character(SmolStr::new("a")), true, false),
            Some(Key::SelectAll)
        );
        assert_eq!(
            map_logical_key(&WinitKey::Character(SmolStr::new("c")), true, false),
            Some(Key::Copy)
        );
        assert_eq!(
            map_logical_key(&WinitKey::Character(SmolStr::new("v")), true, false),
            Some(Key::Paste)
        );
        assert_eq!(
            map_logical_key(&WinitKey::Character(SmolStr::new("q")), true, false),
            None
        );
    }

    #[test]
    fn plain_characters_are_left_to_ime_and_text_input() {
        let key = WinitKey::Character(SmolStr::new("中"));
        assert_eq!(map_logical_key(&key, false, false), None);
    }

    #[test]
    fn file_shortcuts_cover_new_open_save_and_save_as() {
        let n = WinitKey::Character(SmolStr::new("n"));
        let o = WinitKey::Character(SmolStr::new("o"));
        let s = WinitKey::Character(SmolStr::new("S"));
        assert_eq!(map_file_command(&n, false), Some(FileCommand::New));
        assert_eq!(map_file_command(&o, false), Some(FileCommand::Open));
        assert_eq!(map_file_command(&s, false), Some(FileCommand::Save));
        assert_eq!(map_file_command(&s, true), Some(FileCommand::SaveAs));
        assert_eq!(
            map_file_command(&WinitKey::Character(SmolStr::new("z")), false),
            None
        );
        assert_eq!(map_file_command(&named(NamedKey::Tab), false), None);
    }

    #[test]
    fn window_title_shows_file_name_and_dirty_marker() {
        assert_eq!(window_title(None, false), "未命名 — OpenMind");
        assert_eq!(window_title(None, true), "未命名 * — OpenMind");
        assert_eq!(
            window_title(Some(std::path::Path::new("D:/notes/规划.omind")), false),
            "规划.omind — OpenMind"
        );
        assert_eq!(
            window_title(Some(std::path::Path::new("D:/notes/规划.omind")), true),
            "规划.omind * — OpenMind"
        );
    }

    #[test]
    fn autosave_key_follows_saved_file_name() {
        assert_eq!(autosave_key(None), AUTOSAVE_KEY_UNTITLED);
        assert_eq!(
            autosave_key(Some(std::path::Path::new("D:/notes/产品规划.omind"))),
            "产品规划"
        );
    }

    /// 两块节点拼成的固定布局，避免测试依赖字体度量。
    fn sample_layout() -> Layout {
        let mut nodes = std::collections::BTreeMap::new();
        for (index, rect) in [
            Rect {
                x: 0.0,
                y: 0.0,
                width: 200.0,
                height: 60.0,
            },
            Rect {
                x: 320.0,
                y: 120.0,
                width: 160.0,
                height: 44.0,
            },
        ]
        .into_iter()
        .enumerate()
        {
            let id = TopicId(index as u64 + 1);
            nodes.insert(
                id,
                om_layout::LayoutNode {
                    id,
                    rect,
                    subtree_bounds: rect,
                    children_layout: LayoutKind::Right,
                    shape: NodeShape::default(),
                },
            );
        }
        Layout {
            nodes,
            edges: Vec::new(),
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                width: 480.0,
                height: 164.0,
            },
            kind: LayoutKind::Right,
            spine: None,
            boundaries: Vec::new(),
            relationships: Vec::new(),
            summaries: Vec::new(),
        }
    }

    /// 用真实 egui 上下文驱动两帧（按下 + 拖动），验证小地图的命中与换算。
    #[test]
    fn minimap_drag_recenters_view_on_mapped_world_point() {
        let layout = sample_layout();
        let view = ViewState::new(1.0, [240.0, 82.0]);
        let viewport = [800.0, 600.0];
        let chrome = [0.0, CHROME_HEIGHT];
        let screen =
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(viewport[0], viewport[1]));
        let ctx = egui::Context::default();
        let frame = |events: Vec<egui::Event>| {
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            input.events = events;
            let mut rect = None;
            let mut center = None;
            let mut full = ctx.run_ui(input, |ui| {
                let output = show_minimap(ui.ctx(), &layout, view, viewport, chrome, screen);
                rect = output.rect;
                center = output.center;
            });
            // 没有渲染后端消费纹理增量，不清空会在 debug 构建析构时 panic
            full.textures_delta.clear();
            (rect, center)
        };

        let map_center = egui::pos2(
            screen.right() - MINIMAP_SIZE[0] - MINIMAP_MARGIN + MINIMAP_SIZE[0] * 0.5,
            screen.bottom() - MINIMAP_SIZE[1] - MINIMAP_MARGIN + MINIMAP_SIZE[1] * 0.5,
        );
        let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        // 前两帧只是为了登记小地图控件：egui 的命中测试用的是上一帧的控件矩形，
        // 而 Area 的首帧位置还没稳定，要等一帧让 fixed_pos 生效
        frame(Vec::new());
        let (rect, _) = frame(Vec::new());
        let rect = rect.expect("可见时应记录小地图矩形");
        assert!((rect[2] - rect[0] - MINIMAP_SIZE[0]).abs() < 1.0);

        let (_, center) = frame(vec![
            egui::Event::PointerMoved(map_center),
            button(map_center, true),
        ]);
        assert!(center.is_none(), "按下尚未形成拖拽");

        // 按住后在小地图内移动 = 拖拽视口
        let drag_to = map_center + egui::vec2(24.0, -12.0);
        let (_, center) = frame(vec![egui::Event::PointerMoved(drag_to)]);
        let center = center.expect("拖拽小地图应给出新的视口中心");
        let area = Rect {
            x: rect[0],
            y: rect[1],
            width: rect[2] - rect[0],
            height: rect[3] - rect[1],
        };
        let map = Minimap::new(layout.bounds, area, MINIMAP_PADDING).expect("非退化包围盒");
        let world = map.map_to_world([drag_to.x, drag_to.y]);
        // 视口中心 = 落点世界坐标 - 菜单栏遮挡的一半（zoom = 1）
        assert!((center[0] - world[0]).abs() < 0.5);
        assert!((center[1] - (world[1] - CHROME_HEIGHT * 0.5)).abs() < 0.5);
    }

    fn tab(title: &str) -> Tab {
        let mut app = MindMapApp::new(title);
        let layout = app.layout().expect("标签布局");
        Tab {
            app,
            layout,
            view: ViewState::new(1.0, [0.0, 0.0]),
        }
    }

    fn root_title(tab: &Tab) -> String {
        let document = tab.app.document();
        document
            .topic(document.root())
            .map(|topic| topic.title.clone())
            .unwrap_or_default()
    }

    #[test]
    fn tabs_swap_active_document_through_slots() {
        let mut tabs = Tabs::new();
        assert_eq!(tabs.len(), 1);
        assert!(tabs.slots[0].is_none(), "活动槽位应为占位");
        tabs.store(0, tab("first"));
        assert_eq!(tabs.insert_after_active(), 1);
        assert_eq!(tabs.active(), 1);
        // 新标签的文档还在窗口里，容器槽位保持占位
        assert!(tabs.take(1).is_none());
        // 切回第一个标签：取出挂起文档，把当前文档存回它的槽位
        let target = tabs.take(0).expect("第一个标签应可取出");
        assert_eq!(root_title(&target), "first");
        tabs.store(1, tab("second"));
        tabs.set_active(0);
        assert_eq!(tabs.active(), 0);
        assert!(tabs.slots[0].is_none());
        assert_eq!(
            tabs.slots[1].as_ref().map(root_title),
            Some("second".to_owned())
        );
    }

    #[test]
    fn closing_active_tab_hands_over_neighbor() {
        let mut tabs = Tabs::new();
        tabs.store(0, tab("a"));
        tabs.insert_after_active();
        tabs.store(1, tab("b"));
        tabs.insert_after_active();
        // 只剩占位槽的活动标签，关掉后应接管相邻标签
        let next = tabs.close_active().expect("应接管相邻标签");
        assert_eq!(root_title(&next), "b");
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs.active(), 1);
        assert!(tabs.slots[1].is_none());
    }

    #[test]
    fn closing_inactive_tab_keeps_active_document() {
        let mut tabs = Tabs::new();
        tabs.store(0, tab("a"));
        tabs.insert_after_active();
        let removed = tabs.remove(0).expect("非活动标签可关闭");
        assert_eq!(root_title(&removed), "a");
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs.active(), 0);
        assert!(tabs.slots[0].is_none());
        assert!(tabs.remove(0).is_none(), "活动标签不能从容器直接移除");
    }

    #[test]
    fn tab_label_shows_untitled_name_and_dirty_mark() {
        let mut app = MindMapApp::new("临时文档");
        let label = TabLabel::of(&app);
        assert_eq!(label.name, "未命名");
        assert!(!label.dirty);
        app.mark_dirty();
        assert!(TabLabel::of(&app).dirty);
    }

    #[test]
    fn high_dpi_scales_chrome_and_shrinks_fit_zoom() {
        let bounds = Rect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 500.0,
        };
        let viewport = [1600.0, 1000.0];
        let at_1x = fit_view(bounds, viewport, 1.0, true);
        let at_2x = fit_view(bounds, viewport, 2.0, true);
        // 2x 下侧栏与菜单栏占用的物理像素翻倍，可用画布更小，内容只能缩得更小
        assert!(
            at_2x.zoom < at_1x.zoom,
            "2x 应比 1x 缩得更小: {} vs {}",
            at_2x.zoom,
            at_1x.zoom
        );
        // 隐藏侧栏后可用宽度变大，同一缩放下能放得更大
        let without_sidebar = fit_view(bounds, viewport, 2.0, false);
        assert!(without_sidebar.zoom > at_2x.zoom);
        // 缩放比保持有限且为正，避免高 DPI 下出现零/负缩放
        assert!(at_2x.zoom.is_finite() && at_2x.zoom > 0.0);
    }

    #[test]
    fn run_style_splits_overlapping_range() {
        let base = vec![
            TextRun {
                start: 0,
                end: 6,
                bold: true,
                color: None,
            },
            TextRun {
                start: 10,
                end: 16,
                bold: false,
                color: Some("#c0392b".to_owned()),
            },
        ];
        // 在 3..12 上刷蓝色：左边加粗段被切成 0..3，右边红字段被切成 12..16
        let runs = apply_run_style(&base, 3, 12, false, Some("#1f4e9c".to_owned()));
        assert_eq!(
            runs,
            vec![
                TextRun {
                    start: 0,
                    end: 3,
                    bold: true,
                    color: None
                },
                TextRun {
                    start: 12,
                    end: 16,
                    bold: false,
                    color: Some("#c0392b".to_owned())
                },
                TextRun {
                    start: 3,
                    end: 12,
                    bold: false,
                    color: Some("#1f4e9c".to_owned())
                },
            ]
        );
    }

    #[test]
    fn empty_style_clears_range_without_adding_run() {
        let base = vec![TextRun {
            start: 0,
            end: 4,
            bold: true,
            color: None,
        }];
        // 取消加粗 + 不选颜色 = 清除该段样式，而不是写入一条空样式
        let runs = apply_run_style(&base, 0, 4, false, None);
        assert!(runs.is_empty());
    }

    #[test]
    fn char_index_maps_to_utf8_boundaries() {
        let text = "中文abc";
        assert_eq!(char_to_byte(text, 0), 0);
        assert_eq!(char_to_byte(text, 2), 6);
        assert_eq!(char_to_byte(text, 5), text.len());
        assert_eq!(char_to_byte(text, 99), text.len());
    }
}
