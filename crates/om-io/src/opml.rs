//! OPML 2.0 导入导出：`<outline text>` 的层级直接映射到节点层级。

use crate::interop::{absorb_extras, into_document, notes_with_extras, one_line, RawNode};
use crate::xml::{escape_xml, find_tag_end, parse_attributes};
use crate::IoError;
use om_core::{Document, TopicId};
use std::fs;
use std::path::Path;
/// 导出 OPML 到文件。
pub fn export_opml_file(path: impl AsRef<Path>, document: &Document) -> Result<(), IoError> {
    fs::write(path, export_opml(document))?;
    Ok(())
}
// -------------------------------------------------------------------- OPML

/// 导出 OPML 2.0：根与子节点都是 `<outline text="...">`，叶子自闭合。
pub fn export_opml(document: &Document) -> String {
    let mut out =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n");
    out.push_str("  <head>\n");
    let title = document
        .topic(document.root())
        .map(|topic| one_line(&topic.title))
        .unwrap_or_default();
    out.push_str(&format!("    <title>{}</title>\n", escape_xml(&title)));
    out.push_str("  </head>\n  <body>\n");
    write_opml_node(document, document.root(), 2, &mut out);
    // 自由主题在 OPML 里作为额外的顶级大纲项，导入时会并到根节点下
    for topic in document.floating_roots() {
        write_opml_node(document, topic.id, 2, &mut out);
    }
    out.push_str("  </body>\n</opml>\n");
    out
}

fn write_opml_node(document: &Document, id: TopicId, depth: usize, out: &mut String) {
    let Some(topic) = document.topic(id) else {
        return;
    };
    let indent = "  ".repeat(depth);
    let title = escape_xml(&one_line(&topic.title));
    let mut attributes = format!("text=\"{title}\"");
    // 清单与表格没有 OPML 原生位，接到 _note 尾部（导入端 `absorb_extras` 再拆开）
    let notes = notes_with_extras(&topic.notes, &topic.checklist, topic.table.as_ref());
    if !notes.trim().is_empty() {
        // 属性里不能直接放换行，按 XML 字符引用写出
        let notes = escape_xml(&notes).replace('\n', "&#10;");
        attributes.push_str(&format!(" _note=\"{notes}\""));
    }
    if let Some(link) = topic.hyperlink.as_deref().map(str::trim) {
        if !link.is_empty() {
            attributes.push_str(&format!(" url=\"{}\"", escape_xml(link)));
        }
    }
    if topic.children.is_empty() {
        out.push_str(&format!("{indent}<outline {attributes}/>\n"));
    } else {
        out.push_str(&format!("{indent}<outline {attributes}>\n"));
        for child in &topic.children {
            write_opml_node(document, *child, depth + 1, out);
        }
        out.push_str(&format!("{indent}</outline>\n"));
    }
}

/// 解析 OPML。多个顶级 `<outline>` 在单根模型下并到根节点的子级。
pub fn import_opml(text: &str) -> Result<Document, IoError> {
    let mut root: Option<RawNode> = None;
    let mut stack: Vec<RawNode> = Vec::new();
    let mut cursor = 0usize;

    while let Some(offset) = text[cursor..].find('<') {
        let start = cursor + offset;
        let Some(end) = find_tag_end(text, start) else {
            break;
        };
        let inner = &text[start + 1..end];
        cursor = end + 1;

        if inner.starts_with('?') || inner.starts_with('!') {
            continue;
        }
        let closing = inner.starts_with('/');
        let body = inner.trim_start_matches('/').trim();
        let self_closing = body.ends_with('/');
        let body = body.trim_end_matches('/').trim();
        let name_end = body.find(char::is_whitespace).unwrap_or(body.len());
        if !body[..name_end].eq_ignore_ascii_case("outline") {
            continue;
        }

        if closing {
            if let Some(node) = stack.pop() {
                push_opml_node(&mut root, &mut stack, node);
            }
            continue;
        }

        let attributes = parse_attributes(&body[name_end..]);
        let title = attributes
            .iter()
            .find(|(key, _)| key == "text")
            .or_else(|| attributes.iter().find(|(key, _)| key == "title"))
            .map(|(_, value)| value.clone())
            .unwrap_or_default();
        let node = RawNode {
            title,
            notes: attributes
                .iter()
                .find(|(key, _)| key == "_note" || key == "note")
                .map(|(_, value)| value.clone())
                .unwrap_or_default(),
            hyperlink: attributes
                .iter()
                .find(|(key, _)| key == "url" || key == "htmlurl")
                .map(|(_, value)| value.trim().to_owned())
                .filter(|link| !link.is_empty()),
            ..RawNode::default()
        };
        let mut node = node;
        absorb_extras(&mut node);
        if self_closing {
            push_opml_node(&mut root, &mut stack, node);
        } else {
            stack.push(node);
        }
    }

    while let Some(node) = stack.pop() {
        push_opml_node(&mut root, &mut stack, node);
    }
    let root = root.ok_or_else(|| IoError::InvalidDocument("opml has no outline".to_owned()))?;
    into_document(root)
}

fn push_opml_node(root: &mut Option<RawNode>, stack: &mut [RawNode], node: RawNode) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(node);
    } else if let Some(root_node) = root.as_mut() {
        root_node.children.push(node);
    } else {
        *root = Some(node);
    }
}
