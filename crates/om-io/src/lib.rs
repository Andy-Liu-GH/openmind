//! `.omind` 文件读写（决策 D-02）。
//!
//! 容器是 zip，内含 `manifest.json` 与 `content.json`，条目一律 stored（不压缩），
//! 便于大文件快速打开；同时兼容读取纯 JSON，方便调试与第三方工具生成。
//!
//! 未知字段通过 `om_core::ExtraMap` 原样透传，旧版本打开新文件再保存不会丢数据。

use om_core::{Document, ExtraMap, TopicId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Markdown / OPML / XMind 互转（M07-05、M07-07、M07-08）。
pub mod interop;
/// Word / Excel / 交互式 HTML 导出（M15）。
pub mod office;

mod crypto;
pub mod freemind;
mod history;
mod load;
use crate::crypto::ENC_MAGIC;
pub use crypto::{load_document_encrypted, save_document_encrypted};
pub use load::load_document;
pub(crate) use load::{parse_bytes, validate};
pub mod markdown;
pub mod opml;
pub mod xmind;
mod xml;
pub use markdown::*;

pub use history::*;

pub const EXTENSION: &str = "omd";
/// 旧版后缀：内容识别靠 zip/JSON 头，不看后缀，所以老文件照样能打开；
/// 这里保留一个列表，供「另存/关联/自动保存恢复」这类按名字找文件的逻辑兜底。
pub const LEGACY_EXTENSIONS: &[&str] = &["omind"];
/// 当前实现的格式版本。读取到更高版本时直接拒绝，避免写出被截断的半成品。
pub const FORMAT_VERSION: u32 = 1;

const FORMAT_NAME: &str = "openmind";
/// 内容 JSON 顶层的版本字段。容器另有 `manifest.format_version`，
/// 纯 JSON 只能靠这一项自述版本，缺省按 0（旧文件）处理。
pub const SCHEMA_VERSION_KEY: &str = "schemaVersion";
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
    /// `.omd`（旧版 `.omind`）：zip 容器
    Omind,
    /// 纯 JSON，兼容读取
    PlainJson,
    /// `.omind` 的 AES-256 加密容器（批5）
    Encrypted,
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
    Encryption(String),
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
            Self::Encryption(reason) => write!(f, "encryption error: {reason}"),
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
    let bytes = build_omind_bytes(document, app_version)?;
    let temporary = temporary_path(path);
    if let Err(error) = fs::write(&temporary, &bytes) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    commit_temp(&temporary, path)?;

    Ok(SaveReport {
        path: path.to_path_buf(),
        bytes: fs::metadata(path)?.len(),
        topic_count: document.topic_count(),
        container: Container::Omind,
    })
}

/// 把文档打包成 `.omind` 容器字节（不落盘），供普通保存与加密保存复用。
pub(crate) fn build_omind_bytes(
    document: &Document,
    app_version: &str,
) -> Result<Vec<u8>, IoError> {
    let content = document_json(document, false)?;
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
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut buffer);
        writer.start_file(MANIFEST_ENTRY, stored())?;
        writer.write_all(&manifest_bytes)?;
        writer.start_file(CONTENT_ENTRY, stored())?;
        writer.write_all(&content)?;
        writer.finish()?;
    }
    Ok(buffer.into_inner())
}

/// 按文件头判定容器类型；加密容器需密码，普通读取不会误把它当 zip/json。
pub fn classify(bytes: &[u8]) -> Container {
    if bytes.starts_with(&ENC_MAGIC) {
        Container::Encrypted
    } else if bytes.starts_with(&ZIP_MAGIC) {
        Container::Omind
    } else {
        Container::PlainJson
    }
}

/// 写入纯 JSON，供调试、diff 与第三方工具使用；读取时与 `.omind` 等价。
pub fn save_json_document(
    path: impl AsRef<Path>,
    document: &Document,
) -> Result<SaveReport, IoError> {
    let path = path.as_ref();
    let bytes = document_json(document, true)?;
    fs::write(path, &bytes)?;
    Ok(SaveReport {
        path: path.to_path_buf(),
        bytes: bytes.len() as u64,
        topic_count: document.topic_count(),
        container: Container::PlainJson,
    })
}

/// 读取文档。按文件头自动识别 zip 容器与纯 JSON。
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

pub(crate) fn sanitize_key(key: &str) -> String {
    sanitize_file_stem(key)
}

/// 序列化文档，并把 `schemaVersion` 写到顶层：容器与纯 JSON 走同一份字节。
fn document_json(document: &Document, pretty: bool) -> Result<Vec<u8>, IoError> {
    #[derive(serde::Serialize)]
    struct VersionedDocument<'a> {
        #[serde(rename = "schemaVersion")]
        schema_version: u32,
        #[serde(flatten)]
        document: &'a Document,
    }
    // 直接序列化引用，不再先 to_value 建一棵完整的中间树：保存 20k 文档时
    // 这一棵树本身就要几十毫秒，而且紧接着还要再遍历一遍写字节。
    let versioned = VersionedDocument {
        schema_version: FORMAT_VERSION,
        document,
    };
    Ok(if pretty {
        serde_json::to_vec_pretty(&versioned)?
    } else {
        serde_json::to_vec(&versioned)?
    })
}

fn stored() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Stored)
}

/// 临时文件 → 正式文件的原子替换。
///
/// Windows 上 rename 可能被杀软/索引器短暂占用目标文件而失败（错误码 5/32/33），
/// 这里做几次短退避重试；最终失败时把临时文件删掉，免得用户目录里堆满 `<name>.tmp`。
pub(crate) fn commit_temp(temporary: &Path, path: &Path) -> Result<(), IoError> {
    const ATTEMPTS: u32 = 4;
    const BACKOFF_MS: u64 = 25;
    let mut last: Option<std::io::Error> = None;
    for attempt in 0..ATTEMPTS {
        match fs::rename(temporary, path) {
            Ok(()) => return Ok(()),
            Err(error) => {
                let transient = matches!(error.raw_os_error(), Some(5) | Some(32) | Some(33));
                last = Some(error);
                if !transient || attempt + 1 == ATTEMPTS {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(
                    BACKOFF_MS * u64::from(attempt + 1),
                ));
            }
        }
    }
    let _ = fs::remove_file(temporary);
    Err(last.expect("rename 至少失败一次").into())
}

pub(crate) fn temporary_path(path: &Path) -> PathBuf {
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
#[cfg(test)]
mod tests;
