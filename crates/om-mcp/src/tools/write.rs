//! 写入工具：新建、整树写入、增删改挪。每个工具都是「拿写锁 → 读 → 改 → 原子写回」。

use super::{
    open_editor, opt_password, opt_text, path_arg, save, text_arg, topic_id, ToolError, WriteLock,
};
use om_core::{DocumentEditor, EditOp, TopicId};
use om_io::Container;
use serde_json::Value;

/// 打开要改的文档；不存在时按参数新建一个（给了 password 就直接建成加密容器）。
fn editor_for(
    args: &Value,
    path: &std::path::Path,
    password: Option<&str>,
) -> Result<(DocumentEditor, Container), ToolError> {
    if path.exists() {
        return open_editor(path, password);
    }
    let title = opt_text(args, "title")
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| "新建思维导图".to_owned());
    let container = if password.is_some() {
        Container::Encrypted
    } else {
        Container::Omind
    };
    Ok((DocumentEditor::new(title), container))
}

pub(crate) fn create(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    if path.exists() {
        return Err(ToolError::failed(format!(
            "{} 已存在；换个路径，或先用 openmind_outline 看看内容",
            path.display()
        )));
    }
    let password = opt_password(args);
    let _lock = WriteLock::acquire(&path)?;
    let (editor, container) = editor_for(args, &path, password.as_deref())?;
    save(&path, &editor, container, password.as_deref())
}

pub(crate) fn build_tree(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let items = args
        .get("children")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| ToolError::invalid("缺少参数 children（子节点数组）"))?;
    let password = opt_password(args);
    let _lock = WriteLock::acquire(&path)?;
    let (mut editor, container) = editor_for(args, &path, password.as_deref())?;
    let parent = topic_id(
        editor.document(),
        args,
        "parent_id",
        Some(editor.document().root()),
    )?;
    let created = build_children(&mut editor, parent, &items)?;
    let report = save(&path, &editor, container, password.as_deref())?;
    Ok(format!(
        "在 #{} 下新建 {} 棵子树（顶层 {} 个节点）。{report}",
        parent.0,
        count_items(&items),
        created.len()
    ))
}

fn count_items(items: &[Value]) -> usize {
    items
        .iter()
        .map(|item| {
            1 + item
                .get("children")
                .and_then(Value::as_array)
                .map(|children| count_items(children))
                .unwrap_or(0)
        })
        .sum()
}

fn build_children(
    editor: &mut DocumentEditor,
    parent: TopicId,
    items: &[Value],
) -> Result<Vec<TopicId>, ToolError> {
    let mut created: Vec<TopicId> = Vec::new();
    for item in items {
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .ok_or_else(|| ToolError::invalid("children 里每一项都要有非空 title"))?;
        let id = editor
            .insert_topic(parent, title)
            .map_err(|error| format!("建节点失败: {error}"))?;
        if let Some(notes) = item.get("notes").and_then(Value::as_str) {
            if !notes.trim().is_empty() {
                let old = editor
                    .document()
                    .topic(id)
                    .map(|topic| topic.notes.clone())
                    .unwrap_or_default();
                editor
                    .execute(EditOp::SetNotes {
                        id,
                        old,
                        new: notes.to_owned(),
                    })
                    .map_err(|error| format!("写备注失败: {error}"))?;
            }
        }
        created.push(id);
        if let Some(children) = item.get("children").and_then(Value::as_array) {
            build_children(editor, id, children)?;
        }
    }
    Ok(created)
}

fn set_notes_if_any(
    editor: &mut DocumentEditor,
    id: TopicId,
    notes: Option<&str>,
) -> Result<(), ToolError> {
    let Some(notes) = notes else {
        return Ok(());
    };
    let old = editor
        .document()
        .topic(id)
        .map(|topic| topic.notes.clone())
        .unwrap_or_default();
    if old == notes {
        return Ok(());
    }
    editor
        .execute(EditOp::SetNotes {
            id,
            old,
            new: notes.to_owned(),
        })
        .map_err(|error| ToolError::failed(format!("写备注失败: {error}")))
}

pub(crate) fn add_node(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let password = opt_password(args);
    let _lock = WriteLock::acquire(&path)?;
    let (mut editor, container) = editor_for(args, &path, password.as_deref())?;
    let parent = topic_id(
        editor.document(),
        args,
        "parent_id",
        Some(editor.document().root()),
    )?;
    let title = text_arg(args, "title")?;
    let id = editor
        .insert_topic(parent, title.trim())
        .map_err(|error| format!("建节点失败: {error}"))?;
    set_notes_if_any(&mut editor, id, args.get("notes").and_then(Value::as_str))?;
    if let Some(index) = args.get("index").and_then(Value::as_u64) {
        let siblings = editor
            .document()
            .topic(parent)
            .map(|topic| topic.children.len())
            .unwrap_or(1);
        let index = (index as usize).min(siblings.saturating_sub(1));
        editor
            .move_topic(id, parent, index)
            .map_err(|error| format!("调整位置失败: {error}"))?;
    }
    let report = save(&path, &editor, container, password.as_deref())?;
    Ok(format!("新建节点 #{}（{title}）。{report}", id.0))
}

pub(crate) fn update_node(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let password = opt_password(args);
    let _lock = WriteLock::acquire(&path)?;
    let (mut editor, container) = open_editor(&path, password.as_deref())?;
    let id = topic_id(editor.document(), args, "node_id", None)?;
    let (old_title, old_notes, old_labels, old_link, old_priority, old_progress, old_collapsed) = {
        let topic = editor
            .document()
            .topic(id)
            .ok_or_else(|| ToolError::failed(format!("节点 #{} 不存在", id.0)))?;
        (
            topic.title.clone(),
            topic.notes.clone(),
            topic.labels.clone(),
            topic.hyperlink.clone(),
            topic.priority,
            topic.progress,
            topic.collapsed,
        )
    };
    let mut ops: Vec<EditOp> = Vec::new();
    if let Some(title) = args.get("title").and_then(Value::as_str) {
        if title != old_title {
            ops.push(EditOp::SetTitle {
                id,
                old: old_title,
                new: title.to_owned(),
            });
        }
    }
    if let Some(notes) = args.get("notes").and_then(Value::as_str) {
        if notes != old_notes {
            ops.push(EditOp::SetNotes {
                id,
                old: old_notes,
                new: notes.to_owned(),
            });
        }
    }
    if let Some(labels) = args.get("labels").and_then(Value::as_array) {
        let new_labels: Vec<String> = labels
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        if new_labels != old_labels {
            ops.push(EditOp::SetLabels {
                id,
                old: old_labels,
                new: new_labels,
            });
        }
    }
    if let Some(link) = args.get("hyperlink").and_then(Value::as_str) {
        let new_link = if link.trim().is_empty() {
            None
        } else {
            Some(link.to_owned())
        };
        if new_link != old_link {
            ops.push(EditOp::SetHyperlink {
                id,
                old: old_link,
                new: new_link,
            });
        }
    }
    if let Some(priority) = args.get("priority").and_then(Value::as_u64) {
        let priority = priority.min(3) as u8;
        if priority != old_priority {
            ops.push(EditOp::SetPriority {
                id,
                old: old_priority,
                new: priority,
            });
        }
    }
    if let Some(progress) = args.get("progress").and_then(Value::as_u64) {
        let progress = progress.min(100) as u8;
        if progress != old_progress {
            ops.push(EditOp::SetProgress {
                id,
                old: old_progress,
                new: progress,
            });
        }
    }
    if let Some(collapsed) = args.get("collapsed").and_then(Value::as_bool) {
        if collapsed != old_collapsed {
            ops.push(EditOp::SetCollapsed {
                id,
                old: old_collapsed,
                new: collapsed,
            });
        }
    }
    if ops.is_empty() {
        return Ok(format!("节点 #{} 没有需要改的字段。", id.0));
    }
    let changed = ops.len();
    editor
        .execute_batch(ops)
        .map_err(|error| format!("写入失败: {error}"))?;
    let report = save(&path, &editor, container, password.as_deref())?;
    Ok(format!("节点 #{} 已更新 {changed} 个字段。{report}", id.0))
}

pub(crate) fn move_node(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let password = opt_password(args);
    let _lock = WriteLock::acquire(&path)?;
    let (mut editor, container) = open_editor(&path, password.as_deref())?;
    let id = topic_id(editor.document(), args, "node_id", None)?;
    let new_parent = topic_id(editor.document(), args, "new_parent_id", None)?;
    let index = match args.get("index").and_then(Value::as_u64) {
        Some(index) => index as usize,
        None => editor
            .document()
            .topic(new_parent)
            .map(|topic| topic.children.len())
            .ok_or_else(|| ToolError::failed(format!("新父节点 #{} 不存在", new_parent.0)))?,
    };
    editor
        .move_topic(id, new_parent, index)
        .map_err(|error| format!("移动失败: {error}"))?;
    let report = save(&path, &editor, container, password.as_deref())?;
    Ok(format!(
        "节点 #{} 已移到 #{} 的第 {index} 位。{report}",
        id.0, new_parent.0
    ))
}

pub(crate) fn delete_node(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let password = opt_password(args);
    let _lock = WriteLock::acquire(&path)?;
    let (mut editor, container) = open_editor(&path, password.as_deref())?;
    let id = topic_id(editor.document(), args, "node_id", None)?;
    let children = editor
        .document()
        .topic(id)
        .map(|topic| topic.children.len())
        .unwrap_or(0);
    editor
        .delete_topic(id)
        .map_err(|error| format!("删除失败: {error}"))?;
    let report = save(&path, &editor, container, password.as_deref())?;
    Ok(format!(
        "节点 #{} 及其子树已删除（原下挂 {children} 个子节点）。{report}",
        id.0
    ))
}
