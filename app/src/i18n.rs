//! 界面语言（批10）：中文为基准文案，英文走同一套 key。
//!
//! 只翻译界面外壳（菜单、工具条、对话框、侧栏），文档内容本身不翻译；
//! 找不到英文条目时回退中文，避免新增文案漏翻时出现空白。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Language {
    #[default]
    Zh,
    En,
}

impl Language {
    pub fn label(self) -> &'static str {
        match self {
            Self::Zh => "中文",
            Self::En => "English",
        }
    }

    fn code(self) -> u8 {
        match self {
            Self::Zh => 0,
            Self::En => 1,
        }
    }

    fn from_code(code: u8) -> Self {
        match code {
            1 => Self::En,
            _ => Self::Zh,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn language() -> Language {
    Language::from_code(CURRENT.load(Ordering::Relaxed))
}

pub fn set_language(value: Language) {
    CURRENT.store(value.code(), Ordering::Relaxed);
}

/// 翻译界面文案：英文模式下查表，缺条目回退中文。
pub fn t(zh: &'static str) -> &'static str {
    if language() == Language::Zh {
        return zh;
    }
    map().get(zh).copied().unwrap_or(zh)
}

static MAP_INNER: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();

fn map() -> &'static HashMap<&'static str, &'static str> {
    MAP_INNER.get_or_init(|| TABLE.iter().copied().collect())
}

fn pref_path() -> Option<PathBuf> {
    #[cfg(test)]
    if let Ok(dir) = PREF_DIR.lock() {
        if let Some(dir) = dir.as_ref() {
            return Some(dir.join("language.txt"));
        }
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("OpenMind").join("language.txt"))
}

/// 测试专用：把偏好文件挪到临时目录，避免去真实用户目录读写（那里可能只读）。
#[cfg(test)]
static PREF_DIR: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

#[cfg(test)]
pub fn redirect_preference_dir(dir: Option<PathBuf>) {
    let mut slot = PREF_DIR
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *slot = dir;
}

/// 启动时读取上次选择的界面语言。
pub fn load_preference() {
    if let Some(path) = pref_path() {
        if let Ok(text) = std::fs::read_to_string(path) {
            if text.trim() == "en" {
                set_language(Language::En);
            } else if text.trim() == "zh" {
                set_language(Language::Zh);
            }
        }
    }
}

/// 记住界面语言；写失败不影响当前会话。
pub fn save_preference(value: Language) {
    let Some(path) = pref_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let text = match value {
        Language::Zh => "zh",
        Language::En => "en",
    };
    let _ = std::fs::write(path, text);
}

#[rustfmt::skip]
static TABLE: &[(&str, &str)] = &[
    // 文件 / 编辑 / 视图 顶层菜单
    ("文件", "File"),
    ("编辑", "Edit"),
    ("插入", "Insert"),
    ("导出", "Export"),
    ("样式", "Style"),
    ("视图", "View"),
    ("布局", "Layout"),
    ("帮助", "Help"),
    // 菜单分组标题
    ("剪贴板与历史", "Clipboard & History"),
    ("节点内容", "Node Content"),
    ("节点属性", "Node Attributes"),
    ("图片与附件", "Images & Attachments"),
    ("元素", "Elements"),
    ("查找与设置", "Search & Settings"),
    ("文档", "Document"),
    ("节点配色", "Node Colors"),
    ("联系线 / 外框 / 概要", "Relationship / Boundary / Summary"),
    ("样式面板…（画布上可拖动）", "Style panel... (draggable on canvas)"),
    ("浅色玻璃（默认）", "Light Glass (default)"),
    ("深色玻璃", "Dark Glass"),
    ("纸质暖色", "Warm Paper"),
    ("夜幕绿松", "Night Pine"),
    ("新建文件", "New file"),
    ("打开…", "Open..."),
    ("保存", "Save"),
    ("另存为…", "Save As..."),
    ("导入…", "Import..."),
    ("导出…", "Export..."),
    ("导出 PNG…（2×）", "Export PNG... (2x)"),
    ("导出 PNG", "Export PNG"),
    ("导出 SVG…", "Export SVG..."),
    ("导出 PDF…", "Export PDF..."),
    ("导出幻灯片 PDF…（一节点一页）", "Export Slide PDF... (one topic per page)"),
    ("导出 Markdown…", "Export Markdown..."),
    ("导出 OPML…", "Export OPML..."),
    ("导出 FreeMind…", "Export FreeMind..."),
    ("导出 XMind…", "Export XMind..."),
    ("导出 Word…", "Export Word..."),
    ("导出 Excel…", "Export Excel..."),
    ("导出交互式网页…", "Export interactive webpage..."),
    ("导出主题…", "Export theme..."),
    ("导入主题…", "Import theme..."),
    ("导出范围", "Export scope"),
    ("加密另存为…", "Save encrypted as..."),
    ("版本历史", "Version history"),
    ("版本历史…", "Version history..."),
    ("回滚", "Roll back"),
    ("退出", "Quit"),
    ("关闭文件", "Close file"),
    ("关闭", "Close"),
    ("取消", "Cancel"),
    ("确定", "OK"),
    ("应用", "Apply"),
    ("插入图片…", "Insert image..."),
    ("附件", "Attachments"),
    ("添加附件…", "Add attachment..."),
    ("插入自由主题（空白双击）", "Insert floating topic (double-click blank)"),
    ("合并选中节点", "Merge selected topics"),
    ("拆分选中节点（按换行）", "Split selected topic (by newline)"),
    ("自动编号子节点", "Auto-number child topics"),
    ("整理自由主题（网格）", "Tidy floating topics (grid)"),
    ("居中选中节点", "Center selected topic"),
    ("复制所选分支为图片", "Copy selected branch as image"),
    ("适应窗口", "Fit to window"),
    ("放大", "Zoom in"),
    ("缩小", "Zoom out"),
    ("跟随", "Follow"),
    ("跟随主题", "Follow theme"),
    ("节点样式", "Topic style"),
    ("节点形状", "Topic shape"),
    ("节点图标", "Topic icons"),
    ("节点信息", "Topic info"),
    ("节点信息（备注/标记/标签/链接）…", "Topic info (notes/markers/labels/link)..."),
    ("局部文字样式", "Inline text style"),
    ("局部文字样式（加粗/变色）…", "Inline text style (bold/color)..."),
    ("填充色", "Fill color"),
    ("文字色", "Text color"),
    ("渐变终点色", "Gradient end color"),
    ("字号", "Font size"),
    ("形状", "Shape"),
    ("预设", "Presets"),
    ("清除全部图标", "Clear all icons"),
    ("节点公式", "Topic formula"),
    ("公式…", "Formula..."),
    ("高级元素", "Advanced elements"),
    ("关联 .omd 文件（双击打开）", "Associate .omd files (open on double-click)"),
    ("快捷键设置", "Shortcuts"),
    ("快捷键设置…", "Shortcuts..."),
    ("外观设置", "Appearance"),
    ("这里是全文默认样式；只改选中节点请用右侧属性面板", "Document-wide defaults; edit selected nodes in the inspector"),
    ("外观设置…", "Appearance..."),
    ("恢复默认外观", "Reset appearance"),
    ("全部恢复默认", "Reset everything"),
    ("选中时用描边高亮", "Highlight selection with outline"),
    ("应用到选中分支", "Apply to selected branch"),
    ("主题", "Theme"),
    ("搜索…", "Search..."),
    ("没有匹配的节点", "No matching topics"),
    ("双击空白插入自由主题，拖动自由主题可自由定位", "Double-click blank space to insert a floating topic; drag to reposition"),
    ("开始演示", "Start presentation"),
    ("树形表格视图", "Tree table view"),
    ("甘特视图", "Gantt view"),
    ("聚焦选中分支", "Focus selected branch"),
    ("退出聚焦", "Exit focus"),
    ("按标记筛选（M10-03）", "Filter by marker (M10-03)"),
    ("按标签筛选", "Filter by label"),
    ("关于 OpenMind", "About OpenMind"),
    ("诊断日志", "Diagnostics"),
    ("日志文件", "Log file"),
    ("复制路径", "Copy path"),
    (
        "暂无日志：本次运行还没有写入记录。",
        "No log yet: nothing written in this run.",
    ),
    // 节点信息 / 任务属性 / 外观等对话框
    ("标题", "Title"),
    ("备注（Markdown，留空表示无）", "Notes (Markdown, leave empty for none)"),
    ("标记（可多选）", "Markers (multi-select)"),
    ("标签（用逗号分隔，可填多个）", "Labels (comma-separated, multiple allowed)"),
    ("超链接（URL 或本地路径，留空表示无）", "Hyperlink (URL or local path, leave empty for none)"),
    ("演说备注（演示模式下显示，留空表示无）", "Speaker notes (shown in presentation mode, leave empty for none)"),
    ("预览 Markdown", "Preview Markdown"),
    ("任务属性", "Task attributes"),
    ("任务属性（优先级/进度/起止）…", "Task attributes (priority/progress/dates)..."),
    ("优先级", "Priority"),
    ("完成进度", "Progress"),
    ("进度", "Progress"),
    ("开始日期（YYYY-MM-DD，留空表示无）", "Start date (YYYY-MM-DD, leave empty for none)"),
    ("截止日期（YYYY-MM-DD，留空表示无）", "Due date (YYYY-MM-DD, leave empty for none)"),
    ("截止", "Due"),
    ("清晰度", "Resolution"),
    ("透明背景", "Transparent background"),
    ("透明背景适合贴到 PPT 或深色底图上", "Transparent background suits slides or dark backdrops"),
    ("自上而下线性渐变，起点用当前填充色", "Top-to-bottom linear gradient starting from the current fill color"),
    ("文字（留空表示不显示）", "Text (leave empty to hide)"),
    ("线条样式（跟随默认时留空）", "Line style (leave empty to follow default)"),
    ("线型", "Line pattern"),
    ("图片", "Images"),
    ("密码", "Password"),
    ("确认密码", "Confirm password"),
    ("编辑文字", "Edit text"),
    ("回滚会用所选历史版本替换当前文档（保留当前保存路径，需再保存）。", "Rolling back replaces the current document with the chosen version (the save path is kept; save again to persist)."),
    ("暂无历史版本。手动保存后会自动记录快照。", "No versions yet. Snapshots are recorded on manual save."),
    ("外观随文档保存；改动即时生效，「取消」回到打开时的样式。", "Appearance is saved with the document; changes apply immediately and Cancel restores the previous style."),
    ("点「修改」后直接按新组合键；Esc 取消。同一按键只归属一个动作。", "Click Change, then press the new shortcut; Esc cancels. A key can belong to only one action."),
    ("在标题里选中一段文字；不选则应用到整条标题", "Select some text in the title first; with no selection the whole title is styled"),
    ("颜色：", "Color:"),
    ("预览：（空，留空保存表示移除公式）", "Preview: (empty; saving empty removes the formula)"),
    ("LaTeX 子集：\\frac{a}{b}、\\alpha、x^2、\\sum 等会转成 Unicode 近似排版", "LaTeX subset: \\frac{a}{b}, \\alpha, x^2, \\sum etc. are converted to Unicode approximations"),
    ("加粗", "Bold"),
    // 元素与结构
    ("联系线", "Relationship"),
    ("联系线（连接选中节点）", "Relationship (connect selected topics)"),
    ("书签（Ctrl+B 切换）", "Bookmark (Ctrl+B)"),
    ("到期提醒（逾期 / 七天内）", "Due reminders (overdue / next 7 days)"),
    ("到期提醒", "Due reminders"),
    ("没有逾期或临近截止的任务", "No overdue or upcoming due dates"),
    ("已逾期", "Overdue"),
    ("书签列表…", "Bookmarks..."),
    ("书签", "Bookmarks"),
    ("暂无书签，Ctrl+B 收藏当前节点", "No bookmarks yet; press Ctrl+B to bookmark the selected topic"),
    ("移除", "Remove"),
    ("外框", "Boundary"),
    ("外框（包裹选中节点及子树）", "Boundary (wrap selected topic and its subtree)"),
    ("概要", "Summary"),
    ("概要（汇总选中兄弟节点）", "Summary (group selected sibling topics)"),
    ("删除元素", "Delete element"),
    ("删除关联元素", "Delete linked element"),
    ("删除选中节点上的元素", "Delete elements on selected topics"),
    // 底部提示与帮助文案
    (
        "左键框选 · 中键拖拽平移 · 滚轮缩放 · F5 演示",
        "Left-drag to box-select · middle-drag to pan · wheel to zoom · F5 to present",
    ),
    ("Tab 子节点 · Enter 同级 · F2 重命名 · 空格折叠", "Tab child · Enter sibling · F2 rename · Space collapse"),
    ("Ctrl+N/O/S · Ctrl+W 关文件 · Ctrl+Tab 换文件", "Ctrl+N/O/S · Ctrl+W close file · Ctrl+Tab switch file"),
    ("Ctrl+F 打开 · Esc 关闭 · 匹配全部节点标题", "Ctrl+F to open · Esc to close · matches all topic titles"),
    ("Rust + wgpu 桌面思维导图", "Rust + wgpu desktop mind map"),
    ("内置字体：Noto Sans SC（SIL Open Font License 1.1）", "Bundled font: Noto Sans SC (SIL Open Font License 1.1)"),
    ("插件/依赖许可详见安装目录 licenses 文件夹", "Plugin/dependency licenses are in the licenses folder of the install directory"),
    ("许可证：MIT OR Apache-2.0", "License: MIT OR Apache-2.0"),
    // 语言菜单自身
    ("语言", "Language"),
    // 枚举标签：节点形状 / 线型 / 箭头 / 图案（批10b）
    ("圆角矩形", "Rounded rectangle"),
    ("直角矩形", "Rectangle"),
    ("椭圆", "Ellipse"),
    ("菱形", "Diamond"),
    ("胶囊", "Pill"),
    ("下划线", "Underline"),
    ("实线", "Solid"),
    ("虚线", "Dashed"),
    ("点线", "Dotted"),
    ("点划线", "Dash-dot"),
    ("无箭头", "No arrow"),
    ("末端箭头", "End arrow"),
    ("两端箭头", "Both ends"),
    ("无图案", "No pattern"),
    ("网格", "Grid"),
    ("斜点纹", "Diagonal dots"),
    ("圆点阵", "Dot matrix"),
    ("棋盘格", "Checkerboard"),
    ("交叉网纹", "Cross hatch"),
    ("横条纹", "Horizontal stripes"),
    // 布局
    ("思维导图·向右树", "Mind map · right tree"),
    ("思维导图·向左树", "Mind map · left tree"),
    ("思维导图·向下树", "Mind map · downward tree"),
    ("思维导图·向上树", "Mind map · upward tree"),
    ("逻辑图·向右", "Logic chart · right"),
    ("逻辑图·向左", "Logic chart · left"),
    ("组织架构图·向下", "Org chart · down"),
    ("组织架构图·向上", "Org chart · up"),
    ("鱼骨图", "Fishbone"),
    ("时间轴·水平", "Timeline · horizontal"),
    ("时间轴·垂直", "Timeline · vertical"),
    // 主题
    ("海洋", "Ocean"),
    ("暖沙", "Warm sand"),
    ("薄荷", "Mint"),
    ("樱花", "Sakura"),
    ("靛蓝", "Indigo"),
    ("深空", "Deep space"),
    ("午夜蓝", "Midnight blue"),
    ("石墨", "Graphite"),
    ("高对比", "High contrast"),
    // 优先级 / 导出范围 / 快捷键动作
    ("无", "None"),
    ("低", "Low"),
    ("中", "Medium"),
    ("高", "High"),
    ("整图", "Whole map"),
    ("当前分支", "Current branch"),
    ("选中节点", "Selected topics"),
    ("撤销", "Undo"),
    ("重做", "Redo"),
    ("复制", "Copy"),
    ("粘贴", "Paste"),
    ("删除节点", "Delete topic"),
    ("新建同级节点", "New sibling topic"),
    ("新建子节点", "New child topic"),
    ("重命名", "Rename"),
    ("提升一级", "Promote one level"),
    ("折叠 / 展开", "Collapse / expand"),
    ("全选", "Select all"),
    // 工具条按钮与面板行（批10c）
    ("新建", "New"),
    ("打开", "Open"),
    ("子节点", "Child"),
    ("同级", "Sibling"),
    ("删除", "Delete"),
    ("折叠", "Collapse"),
    ("＋", "+"),
    ("－", "-"),
    ("填充", "Fill"),
    ("文字", "Text"),
    ("颜色", "Color"),
    ("新建文件（Ctrl+N）", "New file (Ctrl+N)"),
    ("打开 .omd 文档（Ctrl+O）", "Open .omd document (Ctrl+O)"),
    ("保存当前文档（Ctrl+S）", "Save current document (Ctrl+S)"),
    ("为选中节点新建子节点（Tab）", "New child under selected topic (Tab)"),
    ("在选中节点后新建同级节点（Enter）", "New sibling after selected topic (Enter)"),
    ("就地编辑节点标题（F2 / 双击）", "Edit topic title in place (F2 / double-click)"),
    ("删除选中节点（Delete）", "Delete selected topic (Delete)"),
    ("撤销上一步（Ctrl+Z）", "Undo last step (Ctrl+Z)"),
    ("重做（Ctrl+Y）", "Redo (Ctrl+Y)"),
    ("折叠/展开选中节点（空格）", "Collapse/expand selected topic (Space)"),
    ("整图缩放到窗口", "Fit map to window"),
    ("放大（滚轮 / Ctrl+=）", "Zoom in (wheel / Ctrl+=)"),
    ("缩小（滚轮 / Ctrl+-）", "Zoom out (wheel / Ctrl+-)"),
    // 文件对话框与导出窗口标题（批10d）
    ("OpenMind 文档 (*.omd)", "OpenMind document (*.omd)"),
    ("OpenMind 旧版文档 (*.omind)", "OpenMind legacy document (*.omind)"),
    ("替换为", "Replace with"),
    ("（空，Tab 切换输入焦点）", "(empty; Tab switches focus)"),
    ("替换全部", "Replace all"),
    ("已替换", "Replaced"),
    ("所有文件 (*.*)", "All files (*.*)"),
    ("Word 文档 (*.docx)", "Word document (*.docx)"),
    ("Excel 工作簿 (*.xlsx)", "Excel workbook (*.xlsx)"),
    ("网页 (*.html)", "Web page (*.html)"),
    ("PNG 图片 (*.png)", "PNG image (*.png)"),
    ("PDF 文档 (*.pdf)", "PDF document (*.pdf)"),
    ("SVG 矢量图 (*.svg)", "SVG vector image (*.svg)"),
    ("OpenMind 主题 (*.omtheme)", "OpenMind theme (*.omtheme)"),
    ("导出 OPML", "Export OPML"),
    ("导出 FreeMind", "Export FreeMind"),
    ("导出 XMind", "Export XMind"),
    ("导出 Word", "Export Word"),
    ("导出 Excel", "Export Excel"),
    ("导出交互式网页", "Export interactive webpage"),
    ("导出 PDF", "Export PDF"),
    ("导出 SVG", "Export SVG"),
    ("导出幻灯片 PDF", "Export slide PDF"),
    ("聚焦", "Focus"),
    // 第二批界面细节（批10e）
    ("可导入文件 (*.md;*.markdown;*.opml;*.xmind;*.mm;*.mmd)", "Importable files (*.md;*.markdown;*.opml;*.xmind;*.mm;*.mmd)"),
    ("导出 Markdown", "Export Markdown"),
    ("默认橙", "Default orange"),
    ("深灰", "Dark gray"),
    ("线宽", "Line width"),
    ("默认", "Default"),
    ("加密保存", "Save encrypted"),
    ("输入密码打开", "Open with password"),
    ("密码不能为空", "Password cannot be empty"),
    ("两次输入的密码不一致", "Passwords do not match"),
    ("（未绑定）", "(Unbound)"),
    ("按下新键…", "Press new keys..."),
    ("修改", "Change"),
    ("恢复默认", "Reset"),
    ("节点", "Node"),
    ("连线", "Edges"),
    ("背景", "Background"),
    ("图案", "Pattern"),
    ("根节点填充", "Root fill"),
    ("根节点文字", "Root text"),
    ("描边", "Border"),
    ("描边宽度", "Border width"),
    ("圆角", "Corner radius"),
    ("粗细", "Width"),
    ("底色", "Base color"),
    ("图案色", "Pattern color"),
    ("图案间距", "Pattern spacing"),
    ("图案浓度", "Pattern intensity"),
    ("完成", "Done"),
    ("辅助视图", "View panel"),
    ("全部", "All"),
    ("搜索", "Search"),
    ("输入关键字后按回车跳转", "Type a keyword and press Enter to jump"),
    ("（空标题）", "(untitled)"),
    ("日期需要写成 YYYY-MM-DD，例如 2026-12-31", "Date must be YYYY-MM-DD, e.g. 2026-12-31"),
    ("截止日期早于开始日期", "Due date is earlier than start date"),
    ("蓝", "Blue"),
    ("绿", "Green"),
    ("紫", "Purple"),
    ("红", "Red"),
    ("橙", "Orange"),
    ("灰", "Gray"),
    ("升一级", "Promote one level"),
    // 样式工具条：配色预设与短动作
    ("白色", "White"),
    ("浅黄", "Light yellow"),
    ("浅绿", "Light green"),
    ("浅蓝", "Light blue"),
    ("浅粉", "Light pink"),
    ("浅青", "Light cyan"),
    ("浅紫", "Light purple"),
    ("浅橙", "Light orange"),
    ("红色", "Red"),
    ("蓝色", "Blue"),
    ("绿色", "Green"),
    ("关闭（纯色）", "Off (solid)"),
    ("样式面板", "Style panel"),
    ("打开样式面板（画布上可拖动）", "Open style panel (draggable on canvas)"),
    ("格式刷（复制样式）", "Format brush (copy style)"),
    ("格式刷（只刷文字）", "Format brush (text only)"),
    ("导出分享长图", "Export share image"),
    ("从模板新建", "New from template"),
    ("会议纪要", "Meeting notes"),
    ("项目拆解", "Project breakdown"),
    ("读书笔记", "Reading notes"),
    ("周计划", "Weekly plan"),
    ("格式刷：只刷文字色与字号", "Format brush: text color and size only"),
    (
        "整理标题空格与标点",
        "Clean up title spacing and punctuation",
    ),
    ("格式刷：复制选中节点样式", "Format brush: copy selected node style"),
    // 样式面板：页签、主题区与控件提示
    ("收起样式面板", "Collapse style panel"),
    ("预设与自制主题", "Presets and custom themes"),
    (
        "把全文样式恢复到内置默认",
        "Reset the whole document style to built-in defaults",
    ),
    (
        "清空自定义样式，改用外壳主题色",
        "Clear custom styles and follow the app theme",
    ),
    ("字号减小一档", "One step smaller"),
    ("字号增大一档", "One step larger"),
    ("点这里恢复默认字号", "Click to restore the default font size"),
    ("未选中节点", "No node selected"),
    (
        "选中节点后，这里的改动会立刻生效",
        "Changes apply as soon as a node is selected",
    ),
    ("已选中 1 个节点", "1 node selected"),
    ("（无标题节点）", "(Untitled node)"),
    ("点击套用这套主题", "Click to apply this theme"),
    ("删除这套自制主题", "Delete this custom theme"),
    (
        "格式刷：复制选中节点的样式，再刷给其他节点（Ctrl+Shift+F）",
        "Format brush: copy the selected node style to other nodes (Ctrl+Shift+F)",
    ),
    (
        "格式刷已就绪：点节点套用样式，Esc 或再按一次结束",
        "Format brush ready: click a node to apply, Esc or press again to stop",
    ),
    ("渐变", "Gradient"),
    ("渐变填充", "Gradient fill"),
    ("缩小字号", "Smaller text"),
    ("放大字号", "Larger text"),
    // 工具条上的节点属性入口
    ("节点信息：备注 / 标记 / 标签 / 链接", "Topic info: notes / markers / labels / link"),
    ("任务属性：优先级 / 进度 / 起止日期", "Task fields: priority / progress / dates"),
    ("局部文字样式：加粗 / 变色", "Inline text style: bold / color"),
    ("插入公式", "Insert formula"),
    ("预览", "Preview"),
    ("未命名", "Untitled"),
    ("插入图片", "Insert image"),
    ("添加附件", "Add attachment"),
    ("导出附件", "Export attachment"),
    // 大纲侧栏（批10f）
    ("大纲", "Outline"),
    ("新建兄弟节点", "New sibling topic"),
    ("缩进（Tab）", "Indent (Tab)"),
    ("提升层级（Shift+Tab）", "Promote (Shift+Tab)"),
];

#[cfg(test)]
mod tests;
