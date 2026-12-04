//! FreeMind / Freeplane `.mm` 导入导出：TEXT 层级、FOLDED 折叠与 LINK 超链接。

use crate::interop::{absorb_extras, into_document, notes_with_extras, one_line, RawNode};
use crate::xml::{collapse_whitespace, descendants, escape_xml, local_name, parse_xml, XmlNode};
use crate::IoError;
use om_core::{Document, TopicId};
use std::fs;
use std::path::Path;
/// 导出 FreeMind `.mm`：与导入端互通的 TEXT / FOLDED / 备注节点。
pub fn export_freemind(document: &Document) -> String {
    let mut out =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<map version=\"1.0.1\">\n");
    write_freemind_node(document, document.root(), 1, &mut out);
    let floating = document.floating_roots().collect::<Vec<_>>();
    for topic in floating {
        write_freemind_node(document, topic.id, 1, &mut out);
    }
    out.push_str("</map>\n");
    out
}

/// 导出 FreeMind `.mm` 到文件。
pub fn export_freemind_file(path: impl AsRef<Path>, document: &Document) -> Result<(), IoError> {
    fs::write(path, export_freemind(document))?;
    Ok(())
}

fn write_freemind_node(document: &Document, id: TopicId, depth: usize, out: &mut String) {
    let Some(topic) = document.topic(id) else {
        return;
    };
    let indent = "  ".repeat(depth);
    let title = escape_xml(&one_line(&topic.title));
    out.push_str(&format!("{indent}<node TEXT=\"{title}\""));
    if topic.collapsed {
        out.push_str(" FOLDED=\"true\"");
    }
    if let Some(link) = topic.hyperlink.as_deref().map(str::trim) {
        if !link.is_empty() {
            out.push_str(&format!(" LINK=\"{}\"", escape_xml(link)));
        }
    }
    out.push_str(">\n");
    let notes = notes_with_extras(&topic.notes, &topic.checklist, topic.table.as_ref());
    if !notes.trim().is_empty() {
        // 一行一个 <p>：导入端按 <p> 之间补换行，行序不会被拆散
        let body: String = notes
            .lines()
            .map(|line| format!("<p>{}</p>", escape_xml(line)))
            .collect();
        out.push_str(&format!(
            "{indent}  <richcontent TYPE=\"NOTE\"><html><body>{body}</body></html></richcontent>\n"
        ));
    }
    for child in &topic.children {
        write_freemind_node(document, *child, depth + 1, out);
    }
    out.push_str(&format!("{indent}</node>\n"));
}

// ---------------------------------------------------------------- FreeMind

/// 导入 FreeMind / Freeplane 的 `.mm`（以及部分工具的 `.mmd`）。
///
/// 只取 `<node TEXT>` 的层级结构、`FOLDED` 折叠状态与 `LINK` 超链接，
/// 富文本（`<richcontent>`）与样式按纯文本标题处理。
pub fn import_freemind(text: &str) -> Result<Document, IoError> {
    let xml = parse_xml(text)?;
    let map = if local_name(&xml.name) == "map" {
        &xml
    } else {
        descendants(&xml, "map")
            .into_iter()
            .next()
            .ok_or_else(|| IoError::InvalidDocument("freemind has no map".to_owned()))?
    };
    let roots: Vec<&XmlNode> = map
        .children
        .iter()
        .filter(|child| local_name(&child.name) == "node")
        .collect();
    let root = match roots.split_first() {
        Some((first, rest)) => {
            let mut node = freemind_node(first);
            // 多个根节点（FreeMind 偶尔出现）合并到第一个根下面
            for extra in rest {
                node.children.push(freemind_node(extra));
            }
            node
        }
        None => RawNode {
            title: "思维导图".to_owned(),
            ..RawNode::default()
        },
    };
    into_document(root)
}

fn freemind_node(node: &XmlNode) -> RawNode {
    let title = node
        .attributes
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("text"))
        .map(|(_, value)| collapse_whitespace(value))
        .unwrap_or_default();
    let collapsed = node.attributes.iter().any(|(key, value)| {
        key.eq_ignore_ascii_case("folded") && value.eq_ignore_ascii_case("true")
    });
    // 备注放在 <richcontent TYPE="NOTE"> 里，按 HTML 文本节点收集
    let notes = node
        .children
        .iter()
        .find(|child| {
            local_name(&child.name) == "richcontent"
                && child.attributes.iter().any(|(key, value)| {
                    key.eq_ignore_ascii_case("type") && value.eq_ignore_ascii_case("NOTE")
                })
        })
        .map(|content| collect_xml_text(content).trim().to_owned())
        .unwrap_or_default();
    let children = node
        .children
        .iter()
        .filter(|child| local_name(&child.name) == "node")
        .map(freemind_node)
        .collect();
    let hyperlink = node
        .attributes
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("link"))
        .map(|(_, value)| value.trim().to_owned())
        .filter(|link| !link.is_empty());
    let mut node = RawNode {
        title,
        collapsed,
        notes,
        hyperlink,
        children,
        ..RawNode::default()
    };
    absorb_extras(&mut node);
    node
}
/// 递归拼接 XML 元素的文本：`<br>` 视为换行，`<p>` 之间补换行。
fn collect_xml_text(node: &XmlNode) -> String {
    let mut out = String::new();
    if !node.text.is_empty() {
        out.push_str(&node.text);
    }
    for child in &node.children {
        match local_name(&child.name) {
            "br" => out.push('\n'),
            "p" => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out.push_str(&collect_xml_text(child));
            }
            _ => out.push_str(&collect_xml_text(child)),
        }
    }
    out
}
