//! 极简 XML 解析：标签扫描、属性解析、实体编解码与树结构。

use crate::IoError;

/// 找到标签的 `>`；引号内的 `>` 不算结束。
pub(crate) fn find_tag_end(text: &str, start: usize) -> Option<usize> {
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

pub(crate) fn parse_attributes(input: &str) -> Vec<(String, String)> {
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

pub(crate) fn decode_entities(input: &str) -> String {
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

pub(crate) fn escape_xml(input: &str) -> String {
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

// ------------------------------------------------------------- 极简 XML 树

/// 导入解析用的最小 XML 元素：名称、属性、子元素与拼接后的文本。
pub(crate) struct XmlNode {
    pub(crate) name: String,
    pub(crate) attributes: Vec<(String, String)>,
    pub(crate) children: Vec<XmlNode>,
    pub(crate) text: String,
}

/// 去命名空间前缀（`xmap:topic` → `topic`），比较时只看本地名。
pub(crate) fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// 按本地名查找后代元素（不含自身），用于跳过 XML 声明层级差异。
pub(crate) fn descendants<'a>(node: &'a XmlNode, name: &str) -> Vec<&'a XmlNode> {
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
pub(crate) fn parse_xml(text: &str) -> Result<XmlNode, IoError> {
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
pub(crate) fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}
