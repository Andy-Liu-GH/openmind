//! MCP 工具的入口：分发、参数解析、文件读写公共部分。
//!
//! 工具按「读 / 写 / 互转」拆成子模块，公共的参数解析与读写助手留在这里；
//! 每份文档的解析结果由 [`cache`] 复用，同一文件连续调用不必反复解压。

mod cache;
mod convert;
mod read;
mod spec;
mod write;

#[cfg(test)]
mod tests;

use om_core::{Document, DocumentEditor, TopicId};
use om_io::Container;
use serde_json::Value;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// 工具清单：第一次 `tools/list` 时构建，之后直接复用，避免每帧重建 12 份 schema。
static SPECS: OnceLock<Value> = OnceLock::new();

pub fn specs() -> &'static Value {
    SPECS.get_or_init(spec::build)
}

/// 工具错误分两类：
/// - [`ToolError::Invalid`] 参数本身有问题（缺字段、类型不对），按 JSON-RPC 回 `-32602`；
/// - [`ToolError::Failed`] 参数没问题、但执行失败（文件不存在、格式不支持、口令错），
///   按 MCP 约定回 `result` + `isError: true`，让模型自己看到原因并纠正。
#[derive(Debug)]
pub enum ToolError {
    Invalid(String),
    Failed(String),
}

impl ToolError {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self::Invalid(message.into())
    }

    pub(crate) fn failed(message: impl Into<String>) -> Self {
        Self::Failed(message.into())
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Invalid(message) | Self::Failed(message) => message,
        }
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

/// 工具内部大量 `format!` 出来的失败信息默认按「执行失败」上报。
impl From<String> for ToolError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

impl From<&str> for ToolError {
    fn from(message: &str) -> Self {
        Self::Failed(message.to_owned())
    }
}

/// 分发一次 `tools/call`。返回的字符串直接作为 `content[0].text`。
pub fn call(name: &str, args: &Value) -> Result<String, ToolError> {
    match name {
        "openmind_outline" => read::outline(args),
        "openmind_search" => read::search(args),
        "openmind_read_node" => read::read_node(args),
        "openmind_info" => read::info(args),
        "openmind_create" => write::create(args),
        "openmind_build_tree" => write::build_tree(args),
        "openmind_add_node" => write::add_node(args),
        "openmind_update_node" => write::update_node(args),
        "openmind_move_node" => write::move_node(args),
        "openmind_delete_node" => write::delete_node(args),
        "openmind_import" => convert::import(args),
        "openmind_export" => convert::export(args),
        other => Err(ToolError::invalid(format!("未知工具: {other}"))),
    }
}

/// `tools/list` 里的工具名，供自检与文档校验使用。
pub fn tool_names() -> Vec<String> {
    specs()
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool.get("name").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// 最近读写过的文档，供 `resources/list` 暴露给客户端。
pub fn recent_paths() -> Vec<PathBuf> {
    cache::recent_paths()
}

/// 给 `resources/read` 用：按路径读文档全文（加密文档在 resources 里不列，读时报错）。
pub fn load_for_resource(path: &Path) -> Result<std::sync::Arc<Document>, String> {
    cache::load(path, None)
        .map(|cached| cached.document)
        .map_err(|error| error.message().to_owned())
}

// ---------- 参数解析 ----------

pub(super) fn path_arg(args: &Value, key: &str) -> Result<PathBuf, ToolError> {
    let raw = args
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| ToolError::invalid(format!("缺少参数 {key}（文件路径）")))?;
    Ok(PathBuf::from(raw))
}

pub(super) fn text_arg(args: &Value, key: &str) -> Result<String, ToolError> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| ToolError::invalid(format!("缺少参数 {key}（文本）")))
}

pub(super) fn opt_text(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// 可选口令：空白串按「没给」处理，避免客户端塞空字段导致误判加密。
pub(super) fn opt_password(args: &Value) -> Option<String> {
    opt_text(args, "password").filter(|password| !password.trim().is_empty())
}

pub(super) fn topic_id(
    document: &Document,
    args: &Value,
    key: &str,
    fallback: Option<TopicId>,
) -> Result<TopicId, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => {
            fallback.ok_or_else(|| ToolError::invalid(format!("缺少参数 {key}（节点 id）")))
        }
        Some(Value::Number(number)) => number
            .as_u64()
            .map(TopicId)
            .ok_or_else(|| ToolError::invalid(format!("{key} 需要正整数"))),
        Some(Value::String(text)) => {
            let text = text.trim();
            if text.is_empty() || text.eq_ignore_ascii_case("root") {
                Ok(document.root())
            } else {
                text.trim_start_matches('#')
                    .parse::<u64>()
                    .map(TopicId)
                    .map_err(|_| ToolError::invalid(format!("无法解析 {key}: {text}")))
            }
        }
        _ => Err(ToolError::invalid(format!("{key} 需要整数或字符串"))),
    }
}

// ---------- 文件读写 ----------

/// 打开一份可编辑的文档，连同它的容器类型（写回时要按原容器加密）。
pub(super) fn open_editor(
    path: &Path,
    password: Option<&str>,
) -> Result<(DocumentEditor, Container), ToolError> {
    let cached = cache::load(path, password)?;
    let editor = DocumentEditor::from_document((*cached.document).clone());
    Ok((editor, cached.container))
}

/// 原子写盘 + 回填缓存，返回给人看的一句话。
pub(super) fn save(
    path: &Path,
    editor: &DocumentEditor,
    container: Container,
    password: Option<&str>,
) -> Result<String, ToolError> {
    let report = match container {
        Container::Encrypted => {
            let password = password.ok_or_else(|| {
                ToolError::failed(format!(
                    "{} 是加密文档，写回必须带 password 参数",
                    path.display()
                ))
            })?;
            om_io::save_document_encrypted(path, editor.document(), password)
        }
        _ => om_io::save_document(path, editor.document()),
    }
    .map_err(|error| ToolError::failed(format!("写入失败 {}: {error}", path.display())))?;
    cache::refresh(path, editor.document(), report.container, password);
    Ok(format!(
        "已写入 {}（{} 个节点，{} 字节）",
        report.path.display(),
        report.topic_count,
        report.bytes
    ))
}

// ---------- 跨进程写锁 ----------

/// 同一份文档同一时刻只允许一个 MCP 调用改：两个客户端并行写会互相覆盖。
/// 锁是文档旁边的一个 `.lock` 文件，`create_new` 保证原子；进程崩溃后残留的
/// 陈旧锁（超过 60 秒没动）会被接管。
pub(super) struct WriteLock {
    path: PathBuf,
}

impl WriteLock {
    pub(super) fn acquire(target: &Path) -> Result<Self, ToolError> {
        let lock_path = target.with_extension("omd.lock");
        for attempt in 0..2 {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut file) => {
                    let _ = writeln!(
                        file,
                        "pid={} at={}",
                        std::process::id(),
                        std::time::SystemTime::now()
                            .duration_since(std::time::SystemTime::UNIX_EPOCH)
                            .map(|elapsed| elapsed.as_secs())
                            .unwrap_or(0)
                    );
                    return Ok(Self { path: lock_path });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = std::fs::metadata(&lock_path)
                        .and_then(|meta| meta.modified())
                        .ok()
                        .and_then(|modified| modified.elapsed().ok())
                        .map(|age| age.as_secs() > 60)
                        .unwrap_or(false);
                    if stale && attempt == 0 {
                        let _ = std::fs::remove_file(&lock_path);
                        continue;
                    }
                    return Err(ToolError::failed(format!(
                        "{} 正在被另一个进程写（{} 存在）。等它写完再试，或确认没有进程在写后删掉这个锁文件",
                        target.display(),
                        lock_path.display()
                    )));
                }
                Err(error) => {
                    return Err(ToolError::failed(format!(
                        "无法创建写锁 {}: {error}",
                        lock_path.display()
                    )))
                }
            }
        }
        Err(ToolError::failed(format!(
            "无法获得写锁 {}",
            target.display()
        )))
    }
}

impl Drop for WriteLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
