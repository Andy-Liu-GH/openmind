//! 与外部大纲/思维导图格式互转（M07-05、M07-07、M07-08）。
//!
//! - Markdown：标题层级 ↔ 节点层级，超过 6 级退化为缩进列表；
//! - OPML：`<outline text>` 嵌套；
//! - XMind：读取 2020+ 的 `content.json`，旧版 `content.xml` 按 XML 解析，
//!   尽力映射标题、层级与折叠状态，样式不承诺还原；
//! - FreeMind：`.mm/.mmd` 的 `<map><node TEXT>` 嵌套，`FOLDED` 映射折叠状态。
//!
//! 导入结果总是完整文档（单根、可达、`next_id` 已修复），调用方可以直接接管。

pub use crate::freemind::*;
use crate::markdown::import_markdown;
pub use crate::markdown::{export_markdown, export_markdown_file};
pub use crate::opml::*;
pub use crate::xmind::*;

use om_core::{BinaryAsset, CheckItem, Document, DocumentEditor, Table, TopicId};
use std::fs;
use std::path::Path;

use super::{validate, IoError};

/// 导入时的中间树：与 `Document` 解耦，便于先解析再统一建树。
#[derive(Clone, Debug, Default)]
pub(crate) struct RawNode {
    pub(crate) title: String,
    pub(crate) collapsed: bool,
    pub(crate) notes: String,
    pub(crate) speaker: String,
    pub(crate) priority: u8,
    pub(crate) due: Option<String>,
    pub(crate) progress: u8,
    pub(crate) labels: Vec<String>,
    pub(crate) hyperlink: Option<String>,
    /// 检查清单与表格（批12/13）：外部格式能表达的尽量带出去再带回来
    pub(crate) checklist: Vec<CheckItem>,
    pub(crate) table: Option<Table>,
    /// 内嵌图片（批33）：XMind 2020 的 `image` 字段与 `resources/` 里的原图
    pub(crate) image: Option<BinaryAsset>,
    /// 附件（批43）：Markdown 的 `data:` 下载链接能带回原始字节
    pub(crate) attachments: Vec<BinaryAsset>,
    pub(crate) children: Vec<RawNode>,
}

pub(crate) fn into_document(root: RawNode) -> Result<Document, IoError> {
    let mut editor = DocumentEditor::new(root.title.clone());
    let root_id = editor.document().root();
    for child in &root.children {
        insert_raw(&mut editor, root_id, child);
    }
    apply_raw_fields(&mut editor, root_id, &root);
    let mut document = editor.document().clone();
    document.repair_next_id();
    validate(&document)?;
    Ok(document)
}

/// 把中间节点里的备注、讲稿与任务字段写回文档。
pub(crate) fn apply_raw_fields(editor: &mut DocumentEditor, id: TopicId, node: &RawNode) {
    if node.collapsed {
        let _ = editor.set_collapsed(id, true);
    }
    if !node.notes.trim().is_empty() {
        let _ = editor.set_notes(id, node.notes.clone());
    }
    if !node.speaker.trim().is_empty() {
        let _ = editor.set_speaker_notes(id, node.speaker.clone());
    }
    if node.priority > 0 {
        let _ = editor.set_priority(id, node.priority.min(3));
    }
    if node
        .due
        .as_deref()
        .is_some_and(|due| !due.trim().is_empty())
    {
        let _ = editor.set_due(id, node.due.clone());
    }
    if node.progress > 0 {
        let _ = editor.set_progress(id, node.progress.min(100));
    }
    if !node.labels.is_empty() {
        let _ = editor.set_labels(id, node.labels.clone());
    }
    if !node.checklist.is_empty() {
        let _ = editor.set_checklist(id, node.checklist.clone());
    }
    if let Some(table) = node.table.as_ref().filter(|table| !table.is_empty()) {
        let _ = editor.set_table(id, Some(table.clone()));
    }
    if let Some(image) = node.image.as_ref() {
        let _ = editor.set_image(id, Some(image.clone()));
    }
    if !node.attachments.is_empty() {
        let _ = editor.set_attachments(id, node.attachments.clone());
    }
    if node
        .hyperlink
        .as_deref()
        .is_some_and(|link| !link.trim().is_empty())
    {
        let _ = editor.set_hyperlink(id, node.hyperlink.clone());
    }
}

fn insert_raw(editor: &mut DocumentEditor, parent: TopicId, node: &RawNode) {
    // 中间树来自解析器，父子关系自洽；插入失败只可能是父节点不存在。
    let Ok(id) = editor.insert_topic(parent, node.title.clone()) else {
        return;
    };
    for child in &node.children {
        insert_raw(editor, id, child);
    }
    apply_raw_fields(editor, id, node);
}

/// 按扩展名导入。支持 `.md/.markdown`、`.opml`、`.xmind`、`.mm/.mmd`。
pub fn import_document(path: impl AsRef<Path>) -> Result<Document, IoError> {
    let path = path.as_ref();
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    match extension.as_str() {
        "md" | "markdown" => import_markdown(&fs::read_to_string(path)?),
        "opml" => import_opml(&fs::read_to_string(path)?),
        "xmind" => import_xmind(path),
        "mm" | "mmd" => import_freemind(&fs::read_to_string(path)?),
        other => Err(IoError::InvalidDocument(format!(
            "unsupported import format .{other}"
        ))),
    }
}

/// 标题里的换行在单行格式里没有意义，统一折成空格。
pub(crate) fn one_line(title: &str) -> String {
    title.lines().collect::<Vec<_>>().join(" ")
}

/// OPML / FreeMind / XMind 没有清单和表格的原生结构，统一把它们接到备注尾部：
///
/// ```text
/// 原来的备注
///
/// 清单：
/// ☑ 已完成项
/// ☐ 待办项
///
/// 表格：
/// 阶段 | 里程碑
/// 布局 | 11.90
/// ```
///
/// 段头是带全角冒号的固定字样，`split_extras` 按行精确识别，不会误吞普通备注。
pub(crate) const CHECK_SECTION: &str = "清单：";
pub(crate) const TABLE_SECTION: &str = "表格：";

pub(crate) fn notes_with_extras(
    notes: &str,
    checklist: &[CheckItem],
    table: Option<&Table>,
) -> String {
    let mut out = notes.trim_end().to_owned();
    if !checklist.is_empty() {
        push_section(&mut out, CHECK_SECTION);
        for item in checklist {
            out.push_str(if item.done { "☑ " } else { "☐ " });
            out.push_str(&one_line(&item.text));
            out.push('\n');
        }
        out.pop();
    }
    if let Some(table) = table.filter(|table| !table.is_empty()) {
        push_section(&mut out, TABLE_SECTION);
        for row in &table.rows {
            out.push_str(
                &row.iter()
                    .map(|cell| one_line(cell))
                    .collect::<Vec<_>>()
                    .join(" | "),
            );
            out.push('\n');
        }
        out.pop();
    }
    out
}

/// 备注尾部追加一个段头（前面补空行，段头单独占一行）。
fn push_section(out: &mut String, header: &str) {
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(header);
    out.push('\n');
}

/// `notes_with_extras` 的逆过程：备注尾部的清单段与表格段拆出来。
/// 段内遇到不像清单/表格的行就退回备注，宁可少拆也不吞原文。
pub(crate) fn split_extras(raw: &str) -> (String, Vec<CheckItem>, Option<Table>) {
    let mut notes: Vec<&str> = Vec::new();
    let mut checklist: Vec<CheckItem> = Vec::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut section = 0u8;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed == CHECK_SECTION {
            section = 1;
            continue;
        }
        if trimmed == TABLE_SECTION {
            section = 2;
            continue;
        }
        match section {
            1 => {
                if let Some(text) = trimmed.strip_prefix('☑') {
                    checklist.push(CheckItem {
                        text: text.trim().to_owned(),
                        done: true,
                    });
                } else if let Some(text) = trimmed.strip_prefix('☐') {
                    checklist.push(CheckItem {
                        text: text.trim().to_owned(),
                        done: false,
                    });
                } else {
                    section = 0;
                    notes.push(line);
                }
            }
            2 => {
                if trimmed.is_empty() {
                    section = 0;
                    notes.push(line);
                } else {
                    rows.push(
                        trimmed
                            .split('|')
                            .map(|cell| cell.trim().to_owned())
                            .collect(),
                    );
                }
            }
            _ => notes.push(line),
        }
    }
    while notes.last().is_some_and(|line| line.trim().is_empty()) {
        notes.pop();
    }
    let table = (!rows.is_empty()).then(|| Table::new(rows));
    (notes.join("\n"), checklist, table)
}

/// 导入端统一调用：把备注尾部的清单/表格段落回填到中间树。
pub(crate) fn absorb_extras(node: &mut RawNode) {
    if node.notes.is_empty() {
        return;
    }
    let (notes, checklist, table) = split_extras(&node.notes);
    node.notes = notes;
    if !checklist.is_empty() {
        node.checklist = checklist;
    }
    if table.is_some() {
        node.table = table;
    }
}
#[cfg(test)]
mod tests;
