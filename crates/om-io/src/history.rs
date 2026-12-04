//! 最近文件、历史快照与自动保存：都在应用数据目录下的小型记录文件。

use crate::{
    build_omind_bytes, load_document, now_unix_ms, parse_bytes, sanitize_key, save_document,
    temporary_path, IoError, LoadedDocument, SaveReport, EXTENSION, LEGACY_EXTENSIONS,
};
use om_core::Document;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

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

/// 版本历史快照保留份数。超出后删除最旧的。
pub const HISTORY_KEEP: usize = 20;

/// 一份历史快照的元信息。
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotInfo {
    pub path: PathBuf,
    pub saved_at_unix_ms: u64,
    pub topic_count: usize,
}

/// 磁盘版本历史：手动保存成功后把当前文档留一份不可变快照，供回溯与回滚。
///
/// 快照按 `<目录>/<unix_ms>-<节点数>.omind` 存放；目录由调用方按文档键区分。
pub struct HistoryStore {
    directory: PathBuf,
}

impl HistoryStore {
    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// 写入一份快照；成功后按上限清理旧快照。
    pub fn push(&self, document: &Document, app_version: &str) -> Result<SnapshotInfo, IoError> {
        fs::create_dir_all(&self.directory)?;
        let saved_at_unix_ms = now_unix_ms();
        let topic_count = document.topic_count();
        let name = format!("{saved_at_unix_ms}-{topic_count}.omind");
        let path = self.directory.join(name);
        let bytes = build_omind_bytes(document, app_version)?;
        fs::write(&path, &bytes)?;
        self.prune()?;
        Ok(SnapshotInfo {
            path,
            saved_at_unix_ms,
            topic_count,
        })
    }

    /// 列出快照，按保存时间倒序（最新在前）。目录不存在视为空。
    pub fn list(&self) -> Result<Vec<SnapshotInfo>, IoError> {
        let mut entries = Vec::new();
        if !self.directory.exists() {
            return Ok(entries);
        }
        for entry in fs::read_dir(&self.directory)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some((saved_at_unix_ms, topic_count)) = parse_snapshot_name(&name) {
                entries.push(SnapshotInfo {
                    path: entry.path(),
                    saved_at_unix_ms,
                    topic_count,
                });
            }
        }
        entries.sort_by_key(|info| std::cmp::Reverse(info.saved_at_unix_ms));
        Ok(entries)
    }

    /// 读取某份快照并还原为文档；复用普通文件的校验与迁移流程。
    pub fn restore(&self, path: &Path) -> Result<Document, IoError> {
        let bytes = fs::read(path)?;
        Ok(parse_bytes(&bytes)?.document)
    }

    /// 删除超出保留上限的最旧快照。
    fn prune(&self) -> Result<(), IoError> {
        let mut entries = self.list()?;
        if entries.len() <= HISTORY_KEEP {
            return Ok(());
        }
        entries.sort_by_key(|info| info.saved_at_unix_ms);
        let remove = entries.len() - HISTORY_KEEP;
        for info in entries.iter().take(remove) {
            let _ = fs::remove_file(&info.path);
        }
        Ok(())
    }
}

/// 解析快照文件名 `<unix_ms>-<topics>.omind`；格式不符返回 None。
fn parse_snapshot_name(name: &str) -> Option<(u64, usize)> {
    let stem = name.strip_suffix(".omind")?;
    let mut parts = stem.splitn(2, '-');
    let ms = parts.next()?.parse::<u64>().ok()?;
    let topics = parts.next()?.parse::<usize>().ok()?;
    Some((ms, topics))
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

    /// 旧版后缀的自动保存文件（升级后第一次启动时仍要能恢复）。
    fn legacy_paths(&self) -> Vec<PathBuf> {
        LEGACY_EXTENSIONS
            .iter()
            .map(|extension| {
                self.directory
                    .join(format!("{}.autosave.{}", self.key, extension))
            })
            .collect()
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
            let legacy = self
                .legacy_paths()
                .into_iter()
                .find(|candidate| candidate.exists());
            return match legacy {
                Some(path) => load_document(path).map(Some),
                None => Ok(None),
            };
        }
        load_document(path).map(Some)
    }

    pub fn clear(&self) -> Result<(), IoError> {
        let mut result = Ok(());
        for path in std::iter::once(self.path()).chain(self.legacy_paths()) {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => result = Err(error.into()),
            }
        }
        result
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
