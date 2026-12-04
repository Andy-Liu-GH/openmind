use om_core::{
    CoreError, Document, DocumentEditor, DocumentStyle, EditOp, ElementId, NodeShape, TopicId,
};
use om_io::{
    Autosave, AutosaveStore, HistoryStore, IoError, LoadedDocument, SaveReport, SnapshotInfo,
};
use om_layout::{Layout, LayoutConfig, LayoutKind};
use om_text::{NodeTextEditor, TextEngine, TextInput};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub mod appearance;
pub(crate) mod clipboard;

pub(crate) mod calendar;
pub mod chrome;
pub(crate) mod editing;
pub(crate) mod elements;
pub(crate) mod file_ops;
pub mod i18n;
pub mod icon;
pub mod minimap;
pub mod outline;
pub(crate) mod panel_prefs;
pub mod paths;
pub mod placement;
pub(crate) mod screen_pick;
pub(crate) mod selection;
pub mod shortcuts;
pub(crate) mod style_library;
pub(crate) mod style_ops;
pub mod templates;
pub(crate) mod topic_attrs;
pub(crate) mod topic_clipboard;
pub(crate) mod topic_ops;
pub(crate) mod topic_text_ops;
pub(crate) mod topic_views;
pub mod types;
pub mod ui_theme;
pub mod window;

use clipboard::*;
pub use types::*;

/// 把 `.omd` 关联到当前可执行文件（仅当前用户，M05-08/M12-05）。
pub fn register_document_association() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|error| format!("取不到程序路径: {error}"))?;
    let directory = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .map(|base| base.join("OpenMind"))
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&directory).map_err(|error| format!("创建配置目录失败: {error}"))?;
    let icon = directory.join("openmind.ico");
    std::fs::write(&icon, icon::ico()).map_err(|error| format!("写入图标失败: {error}"))?;
    let command = format!("\"{}\" --window \"%1\"", exe.display());
    let association = om_platform::associations::Association {
        extension: ".omd",
        prog_id: "OpenMind.Document",
        description: "OpenMind 思维导图",
        command: &command,
        icon: &icon.to_string_lossy(),
    };
    om_platform::associations::register(&association)
}

#[derive(Debug)]
pub enum AppError {
    Core(CoreError),
    Io(IoError),
    Json(serde_json::Error),
    /// 尚未有过保存路径，需要先「另存为」
    NoSavePath,
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "{error}"),
            Self::NoSavePath => f.write_str("document has no save path yet"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<CoreError> for AppError {
    fn from(error: CoreError) -> Self {
        Self::Core(error)
    }
}

impl From<IoError> for AppError {
    fn from(error: IoError) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

struct ActiveEdit {
    topic: TopicId,
    editor: NodeTextEditor,
}

/// 冷启动多线程测量的起算节点数：小文档单线程就够，线程调度反而是亏的。
const PARALLEL_MEASURE_MIN_TOPICS: usize = 1_500;
/// 冷启动测量最多切几路：再多的核也吃不满，留点余量给渲染与 UI。
const PARALLEL_MEASURE_WORKERS: usize = 8;

pub struct MindMapApp {
    documents: DocumentEditor,
    text: TextEngine,
    selected: TopicId,
    active_edit: Option<ActiveEdit>,
    layout_config: LayoutConfig,
    /// 当前文档使用的布局骨架（M03-02~08）
    layout_kind: LayoutKind,
    current_path: Option<PathBuf>,
    dirty: bool,
    autosave: Option<Autosave>,
    /// 版本历史快照存储（批5）
    history: Option<HistoryStore>,
    /// 上一次历史快照对应的文档内容号：内容没变时重复保存不再落新快照
    history_revision: Option<u64>,
    /// 主选中之外的附加选中（Ctrl 点选、框选）
    multi: Vec<TopicId>,
    /// 应用内剪贴板，存子树快照；跨进程粘贴需要平台层，暂不接入
    clipboard: Vec<om_core::TopicSnapshot>,
    /// 辅助视图筛选（M10-03）
    filter: Option<NodeFilter>,
    /// 聚焦分支（M10-04）：只显示该节点子树与它的祖先链
    focus: Option<TopicId>,
    /// 增量布局缓存：未改动的分支跨次排版直接复用测量结果
    layout_cache: om_layout::LayoutCache,
    /// 视图侧的分水岭：筛选、聚焦、骨架切换都会换号，窗口层据此判断要不要重排
    view_epoch: u64,
    /// 表格/甘特视图的行缓存：20k 文档每帧重建一次要重新分配两万个标题
    tree_rows_cache: Option<(u64, std::rc::Rc<Vec<TreeRow>>)>,
    /// 文档统计缓存：内容号没变就直接复用，20k 文档每帧遍历一次没必要
    stats_cache: std::cell::RefCell<Option<(u64, DocStats)>>,
}

impl MindMapApp {
    pub fn new(root_title: &str) -> Self {
        Self::from_document(Document::new(root_title))
    }

    /// 接管一份已加载的文档（打开文件）。
    pub fn from_document(document: Document) -> Self {
        let documents = DocumentEditor::from_document(document);
        let selected = documents.document().root();
        Self {
            documents,
            text: TextEngine::new_embedded(),
            selected,
            active_edit: None,
            layout_config: LayoutConfig::default(),
            layout_kind: LayoutKind::default(),
            current_path: None,
            dirty: false,
            autosave: None,
            history: None,
            history_revision: None,
            multi: Vec::new(),
            clipboard: Vec::new(),
            filter: None,
            focus: None,
            layout_cache: om_layout::LayoutCache::new(),
            view_epoch: 0,
            tree_rows_cache: None,
            stats_cache: std::cell::RefCell::new(None),
        }
    }
}

#[cfg(test)]
mod tests;
