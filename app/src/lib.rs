use om_core::{CoreError, Document, DocumentEditor, EditOp, ElementId, NodeShape, TopicId};
use om_io::{Autosave, AutosaveStore, IoError, LoadedDocument, SaveReport};
use om_layout::{Layout, LayoutConfig, LayoutKind};
use om_text::{NodeTextEditor, TextEngine, TextInput};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub mod icon;
pub mod outline;
pub mod shortcuts;
pub mod ui_theme;
pub mod window;

/// 把 `.omind` 关联到当前可执行文件（仅当前用户，M05-08/M12-05）。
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
        extension: ".omind",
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
    /// 尚未有过保存路径，需要先「另存为」
    NoSavePath,
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Core(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "{error}"),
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Key {
    Character(char),
    Tab,
    Enter,
    Backspace,
    Delete,
    ArrowLeft,
    ArrowRight,
    Escape,
    Undo,
    Redo,
    FocusParent,
    ToggleCollapse,
    /// Shift+Tab：把选中节点提升到父节点的同级
    Outdent,
    SelectAll,
    Copy,
    Paste,
}

/// 全文搜索命中的节点：标题与层级用于结果列表缩进展示。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchHit {
    pub id: TopicId,
    pub title: String,
    pub depth: usize,
}

/// 高级结构元素的引用（M11），菜单编辑/删除时定位。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ElementTarget {
    Relationship(ElementId),
    Boundary(ElementId),
    Summary(ElementId),
}

/// 元素列表项：菜单里展示的说明文字与可操作目标。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElementEntry {
    pub target: ElementTarget,
    pub label: String,
}

/// 节点元信息（M06）：备注、标记、标签、超链接，一次编辑合并成一次撤销。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodeMeta {
    pub notes: String,
    pub markers: Vec<String>,
    pub labels: Vec<String>,
    pub hyperlink: Option<String>,
}

/// 辅助视图筛选条件（M10-03）：按标记和/或标签只看命中节点及其上下文。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodeFilter {
    pub marker: Option<String>,
    pub label: Option<String>,
}

/// 统计信息（M10-05）：节点数、最大层级、标题与备注字数。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DocStats {
    pub nodes: usize,
    pub depth: usize,
    pub chars: usize,
}

/// 导出范围（M08-07）：整图 / 当前分支 / 仅选中节点。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ExportScope {
    #[default]
    Whole,
    Branch,
    Selection,
}

impl ExportScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Whole => "整图",
            Self::Branch => "当前分支",
            Self::Selection => "选中节点",
        }
    }
}

struct ActiveEdit {
    topic: TopicId,
    editor: NodeTextEditor,
}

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
    /// 主选中之外的附加选中（Ctrl 点选、框选）
    multi: Vec<TopicId>,
    /// 应用内剪贴板，存子树快照；跨进程粘贴需要平台层，暂不接入
    clipboard: Vec<om_core::TopicSnapshot>,
    /// 辅助视图筛选（M10-03）
    filter: Option<NodeFilter>,
    /// 聚焦分支（M10-04）：只显示该节点子树与它的祖先链
    focus: Option<TopicId>,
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
            multi: Vec::new(),
            clipboard: Vec::new(),
            filter: None,
            focus: None,
        }
    }

    /// 全文搜索：大小写不敏感匹配节点标题，按节点创建顺序返回。
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let document = self.documents.document();
        document
            .topics()
            .filter(|topic| topic.title.to_lowercase().contains(&needle))
            .map(|topic| SearchHit {
                id: topic.id,
                title: topic.title.clone(),
                depth: document.depth(topic.id).unwrap_or(1),
            })
            .collect()
    }

    /// 当前选中的全部节点，主选中排在最后。
    pub fn selection(&self) -> Vec<TopicId> {
        let mut ids = self.multi.clone();
        if !ids.contains(&self.selected) {
            ids.push(self.selected);
        }
        ids
    }

    /// Ctrl 点选：切换某个节点的选中状态，主选中保持不变。
    pub fn toggle_select(&mut self, id: TopicId) -> Result<(), CoreError> {
        if self.documents.document().topic(id).is_none() {
            return Err(CoreError::UnknownTopic(id));
        }
        self.commit_edit()?;
        if id == self.selected {
            self.multi.clear();
            return Ok(());
        }
        if let Some(position) = self.multi.iter().position(|other| *other == id) {
            self.multi.remove(position);
        } else {
            self.multi.push(id);
        }
        Ok(())
    }

    /// 框选：整体替换选中集合，第一个作为主选中。
    pub fn select_many(&mut self, ids: &[TopicId]) {
        self.multi.clear();
        if let Some((first, rest)) = ids.split_first() {
            self.selected = *first;
            self.multi = rest.to_vec();
        }
    }

    pub fn clear_multi_selection(&mut self) {
        self.multi.clear();
    }

    /// 新建自由主题并选中，`position` 是节点中心的世界坐标；不参与树布局（M02-07）。
    pub fn insert_floating(&mut self, position: [f32; 2]) -> Result<TopicId, CoreError> {
        self.commit_edit()?;
        let id = self.documents.insert_floating("自由主题", position)?;
        self.selected = id;
        self.multi.clear();
        self.dirty = true;
        Ok(id)
    }

    /// 拖动自由主题后更新位置；只对无父节点的节点生效。
    pub fn move_floating(&mut self, id: TopicId, position: [f32; 2]) -> Result<(), CoreError> {
        self.documents.set_position(id, position)?;
        self.dirty = true;
        Ok(())
    }

    pub fn is_floating(&self, id: TopicId) -> bool {
        self.documents.document().is_floating(id)
    }

    pub fn delete_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let fallback = self
            .document()
            .topic(self.selected)
            .and_then(|topic| topic.parent)
            .unwrap_or(self.document().root());
        let removed = self.documents.delete_topics(&ids)?;
        if removed > 0 {
            self.dirty = true;
            self.multi.clear();
            self.selected = if self.documents.document().topic(fallback).is_some() {
                fallback
            } else {
                self.documents.document().root()
            };
        }
        Ok(removed)
    }

    pub fn copy_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let mut snapshots = Vec::new();
        for id in self.selection() {
            if self.documents.document().topic(id).is_none() {
                continue;
            }
            let nested = snapshots.iter().any(|snapshot: &om_core::TopicSnapshot| {
                self.documents.is_ancestor(snapshot.id, id).unwrap_or(false)
            });
            if !nested {
                snapshots.push(self.documents.snapshot_of(id)?);
            }
        }
        self.clipboard = snapshots;
        Ok(self.clipboard.len())
    }

    /// 粘贴为当前选中节点的子节点，并选中新子树。
    pub fn paste_clipboard(&mut self) -> Result<usize, CoreError> {
        if self.clipboard.is_empty() {
            return Ok(0);
        }
        self.commit_edit()?;
        let target = self.selected;
        let snapshots = self.clipboard.clone();
        let mut created = Vec::with_capacity(snapshots.len());
        for snapshot in &snapshots {
            let index = self
                .documents
                .document()
                .topic(target)
                .ok_or(CoreError::UnknownTopic(target))?
                .children
                .len();
            created.push(self.documents.insert_copy(target, index, snapshot)?);
        }
        if let Some((first, rest)) = created.split_first() {
            self.selected = *first;
            self.multi = rest.to_vec();
        }
        self.dirty = true;
        Ok(created.len())
    }

    pub fn toggle_collapsed_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let mut changed = 0;
        for id in ids {
            let Some(topic) = self.documents.document().topic(id) else {
                continue;
            };
            if topic.children.is_empty() {
                continue;
            }
            let next = !topic.collapsed;
            self.documents.set_collapsed(id, next)?;
            changed += 1;
        }
        if changed > 0 {
            self.dirty = true;
        }
        Ok(changed)
    }

    /// 大纲视图的折叠箭头：只切换该节点的展开状态，不改变选中。
    pub fn toggle_collapsed(&mut self, id: TopicId) -> Result<bool, CoreError> {
        self.commit_edit()?;
        let Some(topic) = self.documents.document().topic(id) else {
            return Err(CoreError::UnknownTopic(id));
        };
        if topic.children.is_empty() {
            return Ok(false);
        }
        let next = !topic.collapsed;
        self.documents.set_collapsed(id, next)?;
        self.dirty = true;
        Ok(true)
    }

    /// Shift+Tab：把选中节点提升一级，插到原父节点后面（M05-01）。
    pub fn outdent_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let root = self.documents.document().root();
        let mut changed = 0;
        for id in self.selection() {
            let Some(parent) = self
                .documents
                .document()
                .topic(id)
                .and_then(|topic| topic.parent)
            else {
                continue;
            };
            if parent == root {
                continue;
            }
            let Some(grand) = self
                .documents
                .document()
                .topic(parent)
                .and_then(|topic| topic.parent)
            else {
                continue;
            };
            let index = self
                .documents
                .document()
                .topic(grand)
                .and_then(|topic| {
                    topic
                        .children
                        .iter()
                        .position(|child| *child == parent)
                        .map(|position| position + 1)
                })
                .unwrap_or(0);
            self.documents.move_topic(id, grand, index)?;
            changed += 1;
        }
        if changed > 0 {
            self.dirty = true;
        }
        Ok(changed)
    }

    /// 拖动落点提交：把当前选中节点移动到目标父节点/位置。
    pub fn move_selected_to(
        &mut self,
        to_parent: TopicId,
        to_index: usize,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in ids {
            if id == self.documents.document().root() || self.documents.document().is_floating(id) {
                continue;
            }
            self.documents.move_topic(id, to_parent, to_index)?;
        }
        self.dirty = true;
        Ok(())
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// 从自动保存恢复出来的文档没有保存路径，标记为脏以便继续受自动保存保护。
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// 首次保存时建议的文件名：根节点标题 + `.omind`。
    pub fn suggested_file_name(&self) -> String {
        self.suggested_file_name_with(om_io::EXTENSION)
    }

    /// 导出时建议的文件名：根节点标题 + 指定扩展名。
    pub fn suggested_file_name_with(&self, extension: &str) -> String {
        let title = self
            .document()
            .topic(self.document().root())
            .map(|topic| topic.title.as_str())
            .unwrap_or_default();
        format!("{}.{}", om_io::sanitize_file_stem(title), extension)
    }

    pub fn current_path(&self) -> Option<&Path> {
        self.current_path.as_deref()
    }

    pub fn enable_autosave(
        &mut self,
        directory: impl Into<PathBuf>,
        key: &str,
        interval: Duration,
    ) {
        self.autosave = Some(Autosave::new(AutosaveStore::new(directory, key), interval));
    }

    /// 由主循环按帧调用；没有未保存改动或未到间隔时不做任何 I/O。
    pub fn tick_autosave(&mut self, now: Instant) -> Result<Option<PathBuf>, AppError> {
        let Some(autosave) = self.autosave.as_mut() else {
            return Ok(None);
        };
        autosave
            .tick(self.documents.document(), self.dirty, now)
            .map_err(AppError::Io)
    }

    /// 启动时读取上一次自动保存，交给界面决定是否提示恢复。
    pub fn recover_autosave(&self) -> Result<Option<LoadedDocument>, AppError> {
        match self.autosave.as_ref() {
            Some(autosave) => autosave.recover().map_err(AppError::Io),
            None => Ok(None),
        }
    }

    pub fn clear_autosave(&self) -> Result<(), AppError> {
        match self.autosave.as_ref() {
            Some(autosave) => autosave.clear().map_err(AppError::Io),
            None => Ok(()),
        }
    }

    /// 保存到当前路径。
    pub fn save(&mut self) -> Result<SaveReport, AppError> {
        let path = self.current_path.clone().ok_or(AppError::NoSavePath)?;
        self.save_to(path)
    }

    /// 另存为；成功后当前路径随之更新。
    pub fn save_to(&mut self, path: impl AsRef<Path>) -> Result<SaveReport, AppError> {
        self.commit_edit()?;
        let path = path.as_ref();
        let report = om_io::save_document(path, self.document())?;
        self.current_path = Some(path.to_path_buf());
        self.dirty = false;
        if let Some(autosave) = self.autosave.as_mut() {
            autosave.note_manual_save(Instant::now());
        }
        self.autosave
            .as_ref()
            .map_or(Ok(()), |autosave| autosave.clear())?;
        Ok(report)
    }

    /// 打开文件并接管其文档；撤销栈清空，避免撤销到上一个文件。
    pub fn open(&mut self, path: impl AsRef<Path>) -> Result<LoadedDocument, AppError> {
        let path = path.as_ref();
        let loaded = om_io::load_document(path)?;
        self.documents = DocumentEditor::from_document(loaded.document.clone());
        self.selected = self.documents.document().root();
        self.active_edit = None;
        self.current_path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(loaded)
    }

    /// 导入外部格式（Markdown / OPML / XMind）并替换当前文档。
    ///
    /// 导入结果没有保存路径，转为脏文档并交由自动保存保护；用户需另存为 `.omind`。
    pub fn import(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        let document = om_io::interop::import_document(path)?;
        let count = document.topic_count();
        self.documents = DocumentEditor::from_document(document);
        self.selected = self.documents.document().root();
        self.active_edit = None;
        self.current_path = None;
        self.multi.clear();
        self.clipboard.clear();
        self.dirty = true;
        Ok(count)
    }

    /// 导出 Markdown；不改变当前保存路径与脏标记。
    pub fn export_markdown(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::interop::export_markdown_file(path, self.document())?;
        Ok(self.document().topic_count())
    }

    /// 导出 OPML；不改变当前保存路径与脏标记。
    pub fn export_opml(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::interop::export_opml_file(path, self.document())?;
        Ok(self.document().topic_count())
    }

    pub fn document(&self) -> &Document {
        self.documents.document()
    }

    /// 同时拿到文档与文本引擎，供渲染层在不克隆文档的前提下取字形。
    pub fn document_and_text(&mut self) -> (&Document, &mut TextEngine) {
        (self.documents.document(), &mut self.text)
    }

    /// 选中某个节点（点击命中）。会先提交正在进行的编辑。
    pub fn select(&mut self, id: TopicId) -> Result<(), CoreError> {
        if self.documents.document().topic(id).is_none() {
            return Err(CoreError::UnknownTopic(id));
        }
        self.commit_edit()?;
        self.selected = id;
        self.multi.clear();
        Ok(())
    }

    pub fn documents(&self) -> &DocumentEditor {
        &self.documents
    }

    pub fn text(&self) -> &TextEngine {
        &self.text
    }

    pub fn text_mut(&mut self) -> &mut TextEngine {
        &mut self.text
    }

    pub fn selected(&self) -> TopicId {
        self.selected
    }

    pub fn is_editing(&self) -> bool {
        self.active_edit.is_some()
    }

    pub fn begin_edit(&mut self) {
        self.begin_edit_with_current_title();
    }

    fn begin_edit_with_current_title(&mut self) {
        if self.active_edit.is_some() {
            return;
        }
        let original = self
            .document()
            .topic(self.selected)
            .expect("selected topic exists")
            .title
            .clone();
        let editor = self
            .text
            .create_editor(&original, self.layout_config.max_text_width);
        self.active_edit = Some(ActiveEdit {
            topic: self.selected,
            editor,
        });
    }

    fn begin_replacing_title(&mut self) {
        self.begin_edit_with_current_title();
        let active = self.active_edit.as_mut().expect("edit just started");
        active.editor = self
            .text
            .create_editor("", self.layout_config.max_text_width);
    }

    pub fn commit_edit(&mut self) -> Result<(), CoreError> {
        let Some(active) = self.active_edit.take() else {
            return Ok(());
        };
        let text = active.editor.text();
        let changed = self
            .documents
            .document()
            .topic(active.topic)
            .is_some_and(|topic| topic.title != text);
        self.documents.set_title(active.topic, text)?;
        if changed {
            self.dirty = true;
        }
        Ok(())
    }

    pub fn input_text(&mut self, value: &str) -> Result<(), CoreError> {
        for character in value.chars() {
            self.handle_key(Key::Character(character))?;
        }
        Ok(())
    }

    pub fn handle_key(&mut self, key: Key) -> Result<(), CoreError> {
        match key {
            Key::Character(character) => {
                if self.active_edit.is_none() {
                    self.begin_replacing_title();
                }
                let active = self.active_edit.as_mut().expect("edit just started");
                self.text
                    .edit(&mut active.editor, TextInput::Insert(character));
            }
            Key::Backspace | Key::ArrowLeft | Key::ArrowRight => {
                self.begin_edit_with_current_title();
                let input = match key {
                    Key::Backspace => TextInput::Backspace,
                    Key::ArrowLeft => TextInput::Left,
                    Key::ArrowRight => TextInput::Right,
                    _ => unreachable!(),
                };
                let active = self.active_edit.as_mut().expect("edit just started");
                self.text.edit(&mut active.editor, input);
            }
            Key::Tab => {
                self.commit_edit()?;
                let id = self.documents.insert_topic(self.selected, "")?;
                self.selected = id;
                self.dirty = true;
                self.begin_edit_with_current_title();
            }
            Key::Enter => {
                if self.active_edit.is_some() {
                    self.commit_edit()?;
                } else {
                    let selected = self
                        .document()
                        .topic(self.selected)
                        .expect("selected exists");
                    let parent = selected.parent.unwrap_or(self.selected);
                    let id = self.documents.insert_topic(parent, "")?;
                    self.selected = id;
                    self.dirty = true;
                    self.begin_edit_with_current_title();
                }
            }
            Key::Delete => {
                if let Some(active) = self.active_edit.as_mut() {
                    self.text.edit(&mut active.editor, TextInput::Delete);
                } else {
                    self.delete_selection()?;
                }
            }
            Key::Escape => {
                self.active_edit = None;
            }
            Key::Undo => {
                self.commit_edit()?;
                if self.documents.undo()? {
                    self.dirty = true;
                }
                self.ensure_selection_exists();
            }
            Key::Redo => {
                self.commit_edit()?;
                if self.documents.redo()? {
                    self.dirty = true;
                }
                self.ensure_selection_exists();
            }
            Key::FocusParent => {
                self.commit_edit()?;
                if let Some(parent) = self
                    .document()
                    .topic(self.selected)
                    .expect("selected exists")
                    .parent
                {
                    self.selected = parent;
                    self.multi.clear();
                }
            }
            Key::ToggleCollapse => {
                self.toggle_collapsed_selection()?;
            }
            Key::Outdent => {
                self.outdent_selection()?;
            }
            Key::SelectAll => {
                self.commit_edit()?;
                let ids = self
                    .document()
                    .topics()
                    .map(|topic| topic.id)
                    .collect::<Vec<_>>();
                self.select_many(&ids);
            }
            Key::Copy => {
                self.copy_selection()?;
            }
            Key::Paste => {
                self.paste_clipboard()?;
            }
        }
        Ok(())
    }

    fn ensure_selection_exists(&mut self) {
        if self.document().topic(self.selected).is_none() {
            self.selected = self.document().root();
        }
    }

    pub fn layout_kind(&self) -> LayoutKind {
        self.layout_kind
    }

    /// 切换布局骨架；只影响下一次排版，不改动文档内容。
    pub fn set_layout_kind(&mut self, kind: LayoutKind) {
        self.layout_kind = kind;
    }

    /// 给某个分支设置独立的布局骨架；`None` 表示重新继承父级（M03-16）。
    pub fn set_branch_layout(
        &mut self,
        id: TopicId,
        layout: Option<LayoutKind>,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        self.documents.set_layout(id, layout)?;
        self.dirty = true;
        Ok(())
    }

    /// 读取某个分支的布局覆盖，菜单勾选状态用。
    pub fn branch_layout(&self, id: TopicId) -> Option<LayoutKind> {
        self.document().topic(id).and_then(|topic| topic.layout)
    }

    /// 读取节点形状，菜单勾选状态用。
    pub fn shape(&self, id: TopicId) -> NodeShape {
        self.document()
            .topic(id)
            .map(|topic| topic.shape)
            .unwrap_or_default()
    }

    /// 把选中节点（含多选）改成同一种形状，多条修改合并成一次撤销。
    pub fn set_shape_of_selection(&mut self, shape: NodeShape) -> Result<(), CoreError> {
        self.commit_edit()?;
        let mut ops = Vec::new();
        for id in self.selection() {
            let old = self.shape(id);
            if old != shape {
                ops.push(EditOp::SetShape {
                    id,
                    old,
                    new: shape,
                });
            }
        }
        if ops.is_empty() {
            return Ok(());
        }
        self.documents.execute_batch(ops)?;
        self.dirty = true;
        Ok(())
    }

    /// 读取节点元信息（M06）；节点不存在时返回空值。
    pub fn node_meta(&self, id: TopicId) -> NodeMeta {
        self.document()
            .topic(id)
            .map(|topic| NodeMeta {
                notes: topic.notes.clone(),
                markers: topic.markers.clone(),
                labels: topic.labels.clone(),
                hyperlink: topic.hyperlink.clone(),
            })
            .unwrap_or_default()
    }

    /// 写入节点元信息；多项修改合并成一次撤销，脏标记只置一次（M06）。
    pub fn set_node_meta(&mut self, id: TopicId, meta: NodeMeta) -> Result<(), CoreError> {
        self.commit_edit()?;
        self.document()
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?;
        let old = self.node_meta(id);
        let hyperlink = meta
            .hyperlink
            .filter(|value| !value.trim().is_empty())
            .map(|value| value.trim().to_owned());
        let mut ops = Vec::new();
        if old.notes != meta.notes {
            ops.push(EditOp::SetNotes {
                id,
                old: old.notes,
                new: meta.notes,
            });
        }
        if old.markers != meta.markers {
            ops.push(EditOp::SetMarkers {
                id,
                old: old.markers,
                new: meta.markers,
            });
        }
        if old.labels != meta.labels {
            ops.push(EditOp::SetLabels {
                id,
                old: old.labels,
                new: meta.labels,
            });
        }
        if old.hyperlink != hyperlink {
            ops.push(EditOp::SetHyperlink {
                id,
                old: old.hyperlink,
                new: hyperlink,
            });
        }
        if ops.is_empty() {
            return Ok(());
        }
        self.documents.execute_batch(ops)?;
        self.dirty = true;
        Ok(())
    }

    /// 写入节点样式：多个选中节点合并成一次撤销（M04-01/03）。
    fn update_style_for_selection(
        &mut self,
        update: impl Fn(&mut om_core::TopicStyle),
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let mut ops = Vec::new();
        for id in ids {
            let old = self
                .document()
                .topic(id)
                .ok_or(CoreError::UnknownTopic(id))?
                .style
                .clone();
            let mut new = old.clone();
            update(&mut new);
            if new != old {
                ops.push(EditOp::SetStyle { id, old, new });
            }
        }
        if ops.is_empty() {
            return Ok(());
        }
        self.documents.execute_batch(ops)?;
        self.dirty = true;
        Ok(())
    }

    /// 设置选中节点填充色（M04-01）；None 恢复主题默认。
    pub fn set_fill_for_selection(&mut self, fill: Option<String>) -> Result<(), CoreError> {
        self.update_style_for_selection(move |style| style.fill = fill.clone())
    }

    /// 设置选中节点文字色（M04-03）。
    pub fn set_text_color_for_selection(&mut self, text: Option<String>) -> Result<(), CoreError> {
        self.update_style_for_selection(move |style| style.text = text.clone())
    }

    /// 设置选中节点字号倍率（M04-03）；None 恢复主题默认。
    pub fn set_font_scale_for_selection(&mut self, scale: Option<f32>) -> Result<(), CoreError> {
        self.update_style_for_selection(move |style| style.font_scale = scale)
    }

    /// 读取选中节点的样式（取第一个，多选时用于菜单勾选状态）。
    pub fn selected_style(&self) -> om_core::TopicStyle {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.style.clone())
            .unwrap_or_default()
    }

    /// 选中节点的标题（富文本/公式弹窗的初始文本）。
    pub fn selected_title(&self) -> String {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.title.clone())
            .unwrap_or_default()
    }

    /// 选中节点的富文本区间（M13-02）。
    pub fn selected_runs(&self) -> Vec<om_core::TextRun> {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.runs.clone())
            .unwrap_or_default()
    }

    /// 选中节点的图标键（M13-01）。
    pub fn selected_icons(&self) -> Vec<String> {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.icons.clone())
            .unwrap_or_default()
    }

    /// 选中节点的公式源码（M13-03）。
    pub fn selected_formula(&self) -> Option<String> {
        self.document()
            .topic(self.selected())
            .and_then(|topic| topic.formula.clone())
    }

    /// 选中节点的内嵌图片（M13-04）。
    pub fn selected_image(&self) -> Option<om_core::BinaryAsset> {
        self.document()
            .topic(self.selected())
            .and_then(|topic| topic.image.clone())
    }

    /// 选中节点的附件列表（M13-04）。
    pub fn selected_attachments(&self) -> Vec<om_core::BinaryAsset> {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.attachments.clone())
            .unwrap_or_default()
    }

    /// 写入富文本区间；多选时应用到全部选中节点，一次撤销。
    pub fn set_runs_for_selection(&mut self, runs: Vec<om_core::TextRun>) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_runs(*id, runs.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 写入图标键；未知键保留，渲染层兜底成圆点（M13-01）。
    pub fn set_icons_for_selection(&mut self, icons: Vec<String>) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_icons(*id, icons.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 写入公式源码；None 或空白表示移除（M13-03）。
    pub fn set_formula_for_selection(&mut self, formula: Option<String>) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_formula(*id, formula.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 写入/移除内嵌图片（M13-04）。
    pub fn set_image_for_selection(
        &mut self,
        image: Option<om_core::BinaryAsset>,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_image(*id, image.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 追加一个附件；只在主选中节点上追加，避免多选时重复塞同一份数据。
    pub fn add_attachment(&mut self, asset: om_core::BinaryAsset) -> Result<(), CoreError> {
        self.commit_edit()?;
        let id = self.selected();
        let mut attachments = self
            .document()
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .attachments
            .clone();
        attachments.push(asset);
        self.documents.set_attachments(id, attachments)?;
        self.dirty = true;
        Ok(())
    }

    /// 移除指定下标的附件。
    pub fn remove_attachment(&mut self, index: usize) -> Result<(), CoreError> {
        self.commit_edit()?;
        let id = self.selected();
        let mut attachments = self
            .document()
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .attachments
            .clone();
        if index >= attachments.len() {
            return Ok(());
        }
        attachments.remove(index);
        self.documents.set_attachments(id, attachments)?;
        self.dirty = true;
        Ok(())
    }

    /// 清空主选中节点的附件。
    pub fn clear_attachments(&mut self) -> Result<(), CoreError> {
        self.commit_edit()?;
        let id = self.selected();
        self.documents.set_attachments(id, Vec::new())?;
        self.dirty = true;
        Ok(())
    }

    /// 改写标题并写入富文本区间（局部样式弹窗一次应用）。
    pub fn set_title_with_runs(
        &mut self,
        id: TopicId,
        title: String,
        runs: Vec<om_core::TextRun>,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        let changed = self
            .document()
            .topic(id)
            .is_some_and(|topic| topic.title != title);
        self.documents.set_title(id, title)?;
        self.documents.set_runs(id, runs)?;
        if changed {
            self.dirty = true;
        }
        Ok(())
    }

    /// 当前筛选条件；None 表示不筛选（M10-03）。
    pub fn filter(&self) -> Option<&NodeFilter> {
        self.filter.as_ref()
    }

    /// 设置筛选条件；标记与标签都为空即取消筛选。
    pub fn set_filter(&mut self, marker: Option<String>, label: Option<String>) {
        let marker = marker.filter(|value| !value.trim().is_empty());
        let label = label.filter(|value| !value.trim().is_empty());
        self.filter = if marker.is_none() && label.is_none() {
            None
        } else {
            Some(NodeFilter { marker, label })
        };
    }

    /// 当前聚焦的节点（M10-04）。
    pub fn focus(&self) -> Option<TopicId> {
        self.focus
    }

    /// 聚焦某个分支；`None` 退出聚焦模式。
    pub fn set_focus(&mut self, id: Option<TopicId>) -> Result<(), CoreError> {
        if let Some(id) = id {
            self.document()
                .topic(id)
                .ok_or(CoreError::UnknownTopic(id))?;
        }
        self.focus = id;
        Ok(())
    }

    /// 文档里出现过的标记键，供筛选面板列出。
    pub fn available_markers(&self) -> Vec<String> {
        let mut out = Vec::new();
        for topic in self.document().topics() {
            for marker in &topic.markers {
                if !out.contains(marker) {
                    out.push(marker.clone());
                }
            }
        }
        out.sort();
        out
    }

    /// 文档里出现过的标签。
    pub fn available_labels(&self) -> Vec<String> {
        let mut out = Vec::new();
        for topic in self.document().topics() {
            for label in &topic.labels {
                if !out.contains(label) {
                    out.push(label.clone());
                }
            }
        }
        out.sort();
        out
    }

    /// 节点是否命中筛选；标记与标签同时设置时需要都满足。
    fn matches_filter(&self, topic: &om_core::Topic, filter: &NodeFilter) -> bool {
        let marker_hit = match &filter.marker {
            Some(marker) => topic.markers.iter().any(|item| item == marker),
            None => true,
        };
        let label_hit = match &filter.label {
            Some(label) => topic.labels.iter().any(|item| item == label),
            None => true,
        };
        marker_hit && label_hit
    }

    fn collect_subtree(&self, id: TopicId, out: &mut BTreeSet<TopicId>) {
        let Some(topic) = self.document().topic(id) else {
            return;
        };
        out.insert(id);
        for child in &topic.children {
            self.collect_subtree(*child, out);
        }
    }

    /// 当前可见节点集合；None 表示整图都显示。
    pub fn visible_topics(&self) -> Option<BTreeSet<TopicId>> {
        if self.filter.is_none() && self.focus.is_none() {
            return None;
        }
        let document = self.document();
        let mut keep = BTreeSet::new();
        if let Some(focus) = self.focus {
            self.collect_subtree(focus, &mut keep);
            // 祖先链一起保留，聚焦分支仍挂在树上
            let mut current = document.topic(focus).and_then(|topic| topic.parent);
            while let Some(id) = current {
                keep.insert(id);
                current = document.topic(id).and_then(|topic| topic.parent);
            }
        }
        if let Some(filter) = &self.filter {
            let mut filtered = BTreeSet::new();
            for topic in document.topics() {
                if !self.matches_filter(topic, filter) {
                    continue;
                }
                let mut current = Some(topic.id);
                while let Some(id) = current {
                    filtered.insert(id);
                    current = document.topic(id).and_then(|node| node.parent);
                }
            }
            keep = if self.focus.is_some() {
                keep.intersection(&filtered).copied().collect()
            } else {
                filtered
            };
        }
        Some(keep)
    }

    /// 演示顺序（M09-01）：广度优先展开，折叠节点的子节点不参与；
    /// 自由主题排在最后。
    pub fn presentation_order(&self) -> Vec<TopicId> {
        let document = self.document();
        let mut order = Vec::new();
        let mut queue = std::collections::VecDeque::from([document.root()]);
        while let Some(id) = queue.pop_front() {
            let Some(topic) = document.topic(id) else {
                continue;
            };
            order.push(id);
            if topic.collapsed {
                continue;
            }
            for child in &topic.children {
                queue.push_back(*child);
            }
        }
        for topic in document.floating_roots() {
            order.push(topic.id);
        }
        order
    }

    /// 导出范围对应的节点集合；None 表示整图（M08-07）。
    pub fn export_topics(&self, scope: ExportScope) -> Option<BTreeSet<TopicId>> {
        match scope {
            ExportScope::Whole => None,
            ExportScope::Branch => {
                let mut keep = BTreeSet::new();
                self.collect_subtree(self.selected(), &mut keep);
                Some(keep)
            }
            ExportScope::Selection => Some(self.selection().into_iter().collect()),
        }
    }

    /// 统计信息（M10-05）：节点数、最大层级、标题与备注字数。
    pub fn stats(&self) -> DocStats {
        let document = self.document();
        let mut stats = DocStats {
            nodes: document.topic_count(),
            ..DocStats::default()
        };
        for topic in document.topics() {
            stats.chars += topic.title.chars().count() + topic.notes.chars().count();
            stats.depth = stats.depth.max(document.depth(topic.id).unwrap_or(1));
        }
        stats
    }

    pub fn layout(&mut self) -> Result<Layout, CoreError> {
        self.commit_edit()?;
        let document = self.documents.document();
        let text = &mut self.text;
        Ok(om_layout::layout(
            document,
            text,
            self.layout_config,
            self.layout_kind,
        ))
    }

    /// 把选中节点串联成联系线（M11-01），返回最后一条线的 ID。
    pub fn add_relationship_for_selection(&mut self) -> Result<Option<ElementId>, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        if ids.len() < 2 {
            return Ok(None);
        }
        let pairs = ids
            .windows(2)
            .map(|pair| (pair[0], pair[1]))
            .collect::<Vec<_>>();
        let created = self.documents.add_relationships(&pairs, "关联")?;
        if created.is_empty() {
            return Ok(None);
        }
        self.dirty = true;
        Ok(created.last().copied())
    }

    /// 给选中节点逐个加外框（M11-02），返回最后一个外框的 ID。
    pub fn add_boundary_for_selection(&mut self) -> Result<Option<ElementId>, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let created = self.documents.add_boundaries(&ids, "分组")?;
        if created.is_empty() {
            return Ok(None);
        }
        self.dirty = true;
        Ok(created.last().copied())
    }

    /// 选中多个兄弟节点时按父节点分组生成概要（M11-03）。
    pub fn add_summary_for_selection(&mut self) -> Result<Option<ElementId>, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let mut groups: std::collections::BTreeMap<TopicId, Vec<TopicId>> =
            std::collections::BTreeMap::new();
        for id in &ids {
            if let Some(parent) = self.document().topic(*id).and_then(|topic| topic.parent) {
                groups.entry(parent).or_default().push(*id);
            }
        }
        let groups = groups.into_iter().collect::<Vec<_>>();
        let created = self.documents.add_summaries(&groups, "概要")?;
        if created.is_empty() {
            return Ok(None);
        }
        self.dirty = true;
        Ok(created.last().copied())
    }

    pub fn elements(&self) -> Vec<ElementEntry> {
        let document = self.document();
        let title_of = |id: TopicId| {
            document
                .topic(id)
                .map(|topic| topic.title.clone())
                .unwrap_or_default()
        };
        let mut entries = Vec::new();
        for relationship in document.relationships() {
            let mut label = format!(
                "联系线：{} → {}",
                title_of(relationship.from),
                title_of(relationship.to)
            );
            if !relationship.label.trim().is_empty() {
                label.push_str(&format!("（{}）", relationship.label));
            }
            entries.push(ElementEntry {
                target: ElementTarget::Relationship(relationship.id),
                label,
            });
        }
        for boundary in document.boundaries() {
            entries.push(ElementEntry {
                target: ElementTarget::Boundary(boundary.id),
                label: format!("外框：{}", title_of(boundary.topic)),
            });
        }
        for summary in document.summaries() {
            entries.push(ElementEntry {
                target: ElementTarget::Summary(summary.id),
                label: format!(
                    "概要：{}（{} 项）",
                    title_of(summary.parent),
                    summary.children.len()
                ),
            });
        }
        entries
    }

    pub fn element_label(&self, target: ElementTarget) -> Option<String> {
        match target {
            ElementTarget::Relationship(id) => self
                .document()
                .relationship(id)
                .map(|element| element.label.clone()),
            ElementTarget::Boundary(id) => self
                .document()
                .boundary(id)
                .map(|element| element.title.clone()),
            ElementTarget::Summary(id) => self
                .document()
                .summary(id)
                .map(|element| element.title.clone()),
        }
    }

    pub fn set_element_label(
        &mut self,
        target: ElementTarget,
        label: String,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        match target {
            ElementTarget::Relationship(id) => self.documents.set_relationship_label(id, label)?,
            ElementTarget::Boundary(id) => self.documents.set_boundary_title(id, label)?,
            ElementTarget::Summary(id) => self.documents.set_summary_title(id, label)?,
        }
        self.dirty = true;
        Ok(())
    }

    pub fn delete_element(&mut self, target: ElementTarget) -> Result<(), CoreError> {
        self.commit_edit()?;
        let id = match target {
            ElementTarget::Relationship(id)
            | ElementTarget::Boundary(id)
            | ElementTarget::Summary(id) => id,
        };
        self.documents.remove_element(id)?;
        self.dirty = true;
        Ok(())
    }

    /// 删除选中节点上/之间的所有元素（M11-05 手动清理入口）。
    pub fn remove_elements_for_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let document = self.document();
        let touches = |topic: TopicId| ids.contains(&topic);
        let mut elements = Vec::new();
        for relationship in document.relationships() {
            if touches(relationship.from) || touches(relationship.to) {
                elements.push(relationship.id);
            }
        }
        for boundary in document.boundaries() {
            if touches(boundary.topic) {
                elements.push(boundary.id);
            }
        }
        for summary in document.summaries() {
            if touches(summary.parent) || summary.children.iter().any(|child| touches(*child)) {
                elements.push(summary.id);
            }
        }
        let removed = self.documents.remove_elements(&elements)?;
        if removed > 0 {
            self.dirty = true;
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboard_only_input_builds_three_levels() {
        let mut app = MindMapApp::new("中心主题");
        app.input_text("产品规划").unwrap();
        app.handle_key(Key::Enter).unwrap();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("一级分支").unwrap();
        app.handle_key(Key::Enter).unwrap();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("二级分支").unwrap();
        app.handle_key(Key::Enter).unwrap();

        assert_eq!(app.document().topic_count(), 3);
        assert_eq!(app.document().depth(app.selected()), Some(3));
        assert_eq!(
            app.document().topic(app.selected()).unwrap().title,
            "二级分支"
        );
        let layout = app.layout().unwrap();
        assert_eq!(layout.nodes.len(), 3);
        assert_eq!(layout.edges.len(), 2);
        assert_eq!(layout.kind, LayoutKind::Right);
    }

    #[test]
    fn switching_layout_kind_recomputes_geometry() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("分支").unwrap();
        app.handle_key(Key::Enter).unwrap();

        app.set_layout_kind(LayoutKind::Down);
        let down = app.layout().unwrap();
        assert_eq!(down.kind, LayoutKind::Down);
        let root_id = app.document().root();
        let child_id = app.document().topic(root_id).unwrap().children[0];
        let root = down.node(root_id).unwrap().rect;
        let child = down.node(child_id).unwrap().rect;
        assert!(child.y > root.bottom());

        app.set_layout_kind(LayoutKind::Left);
        let left = app.layout().unwrap();
        assert_eq!(left.kind, LayoutKind::Left);
        let root = left.node(root_id).unwrap().rect;
        let child = left.node(child_id).unwrap().rect;
        assert!(child.right() < root.x);
    }

    #[test]
    fn branch_layout_override_is_undoable_and_changes_geometry() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("分支").unwrap();
        app.handle_key(Key::Enter).unwrap();
        let branch = app.selected();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("叶子").unwrap();
        app.commit_edit().unwrap();
        let leaf = app.selected();

        app.set_branch_layout(branch, Some(LayoutKind::Down))
            .unwrap();
        assert_eq!(app.branch_layout(branch), Some(LayoutKind::Down));
        assert!(app.is_dirty());
        let layout = app.layout().unwrap();
        let branch_rect = layout.node(branch).unwrap().rect;
        let leaf_rect = layout.node(leaf).unwrap().rect;
        assert!(
            leaf_rect.y > branch_rect.bottom(),
            "分支改向下后子节点在下方"
        );
        assert_eq!(layout.kind, LayoutKind::Right, "整图布局不受影响");

        app.handle_key(Key::Undo).unwrap();
        assert_eq!(app.branch_layout(branch), None);
        let layout = app.layout().unwrap();
        let branch_rect = layout.node(branch).unwrap().rect;
        let leaf_rect = layout.node(leaf).unwrap().rect;
        assert!(leaf_rect.x > branch_rect.right(), "撤销后恢复继承向右树");
    }

    #[test]
    fn shape_change_resizes_node_and_is_undoable() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("分支").unwrap();
        app.commit_edit().unwrap();
        let branch = app.selected();
        let before = app.layout().unwrap().node(branch).unwrap().rect;

        app.set_shape_of_selection(NodeShape::Diamond).unwrap();
        assert_eq!(app.shape(branch), NodeShape::Diamond);
        assert!(app.is_dirty());
        let layout = app.layout().unwrap();
        let node = layout.node(branch).unwrap();
        assert_eq!(node.shape, NodeShape::Diamond);
        assert!(node.rect.height > before.height, "菱形外接框要变大");

        app.handle_key(Key::Undo).unwrap();
        assert_eq!(app.shape(branch), NodeShape::Rect);
        assert_eq!(app.layout().unwrap().node(branch).unwrap().rect, before);
    }

    #[test]
    fn search_matches_titles_case_insensitively() {
        let mut app = MindMapApp::new("项目计划");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("Roadmap").unwrap();
        app.handle_key(Key::Enter).unwrap();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("里程碑 M1").unwrap();
        app.commit_edit().unwrap();

        let all = app.search("  ");
        assert!(all.is_empty());
        let lower = app.search("road");
        assert_eq!(lower.len(), 1);
        assert_eq!(lower[0].title, "Roadmap");
        assert_eq!(lower[0].depth, 2);

        let milestone = app.search("里程碑");
        assert_eq!(milestone.len(), 1);
        assert_eq!(milestone[0].depth, 3);
        assert!(app.search("不存在的关键字").is_empty());

        // 命中根节点时层级为 1
        let root = app.search("项目");
        assert_eq!(root.len(), 1);
        assert_eq!(root[0].id, app.document().root());
        assert_eq!(root[0].depth, 1);
    }

    #[test]
    fn continuous_typing_is_one_undoable_title_edit() {
        let mut app = MindMapApp::new("原标题");
        app.input_text("完整的一次中文输入").unwrap();
        app.commit_edit().unwrap();
        assert_eq!(
            app.document().topic(app.selected()).unwrap().title,
            "完整的一次中文输入"
        );
        app.handle_key(Key::Undo).unwrap();
        assert_eq!(
            app.document().topic(app.selected()).unwrap().title,
            "原标题"
        );
        app.handle_key(Key::Redo).unwrap();
        assert_eq!(
            app.document().topic(app.selected()).unwrap().title,
            "完整的一次中文输入"
        );
    }

    #[test]
    fn delete_then_undo_restores_edited_node() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("待恢复分支").unwrap();
        app.handle_key(Key::Enter).unwrap();
        let child = app.selected();
        app.handle_key(Key::Delete).unwrap();
        assert_eq!(app.document().topic_count(), 1);
        app.handle_key(Key::Undo).unwrap();
        assert_eq!(app.document().topic(child).unwrap().title, "待恢复分支");
        assert_eq!(app.document().topic_count(), 2);
    }

    #[test]
    fn floating_topic_can_be_inserted_moved_and_removed() {
        let mut app = MindMapApp::new("根");
        let id = app.insert_floating([240.0, -80.0]).unwrap();
        assert_eq!(app.selected(), id);
        assert!(app.is_floating(id));
        assert!(app.is_dirty());
        assert_eq!(
            app.document().topic(id).unwrap().position,
            Some([240.0, -80.0])
        );

        app.move_floating(id, [400.0, 120.0]).unwrap();
        assert_eq!(
            app.document().topic(id).unwrap().position,
            Some([400.0, 120.0])
        );
        assert!(
            app.layout().unwrap().node(id).is_some(),
            "自由主题也要进布局"
        );

        app.handle_key(Key::Delete).unwrap();
        assert!(app.document().topic(id).is_none());
        app.handle_key(Key::Undo).unwrap();
        assert_eq!(
            app.document().topic(id).unwrap().position,
            Some([400.0, 120.0])
        );
    }

    #[test]
    fn escape_cancels_uncommitted_edit() {
        let mut app = MindMapApp::new("原标题");
        app.input_text("不应提交").unwrap();
        app.handle_key(Key::Escape).unwrap();
        assert!(!app.is_editing());
        assert_eq!(
            app.document().topic(app.selected()).unwrap().title,
            "原标题"
        );
    }

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!("om-app-{label}-{stamp}"));
            std::fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn join(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn edits_mark_dirty_and_save_clears_it() {
        let dir = TempDir::new("dirty");
        let mut app = MindMapApp::new("草稿");
        assert!(!app.is_dirty());
        assert!(matches!(app.save(), Err(AppError::NoSavePath)));

        app.input_text("改了标题").unwrap();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("新分支").unwrap();
        assert!(app.is_dirty());

        let path = dir.join("draft.omind");
        let report = app.save_to(&path).unwrap();
        assert_eq!(report.topic_count, 2);
        assert!(!app.is_dirty());
        assert_eq!(app.current_path(), Some(path.as_path()));

        // 保存后再无改动，重复 tick 不应产生自动保存
        app.enable_autosave(&dir.path, "draft", Duration::from_secs(1));
        assert_eq!(app.tick_autosave(Instant::now()).unwrap(), None);

        let reopened = MindMapApp::from_document(om_io::load_document(&path).unwrap().document);
        assert_eq!(reopened.document(), app.document());
    }

    #[test]
    fn autosave_writes_after_interval_and_recovers_after_crash() {
        let dir = TempDir::new("autosave");
        let mut app = MindMapApp::new("未保存的文档");
        app.enable_autosave(&dir.path, "crash-test", Duration::from_secs(30));
        app.handle_key(Key::Tab).unwrap();
        app.input_text("崩溃前输入").unwrap();
        app.commit_edit().unwrap();

        let start = Instant::now();
        let written = app
            .tick_autosave(start)
            .unwrap()
            .expect("首次脏 tick 立即写盘，尽早保护未保存内容");
        assert!(written.exists());
        assert_eq!(
            app.tick_autosave(start + Duration::from_secs(1)).unwrap(),
            None,
            "未到间隔不重复写"
        );
        assert!(app
            .tick_autosave(start + Duration::from_secs(31))
            .unwrap()
            .is_some());

        // 模拟崩溃：丢掉当前 app，用新实例恢复
        let mut restarted = MindMapApp::new("空");
        restarted.enable_autosave(&dir.path, "crash-test", Duration::from_secs(30));
        let recovered = restarted
            .recover_autosave()
            .unwrap()
            .expect("应能读到自动保存文件");
        assert_eq!(&recovered.document, app.document());
        assert!(recovered.document.topic_count() == 2);

        restarted.clear_autosave().unwrap();
        assert!(restarted.recover_autosave().unwrap().is_none());
    }

    #[test]
    fn open_replaces_document_and_resets_undo_history() {
        let dir = TempDir::new("open");
        let path = dir.join("source.omind");

        let mut source = MindMapApp::new("外部文档");
        source.handle_key(Key::Tab).unwrap();
        source.input_text("已有内容").unwrap();
        source.save_to(&path).unwrap();
        let expected = source.document().clone();

        let mut target = MindMapApp::new("别的文档");
        target.handle_key(Key::Tab).unwrap();
        assert_eq!(target.documents().undo_len(), 1);

        let loaded = target.open(&path).unwrap();
        assert_eq!(loaded.container, om_io::Container::Omind);
        assert_eq!(target.document(), &expected);
        assert_eq!(target.selected(), expected.root());
        assert_eq!(target.documents().undo_len(), 0);
        assert!(!target.is_dirty());
        assert_eq!(target.current_path(), Some(path.as_path()));
        assert!(!target.handle_key(Key::Undo).is_err());
        assert_eq!(target.document(), &expected, "打开后不应撤销到上一个文件");
    }

    #[test]
    fn import_replaces_document_and_leaves_no_save_path() {
        let dir = TempDir::new("import");
        let path = dir.join("outline.md");
        std::fs::write(&path, "# 导入根\n## 分支\n").unwrap();

        let mut app = MindMapApp::new("原标题");
        app.handle_key(Key::Tab).unwrap();
        assert_eq!(app.import(&path).unwrap(), 2);

        let root = app.document().root();
        assert_eq!(app.document().topic(root).unwrap().title, "导入根");
        assert_eq!(app.selected(), root);
        assert!(app.current_path().is_none());
        assert!(app.is_dirty());
        assert_eq!(app.documents().undo_len(), 0);
        assert_eq!(app.selection().len(), 1);
    }

    #[test]
    fn export_markdown_and_opml_write_current_document() {
        let dir = TempDir::new("export");
        let mut app = MindMapApp::new("规划");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("阶段一").unwrap();
        app.commit_edit().unwrap();

        let markdown = dir.join("plan.md");
        let opml = dir.join("plan.opml");
        assert_eq!(app.export_markdown(&markdown).unwrap(), 2);
        assert_eq!(app.export_opml(&opml).unwrap(), 2);

        let markdown_text = std::fs::read_to_string(&markdown).unwrap();
        assert!(markdown_text.starts_with("# 规划\n"));
        assert!(markdown_text.contains("## 阶段一"));
        let opml_text = std::fs::read_to_string(&opml).unwrap();
        assert!(opml_text.contains("<outline text=\"规划\">"));
        assert!(opml_text.contains("<outline text=\"阶段一\"/>"));

        // 导出不应把文档标记成已保存，也不应改变保存路径
        assert!(app.is_dirty());
        assert!(app.current_path().is_none());
        assert_eq!(app.suggested_file_name_with("md"), "规划.md");
    }

    #[test]
    fn node_meta_edit_is_single_undo_and_exported() {
        let dir = TempDir::new("meta");
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("分支").unwrap();
        app.commit_edit().unwrap();
        let child = app.selected();
        let undo_before = app.documents().undo_len();

        let meta = NodeMeta {
            notes: "第一行\n第二行".to_owned(),
            markers: vec!["star".to_owned()],
            labels: vec!["重要".to_owned(), "待办".to_owned()],
            hyperlink: Some("https://example.com".to_owned()),
        };
        app.set_node_meta(child, meta.clone()).unwrap();
        assert_eq!(app.node_meta(child), meta);
        // 四项修改合并成一次撤销
        assert_eq!(app.documents().undo_len(), undo_before + 1);
        assert!(app.is_dirty());

        let path = dir.join("meta.md");
        app.export_markdown(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("`重要` `待办`"));
        assert!(text.contains("> 第一行"));
        assert!(text.contains("> 第二行"));
        assert!(text.contains("[链接](https://example.com)"));

        app.handle_key(Key::Undo).unwrap();
        assert_eq!(app.node_meta(child), NodeMeta::default());
        app.handle_key(Key::Redo).unwrap();
        assert_eq!(
            app.node_meta(child).labels,
            vec!["重要".to_owned(), "待办".to_owned()]
        );

        // 带标记/标签的节点在布局里比普通节点更宽更高
        let decorated = app.layout().unwrap().node(child).unwrap().rect;
        let mut plain = MindMapApp::new("根");
        plain.handle_key(Key::Tab).unwrap();
        plain.input_text("分支").unwrap();
        plain.commit_edit().unwrap();
        let plain_child = plain.selected();
        let plain_rect = plain.layout().unwrap().node(plain_child).unwrap().rect;
        assert!(decorated.width > plain_rect.width);
    }

    #[test]
    fn filter_focus_and_stats_limit_visible_nodes() {
        let mut app = MindMapApp::new("根");
        let root = app.document().root();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("分支A").unwrap();
        app.commit_edit().unwrap();
        let a = app.selected();
        app.handle_key(Key::Enter).unwrap();
        app.input_text("分支B").unwrap();
        app.commit_edit().unwrap();
        let b = app.selected();
        app.set_node_meta(
            a,
            NodeMeta {
                markers: vec!["priority-1".to_owned()],
                labels: vec!["重要".to_owned()],
                ..NodeMeta::default()
            },
        )
        .unwrap();

        assert!(app.visible_topics().is_none());
        assert_eq!(app.available_markers(), vec!["priority-1".to_owned()]);
        assert_eq!(app.available_labels(), vec!["重要".to_owned()]);

        app.set_filter(Some("priority-1".to_owned()), None);
        let visible = app.visible_topics().unwrap();
        assert!(visible.contains(&root));
        assert!(visible.contains(&a));
        assert!(!visible.contains(&b));

        // 同时设置标记与标签时要都满足
        app.set_filter(Some("priority-1".to_owned()), Some("重要".to_owned()));
        assert!(app.visible_topics().unwrap().contains(&a));
        app.set_filter(None, Some("重要".to_owned()));
        assert!(app.visible_topics().unwrap().contains(&a));

        // 聚焦分支 B：只剩 B 与它的祖先链
        app.set_filter(None, None);
        app.set_focus(Some(b)).unwrap();
        let focused = app.visible_topics().unwrap();
        assert!(focused.contains(&b));
        assert!(focused.contains(&root));
        assert!(!focused.contains(&a));

        let stats = app.stats();
        assert_eq!(stats.nodes, 3);
        assert_eq!(stats.depth, 2);
        assert_eq!(stats.chars, 7);

        app.set_focus(None).unwrap();
        assert!(app.visible_topics().is_none());
    }

    #[test]
    fn presentation_order_is_breadth_first_and_skips_collapsed() {
        let mut app = MindMapApp::new("根");
        let root = app.document().root();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("A").unwrap();
        app.commit_edit().unwrap();
        let a = app.selected();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("A1").unwrap();
        app.commit_edit().unwrap();
        let a1 = app.selected();
        app.select(root).unwrap();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("B").unwrap();
        app.commit_edit().unwrap();
        let b = app.selected();

        let order = app.presentation_order();
        assert_eq!(order, vec![root, a, b, a1]);

        app.toggle_collapsed(a).unwrap();
        assert_eq!(app.presentation_order(), vec![root, a, b]);
    }

    #[test]
    fn export_scope_limits_topics() {
        let mut app = MindMapApp::new("根");
        let root = app.document().root();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("分支").unwrap();
        app.commit_edit().unwrap();
        let branch = app.selected();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("叶子").unwrap();
        app.commit_edit().unwrap();
        let leaf = app.selected();
        app.select(root).unwrap();

        assert!(app.export_topics(ExportScope::Whole).is_none());

        app.select(branch).unwrap();
        let scoped = app.export_topics(ExportScope::Branch).unwrap();
        assert!(scoped.contains(&branch));
        assert!(scoped.contains(&leaf));
        assert!(!scoped.contains(&root));

        let only = app.export_topics(ExportScope::Selection).unwrap();
        assert_eq!(only.len(), 1);
        assert!(only.contains(&branch));
    }

    #[test]
    fn node_style_edit_is_undoable_and_affects_layout() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("分支").unwrap();
        app.commit_edit().unwrap();
        let child = app.selected();
        let base = app.layout().unwrap().node(child).unwrap().rect;

        app.set_fill_for_selection(Some("#fff3bf".to_owned()))
            .unwrap();
        assert_eq!(app.selected_style().fill.as_deref(), Some("#fff3bf"));
        app.set_text_color_for_selection(Some("#c0392b".to_owned()))
            .unwrap();
        app.set_font_scale_for_selection(Some(1.5)).unwrap();
        assert_eq!(app.selected_style().font_scale, Some(1.5));
        let scaled = app.layout().unwrap().node(child).unwrap().rect;
        assert!(scaled.height > base.height);

        app.handle_key(Key::Undo).unwrap();
        assert_eq!(app.selected_style().font_scale, None);
        app.handle_key(Key::Undo).unwrap();
        assert_eq!(app.selected_style().text, None);
        app.handle_key(Key::Undo).unwrap();
        assert_eq!(app.selected_style(), om_core::TopicStyle::default());
    }

    #[test]
    fn multi_selection_delete_is_a_single_undo_step() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("A").unwrap();
        app.commit_edit().unwrap();
        let a = app.selected();
        app.handle_key(Key::Enter).unwrap();
        app.input_text("B").unwrap();
        app.commit_edit().unwrap();
        let b = app.selected();

        app.toggle_select(a).unwrap();
        assert_eq!(app.selection().len(), 2);
        assert_eq!(app.delete_selection().unwrap(), 2);
        assert_eq!(app.document().topic_count(), 1);
        assert_eq!(app.selected(), app.document().root());

        app.handle_key(Key::Undo).unwrap();
        assert_eq!(app.document().topic_count(), 3);
        assert_eq!(app.document().topic(a).unwrap().title, "A");
        assert_eq!(app.document().topic(b).unwrap().title, "B");
    }

    #[test]
    fn copy_and_paste_subtree_creates_independent_nodes() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("分支").unwrap();
        app.commit_edit().unwrap();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("叶子").unwrap();
        app.commit_edit().unwrap();
        let leaf = app.selected();
        let branch = app.document().topic(leaf).unwrap().parent.unwrap();

        app.select(branch).unwrap();
        assert_eq!(app.copy_selection().unwrap(), 1);
        app.select(app.document().root()).unwrap();
        assert_eq!(app.paste_clipboard().unwrap(), 1);

        let pasted = app.selected();
        assert_ne!(pasted, branch);
        assert_eq!(app.document().topic(pasted).unwrap().title, "分支");
        assert_eq!(app.document().topic(pasted).unwrap().children.len(), 1);
        let pasted_leaf = app.document().topic(pasted).unwrap().children[0];
        assert_ne!(pasted_leaf, leaf);
        assert_eq!(app.document().topic(pasted_leaf).unwrap().title, "叶子");
    }

    #[test]
    fn move_reparents_selected_node() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("A").unwrap();
        app.commit_edit().unwrap();
        let a = app.selected();
        app.handle_key(Key::Enter).unwrap();
        app.input_text("B").unwrap();
        app.commit_edit().unwrap();
        let b = app.selected();

        app.move_selected_to(a, 0).unwrap();
        assert_eq!(app.document().topic(a).unwrap().children, vec![b]);
        assert_eq!(app.document().topic(b).unwrap().parent, Some(a));
        assert!(app.is_dirty());

        app.handle_key(Key::Undo).unwrap();
        assert_eq!(
            app.document()
                .topic(app.document().root())
                .unwrap()
                .children,
            vec![a, b]
        );
    }

    #[test]
    fn outdent_moves_node_to_grandparent_level() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("A").unwrap();
        app.commit_edit().unwrap();
        let a = app.selected();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("叶子").unwrap();
        app.commit_edit().unwrap();
        let leaf = app.selected();

        assert_eq!(app.outdent_selection().unwrap(), 1);
        assert_eq!(
            app.document().topic(leaf).unwrap().parent,
            Some(app.document().root())
        );
        assert_eq!(
            app.document()
                .topic(app.document().root())
                .unwrap()
                .children,
            vec![a, leaf]
        );

        // 根节点的子节点已经在最高层，Shift+Tab 不再变化
        assert_eq!(app.outdent_selection().unwrap(), 0);
    }

    #[test]
    fn collapse_toggle_applies_to_selection() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("A").unwrap();
        app.commit_edit().unwrap();
        app.handle_key(Key::Tab).unwrap();
        app.input_text("叶子").unwrap();
        app.commit_edit().unwrap();
        let leaf = app.selected();
        let branch = app.document().topic(leaf).unwrap().parent.unwrap();

        app.select(branch).unwrap();
        assert_eq!(app.toggle_collapsed_selection().unwrap(), 1);
        assert!(app.document().topic(branch).unwrap().collapsed);
        assert_eq!(app.toggle_collapsed_selection().unwrap(), 1);
        assert!(!app.document().topic(branch).unwrap().collapsed);
    }

    #[test]
    fn advanced_elements_are_created_labeled_and_removed() {
        let mut app = MindMapApp::new("根");
        app.handle_key(Key::Tab).unwrap();
        app.input_text("甲").unwrap();
        app.commit_edit().unwrap();
        let first = app.selected();
        app.handle_key(Key::Enter).unwrap();
        app.input_text("乙").unwrap();
        app.commit_edit().unwrap();
        let second = app.selected();

        app.select_many(&[first, second]);
        let relationship = app
            .add_relationship_for_selection()
            .unwrap()
            .expect("两个节点生成联系线");
        assert_eq!(app.document().relationships().len(), 1);
        assert_eq!(
            app.element_label(ElementTarget::Relationship(relationship)),
            Some("关联".to_owned())
        );
        app.set_element_label(ElementTarget::Relationship(relationship), "因果".to_owned())
            .unwrap();
        assert_eq!(
            app.document().relationship(relationship).unwrap().label,
            "因果"
        );
        assert!(app.is_dirty());

        let boundary = app
            .add_boundary_for_selection()
            .unwrap()
            .expect("选中节点生成外框");
        assert_eq!(app.document().boundaries().len(), 2);
        assert!(app.document().boundary(boundary).is_some());

        app.select_many(&[first, second]);
        let summary = app
            .add_summary_for_selection()
            .unwrap()
            .expect("兄弟节点生成概要");
        assert_eq!(
            app.document().summary(summary).unwrap().children,
            vec![first, second]
        );
        assert_eq!(app.elements().len(), 4);

        let layout = app.layout().unwrap();
        assert_eq!(layout.relationships.len(), 1);
        assert_eq!(layout.boundaries.len(), 2);
        assert_eq!(layout.summaries.len(), 1);

        // 删除元素后布局同步减少
        app.delete_element(ElementTarget::Summary(summary)).unwrap();
        assert!(app.layout().unwrap().summaries.is_empty());

        // 删除节点自动清理引用它的元素
        app.select(first).unwrap();
        app.delete_selection().unwrap();
        assert!(app.document().relationships().is_empty());
        assert!(app
            .document()
            .boundaries()
            .iter()
            .all(|boundary| boundary.topic != first));
        assert!(app.document().summaries().is_empty());
    }
}
