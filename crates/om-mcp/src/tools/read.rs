//! 只读工具：大纲、搜索、单节点详情、文档概况。全部走 [`super::cache`]，连续调用不重复解析。

use super::{cache, opt_password, path_arg, text_arg, topic_id, ToolError};
use om_core::{Document, Topic, TopicId};
use serde_json::{json, Value};
use std::fmt::Write as _;

pub(crate) fn outline(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let password = opt_password(args);
    let cached = cache::load(&path, password.as_deref())?;
    let document = cached.document.as_ref();
    let max_depth = args
        .get("max_depth")
        .and_then(Value::as_u64)
        .unwrap_or(4)
        .clamp(1, 32) as usize;
    let include_notes = args
        .get("include_notes")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    // 一节点约 40 字节，封顶按 4000 个预留，避免被离谱的截断上限撑爆
    let mut output = String::with_capacity(document.topic_count().min(4000) * 40 + 64);
    let _ = writeln!(
        output,
        "文档：{}\n根节点 #{:<4} {}（共 {} 个节点）\n",
        path.display(),
        document.root().0,
        display_title(document.topic(document.root())),
        document.topic_count()
    );
    render_tree(
        document,
        document.root(),
        0,
        max_depth,
        include_notes,
        &mut output,
    );
    Ok(output)
}

fn indent(output: &mut String, depth: usize) {
    for _ in 0..depth {
        output.push_str("  ");
    }
}

fn render_tree(
    document: &Document,
    id: TopicId,
    depth: usize,
    max_depth: usize,
    include_notes: bool,
    output: &mut String,
) {
    let Some(topic) = document.topic(id) else {
        return;
    };
    indent(output, depth);
    let _ = write!(output, "- #{} {}", topic.id.0, display_title(Some(topic)));
    if !topic.markers.is_empty() {
        let _ = write!(output, " ⟨{}⟩", topic.markers.join(","));
    }
    if topic.priority > 0 {
        let _ = write!(output, " (P{})", topic.priority);
    }
    if topic.progress > 0 {
        let _ = write!(output, " ({}%)", topic.progress.min(100));
    }
    output.push('\n');
    if include_notes && !topic.notes.trim().is_empty() {
        indent(output, depth + 1);
        output.push_str("备注: ");
        for character in topic.notes.chars().take(120) {
            output.push(if character == '\n' { ' ' } else { character });
        }
        output.push('\n');
    }
    if depth + 1 >= max_depth {
        if !topic.children.is_empty() {
            indent(output, depth);
            let _ = writeln!(
                output,
                "    …（另有 {} 个子节点未展开）",
                topic.children.len()
            );
        }
        return;
    }
    for child in &topic.children {
        render_tree(
            document,
            *child,
            depth + 1,
            max_depth,
            include_notes,
            output,
        );
    }
}

fn display_title(topic: Option<&Topic>) -> String {
    match topic {
        Some(topic) if !topic.title.trim().is_empty() => topic.title.clone(),
        _ => "（无标题）".to_owned(),
    }
}

fn path_of(document: &Document, id: TopicId) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut current = document.topic(id);
    while let Some(topic) = current {
        parts.push(display_title(Some(topic)));
        current = topic.parent.and_then(|parent| document.topic(parent));
    }
    parts.reverse();
    parts.join(" / ")
}

/// 字节级的大小写不敏感包含判断。
///
/// 不用 `to_lowercase()`：20k 文档搜一次要为此分配几十兆临时字符串。这里只对 ASCII
/// 做折叠比较，其余字节（包括中文多字节）按原样比，中文命中照样成立。
pub(super) fn contains_fold(haystack: &str, needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    let bytes = haystack.as_bytes();
    if bytes.len() < needle.len() {
        return false;
    }
    bytes.windows(needle.len()).any(|window| {
        window
            .iter()
            .zip(needle)
            .all(|(left, right)| left.eq_ignore_ascii_case(right))
    })
}

pub(crate) fn search(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let password = opt_password(args);
    let cached = cache::load(&path, password.as_deref())?;
    let document = cached.document.as_ref();
    let query = text_arg(args, "query")?;
    let needle = query.as_bytes();
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(20)
        .clamp(1, 200) as usize;
    let mut hits: Vec<String> = Vec::new();
    for topic in document.topics() {
        let title_hit = contains_fold(&topic.title, needle);
        let notes_hit = if title_hit {
            false
        } else {
            contains_fold(&topic.notes, needle)
        };
        if !title_hit && !notes_hit {
            continue;
        }
        let snippet = if title_hit {
            topic.title.clone()
        } else {
            let mut snippet = String::new();
            for character in topic.notes.chars().take(80) {
                snippet.push(if character == '\n' { ' ' } else { character });
            }
            snippet
        };
        hits.push(format!(
            "#{}  [{}]  {}\n      路径：{}",
            topic.id.0,
            if title_hit { "标题" } else { "备注" },
            snippet,
            path_of(document, topic.id)
        ));
        if hits.len() >= limit {
            break;
        }
    }
    Ok(if hits.is_empty() {
        format!("没有命中「{query}」。")
    } else {
        format!(
            "命中 {} 条（关键词「{query}」）：\n\n{}",
            hits.len(),
            hits.join("\n\n")
        )
    })
}

pub(crate) fn read_node(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let password = opt_password(args);
    let cached = cache::load(&path, password.as_deref())?;
    let document = cached.document.as_ref();
    let id = topic_id(document, args, "node_id", None)?;
    let topic = document
        .topic(id)
        .ok_or_else(|| ToolError::failed(format!("节点 #{} 不存在", id.0)))?;
    let detail = json!({
        "id": topic.id.0,
        "title": topic.title,
        "path": path_of(document, topic.id),
        "parent": topic.parent.map(|parent| parent.0),
        "children": topic.children.iter().map(|child| child.0).collect::<Vec<u64>>(),
        "notes": topic.notes,
        "labels": topic.labels,
        "markers": topic.markers,
        "icons": topic.icons,
        "hyperlink": topic.hyperlink,
        "formula": topic.formula,
        "priority": topic.priority,
        "progress": topic.progress,
        "due": topic.due,
        "start": topic.start,
        "milestone": topic.milestone,
        "collapsed": topic.collapsed,
        "has_image": topic.image.is_some(),
        "attachments": topic.attachments.len(),
        "checklist": topic.checklist.len(),
        "bookmarked": document.bookmarks().contains(&topic.id)
    });
    serde_json::to_string_pretty(&detail).map_err(|error| ToolError::failed(error.to_string()))
}

fn max_depth_of(document: &Document, id: TopicId) -> usize {
    let Some(topic) = document.topic(id) else {
        return 0;
    };
    let mut deepest = 0;
    for child in &topic.children {
        deepest = deepest.max(max_depth_of(document, *child));
    }
    deepest + 1
}

pub(crate) fn info(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let password = opt_password(args);
    let cached = cache::load(&path, password.as_deref())?;
    let document = cached.document.as_ref();
    let bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
    let detail = json!({
        "path": path.display().to_string(),
        "root_title": display_title(document.topic(document.root())),
        "root_id": document.root().0,
        "topics": document.topic_count(),
        "max_depth": max_depth_of(document, document.root()),
        "floating_topics": document.floating_roots().count(),
        "bookmarks": document.bookmarks().len(),
        "relationships": document.relationships().len(),
        "boundaries": document.boundaries().len(),
        "summaries": document.summaries().len(),
        "bytes": bytes,
        "container": format!("{:?}", cached.container),
        "log": crate::log::location()
    });
    serde_json::to_string_pretty(&detail).map_err(|error| ToolError::failed(error.to_string()))
}
