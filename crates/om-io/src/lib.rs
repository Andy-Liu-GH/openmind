//! `.omind` 文件读写（决策 D-02）。
//!
//! 容器是 zip，内含 `manifest.json` 与 `content.json`，条目一律 stored（不压缩），
//! 便于大文件快速打开；同时兼容读取纯 JSON，方便调试与第三方工具生成。
//!
//! 未知字段通过 `om_core::ExtraMap` 原样透传，旧版本打开新文件再保存不会丢数据。

use om_core::{Document, ExtraMap, TopicId};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Markdown / OPML / XMind 互转（M07-05、M07-07、M07-08）。
pub mod interop;

pub const EXTENSION: &str = "omind";
/// 当前实现的格式版本。读取到更高版本时直接拒绝，避免写出被截断的半成品。
pub const FORMAT_VERSION: u32 = 1;

const FORMAT_NAME: &str = "openmind";
const MANIFEST_ENTRY: &str = "manifest.json";
const CONTENT_ENTRY: &str = "content.json";
const ZIP_MAGIC: [u8; 4] = [b'P', b'K', 3, 4];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub format_version: u32,
    pub app_version: String,
    pub saved_at_unix_ms: u64,
    pub root: u64,
    pub topic_count: usize,
    #[serde(flatten)]
    pub extra: ExtraMap,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Container {
    /// `.omind`：zip 容器
    Omind,
    /// 纯 JSON，兼容读取
    PlainJson,
}

#[derive(Clone, Debug)]
pub struct LoadedDocument {
    pub document: Document,
    pub manifest: Option<Manifest>,
    pub container: Container,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SaveReport {
    pub path: PathBuf,
    pub bytes: u64,
    pub topic_count: usize,
    pub container: Container,
}

#[derive(Debug)]
pub enum IoError {
    Io(std::io::Error),
    Json(serde_json::Error),
    Zip(zip::result::ZipError),
    UnsupportedVersion { found: u32, supported: u32 },
    MissingEntry(&'static str),
    InvalidDocument(String),
}

impl std::fmt::Display for IoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "io error: {error}"),
            Self::Json(error) => write!(f, "json error: {error}"),
            Self::Zip(error) => write!(f, "zip error: {error}"),
            Self::UnsupportedVersion { found, supported } => write!(
                f,
                "file format version {found} is newer than supported version {supported}"
            ),
            Self::MissingEntry(name) => write!(f, "container is missing entry {name}"),
            Self::InvalidDocument(reason) => write!(f, "document is invalid: {reason}"),
        }
    }
}

impl std::error::Error for IoError {}

impl From<std::io::Error> for IoError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for IoError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<zip::result::ZipError> for IoError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(error)
    }
}

/// 写入 `.omind`。先写同目录临时文件再原子替换，避免崩溃时留下半截文件。
pub fn save_document(path: impl AsRef<Path>, document: &Document) -> Result<SaveReport, IoError> {
    save_document_with_version(path, document, env!("CARGO_PKG_VERSION"))
}

pub fn save_document_with_version(
    path: impl AsRef<Path>,
    document: &Document,
    app_version: &str,
) -> Result<SaveReport, IoError> {
    let path = path.as_ref();
    let content = serde_json::to_vec(document)?;
    let manifest = Manifest {
        format: FORMAT_NAME.to_owned(),
        format_version: FORMAT_VERSION,
        app_version: app_version.to_owned(),
        saved_at_unix_ms: now_unix_ms(),
        root: document.root().0,
        topic_count: document.topic_count(),
        extra: ExtraMap::new(),
    };
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;

    let temporary = temporary_path(path);
    {
        let file = fs::File::create(&temporary)?;
        let mut writer = ZipWriter::new(file);
        writer.start_file(MANIFEST_ENTRY, stored())?;
        writer.write_all(&manifest_bytes)?;
        writer.start_file(CONTENT_ENTRY, stored())?;
        writer.write_all(&content)?;
        writer.finish()?;
    }
    fs::rename(&temporary, path)?;

    Ok(SaveReport {
        path: path.to_path_buf(),
        bytes: fs::metadata(path)?.len(),
        topic_count: document.topic_count(),
        container: Container::Omind,
    })
}

/// 写入纯 JSON，供调试、diff 与第三方工具使用；读取时与 `.omind` 等价。
pub fn save_json_document(
    path: impl AsRef<Path>,
    document: &Document,
) -> Result<SaveReport, IoError> {
    let path = path.as_ref();
    let bytes = serde_json::to_vec_pretty(document)?;
    fs::write(path, &bytes)?;
    Ok(SaveReport {
        path: path.to_path_buf(),
        bytes: bytes.len() as u64,
        topic_count: document.topic_count(),
        container: Container::PlainJson,
    })
}

/// 读取文档。按文件头自动识别 zip 容器与纯 JSON。
pub fn load_document(path: impl AsRef<Path>) -> Result<LoadedDocument, IoError> {
    let path = path.as_ref();
    let bytes = fs::read(path)?;
    let (document, manifest, container) = if bytes.starts_with(&ZIP_MAGIC) {
        let (content, manifest) = read_container(&bytes)?;
        let document = serde_json::from_slice(&content)?;
        (document, Some(manifest), Container::Omind)
    } else {
        (serde_json::from_slice(&bytes)?, None, Container::PlainJson)
    };

    validate(&document)?;
    let mut document = document;
    document.repair_next_id();
    Ok(LoadedDocument {
        document,
        manifest,
        container,
        bytes: bytes.len() as u64,
    })
}

/// 最近文件列表上限（M07-04）。多于此数时丢弃最旧的。
pub const MAX_RECENT: usize = 10;

/// 最近文件列表。文件不存在视为空列表；损坏时返回错误，由界面决定是否重建。
///
/// 每次改动都整体重写（先写临时文件再原子替换），列表很小，无需增量维护。
pub struct RecentList {
    path: PathBuf,
    files: Vec<PathBuf>,
}

#[derive(Serialize, Deserialize)]
struct RecentFile {
    version: u32,
    files: Vec<PathBuf>,
}

impl RecentList {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            files: Vec::new(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// 读取列表。缺文件返回空列表（`Ok`），只有真实损坏才返回错误。
    pub fn load(&mut self) -> Result<&[PathBuf], IoError> {
        match fs::read(&self.path) {
            Ok(bytes) => {
                let stored: RecentFile = serde_json::from_slice(&bytes)?;
                self.files = stored.files;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                self.files.clear();
            }
            Err(error) => return Err(error.into()),
        }
        self.files.truncate(MAX_RECENT);
        Ok(&self.files)
    }

    /// 记录一次打开/保存：去重后插到最前，超出上限截断。
    pub fn record(&mut self, path: impl AsRef<Path>) -> Result<(), IoError> {
        let path = path.as_ref().to_path_buf();
        self.files.retain(|existing| existing != &path);
        self.files.insert(0, path);
        self.files.truncate(MAX_RECENT);
        self.save()
    }

    pub fn remove(&mut self, path: &Path) -> Result<(), IoError> {
        self.files.retain(|existing| existing != path);
        self.save()
    }

    /// 丢掉已不存在的文件，返回移除条数；启动时调用一次，避免列表越用越脏。
    pub fn prune_missing(&mut self) -> Result<usize, IoError> {
        let before = self.files.len();
        self.files.retain(|path| path.exists());
        let removed = before - self.files.len();
        if removed > 0 {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn clear(&mut self) -> Result<(), IoError> {
        self.files.clear();
        self.save()
    }

    fn save(&self) -> Result<(), IoError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let payload = serde_json::to_vec_pretty(&RecentFile {
            version: 1,
            files: self.files.clone(),
        })?;
        let temporary = temporary_path(&self.path);
        fs::write(&temporary, &payload)?;
        fs::rename(&temporary, &self.path)?;
        Ok(())
    }
}

/// 自动保存文件的落盘位置与恢复入口。
///
/// 崩溃恢复的语义是「下次启动读回最近一次自动保存」，
/// 因此目录、命名与清理都集中在这里，调用方不需要拼路径。
pub struct AutosaveStore {
    directory: PathBuf,
    key: String,
}

impl AutosaveStore {
    pub fn new(directory: impl Into<PathBuf>, key: &str) -> Self {
        Self {
            directory: directory.into(),
            key: sanitize_key(key),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.directory
            .join(format!("{}.autosave.{}", self.key, EXTENSION))
    }

    pub fn write(&self, document: &Document) -> Result<SaveReport, IoError> {
        fs::create_dir_all(&self.directory)?;
        save_document(self.path(), document)
    }

    /// 没有自动保存文件时返回 `Ok(None)`；文件存在但损坏时返回错误，
    /// 让界面能明确告知用户「恢复文件已损坏」，而不是静默当作没有。
    pub fn latest(&self) -> Result<Option<LoadedDocument>, IoError> {
        let path = self.path();
        if !path.exists() {
            return Ok(None);
        }
        load_document(path).map(Some)
    }

    pub fn clear(&self) -> Result<(), IoError> {
        match fs::remove_file(self.path()) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

/// 自动保存节流器。是否该写盘由调用方传入的 `now` 决定，
/// 时间不从内部读取，保证行为可测、不受系统时钟影响。
pub struct Autosave {
    store: AutosaveStore,
    interval: std::time::Duration,
    last_write: Option<std::time::Instant>,
}

impl Autosave {
    pub fn new(store: AutosaveStore, interval: std::time::Duration) -> Self {
        Self {
            store,
            interval,
            last_write: None,
        }
    }

    pub fn store(&self) -> &AutosaveStore {
        &self.store
    }

    pub fn interval(&self) -> std::time::Duration {
        self.interval
    }

    /// 仅在有未保存改动且已过间隔时写盘，返回写出的路径。
    pub fn tick(
        &mut self,
        document: &Document,
        dirty: bool,
        now: std::time::Instant,
    ) -> Result<Option<PathBuf>, IoError> {
        if !dirty {
            return Ok(None);
        }
        let due = match self.last_write {
            None => true,
            Some(last) => now.saturating_duration_since(last) >= self.interval,
        };
        if !due {
            return Ok(None);
        }
        let report = self.store.write(document)?;
        self.last_write = Some(now);
        Ok(Some(report.path))
    }

    /// 用户手动保存成功后调用：重置节流计时，避免紧接着重复自动保存。
    pub fn note_manual_save(&mut self, now: std::time::Instant) {
        self.last_write = Some(now);
    }

    pub fn recover(&self) -> Result<Option<LoadedDocument>, IoError> {
        self.store.latest()
    }

    pub fn clear(&self) -> Result<(), IoError> {
        self.store.clear()
    }
}

/// 把标题变成可安全用作文件名的主干：只保留字母数字、`-`、`_`，
/// 其余替换为 `_`；空标题退回 `untitled`。中文会保留下来。
pub fn sanitize_file_stem(title: &str) -> String {
    let cleaned = title
        .chars()
        .map(|character| {
            if character.is_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect::<String>();
    if cleaned.is_empty() {
        "untitled".to_owned()
    } else {
        cleaned
    }
}

fn sanitize_key(key: &str) -> String {
    sanitize_file_stem(key)
}

fn read_container(bytes: &[u8]) -> Result<(Vec<u8>, Manifest), IoError> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)?;
    let mut manifest_entry = archive
        .by_name(MANIFEST_ENTRY)
        .map_err(|_| IoError::MissingEntry(MANIFEST_ENTRY))?;
    let mut manifest_bytes = Vec::new();
    manifest_entry.read_to_end(&mut manifest_bytes)?;
    drop(manifest_entry);

    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)?;
    if manifest.format_version > FORMAT_VERSION {
        return Err(IoError::UnsupportedVersion {
            found: manifest.format_version,
            supported: FORMAT_VERSION,
        });
    }

    let mut content_entry = archive
        .by_name(CONTENT_ENTRY)
        .map_err(|_| IoError::MissingEntry(CONTENT_ENTRY))?;
    let mut content = Vec::new();
    content_entry.read_to_end(&mut content)?;
    Ok((content, manifest))
}

/// 结构一致性校验。文件是系统边界，坏数据必须在这里拦住，不能留给布局层崩。
fn validate(document: &Document) -> Result<(), IoError> {
    let root = document.root();
    let root_topic = document
        .topic(root)
        .ok_or_else(|| IoError::InvalidDocument(format!("root topic {} is missing", root.0)))?;
    if root_topic.parent.is_some() {
        return Err(IoError::InvalidDocument(
            "root topic has a parent".to_owned(),
        ));
    }

    for topic in document.topics() {
        for child in &topic.children {
            let child_topic = document.topic(*child).ok_or_else(|| {
                IoError::InvalidDocument(format!(
                    "topic {} lists missing child {}",
                    topic.id.0, child.0
                ))
            })?;
            if child_topic.parent != Some(topic.id) {
                return Err(IoError::InvalidDocument(format!(
                    "topic {} parent does not point back to {}",
                    child.0, topic.id.0
                )));
            }
        }
        ensure_acyclic(document, topic.id)?;
    }

    let mut reachable = HashSet::new();
    collect_reachable(document, root, &mut reachable);
    // 自由主题各自成根，不挂在中心主题下，但同样必须可达且带位置
    for floating in document.floating_roots() {
        if floating.position.is_none() {
            return Err(IoError::InvalidDocument(format!(
                "floating topic {} has no position",
                floating.id.0
            )));
        }
        collect_reachable(document, floating.id, &mut reachable);
    }
    if reachable.len() != document.topic_count() {
        return Err(IoError::InvalidDocument(format!(
            "{} topic(s) are not reachable from root or a floating topic",
            document.topic_count() - reachable.len()
        )));
    }
    Ok(())
}

fn ensure_acyclic(document: &Document, id: TopicId) -> Result<(), IoError> {
    let mut seen = HashSet::new();
    let mut current = Some(id);
    while let Some(topic_id) = current {
        if !seen.insert(topic_id) {
            return Err(IoError::InvalidDocument(format!(
                "topic {} is part of a parent cycle",
                id.0
            )));
        }
        current = document.topic(topic_id).and_then(|topic| topic.parent);
    }
    Ok(())
}

fn collect_reachable(document: &Document, id: TopicId, visited: &mut HashSet<TopicId>) {
    if !visited.insert(id) {
        return;
    }
    if let Some(topic) = document.topic(id) {
        for child in &topic.children {
            collect_reachable(document, *child, visited);
        }
    }
}

fn stored() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use om_core::DocumentEditor;
    use std::path::PathBuf;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!("om-io-{label}-{stamp}"));
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn join(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn sample_document() -> Document {
        let mut editor = DocumentEditor::new("中心主题");
        let root = editor.document().root();
        let branch = editor.insert_topic(root, "分支一").unwrap();
        editor.insert_topic(root, "分支二").unwrap();
        editor.insert_topic(branch, "叶子").unwrap();
        editor.set_collapsed(branch, true).unwrap();
        editor.document().clone()
    }

    #[test]
    fn omind_round_trip_preserves_structure_and_ids() {
        let dir = TempDir::new("roundtrip");
        let path = dir.join("sample.omind");
        let original = sample_document();

        let report = save_document(&path, &original).unwrap();
        assert_eq!(report.container, Container::Omind);
        assert!(report.bytes > 0);
        assert!(path.starts_with(&dir.path));

        let loaded = load_document(&path).unwrap();
        assert_eq!(loaded.container, Container::Omind);
        assert_eq!(loaded.document, original);
        assert_eq!(loaded.document.root(), original.root());
        assert_eq!(loaded.document.topic_count(), 4);
        assert!(loaded.document.topic(original.root()).is_some());
        let manifest = loaded.manifest.expect("manifest present");
        assert_eq!(manifest.format, FORMAT_NAME);
        assert_eq!(manifest.format_version, FORMAT_VERSION);
        assert_eq!(manifest.topic_count, 4);
    }

    #[test]
    fn floating_topics_survive_round_trip() {
        let dir = TempDir::new("floating");
        let path = dir.join("floating.omind");
        let mut editor = DocumentEditor::new("中心主题");
        let floating = editor.insert_floating("浮动主题", [880.0, -120.0]).unwrap();
        editor.insert_topic(floating, "浮动子节点").unwrap();
        let original = editor.document().clone();

        save_document(&path, &original).unwrap();
        let loaded = load_document(&path).unwrap();
        assert_eq!(loaded.document, original);
        let topic = loaded.document.topic(floating).expect("floating topic");
        assert_eq!(topic.position, Some([880.0, -120.0]));
        assert_eq!(loaded.document.floating_roots().count(), 1);
        assert!(loaded.document.is_floating(floating));
    }

    #[test]
    fn plain_json_is_written_and_read_back() {
        let dir = TempDir::new("plain");
        let path = dir.join("sample.json");
        let original = sample_document();

        let report = save_json_document(&path, &original).unwrap();
        assert_eq!(report.container, Container::PlainJson);
        assert!(path.exists());

        let loaded = load_document(&path).unwrap();
        assert_eq!(loaded.container, Container::PlainJson);
        assert_eq!(loaded.document, original);
        assert!(loaded.manifest.is_none());
    }

    #[test]
    fn unknown_fields_survive_load_and_save() {
        let dir = TempDir::new("forward");
        let source = dir.join("future.json");
        let legacy = serde_json::json!({
            "root": 1,
            "next_id": 3,
            "topics": {
                "1": {
                    "id": 1,
                    "title": "根",
                    "parent": null,
                    "children": [2],
                    "collapsed": false,
                    "futureFlag": {"nested": 1},
                    "futureText": "保留我"
                },
                "2": {
                    "id": 2,
                    "title": "子",
                    "parent": 1,
                    "children": [],
                    "collapsed": false
                }
            },
            "futureDocField": [1, 2, 3]
        });
        fs::write(&source, serde_json::to_vec(&legacy).unwrap()).unwrap();

        let loaded = load_document(&source).unwrap();
        assert_eq!(
            loaded
                .document
                .topic_extra(TopicId(1))
                .unwrap()
                .get("futureText"),
            Some(&serde_json::json!("保留我"))
        );
        assert_eq!(
            loaded.document.extra().get("futureDocField"),
            Some(&serde_json::json!([1, 2, 3]))
        );

        let target = dir.join("resaved.omind");
        save_document(&target, &loaded.document).unwrap();
        let reloaded = load_document(&target).unwrap();
        let topic_extra = reloaded.document.topic_extra(TopicId(1)).unwrap();
        assert_eq!(
            topic_extra.get("futureFlag"),
            Some(&serde_json::json!({"nested": 1}))
        );
        assert_eq!(
            reloaded.document.extra().get("futureDocField"),
            Some(&serde_json::json!([1, 2, 3]))
        );
        assert_eq!(reloaded.document, loaded.document);
    }

    #[test]
    fn newer_format_version_is_rejected() {
        let dir = TempDir::new("version");
        let path = dir.join("future.omind");
        let manifest = serde_json::json!({
            "format": FORMAT_NAME,
            "format_version": FORMAT_VERSION + 1,
            "app_version": "9.9.9",
            "saved_at_unix_ms": 0,
            "root": 1,
            "topic_count": 1
        });
        let content = serde_json::json!({
            "root": 1,
            "next_id": 2,
            "topics": {"1": {"id": 1, "title": "根", "parent": null, "children": [], "collapsed": false}}
        });
        {
            let file = fs::File::create(&path).unwrap();
            let mut writer = ZipWriter::new(file);
            writer.start_file(MANIFEST_ENTRY, stored()).unwrap();
            writer
                .write_all(&serde_json::to_vec(&manifest).unwrap())
                .unwrap();
            writer.start_file(CONTENT_ENTRY, stored()).unwrap();
            writer
                .write_all(&serde_json::to_vec(&content).unwrap())
                .unwrap();
            writer.finish().unwrap();
        }
        assert!(matches!(
            load_document(&path),
            Err(IoError::UnsupportedVersion { .. })
        ));
    }

    #[test]
    fn broken_structure_is_rejected() {
        let dir = TempDir::new("broken");
        let path = dir.join("broken.json");
        let broken = serde_json::json!({
            "root": 1,
            "next_id": 3,
            "topics": {
                "1": {"id": 1, "title": "根", "parent": null, "children": [7], "collapsed": false},
                "2": {"id": 2, "title": "孤立", "parent": 1, "children": [], "collapsed": false}
            }
        });
        fs::write(&path, serde_json::to_vec(&broken).unwrap()).unwrap();
        assert!(matches!(
            load_document(&path),
            Err(IoError::InvalidDocument(_))
        ));
    }

    #[test]
    fn stale_next_id_is_repaired_on_load() {
        let dir = TempDir::new("nextid");
        let path = dir.join("stale.json");
        let stale = serde_json::json!({
            "root": 1,
            "next_id": 1,
            "topics": {
                "1": {"id": 1, "title": "根", "parent": null, "children": [5], "collapsed": false},
                "5": {"id": 5, "title": "子", "parent": 1, "children": [], "collapsed": false}
            }
        });
        fs::write(&path, serde_json::to_vec(&stale).unwrap()).unwrap();
        let loaded = load_document(&path).unwrap().document;
        let mut editor = DocumentEditor::from_document(loaded);
        let new_id = editor.insert_topic(TopicId(1), "新增").unwrap();
        assert!(new_id.0 > 5);
        assert_eq!(editor.document().topic_count(), 3);
    }

    #[test]
    fn saving_over_existing_file_replaces_it() {
        let dir = TempDir::new("overwrite");
        let path = dir.join("same.omind");
        save_document(&path, &Document::new("第一版")).unwrap();
        let original = sample_document();
        save_document(&path, &original).unwrap();

        let loaded = load_document(&path).unwrap();
        assert_eq!(loaded.document, original);
        assert!(!dir.join("same.omind.tmp").exists());
    }

    #[test]
    fn autosave_writes_only_when_dirty_and_due() {
        let dir = TempDir::new("autosave");
        let store = AutosaveStore::new(&dir.path, "document:1/草稿");
        assert!(store.path().ends_with("document_1_草稿.autosave.omind"));
        let original = sample_document();
        let mut autosave = Autosave::new(store, std::time::Duration::from_secs(5));
        let start = std::time::Instant::now();

        assert_eq!(autosave.tick(&original, false, start).unwrap(), None);
        let first = autosave.tick(&original, true, start).unwrap();
        assert!(first.is_some(), "脏文档首次 tick 应立即写盘");
        assert_eq!(
            autosave.tick(&original, true, start).unwrap(),
            None,
            "未到间隔不重复写"
        );

        let later = start + std::time::Duration::from_secs(6);
        assert!(autosave.tick(&original, true, later).unwrap().is_some());
        assert_eq!(autosave.tick(&original, false, later).unwrap(), None);
    }

    #[test]
    fn autosave_recovers_latest_and_clears() {
        let dir = TempDir::new("recover");
        let store = AutosaveStore::new(&dir.path, "recovery");
        let mut autosave = Autosave::new(store, std::time::Duration::from_secs(1));
        assert!(autosave.recover().unwrap().is_none());

        let mut editor = DocumentEditor::new("崩溃前的文档");
        let root = editor.document().root();
        editor.insert_topic(root, "未保存的分支").unwrap();
        let document = editor.document().clone();
        autosave
            .tick(&document, true, std::time::Instant::now())
            .unwrap();

        let recovered = autosave.recover().unwrap().expect("恢复文件存在");
        assert_eq!(recovered.document, document);
        assert_eq!(recovered.manifest.unwrap().format, FORMAT_NAME);

        autosave.clear().unwrap();
        assert!(autosave.recover().unwrap().is_none());
        autosave.clear().unwrap();
    }

    #[test]
    fn corrupt_autosave_is_reported_not_silently_ignored() {
        let dir = TempDir::new("corrupt");
        let store = AutosaveStore::new(&dir.path, "broken");
        fs::create_dir_all(&dir.path).unwrap();
        fs::write(store.path(), b"PK\x03\x04not a real zip").unwrap();
        assert!(store.latest().is_err());
    }

    #[test]
    fn recent_list_keeps_newest_first_deduped_and_capped() {
        let dir = TempDir::new("recent");
        let store = dir.join("recent.json");
        let mut recent = RecentList::new(&store);
        assert_eq!(recent.load().unwrap(), &[] as &[PathBuf]);

        for index in 0..(MAX_RECENT + 3) {
            recent
                .record(dir.path.join(format!("file-{index}.omind")))
                .unwrap();
        }
        assert_eq!(recent.files().len(), MAX_RECENT);
        assert_eq!(
            recent.files()[0],
            dir.path.join(format!("file-{}.omind", MAX_RECENT + 2)),
            "最新的排最前"
        );

        // 重复记录同一个文件只保留一份，并提到最前
        recent.record(dir.join("file-5.omind")).unwrap();
        assert_eq!(
            recent
                .files()
                .iter()
                .filter(|path| path.ends_with("file-5.omind"))
                .count(),
            1
        );
        assert_eq!(recent.files()[0], dir.join("file-5.omind"));

        // 重新载入读到同样的顺序
        let mut reloaded = RecentList::new(&store);
        reloaded.load().unwrap();
        assert_eq!(reloaded.files(), recent.files());

        reloaded.clear().unwrap();
        assert!(reloaded.files().is_empty());
        let mut empty = RecentList::new(&store);
        assert!(empty.load().unwrap().is_empty());
    }

    #[test]
    fn recent_list_prunes_missing_files() {
        let dir = TempDir::new("recent-prune");
        let store = dir.join("recent.json");
        let existing = dir.join("kept.omind");
        fs::write(&existing, b"{}").unwrap();
        let missing = dir.join("gone.omind");

        let mut recent = RecentList::new(&store);
        recent.record(&existing).unwrap();
        recent.record(&missing).unwrap();
        assert_eq!(recent.files().len(), 2);

        assert_eq!(recent.prune_missing().unwrap(), 1);
        assert_eq!(recent.files(), std::slice::from_ref(&existing));

        let mut reloaded = RecentList::new(&store);
        reloaded.load().unwrap();
        assert_eq!(reloaded.files(), std::slice::from_ref(&existing));
    }

    #[test]
    fn corrupt_recent_list_is_an_error_not_a_panic() {
        let dir = TempDir::new("recent-broken");
        let store = dir.join("recent.json");
        fs::write(&store, b"not json").unwrap();
        let mut recent = RecentList::new(&store);
        assert!(recent.load().is_err());
    }

    #[test]
    fn file_stem_sanitizer_keeps_readable_characters() {
        assert_eq!(sanitize_file_stem("产品规划 v2"), "产品规划_v2");
        assert_eq!(sanitize_file_stem("a/b:c*d"), "a_b_c_d");
        assert_eq!(sanitize_file_stem(""), "untitled");
        assert_eq!(sanitize_file_stem("///"), "___");
    }
}
