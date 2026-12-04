//! XMind 导入导出：2020+ 读 `content.json`，旧版（XMind 8）读 `content.xml`。

use crate::interop::{absorb_extras, into_document, notes_with_extras, RawNode};
use crate::xml::{
    collapse_whitespace, decode_entities, descendants, local_name, parse_xml, XmlNode,
};
use crate::IoError;
use om_core::{BinaryAsset, Document, TopicId};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;
/// 导出 XMind（2020+ `content.json` 包）：只写标题与层级，样式不承诺保留。
pub fn export_xmind(path: impl AsRef<Path>, document: &Document) -> Result<(), IoError> {
    use std::io::Write as _;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

    let mut resources: Vec<(String, Vec<u8>)> = Vec::new();
    let topic = xmind_export_topic(document, document.root(), &mut resources);
    let content = serde_json::Value::Array(vec![serde_json::json!({
        "id": format!("sheet-{}", document.root().0),
        "class": "sheet",
        "title": "Sheet 1",
        "rootTopic": topic,
    })]);
    let content = serde_json::to_string(&content)?;
    let manifest = r#"{"file-entries":{"content.json":{},"metadata.json":{}}}"#;
    // 元数据里的版本跟 Cargo 走，避免升版本时漏改
    let metadata = format!(
        r#"{{"creator":{{"name":"OpenMind","version":"{}"}}}}"#,
        env!("CARGO_PKG_VERSION")
    );

    let path = path.as_ref();
    let temporary = path.with_extension("xmind.tmp");
    {
        let file = fs::File::create(&temporary)?;
        let mut zip = ZipWriter::new(file);
        let stored = SimpleFileOptions::default();
        zip.start_file("content.json", stored)?;
        zip.write_all(content.as_bytes())?;
        zip.start_file("manifest.json", stored)?;
        zip.write_all(manifest.as_bytes())?;
        zip.start_file("metadata.json", stored)?;
        zip.write_all(metadata.as_bytes())?;
        // 内嵌图片原样放进 resources/，content.json 里用 `xap:resources/<name>` 引用
        for (name, bytes) in &resources {
            zip.start_file(format!("resources/{name}"), stored)?;
            zip.write_all(bytes)?;
        }
        zip.finish()?;
    }
    fs::rename(&temporary, path)?;
    Ok(())
}

fn xmind_export_topic(
    document: &Document,
    id: TopicId,
    resources: &mut Vec<(String, Vec<u8>)>,
) -> serde_json::Value {
    let Some(topic) = document.topic(id) else {
        return serde_json::json!({ "id": format!("topic-{}", id.0), "title": "" });
    };
    let mut node = serde_json::json!({
        "id": format!("topic-{}", id.0),
        "class": "topic",
        "title": topic.title.clone(),
    });
    if !topic.children.is_empty() {
        let attached: Vec<serde_json::Value> = topic
            .children
            .iter()
            .map(|child| xmind_export_topic(document, *child, resources))
            .collect();
        node["children"] = serde_json::json!({ "attached": attached });
    }
    // 内嵌图片（批33）：原图落 resources/，节点只存引用与显示尺寸
    if let Some(image) = topic.image.as_ref() {
        if let Ok(bytes) = image.decode() {
            let name = format!("topic-{}.{}", id.0, xmind_image_extension(image));
            let mut block = serde_json::json!({ "src": format!("xap:resources/{name}") });
            if let Some(width) = image.width {
                block["width"] = serde_json::json!(width);
            }
            if let Some(height) = image.height {
                block["height"] = serde_json::json!(height);
            }
            node["image"] = block;
            resources.push((name, bytes));
        }
    }
    if !topic.notes.trim().is_empty()
        || !topic.checklist.is_empty()
        || topic.table.as_ref().is_some_and(|table| !table.is_empty())
    {
        // 清单与表格接到备注正文尾部（导入端 `absorb_extras` 再拆）
        let notes = notes_with_extras(&topic.notes, &topic.checklist, topic.table.as_ref());
        node["notes"] = serde_json::json!({ "plain": { "content": notes } });
    }
    if let Some(link) = topic.hyperlink.as_deref().map(str::trim) {
        if !link.is_empty() {
            node["href"] = serde_json::json!(link);
        }
    }
    // 优先级映射到 XMind 标准标记：内部 3/2/1（高/中/低）→ priority-1/2/3；
    // 进度映射到 task-start/…/task-done 九档任务进度标记。
    let mut markers: Vec<serde_json::Value> = Vec::new();
    if (1..=3).contains(&topic.priority) {
        let marker = 4 - topic.priority;
        markers.push(serde_json::json!({ "markerId": format!("priority-{marker}") }));
    }
    if let Some(marker) = xmind_progress_marker(topic.progress) {
        markers.push(serde_json::json!({ "markerId": marker }));
    }
    if !markers.is_empty() {
        node["markers"] = serde_json::json!(markers);
    }
    node
}

/// 0–100 进度 → XMind 九档任务进度标记（task-start 为 0%，task-done 为 100%）。
/// 图片落盘扩展名：优先 MIME，其次文件名后缀，都没有就用 `bin`。
fn xmind_image_extension(image: &BinaryAsset) -> String {
    let from_mime = match image.mime.to_ascii_lowercase().as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/bmp" => Some("bmp"),
        "image/svg+xml" => Some("svg"),
        _ => None,
    };
    if let Some(ext) = from_mime {
        return ext.to_owned();
    }
    image
        .name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .filter(|ext| !ext.is_empty() && ext.len() <= 5)
        .unwrap_or_else(|| "bin".to_owned())
}

/// 资源扩展名 → MIME，导入时还原 `BinaryAsset`。
fn xmind_mime_from_name(name: &str) -> String {
    match name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
    .to_owned()
}

fn xmind_progress_marker(progress: u8) -> Option<&'static str> {
    let progress = progress.min(100);
    Some(match progress {
        0 => return None,
        1..=12 => "task-start",
        13..=25 => "task-oct",
        26..=37 => "task-quarter",
        38..=50 => "task-3oct",
        51..=62 => "task-half",
        63..=75 => "task-5oct",
        76..=87 => "task-3quar",
        88..=99 => "task-7oct",
        100 => "task-done",
        _ => return None,
    })
}

/// XMind 任务进度标记 → 0–100 进度（取每档的中位值）。
fn xmind_progress_from_marker(marker: &str) -> Option<u8> {
    Some(match marker {
        "task-start" => 6,
        "task-oct" => 19,
        "task-quarter" => 31,
        "task-3oct" => 44,
        "task-half" => 56,
        "task-5oct" => 69,
        "task-3quar" => 81,
        "task-7oct" => 94,
        "task-done" => 100,
        _ => return None,
    })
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
    // 资源目录里的原图先全读出来，节点里的 `xap:resources/<name>` 再按名取
    let mut resources: std::collections::HashMap<String, BinaryAsset> =
        std::collections::HashMap::new();
    let resource_names: Vec<String> = archive
        .file_names()
        .filter(|name| name.starts_with("resources/") && !name.ends_with('/'))
        .map(str::to_owned)
        .collect();
    for name in resource_names {
        let mut bytes = Vec::new();
        if let Ok(mut entry) = archive.by_name(&name) {
            entry.read_to_end(&mut bytes)?;
        }
        let base = name.rsplit('/').next().unwrap_or(&name).to_owned();
        let asset = BinaryAsset::new(base.clone(), xmind_mime_from_name(&base), &bytes);
        resources.insert(name.clone(), asset.clone());
        resources.insert(base, asset);
    }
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
        let node = xmind_node(topic, &resources);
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

fn xmind_node(
    value: &Value,
    resources: &std::collections::HashMap<String, BinaryAsset>,
) -> RawNode {
    let title = value
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let collapsed = value.get("branch").and_then(Value::as_str) == Some("folded")
        || value.get("folded").and_then(Value::as_bool) == Some(true);
    let notes = value
        .get("notes")
        .and_then(|notes| notes.get("plain"))
        .and_then(|plain| plain.get("content"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let hyperlink = value
        .get("href")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|link| !link.is_empty())
        .map(str::to_owned);
    // priority-1 最高，映射回内部 3/2/1；任务进度标记映射回 0–100。
    let mut priority = 0u8;
    let mut progress = 0u8;
    if let Some(markers) = value.get("markers").and_then(Value::as_array) {
        for marker in markers {
            let Some(id) = marker.get("markerId").and_then(Value::as_str) else {
                continue;
            };
            if let Some(level) = id
                .strip_prefix("priority-")
                .and_then(|level| level.parse::<u8>().ok())
            {
                priority = 4u8.saturating_sub(level).clamp(1, 3);
            } else if let Some(value) = xmind_progress_from_marker(id) {
                progress = value;
            }
        }
    }
    let image = value
        .get("image")
        .and_then(|image| image.get("src"))
        .and_then(Value::as_str)
        .and_then(|src| {
            let key = src.strip_prefix("xap:").unwrap_or(src);
            resources
                .get(key)
                .or_else(|| resources.get(key.rsplit('/').next().unwrap_or(key)))
                .cloned()
        });
    let children = value
        .get("children")
        .and_then(|children| children.get("attached"))
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|child| xmind_node(child, resources))
                .collect()
        })
        .unwrap_or_default();
    let mut node = RawNode {
        title,
        collapsed,
        notes,
        hyperlink,
        priority,
        progress,
        image,
        children,
        ..RawNode::default()
    };
    absorb_extras(&mut node);
    node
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
    // XMind 8 的超链接挂在 topic 的 href（或 xlink:href）属性上
    let hyperlink = node
        .attributes
        .iter()
        .find(|(key, _)| {
            let lower = key.to_ascii_lowercase();
            lower == "href" || lower == "xlink:href"
        })
        .map(|(_, value)| decode_entities(value.trim()))
        .filter(|link| !link.is_empty());
    // 优先级用 <marker-ref markerId="priority-1"/> 表示（1 为最高），
    // 任务进度用 <marker-ref markerId="task-*"/> 表示。
    let mut priority = 0u8;
    let mut progress = 0u8;
    for marker in descendants(node, "marker-ref") {
        let Some(id) = marker
            .attributes
            .iter()
            .find(|(key, _)| key == "markerid" || key == "markerId")
            .map(|(_, value)| value.trim())
        else {
            continue;
        };
        if let Some(level) = id
            .strip_prefix("priority-")
            .and_then(|level| level.parse::<u8>().ok())
        {
            priority = 4u8.saturating_sub(level).clamp(1, 3);
        } else if let Some(value) = xmind_progress_from_marker(id) {
            progress = value;
        }
    }
    RawNode {
        title,
        collapsed,
        notes: String::new(),
        hyperlink,
        priority,
        progress,
        children,
        ..RawNode::default()
    }
}
