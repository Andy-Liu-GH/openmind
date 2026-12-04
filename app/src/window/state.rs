//! 窗口层的数据类型：指针手势、导出格式、`Shell` 与标签页、各类浮动编辑器状态。

use super::*;

/// 左键按下后的指针状态。同一时刻只会有一种手势。
pub(super) enum Pointer {
    Idle,
    /// 中键拖拽 = 平移画布（记录发起按钮，松手时只认这一个键）
    Pan {
        last: [f32; 2],
        button: MouseButton,
    },
    /// 节点上拖拽 = 改父/调序；自由主题则是移动位置
    Drag {
        topic: TopicId,
        start: [f32; 2],
        /// 上一次指针位置，用来给自由主题算增量位移
        last: [f32; 2],
        moved: bool,
    },
    /// 左键空白拖拽 = 框选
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

/// 导出格式：只决定扩展名、对话框标题与过滤器。
#[derive(Clone, Copy)]
pub(super) enum InteropExport {
    Markdown,
    Opml,
    FreeMind,
    XMind,
    Word,
    Excel,
    Html,
    /// PPTX 演示文稿（批14）：一页一个一级分支
    Pptx,
}

impl InteropExport {
    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Opml => "opml",
            Self::FreeMind => "mm",
            Self::XMind => "xmind",
            Self::Word => "docx",
            Self::Excel => "xlsx",
            Self::Html => "html",
            Self::Pptx => "pptx",
        }
    }

    pub(super) fn dialog_title(self) -> &'static str {
        match self {
            Self::Markdown => t("导出 Markdown"),
            Self::Opml => t("导出 OPML"),
            Self::FreeMind => t("导出 FreeMind"),
            Self::XMind => t("导出 XMind"),
            Self::Word => t("导出 Word"),
            Self::Excel => t("导出 Excel"),
            Self::Html => t("导出交互式网页"),
            Self::Pptx => t("导出 PPTX 演示文稿"),
        }
    }

    pub(super) fn filter(self) -> FileFilter {
        match self {
            Self::Markdown => FileFilter::new("Markdown (*.md)", "*.md"),
            Self::Opml => FileFilter::new("OPML (*.opml)", "*.opml"),
            Self::FreeMind => FileFilter::new("FreeMind (*.mm)", "*.mm"),
            Self::XMind => FileFilter::new("XMind (*.xmind)", "*.xmind"),
            Self::Word => FileFilter::new(t("Word 文档 (*.docx)"), "*.docx"),
            Self::Excel => FileFilter::new(t("Excel 工作簿 (*.xlsx)"), "*.xlsx"),
            Self::Html => FileFilter::new(t("网页 (*.html)"), "*.html"),
            Self::Pptx => FileFilter::new(t("PPTX 演示文稿 (*.pptx)"), "*.pptx"),
        }
    }
}

/// 位图/PDF 导出：PNG 固定 2x 出图，PDF 直接复用当前布局。
#[derive(Clone, Copy)]
pub(super) enum ImageExport {
    Png,
    /// 分享长图：按内容比例定高、透明底、3× 输出，直接发群用
    SharePng,
    Pdf,
    /// 分页 PDF（A4 横向/纵向自适应，长图切瓦片多页打印用）
    PdfA4,
    Svg,
    /// 幻灯片 PDF（批8）：一节点一页，附演说备注
    Slides,
}

impl ImageExport {
    pub(super) fn extension(self) -> &'static str {
        match self {
            Self::Png | Self::SharePng => "png",
            Self::Pdf | Self::PdfA4 | Self::Slides => "pdf",
            Self::Svg => "svg",
        }
    }

    pub(super) fn dialog_title(self) -> &'static str {
        match self {
            Self::Png => t("导出 PNG"),
            Self::SharePng => t("导出分享长图"),
            Self::Pdf => t("导出 PDF"),
            Self::PdfA4 => t("导出分页 PDF（A4）"),
            Self::Svg => t("导出 SVG"),
            Self::Slides => t("导出幻灯片 PDF"),
        }
    }

    pub(super) fn filter(self) -> FileFilter {
        match self {
            Self::Png | Self::SharePng => FileFilter::new(t("PNG 图片 (*.png)"), "*.png"),
            Self::Pdf | Self::PdfA4 | Self::Slides => {
                FileFilter::new(t("PDF 文档 (*.pdf)"), "*.pdf")
            }
            Self::Svg => FileFilter::new(t("SVG 矢量图 (*.svg)"), "*.svg"),
        }
    }
}

/// 菜单导出的固定画布与倍率；2x 下会分成多张瓦片渲染再拼接。
pub(super) const EXPORT_WIDTH: u32 = 1600;
pub(super) const EXPORT_HEIGHT: u32 = 1000;
pub(super) const EXPORT_SCALE: f32 = 2.0;
/// 自由主题拖动松手时的网格吸附步长（世界坐标，批3）
pub(super) const GRID_SNAP: f32 = 24.0;

/// 窗口标题：文件名（无路径时「未命名」）+ 未保存标记 + 崩溃恢复标记。
///
/// 「已恢复」直接写在标题里，而不是弹窗：恢复出来的内容是脏的，用户一眼就能
/// 看到这份东西还没落盘，点保存即清掉这个后缀。
pub fn window_title(path: Option<&Path>, dirty: bool, recovered: bool) -> String {
    let name = path
        .and_then(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| t("未命名").to_owned());
    let mark = if dirty { " *" } else { "" };
    let restored = if recovered { "（已恢复）" } else { "" };
    format!("{name}{mark}{restored} — OpenMind")
}
pub(super) struct Shell {
    pub(super) state: Option<WindowState>,
    pub(super) initial: Option<PathBuf>,
    pub(super) recent: RecentList,
    /// egui 安排的下一次重绘时刻：动画、弹层淡入淡出、悬停过渡都靠它续帧
    pub(super) next_repaint: Option<Instant>,
    /// 主实例守卫：进程存活期间保持持有，drop 后其它进程才能启动
    pub(super) _instance: Option<InstanceGuard>,
    /// 窗口就绪标记：建好窗口后才让其它进程把请求转发给自己
    pub(super) ready: Option<ReadyHandle>,
    pub(super) title: String,
    /// 本次启动是否从自动保存里恢复过内容：标题里带「已恢复」，保存后清掉
    pub(super) recovered: bool,
    pub(super) view: ViewState,
    pub(super) preedit: String,
    pub(super) modifiers: ModifiersState,
    pub(super) cursor: [f32; 2],
    pub(super) pointer: Pointer,
    pub(super) last_click_at: Option<Instant>,
    pub(super) last_clicked_topic: Option<om_core::TopicId>,
    /// 空白处上一次点击（时间 + 屏幕位置），双击空白插入自由主题
    pub(super) last_blank_click: Option<(Instant, [f32; 2])>,
    /// 视图菜单可隐藏大纲侧栏；隐藏后画布占满整窗
    pub(super) outline_visible: bool,
    /// 大纲侧栏宽度（逻辑点），拖动改宽后立即生效，退出时落盘
    pub(super) outline_width: f32,
    /// 样式面板（右侧停靠）宽度，退出时与大纲宽度一起落盘
    pub(super) appearance_width: f32,
    /// 右下角小地图；隐藏后画布手势不受其影响
    pub(super) minimap_visible: bool,
    /// Zen 专注模式：隐藏菜单/工具栏/侧栏，只留画布与小地图（批3）
    pub(super) zen_mode: bool,
    /// 小地图的物理像素矩形（左、上、右、下），用于屏蔽画布滚轮与点击
    pub(super) minimap_rect: Option<[f32; 4]>,
    /// 小地图缩略图位图缓存：文档不变时只贴纹理，不重建形状
    pub(super) minimap_cache: crate::minimap::MinimapCache,
    /// 「关于」面板是否打开
    pub(super) about_open: bool,
    /// 诊断日志面板（帮助菜单）：双击没反应时可以直接看启动日志
    pub(super) diagnostics_open: bool,
    pub(super) diagnostics_text: String,
    /// 菜单里点了退出：等下一次空闲时统一保存并退出
    pub(super) quit_requested: bool,
    /// 右键上下文菜单的屏幕位置（物理像素），None 表示未打开
    pub(super) context_menu: Option<[f32; 2]>,
    /// 全文搜索面板是否打开
    pub(super) search_open: bool,
    /// 辅助视图面板（筛选/聚焦/统计，M10-03~05）是否打开
    pub(super) view_panel_open: bool,
    /// 右侧属性面板（检查器）是否打开：选中节点后样式/属性在这里直接改
    /// 树形表格视图是否打开（批8）
    pub(super) table_view_open: bool,
    /// 甘特视图是否打开（批8）
    pub(super) gantt_view_open: bool,
    /// 日历视图是否打开与其当前月份（年、月）（批11）
    pub(super) calendar_open: bool,
    pub(super) calendar_view: (i32, u32),
    /// 任务属性编辑弹窗（批8）：优先级/进度/起止日期
    pub(super) task_editor: Option<TaskEditor>,
    /// 当前界面语言（批10）
    pub(super) language: Language,
    /// PNG 导出选项弹窗（批9）：倍率与透明底色
    pub(super) png_options_open: bool,
    pub(super) png_scale: f32,
    pub(super) png_transparent: bool,
    pub(super) search_query: String,
    /// 替换框内容与焦点（批10：全文替换）
    pub(super) search_replace: String,
    pub(super) search_replace_active: bool,
    /// 最近一次替换的命中统计，面板上显示一行结果
    pub(super) search_replace_note: String,
    /// 到期提醒行（批10）：(节点, 标题, 截止日期, 是否过期)
    pub(super) reminders: Vec<(TopicId, String, String, bool)>,
    pub(super) reminders_open: bool,
    /// 书签面板是否打开（批10）
    pub(super) bookmark_open: bool,
    pub(super) search_hits: Vec<crate::SearchHit>,
    pub(super) search_index: usize,
    /// 当前搜索结果的画布高亮（绿色），关闭搜索时清除
    pub(super) search_highlight: Option<TopicId>,
    /// 多标签：活动文档放在 WindowState 里，其余标签存在这里
    pub(super) tabs: Tabs,
    /// 新建的未命名标签用它生成唯一自动保存键，避免互相覆盖
    pub(super) untitled_seq: usize,
    /// 高级结构元素（联系线/外框/概要）文字编辑弹窗
    pub(super) element_editor: Option<ElementEditor>,
    /// 节点备注/标记/标签/超链接编辑弹窗（M06）
    pub(super) node_meta_editor: Option<NodeMetaEditor>,
    /// 演示模式（M09）：全屏、按广度顺序逐节点展开
    pub(super) presentation: Option<Presentation>,
    /// 导出范围（M08-07）
    pub(super) export_scope: crate::ExportScope,
    /// 当前主题序号（M04-07/09/10），对应 om_render::Theme::THEMES
    pub(super) theme_index: usize,
    /// 局部文字样式弹窗（M13-02）
    pub(super) rich_text_editor: Option<RichTextEditor>,
    /// 公式编辑弹窗（M13-03）
    pub(super) formula_editor: Option<FormulaEditor>,
    /// 快捷键设置面板与录制状态（M13-05）
    pub(super) shortcuts: Shortcuts,
    pub(super) shortcuts_path: PathBuf,
    pub(super) shortcuts_open: bool,
    pub(super) shortcut_recording: Option<ShortcutAction>,
    /// 外观设置面板（M14）：草稿 + 打开前的快照，取消时回滚
    pub(super) appearance_open: bool,
    /// 格式刷：拿着一个节点的样式，等下一次点击把它刷到别的节点。
    pub(super) format_brush: Option<FormatBrush>,
    /// 吸管取色：下一次画布左键按下时读屏幕像素，套到选中节点填充
    pub(super) eyedropper: bool,
    /// 刷子当前的作用范围：整包或只改文字
    pub(super) format_scope: FormatScope,
    pub(super) appearance_draft: om_core::DocumentStyle,
    pub(super) appearance_snapshot: om_core::DocumentStyle,
    /// 本次拖动前的样式：松手时用它作为撤销基准，把逐帧预览合并成一条
    pub(super) appearance_origin: Option<om_core::DocumentStyle>,
    /// 加密保存 / 加密打开的口令对话框（批5）
    pub(super) password_dialog: Option<PasswordDialog>,
    /// 版本历史面板是否打开（批5）
    pub(super) history_open: bool,
    /// 并排对照文档（批19）：右侧只读大纲，不参与保存与撤销
    pub(super) compare: Option<super::compare::CompareDoc>,
    /// 并排对照栏宽度（逻辑点），拖动改宽后用于屏蔽画布手势
    pub(super) compare_width: f32,
    /// 正在连续输入的节点；布局提交编辑后靠它把后续字符接在已有标题后面
    pub(super) typing_topic: Option<TopicId>,
    /// 大文档后台排版：完成前画布先显示浅层骨架，完成后整体替换
    pub(super) pending_layout: Option<PendingLayout>,
    /// 当前几何对应的（文档内容号, 视图号）；两者都没变就不用重排
    pub(super) layout_key: Option<(u64, u64)>,
}

/// 后台排版任务：线程排完整份文档，结果通过通道送回窗口。
pub(super) struct PendingLayout {
    pub(super) receiver: std::sync::mpsc::Receiver<Layout>,
    pub(super) topics: usize,
}

/// 超过这个节点数才把排版挪到后台；小文档直接同步排，免得多等线程往返。
pub(super) const DEFERRED_LAYOUT_NODES: usize = 1200;
/// 骨架先排到第几层（含根）
pub(super) const DEFERRED_TRUNK_DEPTH: usize = 2;

/// 任务属性编辑状态（批8）：优先级、进度与起止日期，应用时一次写回。
#[derive(Clone)]
pub(crate) struct TaskEditor {
    pub(super) id: TopicId,
    pub(super) priority: u8,
    pub(super) progress: u8,
    pub(super) start: String,
    pub(super) due: String,
    /// 里程碑开关（批11）
    pub(super) milestone: bool,
    /// 当前前置依赖（批11），应用时随任务属性一起提交
    pub(super) deps: Vec<TopicId>,
    /// 可选的前驱候选（标题已经展开好，弹窗里不再回查文档）
    pub(super) dep_options: Vec<(TopicId, String)>,
}

/// 演示状态：已展开的节点顺序、当前进度、进入前的显示开关（退出时恢复）。
pub(super) struct Presentation {
    pub(super) order: Vec<TopicId>,
    pub(super) index: usize,
    pub(super) outline: bool,
    pub(super) minimap: bool,
    /// 进入演示的时刻，用于顶部浮层计时
    pub(super) started: std::time::Instant,
    /// 自动放映间隔（秒）；None 表示手翻
    pub(super) auto_seconds: Option<f32>,
    /// 下一张何时翻（自动放映用，手动翻页时重置）
    pub(super) advance_at: std::time::Instant,
    /// 镜头聚焦：只看当前页节点，而不是把所有已展开内容塞进一屏
    pub(super) focus: bool,
    /// 底部演说备注窗是否显示
    pub(super) notes: bool,
    /// 激光笔：鼠标位置画一个红点
    pub(super) laser: bool,
}

/// 节点元信息编辑状态：关闭前每帧把输入框内容写回 Shell。
#[derive(Clone)]
pub(super) struct NodeMetaEditor {
    pub(super) id: TopicId,
    pub(super) notes: String,
    /// 标签用逗号分隔输入，应用时再拆成集合
    pub(super) labels: String,
    pub(super) hyperlink: String,
    pub(super) markers: Vec<String>,
    /// 检查清单（批12）：一行一条，`[x]` 前缀表示已完成
    pub(super) checklist: String,
    /// 表格（批13）：一行一条，列间用制表符或 `|` 分隔
    pub(super) table: String,
    /// 演说备注（批8）：演示时展示，与备注分开存
    pub(super) speaker_notes: String,
    /// 备注是否切换为 Markdown 预览（批2）
    pub(super) preview_notes: bool,
}

/// 元素文字编辑状态：关闭前每帧把输入框内容写回 Shell。
#[derive(Clone)]
pub(super) struct ElementEditor {
    pub(super) target: ElementTarget,
    pub(super) heading: String,
    pub(super) text: String,
    /// 联系线独立样式（批9）：仅联系线显示；跟随默认时为 None
    pub(super) style_color: Option<String>,
    pub(super) style_dash: Option<om_core::EdgeDash>,
    pub(super) style_width: f32,
}

/// 口令对话框用途：加密另存为 / 打开加密文档。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PasswordMode {
    Save,
    Open,
}

/// AES-256-GCM 口令输入对话框（批5）。保存时二次确认，打开时只输一次。
#[derive(Clone)]
pub(super) struct PasswordDialog {
    pub(super) mode: PasswordMode,
    pub(super) path: PathBuf,
    pub(super) password: String,
    pub(super) confirm: String,
    pub(super) error: String,
}

/// 对话框确认后回写段执行的动作；取消不产生动作。
#[derive(Clone)]
pub(crate) struct PasswordDialogAction {
    pub(super) mode: PasswordMode,
    pub(super) path: PathBuf,
    pub(super) password: String,
}

/// 局部文字样式弹窗：标题与选区一起编辑，应用时一次写回。
#[derive(Clone)]
pub(super) struct RichTextEditor {
    pub(super) topic: TopicId,
    /// 编辑中的标题；只选不改时与原文一致
    pub(super) title: String,
    /// 打开时的区间，作为新样式的基底
    pub(super) base_runs: Vec<TextRun>,
    /// 选区（字符下标），start == end 表示未选择、按整条标题处理
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) bold: bool,
    /// None = 跟随主题文字色
    pub(super) color: Option<String>,
}

/// 公式弹窗：源码实时预览 Unicode 近似排版。
#[derive(Clone)]
pub(super) struct FormulaEditor {
    pub(super) source: String,
}

/// 非活动标签：文档连同自己的布局与视口一起挂起，切回来时原样恢复。
pub(super) struct Tab {
    pub(super) app: MindMapApp,
    pub(super) layout: Layout,
    pub(super) view: ViewState,
}

/// 标签容器：活动标签的文档由 `WindowState` 持有，这里用 `None` 占位。
/// 约定 `slots[active]` 始终为 `None`，其余槽位都是挂起的标签。
pub(super) struct Tabs {
    pub(super) slots: Vec<Option<Tab>>,
    pub(super) active: usize,
}

impl Tabs {
    pub(super) fn new() -> Self {
        Self {
            slots: vec![None],
            active: 0,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.slots.len()
    }

    pub(super) fn active(&self) -> usize {
        self.active
    }

    /// 把当前活动文档存进它自己的槽位（新建/切换前调用）。
    pub(super) fn store(&mut self, index: usize, tab: Tab) {
        if let Some(slot) = self.slots.get_mut(index) {
            *slot = Some(tab);
        }
    }

    /// 取出某个挂起的标签；活动槽位不可取。
    pub(super) fn take(&mut self, index: usize) -> Option<Tab> {
        if index == self.active {
            return None;
        }
        self.slots.get_mut(index)?.take()
    }

    /// 在当前标签后插一个空槽位作为新活动标签，返回它的下标。
    pub(super) fn insert_after_active(&mut self) -> usize {
        let index = self.active + 1;
        self.slots.insert(index, None);
        self.active = index;
        index
    }

    pub(super) fn set_active(&mut self, index: usize) {
        if index < self.slots.len() {
            self.active = index;
        }
    }

    /// 关闭一个非活动标签，返回被关闭的文档供调用方兜底保存。
    pub(super) fn remove(&mut self, index: usize) -> Option<Tab> {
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
    pub(super) fn close_active(&mut self) -> Option<Tab> {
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
