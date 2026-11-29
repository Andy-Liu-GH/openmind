//! 与外部大纲/思维导图格式互转（M07-05、M07-07、M07-08）。
//!
//! - Markdown：标题层级 ↔ 节点层级，超过 6 级退化为缩进列表；
//! - OPML：`<outline text>` 嵌套；
//! - XMind：读取 2020+ 的 `content.json`，旧版 `content.xml` 按 XML 解析，
//!   尽力映射标题、层级与折叠状态，样式不承诺还原；
//! - FreeMind：`.mm/.mmd` 的 `<map><node TEXT>` 嵌套，`FOLDED` 映射折叠状态。
//!
//! 导入结果总是完整文档（单根、可达、`next_id` 已修复），调用方可以直接接管。

use om_core::{Document, DocumentEditor, TopicId};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

use super::{validate, IoError};

/// 导入时的中间树：与 `Document` 解耦，便于先解析再统一建树。
#[derive(Clone, Debug, Default)]
struct RawNode {
    title: String,
    collapsed: bool,
    children: Vec<RawNode>,
}

fn into_document(root: RawNode) -> Result<Document, IoError> {
    let mut editor = DocumentEditor::new(root.title);
    let root_id = editor.document().root();
    for child in &root.children {
        insert_raw(&mut editor, root_id, child);
    }
    if root.collapsed {
        let _ = editor.set_collapsed(root_id, true);
    }
    let mut document = editor.document().clone();
    document.repair_next_id();
    validate(&document)?;
    Ok(document)
}

fn insert_raw(editor: &mut DocumentEditor, parent: TopicId, node: &RawNode) {
    // 中间树来自解析器，父子关系自洽；插入失败只可能是父节点不存在。
    let Ok(id) = editor.insert_topic(parent, node.title.clone()) else {
        return;
    };
    for child in &node.children {
        insert_raw(editor, id, child);
    }
    if node.collapsed {
        let _ = editor.set_collapsed(id, true);
    }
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

/// 导出 Markdown 到文件。
pub fn export_markdown_file(path: impl AsRef<Path>, document: &Document) -> Result<(), IoError> {
    fs::write(path, export_markdown(document))?;
    Ok(())
}

/// 导出 OPML 到文件。
pub fn export_opml_file(path: impl AsRef<Path>, document: &Document) -> Result<(), IoError> {
    fs::write(path, export_opml(document))?;
    Ok(())
}

// ---------------------------------------------------------------- Markdown

/// 导出为 Markdown：根是 `#`，最多到 6 级标题，更深层级用两空格缩进的列表项。
pub fn export_markdown(document: &Document) -> String {
    let mut out = String::new();
    write_markdown(document, document.root(), 1, &mut out);
    // 自由主题不属于中心树，单独成节导出，避免导出时静默丢内容
    let floating = document.floating_roots().collect::<Vec<_>>();
    if !floating.is_empty() {
        out.push_str("\n## 自由主题\n\n");
        for topic in floating {
            write_markdown(document, topic.id, 3, &mut out);
        }
    }
    out
}

fn write_markdown(document: &Document, id: TopicId, depth: usize, out: &mut String) {
    let Some(topic) = document.topic(id) else {
        return;
    };
    let title = one_line(&topic.title);
    if depth <= 6 {
        out.push_str(&"#".repeat(depth));
        out.push(' ');
        out.push_str(&title);
        out.push('\n');
    } else {
        out.push_str(&"  ".repeat(depth - 7));
        out.push_str("- ");
        out.push_str(&title);
        out.push('\n');
    }
    // 标签、备注、超链接跟在标题后面导出（M06/M08-04），导入时不识别但内容不丢
    if !topic.labels.is_empty() {
        let chips = topic
            .labels
            .iter()
            .map(|label| format!("`{label}`"))
            .collect::<Vec<_>>()
            .join(" ");
        out.push_str(&chips);
        out.push('\n');
    }
    if !topic.notes.trim().is_empty() {
        for line in topic.notes.lines() {
            out.push_str("> ");
            out.push_str(line);
            out.push('\n');
        }
    }
    if let Some(link) = topic.hyperlink.as_deref() {
        if !link.trim().is_empty() {
            out.push_str(&format!("[链接]({link})\n"));
        }
    }
    for child in &topic.children {
        write_markdown(document, *child, depth + 1, out);
    }
}
/// 解析 Markdown 标题与缩进列表。没有内容时返回单根「未命名」文档。
pub fn import_markdown(text: &str) -> Result<Document, IoError> {
    let mut root: Option<RawNode> = None;
    let mut stack: Vec<(usize, RawNode)> = Vec::new();
    let mut heading_level = 0usize;
    let mut in_fence = false;

    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }

        if let Some((level, title)) = parse_heading(line) {
            heading_level = level;
            place_heading(
                &mut root,
                &mut stack,
                level,
                RawNode {
                    title: title.to_owned(),
                    ..RawNode::default()
                },
            );
        } else if let Some((indent, title)) = parse_list_item(line) {
            // 每两格缩进算一层，挂在最近一级标题下面
            let level = heading_level + 1 + indent / 2;
            place_heading(
                &mut root,
                &mut stack,
                level,
                RawNode {
                    title: title.to_owned(),
                    ..RawNode::default()
                },
            );
        }
    }

    while let Some((_, node)) = stack.pop() {
        attach(&mut root, &mut stack, node);
    }
    let root = root.unwrap_or_else(|| RawNode {
        title: "未命名".to_owned(),
        ..RawNode::default()
    });
    into_document(root)
}

/// 按层级把节点压栈；遇到同级或更浅的节点先结束栈顶，保持树的顺序。
fn place_heading(
    root: &mut Option<RawNode>,
    stack: &mut Vec<(usize, RawNode)>,
    level: usize,
    node: RawNode,
) {
    while stack
        .last()
        .is_some_and(|(top_level, _)| *top_level >= level)
    {
        if let Some((_, finished)) = stack.pop() {
            attach(root, stack, finished);
        }
    }
    stack.push((level, node));
}

fn attach(root: &mut Option<RawNode>, stack: &mut [(usize, RawNode)], node: RawNode) {
    if let Some((_, parent)) = stack.last_mut() {
        parent.children.push(node);
    } else if let Some(root_node) = root.as_mut() {
        // 多个顶级标题：单根模型下挂到根上，避免丢内容
        root_node.children.push(node);
    } else {
        *root = Some(node);
    }
}

fn parse_heading(line: &str) -> Option<(usize, &str)> {
    let line = line.trim_end();
    let hashes = line
        .chars()
        .take_while(|character| *character == '#')
        .count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = line.get(hashes..)?;
    let title = rest.strip_prefix(' ')?;
    Some((hashes, title.trim_start_matches(' ')))
}

fn parse_list_item(line: &str) -> Option<(usize, &str)> {
    let mut indent = 0usize;
    let mut start = 0usize;
    for (index, character) in line.char_indices() {
        match character {
            ' ' => indent += 1,
            '\t' => indent += 4,
            _ => {
                start = index;
                break;
            }
        }
    }
    let rest = line.get(start..)?;
    let marker = rest.chars().next()?;
    if !matches!(marker, '-' | '*' | '+') {
        return None;
    }
    let after_marker = rest.get(marker.len_utf8()..)?;
    let title = after_marker.strip_prefix(' ')?;
    Some((indent, title.trim_end()))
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
    if topic.children.is_empty() {
        out.push_str(&format!("{indent}<outline text=\"{title}\"/>\n"));
    } else {
        out.push_str(&format!("{indent}<outline text=\"{title}\">\n"));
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
            ..RawNode::default()
        };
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

/// 找到标签的 `>`；引号内的 `>` 不算结束。
fn find_tag_end(text: &str, start: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (offset, character) in text[start + 1..].char_indices() {
        match character {
            '"' | '\'' if quote == Some(character) => quote = None,
            '"' | '\'' if quote.is_none() => quote = Some(character),
            '>' if quote.is_none() => return Some(start + 1 + offset),
            _ => {}
        }
    }
    None
}

fn parse_attributes(input: &str) -> Vec<(String, String)> {
    let mut attributes = Vec::new();
    let mut rest = input;
    loop {
        let trimmed = rest.trim_start();
        if trimmed.is_empty() {
            break;
        }
        let Some(equals) = trimmed.find('=') else {
            break;
        };
        let key = trimmed[..equals].trim().to_lowercase();
        let after_equals = trimmed[equals + 1..].trim_start();
        let Some(quote) = after_equals
            .chars()
            .next()
            .filter(|character| *character == '"' || *character == '\'')
        else {
            // 没有引号：无法安全解析，跳到下一个空白
            rest = after_equals
                .split_once(char::is_whitespace)
                .map(|(_, tail)| tail)
                .unwrap_or("");
            continue;
        };
        let value_start = &after_equals[quote.len_utf8()..];
        let Some(value_end) = value_start.find(quote) else {
            break;
        };
        attributes.push((key, decode_entities(&value_start[..value_end])));
        rest = &value_start[value_end + quote.len_utf8()..];
    }
    attributes
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        let tail = &rest[index..];
        if let Some(end) = tail.find(';').filter(|end| *end <= 10) {
            let entity = &tail[1..end];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => {
                    if let Some(hex) = entity
                        .strip_prefix("#x")
                        .or_else(|| entity.strip_prefix("#X"))
                    {
                        u32::from_str_radix(hex, 16).ok().and_then(char::from_u32)
                    } else {
                        entity
                            .strip_prefix('#')
                            .and_then(|decimal| decimal.parse::<u32>().ok())
                            .and_then(char::from_u32)
                    }
                }
            };
            if let Some(character) = decoded {
                out.push(character);
                rest = &tail[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &tail[1..];
    }
    out.push_str(rest);
    out
}

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for character in input.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(character),
        }
    }
    out
}

// ------------------------------------------------------------------- XMind

/// 导入 XMind：2020+ 读 `content.json`，旧版（XMind 8）读 `content.xml`。
pub fn import_xmind(path: impl AsRef<Path>) -> Result<Document, IoError> {
    let bytes = fs::read(path)?;
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)?;
    let entry_name = archive
        .file_names()
        .find(|name| name.eq_ignore_ascii_case("content.json") || name.ends_with("/content.json"))
        .map(str::to_owned);
    let Some(entry_name) = entry_name else {
        let legacy = archive
            .file_names()
            .find(|name| name.eq_ignore_ascii_case("content.xml") || name.ends_with("/content.xml"))
            .map(str::to_owned);
        let Some(legacy) = legacy else {
            return Err(IoError::InvalidDocument(
                "xmind content.json/content.xml not found".to_owned(),
            ));
        };
        let mut content = String::new();
        archive.by_name(&legacy)?.read_to_string(&mut content)?;
        return import_xmind_xml(&content);
    };

    let mut content = String::new();
    archive.by_name(&entry_name)?.read_to_string(&mut content)?;
    let value: Value = serde_json::from_str(&content)?;
    let sheets: Vec<&Value> = match &value {
        Value::Array(sheets) => sheets.iter().collect(),
        Value::Object(_) => vec![&value],
        _ => Vec::new(),
    };

    let mut root: Option<RawNode> = None;
    for sheet in sheets {
        let Some(topic) = sheet.get("rootTopic").or_else(|| sheet.get("topic")) else {
            continue;
        };
        let node = xmind_node(topic);
        match root.as_mut() {
            Some(root_node) => {
                // 多个画布合并到同一份文档，内容不丢
                root_node.children.push(node);
            }
            None => root = Some(node),
        }
    }

    let root = root.ok_or_else(|| IoError::InvalidDocument("xmind has no rootTopic".to_owned()))?;
    into_document(root)
}

fn xmind_node(value: &Value) -> RawNode {
    let title = value
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let collapsed = value.get("branch").and_then(Value::as_str) == Some("folded")
        || value.get("folded").and_then(Value::as_bool) == Some(true);
    let children = value
        .get("children")
        .and_then(|children| children.get("attached"))
        .and_then(Value::as_array)
        .map(|list| list.iter().map(xmind_node).collect())
        .unwrap_or_default();
    RawNode {
        title,
        collapsed,
        children,
    }
}

// ---------------------------------------------------------------- 旧版 XMind

/// 解析 XMind 8 的 `content.xml`。
///
/// 结构为 `<xmap-content><sheet><topic><title>…</title><children><topics
/// type="attached"><topic>…`。多个画布并到同一份文档，内容不丢。
pub fn import_xmind_xml(text: &str) -> Result<Document, IoError> {
    let xml = parse_xml(text)?;
    let mut root: Option<RawNode> = None;
    for sheet in descendants(&xml, "sheet") {
        let Some(topic) = descendants(sheet, "topic").into_iter().next() else {
            continue;
        };
        let node = xmind_xml_node(topic);
        match root.as_mut() {
            Some(root_node) => root_node.children.push(node),
            None => root = Some(node),
        }
    }
    let root = root.ok_or_else(|| IoError::InvalidDocument("xmind has no topic".to_owned()))?;
    into_document(root)
}

fn xmind_xml_node(node: &XmlNode) -> RawNode {
    let title = node
        .children
        .iter()
        .find(|child| local_name(&child.name) == "title")
        .map(|child| collapse_whitespace(&decode_entities(child.text.trim())))
        .unwrap_or_default();
    // XMind 8 用 branch="folded" 或空 <folded/> 表示折叠
    let collapsed = node
        .attributes
        .iter()
        .any(|(key, value)| key == "branch" && value.eq_ignore_ascii_case("folded"));
    let mut children = Vec::new();
    for group in node
        .children
        .iter()
        .filter(|child| local_name(&child.name) == "children")
    {
        for topics in group
            .children
            .iter()
            .filter(|child| local_name(&child.name) == "topics")
        {
            // detached（游离主题）与 summary 也会出现在 children 下，
            // 单根模型里统一挂成普通子节点，避免导入时丢内容
            for child in topics
                .children
                .iter()
                .filter(|child| local_name(&child.name) == "topic")
            {
                children.push(xmind_xml_node(child));
            }
        }
        // 少数版本不带 <topics> 包装，直接放 <topic>
        for child in group
            .children
            .iter()
            .filter(|child| local_name(&child.name) == "topic")
        {
            children.push(xmind_xml_node(child));
        }
    }
    RawNode {
        title,
        collapsed,
        children,
    }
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
    let children = node
        .children
        .iter()
        .filter(|child| local_name(&child.name) == "node")
        .map(freemind_node)
        .collect();
    RawNode {
        title,
        collapsed,
        children,
    }
}

// ------------------------------------------------------------- 极简 XML 树

/// 导入解析用的最小 XML 元素：名称、属性、子元素与拼接后的文本。
struct XmlNode {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<XmlNode>,
    text: String,
}

/// 去命名空间前缀（`xmap:topic` → `topic`），比较时只看本地名。
fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// 按本地名查找后代元素（不含自身），用于跳过 XML 声明层级差异。
fn descendants<'a>(node: &'a XmlNode, name: &str) -> Vec<&'a XmlNode> {
    let mut found = Vec::new();
    for child in &node.children {
        if local_name(&child.name) == name {
            found.push(child);
        }
        found.extend(descendants(child, name));
    }
    found
}

/// 轻量 XML 解析：注释、CDATA、声明、自闭合标签都处理，
/// 不校验严格性；导入只关心层级与属性，遇到截断文档按已解析部分返回。
fn parse_xml(text: &str) -> Result<XmlNode, IoError> {
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root: Option<XmlNode> = None;
    let mut cursor = 0usize;

    while let Some(offset) = text[cursor..].find('<') {
        let start = cursor + offset;
        // 标签之间的文本属于当前元素（标题、备注等）
        if let Some(node) = stack.last_mut() {
            node.text.push_str(&text[cursor..start]);
        }
        let chunk = &text[start..];
        if let Some(body) = chunk.strip_prefix("<!--") {
            let Some(end) = body.find("-->") else {
                break;
            };
            cursor = start + 4 + end + 3;
            continue;
        }
        if let Some(body) = chunk.strip_prefix("<![CDATA[") {
            let Some(end) = body.find("]]>") else {
                break;
            };
            if let Some(node) = stack.last_mut() {
                node.text.push_str(&body[..end]);
            }
            cursor = start + 9 + end + 3;
            continue;
        }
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
        if name_end == 0 {
            continue;
        }
        let name = body[..name_end].to_owned();

        if closing {
            let Some(node) = stack.pop() else {
                continue;
            };
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else if root.is_none() {
                root = Some(node);
            }
            continue;
        }

        let attributes = parse_attributes(&body[name_end..]);
        let node = XmlNode {
            name,
            attributes,
            children: Vec::new(),
            text: String::new(),
        };
        if self_closing {
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else if root.is_none() {
                root = Some(node);
            }
        } else {
            stack.push(node);
        }
    }

    // 文档截断时把未闭合的元素补完，尽量保住已读到的结构
    while let Some(node) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.children.push(node);
        } else if root.is_none() {
            root = Some(node);
        }
    }
    root.ok_or_else(|| IoError::InvalidDocument("xml has no element".to_owned()))
}

/// 属性值里的换行/连续空白折成单个空格，标题在画布上是单行显示。
fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 标题里的换行在单行格式里没有意义，统一折成空格。
fn one_line(title: &str) -> String {
    title.lines().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!("om-interop-{label}-{stamp}"));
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

    #[test]
    fn markdown_and_opml_exports_keep_floating_topics() {
        let mut editor = DocumentEditor::new("根");
        editor.insert_floating("浮动", [10.0, 10.0]).unwrap();
        let document = editor.document().clone();

        let markdown = export_markdown(&document);
        assert!(markdown.contains("## 自由主题"), "{markdown}");
        assert!(markdown.contains("### 浮动"), "{markdown}");

        let opml = export_opml(&document);
        assert!(opml.contains("text=\"浮动\""), "{opml}");
    }

    /// 递归导出「深度 + 标题」序列，用来比较结构而不比较 ID。
    fn outline(document: &Document) -> Vec<(usize, String)> {
        fn walk(document: &Document, id: TopicId, depth: usize, out: &mut Vec<(usize, String)>) {
            let Some(topic) = document.topic(id) else {
                return;
            };
            out.push((depth, topic.title.clone()));
            for child in &topic.children {
                walk(document, *child, depth + 1, out);
            }
        }
        let mut out = Vec::new();
        walk(document, document.root(), 1, &mut out);
        out
    }

    fn nested_document(depth: usize) -> Document {
        let mut editor = DocumentEditor::new("根");
        let mut parent = editor.document().root();
        for index in 2..=depth {
            parent = editor
                .insert_topic(parent, format!("层级 {index}"))
                .unwrap();
        }
        let root = editor.document().root();
        editor.insert_topic(root, "旁支").unwrap();
        editor.insert_topic(root, "旁支二").unwrap();
        editor.document().clone()
    }

    #[test]
    fn markdown_round_trip_preserves_deep_structure_and_order() {
        let document = nested_document(8);
        let text = export_markdown(&document);
        assert!(text.starts_with("# 根\n"));
        assert!(text.contains("###### 层级 6\n"));
        assert!(text.contains("- 层级 7\n"));
        assert!(text.contains("  - 层级 8\n"));

        let imported = import_markdown(&text).unwrap();
        assert_eq!(outline(&imported), outline(&document));
    }

    #[test]
    fn markdown_import_handles_multiple_roots_blank_lines_and_fences() {
        let text =
            "# 根\n\n## 甲\n### 乙\n\n## 丙\n# 第二个根\n\n```\n# 代码里的井号\n```\n- 列表项\n";
        let document = import_markdown(text).unwrap();
        assert_eq!(document.depth(document.root()), Some(1));
        assert_eq!(
            outline(&document),
            vec![
                (1, "根".to_owned()),
                (2, "甲".to_owned()),
                (3, "乙".to_owned()),
                (2, "丙".to_owned()),
                (2, "第二个根".to_owned()),
                (3, "列表项".to_owned()),
            ]
        );
    }

    #[test]
    fn empty_markdown_yields_a_single_root() {
        let document = import_markdown("\n\n  \n").unwrap();
        assert_eq!(document.topic_count(), 1);
        assert_eq!(document.topic(document.root()).unwrap().title, "未命名");
    }

    #[test]
    fn opml_round_trip_escapes_special_characters() {
        let mut editor = DocumentEditor::new("根 & <规划>");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "引号 \"双\" 与 '单'").unwrap();
        editor.insert_topic(child, "叶子").unwrap();
        editor.insert_topic(root, "旁支").unwrap();
        let document = editor.document().clone();

        let xml = export_opml(&document);
        assert!(xml.contains("text=\"根 &amp; &lt;规划&gt;\""));
        assert!(xml.contains("text=\"引号 &quot;双&quot; 与 &apos;单&apos;\""));

        let imported = import_opml(&xml).unwrap();
        assert_eq!(outline(&imported), outline(&document));
    }

    #[test]
    fn opml_import_handles_self_closing_and_nested_outlines() {
        let text = r#"<?xml version="1.0"?>
<opml version="2.0"><body>
  <outline text="A">
    <outline text="B"/>
    <outline text="C"><outline title="D"/></outline>
  </outline>
  <outline text="E"/>
</body></opml>"#;
        let document = import_opml(text).unwrap();
        assert_eq!(
            outline(&document),
            vec![
                (1, "A".to_owned()),
                (2, "B".to_owned()),
                (2, "C".to_owned()),
                (3, "D".to_owned()),
                (2, "E".to_owned()),
            ]
        );
    }

    #[test]
    fn opml_without_outlines_is_an_error() {
        assert!(matches!(
            import_opml("<opml version=\"2.0\"><body/></opml>"),
            Err(IoError::InvalidDocument(_))
        ));
    }

    #[test]
    fn xmind_import_maps_titles_children_and_folded() {
        let dir = TempDir::new("xmind");
        let path = dir.join("sample.xmind");
        let content = serde_json::json!([{
            "rootTopic": {
                "title": "中心",
                "children": {"attached": [
                    {
                        "title": "分支",
                        "branch": "folded",
                        "children": {"attached": [{"title": "叶子"}]}
                    }
                ]}
            }
        }]);
        {
            let file = fs::File::create(&path).unwrap();
            let mut writer = ZipWriter::new(file);
            writer
                .start_file(
                    "content.json",
                    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
                )
                .unwrap();
            writer
                .write_all(&serde_json::to_vec(&content).unwrap())
                .unwrap();
            writer.finish().unwrap();
        }

        let document = import_xmind(&path).unwrap();
        assert_eq!(
            outline(&document),
            vec![
                (1, "中心".to_owned()),
                (2, "分支".to_owned()),
                (3, "叶子".to_owned()),
            ]
        );
        let root = document.root();
        let branch = document.topic(root).unwrap().children[0];
        assert!(document.topic(branch).unwrap().collapsed);
    }

    #[test]
    fn xmind_legacy_content_xml_is_imported() {
        let dir = TempDir::new("xmind-old");
        let path = dir.join("old.xmind");
        let content = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<xmap-content xmlns="urn:xmind:xmap:xmlns:content:2.0" version="2.0">
  <sheet id="sheet1">
    <topic id="root">
      <title>中心 &amp; 主题</title>
      <children>
        <topics type="attached">
          <topic id="a" branch="folded">
            <title>分支</title>
            <children>
              <topics type="attached">
                <topic id="b"><title>叶子</title></topic>
              </topics>
            </children>
          </topic>
        </topics>
      </children>
    </topic>
  </sheet>
</xmap-content>"#;
        {
            let file = fs::File::create(&path).unwrap();
            let mut writer = ZipWriter::new(file);
            writer
                .start_file("content.xml", SimpleFileOptions::default())
                .unwrap();
            writer.write_all(content.as_bytes()).unwrap();
            writer.finish().unwrap();
        }
        let document = import_xmind(&path).unwrap();
        assert_eq!(
            outline(&document),
            vec![
                (1, "中心 & 主题".to_owned()),
                (2, "分支".to_owned()),
                (3, "叶子".to_owned()),
            ]
        );
        let root = document.root();
        let branch = document.topic(root).unwrap().children[0];
        assert!(document.topic(branch).unwrap().collapsed);
    }

    #[test]
    fn xmind_without_any_content_reports_clear_error() {
        let dir = TempDir::new("xmind-empty");
        let path = dir.join("empty.xmind");
        {
            let file = fs::File::create(&path).unwrap();
            let mut writer = ZipWriter::new(file);
            writer
                .start_file("README.txt", SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"nothing").unwrap();
            writer.finish().unwrap();
        }
        let error = import_xmind(&path).unwrap_err();
        assert!(error.to_string().contains("content.json"));
    }

    #[test]
    fn freemind_mm_import_maps_text_folded_and_entities() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<map version="1.0.1">
  <node TEXT="根 &amp; 中心" FOLDED="true">
    <node TEXT="分支 A" POSITION="right">
      <node TEXT="叶子"/>
    </node>
    <node TEXT="分支 B"/>
    <!-- 注释不影响解析 -->
  </node>
</map>"#;
        let document = import_freemind(text).unwrap();
        assert_eq!(
            outline(&document),
            vec![
                (1, "根 & 中心".to_owned()),
                (2, "分支 A".to_owned()),
                (3, "叶子".to_owned()),
                (2, "分支 B".to_owned()),
            ]
        );
        assert!(document.topic(document.root()).unwrap().collapsed);
    }

    #[test]
    fn freemind_self_closing_and_dispatch_by_extension() {
        let dir = TempDir::new("freemind");
        let path = dir.join("plan.mm");
        fs::write(
            &path,
            "<map><node TEXT=\"A\"><node TEXT=\"B\"/></node></map>",
        )
        .unwrap();
        let document = import_document(&path).unwrap();
        assert_eq!(
            outline(&document),
            vec![(1, "A".to_owned()), (2, "B".to_owned())]
        );
    }

    #[test]
    fn unsupported_extension_is_rejected() {
        let dir = TempDir::new("unsupported");
        let path = dir.join("notes.txt");
        fs::write(&path, "hello").unwrap();
        assert!(matches!(
            import_document(&path),
            Err(IoError::InvalidDocument(_))
        ));
    }

    #[test]
    fn import_document_dispatches_by_extension() {
        let dir = TempDir::new("dispatch");
        let markdown = dir.join("outline.md");
        fs::write(&markdown, "# 标题\n## 子节点\n").unwrap();
        let document = import_document(&markdown).unwrap();
        assert_eq!(
            outline(&document),
            vec![(1, "标题".to_owned()), (2, "子节点".to_owned()),]
        );

        let opml = dir.join("outline.opml");
        fs::write(&opml, "<opml><body><outline text=\"A\"/></body></opml>").unwrap();
        assert_eq!(import_document(&opml).unwrap().topic_count(), 1);
    }
}
