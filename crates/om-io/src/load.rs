//! 读取路径：容器解包、结构校验（可达性、无环）、纯 JSON 回退。

use super::*;

pub fn load_document(path: impl AsRef<Path>) -> Result<LoadedDocument, IoError> {
    let path = path.as_ref();
    let bytes = fs::read(path)?;
    let document = parse_bytes(&bytes)?;
    Ok(document)
}

/// 解析已读入的 `.omind` 字节：自动识别 zip 容器与纯 JSON（加密容器由调用方先解密）。
pub(crate) fn parse_bytes(bytes: &[u8]) -> Result<LoadedDocument, IoError> {
    if classify(bytes) == Container::Encrypted {
        return Err(IoError::InvalidDocument(
            "file is encrypted; open it with a password".to_owned(),
        ));
    }
    let (raw, manifest, container) = if bytes.starts_with(&ZIP_MAGIC) {
        let (content, manifest) = read_container(bytes)?;
        (content, Some(manifest), Container::Omind)
    } else {
        (bytes.to_vec(), None, Container::PlainJson)
    };
    let (style_present, schema) = probe_top_level(&raw);
    // 纯 JSON 没有 manifest，版本只能从内容顶层的 schemaVersion 读；
    // 缺这个字段就是 0（旧文件），可以被向下兼容读取。
    let schema = schema.unwrap_or(0) as u32;
    if schema > FORMAT_VERSION {
        return Err(IoError::UnsupportedVersion {
            found: schema,
            supported: FORMAT_VERSION,
        });
    }
    // 直接反序列化成文档，不再先建一整棵 serde_json::Value 再搬家：
    // 20k 节点省掉一份完整 JSON 树的分配与释放，读取明显快一截。
    let mut document: Document = serde_json::from_slice(&raw)?;
    let legacy_style = !style_present;
    // 版本字段由读写层维护，不进文档模型；它会被 extra 接住，这里摘掉
    let _ = document.take_extra(SCHEMA_VERSION_KEY);

    validate(&document)?;
    document.repair_next_id();
    // 老文件（没有 style 字段）升级到新默认外观；有样式的文档原样保留
    if legacy_style {
        document.adopt_default_style();
    }
    Ok(LoadedDocument {
        document,
        manifest,
        container,
        bytes: bytes.len() as u64,
    })
}

/// 轻扫顶层 JSON 键：只做字符串与括号计数，不建树，用来拿 `schemaVersion`
/// 和判断有没有 `style`。正常文档这两个键在顶层各出现一次。
fn probe_top_level(raw: &[u8]) -> (bool, Option<u64>) {
    let mut depth = 0i32;
    let mut style = false;
    let mut schema = None;
    let mut index = 0usize;
    while index < raw.len() {
        match raw[index] {
            b'"' => {
                let start = index + 1;
                let mut end = start;
                while end < raw.len() {
                    match raw[end] {
                        b'\\' => end += 2,
                        b'"' => break,
                        _ => end += 1,
                    }
                }
                let key = &raw[start..end.min(raw.len())];
                let mut colon = end + 1;
                while colon < raw.len() && raw[colon].is_ascii_whitespace() {
                    colon += 1;
                }
                if depth == 1 && row_is_key(key) && raw.get(colon) == Some(&b':') {
                    match key {
                        b"style" => style = true,
                        b"schemaVersion" => {
                            let mut number = colon + 1;
                            while number < raw.len() && raw[number].is_ascii_whitespace() {
                                number += 1;
                            }
                            let start = number;
                            while number < raw.len() && raw[number].is_ascii_digit() {
                                number += 1;
                            }
                            if let Ok(value) = std::str::from_utf8(&raw[start..number])
                                .unwrap_or("")
                                .parse()
                            {
                                schema = Some(value);
                            }
                        }
                        _ => {}
                    }
                }
                index = end + 1;
            }
            b'{' | b'[' => {
                depth += 1;
                index += 1;
            }
            b'}' | b']' => {
                depth -= 1;
                index += 1;
            }
            _ => index += 1,
        }
    }
    (style, schema)
}

fn row_is_key(key: &[u8]) -> bool {
    key == b"style" || key == b"schemaVersion"
}

fn read_container(bytes: &[u8]) -> Result<(Vec<u8>, Manifest), IoError> {
    let cursor = std::io::Cursor::new(bytes);
    let mut archive = ZipArchive::new(cursor)?;
    let mut manifest_entry = archive
        .by_name(MANIFEST_ENTRY)
        .map_err(|_| IoError::MissingEntry(MANIFEST_ENTRY))?;
    // 按 zip 里声明的大小一次性预留：不预留的话 1.6 MB 内容要经历十几次扩容复制
    let mut manifest_bytes = Vec::with_capacity(manifest_entry.size() as usize + 1);
    manifest_entry.read_to_end(&mut manifest_bytes)?;
    drop(manifest_entry);

    let manifest: Manifest = serde_json::from_slice(&manifest_bytes)?;
    if manifest.format_version > FORMAT_VERSION {
        return Err(IoError::UnsupportedVersion {
            found: manifest.format_version,
            supported: FORMAT_VERSION,
        });
    }

    let mut content_entry = archive
        .by_name(CONTENT_ENTRY)
        .map_err(|_| IoError::MissingEntry(CONTENT_ENTRY))?;
    let mut content = Vec::with_capacity(content_entry.size() as usize + 1);
    content_entry.read_to_end(&mut content)?;
    Ok((content, manifest))
}

/// 结构一致性校验。文件是系统边界，坏数据必须在这里拦住，不能留给布局层崩。
pub(crate) fn validate(document: &Document) -> Result<(), IoError> {
    let root = document.root();
    let root_topic = document
        .topic(root)
        .ok_or_else(|| IoError::InvalidDocument(format!("root topic {} is missing", root.0)))?;
    if root_topic.parent.is_some() {
        return Err(IoError::InvalidDocument(
            "root topic has a parent".to_owned(),
        ));
    }

    for topic in document.topics() {
        for child in &topic.children {
            let child_topic = document.topic(*child).ok_or_else(|| {
                IoError::InvalidDocument(format!(
                    "topic {} lists missing child {}",
                    topic.id.0, child.0
                ))
            })?;
            if child_topic.parent != Some(topic.id) {
                return Err(IoError::InvalidDocument(format!(
                    "topic {} parent does not point back to {}",
                    child.0, topic.id.0
                )));
            }
        }
        ensure_acyclic(document, topic.id)?;
    }

    let mut reachable = HashSet::new();
    collect_reachable(document, root, &mut reachable);
    // 自由主题各自成根，不挂在中心主题下，但同样必须可达且带位置
    for floating in document.floating_roots() {
        if floating.position.is_none() {
            return Err(IoError::InvalidDocument(format!(
                "floating topic {} has no position",
                floating.id.0
            )));
        }
        collect_reachable(document, floating.id, &mut reachable);
    }
    if reachable.len() != document.topic_count() {
        return Err(IoError::InvalidDocument(format!(
            "{} topic(s) are not reachable from root or a floating topic",
            document.topic_count() - reachable.len()
        )));
    }
    Ok(())
}

fn ensure_acyclic(document: &Document, id: TopicId) -> Result<(), IoError> {
    let mut seen = HashSet::new();
    let mut current = Some(id);
    while let Some(topic_id) = current {
        if !seen.insert(topic_id) {
            return Err(IoError::InvalidDocument(format!(
                "topic {} is part of a parent cycle",
                id.0
            )));
        }
        current = document.topic(topic_id).and_then(|topic| topic.parent);
    }
    Ok(())
}

fn collect_reachable(document: &Document, id: TopicId, visited: &mut HashSet<TopicId>) {
    if !visited.insert(id) {
        return;
    }
    if let Some(topic) = document.topic(id) {
        for child in &topic.children {
            collect_reachable(document, *child, visited);
        }
    }
}

#[cfg(test)]
mod probe_tests {
    use super::probe_top_level;

    #[test]
    fn reads_top_level_style_and_version() {
        let raw = br#"{"root":{},"schemaVersion":3,"style":{"preset":"modern"}}"#;
        assert_eq!(probe_top_level(raw), (true, Some(3)));
    }

    #[test]
    fn ignores_nested_keys_and_string_values() {
        let raw = br#"{"note":"\"style\": 1","topics":{"style":{},"schemaVersion":"9"}}"#;
        assert_eq!(probe_top_level(raw), (false, None));
    }

    #[test]
    fn legacy_document_reports_no_style() {
        assert_eq!(probe_top_level(br#"{"root":{}}"#), (false, None));
    }

    #[test]
    fn tolerates_whitespace_and_pretty_output() {
        let raw = br#"{
            "style" : { "preset" : "modern" },
            "schemaVersion" : 2
        }"#;
        assert_eq!(probe_top_level(raw), (true, Some(2)));
    }
}
