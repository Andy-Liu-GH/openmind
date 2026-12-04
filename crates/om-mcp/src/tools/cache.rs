//! 文档读取缓存：同一文件在连续调用之间复用已解析的文档。
//!
//! 命中条件是「路径 + 修改时间 + 字节数 + 口令指纹」全部一致；OpenMind 保存过文件、
//! 或外部改写过，mtime/长度就会变，缓存自然失效，不会读到旧内容。单槽足够——MCP 的
//! 调用都是围绕一份文档展开的。另外顺带记下最近碰过的几份文档，供 `resources/list` 暴露。

use om_core::Document;
use om_io::Container;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

/// 一次读取结果：文档本身（共享，避免每帧深拷贝）+ 容器类型。
pub(crate) struct Cached {
    pub document: Arc<Document>,
    pub container: Container,
}

struct Slot {
    path: PathBuf,
    modified_nanos: u128,
    len: u64,
    password: Option<u64>,
    container: Container,
    document: Arc<Document>,
}

static SLOT: Mutex<Option<Slot>> = Mutex::new(None);
/// 最近读写过的文档（最多 8 个），`resources/list` 用它给客户端列可读资源。
static RECENT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

const RECENT_LIMIT: usize = 8;

fn lock() -> MutexGuard<'static, Option<Slot>> {
    // 缓存本身没有不变量被破坏的风险：就算上一帧中毒，也只是重读一次文件
    SLOT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn recent_lock() -> MutexGuard<'static, Vec<PathBuf>> {
    RECENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn stamp(path: &Path) -> Option<(u128, u64)> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?;
    let nanos = modified
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((nanos, metadata.len()))
}

/// 口令只用来判断「同一个文件换没换口令」，不在内存里留明文。
fn password_tag(password: Option<&str>) -> Option<u64> {
    password.map(|password| {
        let mut hasher = DefaultHasher::new();
        password.hash(&mut hasher);
        hasher.finish()
    })
}

fn remember(path: &Path) {
    let mut recent = recent_lock();
    recent.retain(|entry| entry != path);
    recent.insert(0, path.to_path_buf());
    recent.truncate(RECENT_LIMIT);
}

pub(crate) fn load(path: &Path, password: Option<&str>) -> Result<Cached, crate::tools::ToolError> {
    let Some(stamp) = stamp(path) else {
        return Err(crate::tools::ToolError::failed(format!(
            "读取失败 {}: 文件不存在或不可访问",
            path.display()
        )));
    };
    let tag = password_tag(password);
    {
        let slot = lock();
        if let Some(cached) = slot.as_ref() {
            if cached.path == path
                && cached.modified_nanos == stamp.0
                && cached.len == stamp.1
                && cached.password == tag
            {
                remember(path);
                return Ok(Cached {
                    document: Arc::clone(&cached.document),
                    container: cached.container,
                });
            }
        }
    }
    let loaded = match password {
        Some(password) => om_io::load_document_encrypted(path, password),
        None => om_io::load_document(path),
    }
    .map_err(|error| {
        let hint = if error.to_string().contains("encrypted") {
            "。这是加密文档，需要传 password 参数"
        } else {
            ""
        };
        crate::tools::ToolError::failed(format!("读取失败 {}: {error}{hint}", path.display()))
    })?;
    let document = Arc::new(loaded.document);
    store(path, stamp, tag, loaded.container, Arc::clone(&document));
    remember(path);
    Ok(Cached {
        document,
        container: loaded.container,
    })
}

fn store(
    path: &Path,
    stamp: (u128, u64),
    password: Option<u64>,
    container: Container,
    document: Arc<Document>,
) {
    *lock() = Some(Slot {
        path: path.to_path_buf(),
        modified_nanos: stamp.0,
        len: stamp.1,
        password,
        container,
        document,
    });
}

/// 写盘之后把内存里的新版本放回缓存，省掉下一次调用的重新解析。
pub(crate) fn refresh(
    path: &Path,
    document: &Document,
    container: Container,
    password: Option<&str>,
) {
    match stamp(path) {
        Some(stamp) => {
            store(
                path,
                stamp,
                password_tag(password),
                container,
                Arc::new(document.clone()),
            );
            remember(path);
        }
        // 拿不到时间戳（文件还没落地）就清掉缓存，下一帧老老实实重读
        None => *lock() = None,
    }
}

/// 最近碰过的文档路径，供 `resources/list` 用。
pub(crate) fn recent_paths() -> Vec<PathBuf> {
    recent_lock().clone()
}
