//! Markdown 导入导出：标题层级映射到节点深度，标签/超链接/任务状态随行解析。

use crate::interop::{into_document, one_line, RawNode};
use crate::IoError;
use om_core::{Document, Table, TopicId};
use std::fs;
use std::path::Path;
/// 导出 Markdown 到文件；超过内嵌上限的附件落到同名 `_attachments` 目录，正文写相对链接。
pub fn export_markdown_file(path: impl AsRef<Path>, document: &Document) -> Result<(), IoError> {
    let path = path.as_ref();
    let prefix = format!(
        "{}_attachments",
        path.file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "附件".to_owned())
    );
    let mut sink = MarkdownAssetSink {
        prefix: prefix.clone(),
        files: Vec::new(),
    };
    let mut out = String::new();
    write_markdown(document, document.root(), 1, &mut out, Some(&mut sink));
    let floating = document.floating_roots().collect::<Vec<_>>();
    if !floating.is_empty() {
        out.push_str("\n## 自由主题\n\n");
        for topic in floating {
            write_markdown(document, topic.id, 3, &mut out, Some(&mut sink));
        }
    }
    if !sink.files.is_empty() {
        let directory = path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(&prefix);
        fs::create_dir_all(&directory)?;
        for (name, bytes) in &sink.files {
            fs::write(directory.join(name), bytes)?;
        }
    }
    fs::write(path, out)?;
    Ok(())
}

pub fn export_markdown(document: &Document) -> String {
    let mut out = String::new();
    write_markdown(document, document.root(), 1, &mut out, None);
    // 自由主题不属于中心树，单独成节导出，避免导出时静默丢内容
    let floating = document.floating_roots().collect::<Vec<_>>();
    if !floating.is_empty() {
        out.push_str("\n## 自由主题\n\n");
        for topic in floating {
            write_markdown(document, topic.id, 3, &mut out, None);
        }
    }
    out
}

/// 大附件外链清单：`prefix` 为相对目录名，`files` 为 `(文件名, 原始字节)`。
pub(crate) struct MarkdownAssetSink {
    prefix: String,
    files: Vec<(String, Vec<u8>)>,
}

impl MarkdownAssetSink {
    fn push(&mut self, asset: &om_core::BinaryAsset) -> Option<String> {
        let bytes = asset.decode().ok()?;
        let number = self.files.len() + 1;
        let clean = md_safe_filename(&asset.name, number);
        self.files.push((clean.clone(), bytes));
        Some(format!("./{}/{}", self.prefix, clean))
    }
}

pub(crate) fn write_markdown(
    document: &Document,
    id: TopicId,
    depth: usize,
    out: &mut String,
    mut assets: Option<&mut MarkdownAssetSink>,
) {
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
    // 演说备注与任务字段也随节点导出，避免做讲稿/复盘时还要回软件查
    let speaker = topic.speaker_notes.trim();
    if !speaker.is_empty() {
        for (index, line) in speaker.lines().enumerate() {
            if index == 0 {
                out.push_str("> 🎤 ");
            } else {
                out.push_str("> ");
            }
            out.push_str(line);
            out.push('\n');
        }
    }
    // 附件清单（批37）：先留名字与体积；批43 再把原始字节写成 `data:` 下载链接
    if !topic.attachments.is_empty() {
        let list = topic
            .attachments
            .iter()
            .map(|asset| format!("{}（{}）", asset.name, md_human_size(asset.byte_len())))
            .collect::<Vec<_>>()
            .join(" · ");
        out.push_str("> 📎 附件：");
        out.push_str(&list);
        out.push('\n');
        for asset in &topic.attachments {
            if asset.data.is_empty() {
                continue;
            }
            if asset.byte_len() <= MD_ATTACHMENT_EMBED_LIMIT {
                out.push_str("> 📎 文件：");
                out.push_str(&asset.name);
                out.push_str(&format!(
                    "（{}）[下载](data:{};base64,{})\n",
                    md_human_size(asset.byte_len()),
                    md_mime(asset),
                    asset.data
                ));
            } else if let Some(sink) = assets.as_deref_mut() {
                if let Some(href) = sink.push(asset) {
                    out.push_str(&format!(
                        "> 📎 文件：{}（{}）[下载]({})\n",
                        asset.name,
                        md_human_size(asset.byte_len()),
                        href
                    ));
                }
            }
        }
    }
    let mut task_parts: Vec<String> = Vec::new();
    if topic.priority > 0 {
        let level = match topic.priority {
            1 => "低",
            2 => "中",
            _ => "高",
        };
        task_parts.push(format!("优先级 {level}"));
    }
    if let Some(due) = topic.due.as_deref().map(str::trim) {
        if !due.is_empty() {
            task_parts.push(format!("截止 {due}"));
        }
    }
    if topic.progress > 0 {
        task_parts.push(format!("进度 {}%", topic.progress.min(100)));
    }
    if !task_parts.is_empty() {
        out.push_str("> 任务：");
        out.push_str(&task_parts.join(" · "));
        out.push('\n');
    }
    // 节点图片（批38）：写成 data URI，Markdown 单文件也能显示；导入时按同一形式读回
    if let Some(image) = topic.image.as_ref().filter(|image| image.is_image()) {
        let mime = if image.mime.trim().is_empty() {
            "image/png"
        } else {
            image.mime.as_str()
        };
        out.push_str("![图片](data:");
        out.push_str(mime);
        out.push_str(";base64,");
        out.push_str(&image.data);
        out.push_str(")\n");
    }
    if let Some(link) = topic.hyperlink.as_deref() {
        if !link.trim().is_empty() {
            out.push_str(&format!("[链接]({link})\n"));
        }
    }
    // 检查清单（批12）用 `> ☑/☐` 行导出，导入时按前缀读回 done；表格（批13）走标准表格行，
    // 这样在 GitHub / Typora 里也是能读的样子，而不是一串看不懂的自定义标记。
    for item in &topic.checklist {
        out.push_str(if item.done { "> ☑ " } else { "> ☐ " });
        out.push_str(&one_line(&item.text));
        out.push('\n');
    }
    if let Some(table) = topic.table.as_ref().filter(|table| !table.is_empty()) {
        for row in &table.rows {
            out.push('|');
            for cell in row {
                out.push(' ');
                out.push_str(&one_line(cell).replace('|', "\\|"));
                out.push_str(" |");
            }
            out.push('\n');
        }
        out.push('\n');
    }
    for child in &topic.children {
        write_markdown(document, *child, depth + 1, out, assets.as_deref_mut());
    }
}
/// 解析 Markdown 标题与缩进列表。没有内容时返回单根「未命名」文档。
///
/// 标题后面的引用块会回填到该节点：`> 🎤` 开头算演说备注，`> 任务：` 算任务字段，
/// 其余引用行并入普通备注，保证导出的内容能被读回来。
pub fn import_markdown(text: &str) -> Result<Document, IoError> {
    let mut root: Option<RawNode> = None;
    let mut stack: Vec<(usize, RawNode)> = Vec::new();
    let mut heading_level = 0usize;
    let mut in_fence = false;
    let mut block = MdBlock::None;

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
            block = MdBlock::None;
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
            block = MdBlock::None;
            place_heading(
                &mut root,
                &mut stack,
                level,
                RawNode {
                    title: title.to_owned(),
                    ..RawNode::default()
                },
            );
        } else if let Some(quoted) = trimmed.strip_prefix('>') {
            let quoted = quoted.strip_prefix(' ').unwrap_or(quoted);
            let Some((_, last)) = stack.last_mut() else {
                continue;
            };
            if let Some(spoken) = quoted.strip_prefix("🎤") {
                block = MdBlock::Speaker;
                push_line(&mut last.speaker, spoken.trim_start());
            } else if let Some(done) = quoted.strip_prefix('☑') {
                // 已完成的清单项（批12 导出回来的形式）
                block = MdBlock::None;
                push_check(&mut last.checklist, done, true);
            } else if let Some(todo) = quoted.strip_prefix('☐') {
                block = MdBlock::None;
                push_check(&mut last.checklist, todo, false);
            } else if let Some(asset) = parse_attachment_line(quoted) {
                // 附件 data URI（批43）：把原始字节塞回节点
                block = MdBlock::None;
                last.attachments.push(asset);
            } else if let Some(task) = quoted.strip_prefix("任务：") {
                block = MdBlock::None;
                apply_task_text(last, task);
            } else if quoted.starts_with('`') {
                // 标签行，导入不识别
                block = MdBlock::None;
            } else {
                match block {
                    MdBlock::Speaker => push_line(&mut last.speaker, quoted),
                    _ => {
                        block = MdBlock::Notes;
                        push_line(&mut last.notes, quoted);
                    }
                }
            }
        } else if trimmed.starts_with('`') {
            // 标签行：`标签` `标签`，回填到上一个节点
            let Some((_, last)) = stack.last_mut() else {
                continue;
            };
            block = MdBlock::None;
            last.labels = parse_label_chips(trimmed);
        } else if let Some(link) = parse_hyperlink_line(trimmed) {
            // 超链接行：`[链接](url)`
            let Some((_, last)) = stack.last_mut() else {
                continue;
            };
            block = MdBlock::None;
            last.hyperlink = Some(link.to_owned());
        } else if let Some(image) = parse_image_line(trimmed) {
            // 节点图片：`![图片](data:<mime>;base64,<data>)`
            let Some((_, last)) = stack.last_mut() else {
                continue;
            };
            block = MdBlock::None;
            last.image = Some(image);
        } else if let Some(cells) = parse_table_row(trimmed) {
            // 表格行：`| a | b |`，连续行并进同一个节点表格（批13）
            let Some((_, last)) = stack.last_mut() else {
                continue;
            };
            block = MdBlock::None;
            push_table_row(last, cells);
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

/// `☑` / `☐` 行去掉前缀后追加一条清单项（完成项不退化成普通备注）。
fn push_check(items: &mut Vec<om_core::CheckItem>, text: &str, done: bool) {
    let text = text.trim();
    if text.is_empty() || items.len() >= 40 {
        return;
    }
    items.push(om_core::CheckItem {
        text: text.to_owned(),
        done,
    });
}

/// `![图片](data:<mime>;base64,<data>)` → 内嵌图片；PNG 顺手读出像素尺寸，
/// 免得导入后因为缺宽高在画布上不显示。
fn parse_image_line(line: &str) -> Option<om_core::BinaryAsset> {
    let rest = line.strip_prefix("![")?;
    let (_, rest) = rest.split_once("](")?;
    let payload = rest.strip_suffix(')')?;
    let (mime, data) = payload.strip_prefix("data:")?.split_once(";base64,")?;
    if !mime.starts_with("image/") || data.is_empty() {
        return None;
    }
    let bytes = om_core::base64::decode(data).ok()?;
    let (width, height) = png_size(&bytes).unzip();
    let extension = match mime {
        "image/jpeg" => "jpg",
        "image/svg+xml" => "svg",
        other => other.rsplit('/').next().unwrap_or("png"),
    };
    Some(om_core::BinaryAsset {
        name: format!("image.{extension}"),
        mime: mime.to_owned(),
        data: data.to_owned(),
        width,
        height,
    })
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || bytes.len() < 24 {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    (width > 0 && height > 0).then_some((width, height))
}

/// `| a | b |` → 单元格；首尾竖线与分隔行（`| --- |`）都跳过。
fn parse_table_row(line: &str) -> Option<Vec<String>> {
    let line = line.trim();
    if !line.starts_with('|') || !line.ends_with('|') || line.len() < 2 {
        return None;
    }
    let inner = &line[1..line.len() - 1];
    let cells: Vec<String> = inner
        .split('|')
        .map(|cell| cell.trim().replace("\\|", "|"))
        .collect();
    // 对齐行 `| --- | :---: |` 不是数据，丢掉以免表格首行被污染
    if !cells.is_empty()
        && cells.iter().all(|cell| {
            let cell = cell.trim_matches(':');
            !cell.is_empty() && cell.chars().all(|c| c == '-' || c == ' ')
        })
    {
        return None;
    }
    Some(cells)
}

fn push_table_row(node: &mut RawNode, cells: Vec<String>) {
    let table = node.table.get_or_insert_with(|| Table::new(Vec::new()));
    if table.rows.len() >= Table::MAX_ROWS || cells.len() > Table::MAX_COLS {
        return;
    }
    table.rows.push(cells);
}

/// `\`标签\` \`标签\`` 形式的标签行 → 标签列表，去重后保序。
pub(crate) fn parse_label_chips(line: &str) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    for chunk in line.split('`') {
        let chunk = chunk.trim();
        if chunk.is_empty() {
            continue;
        }
        if !labels.iter().any(|existing| existing == chunk) {
            labels.push(chunk.to_owned());
        }
    }
    labels
}

/// `[链接](url)` 超链接行 → url。
pub(crate) fn parse_hyperlink_line(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("[链接](")?;
    let url = rest.strip_suffix(')')?.trim();
    (!url.is_empty()).then_some(url)
}

/// 引用块落到哪个字段：`🎤` 段内后续的 `> ` 行要继续并入讲稿。
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MdBlock {
    None,
    Notes,
    Speaker,
}

fn push_line(target: &mut String, text: &str) {
    if !target.is_empty() {
        target.push('\n');
    }
    target.push_str(text.trim_end());
}

/// 解析 `优先级 高 · 截止 2026-12-31 · 进度 60%` 形式的任务摘要。
fn apply_task_text(node: &mut RawNode, text: &str) {
    for part in text.split('·') {
        let part = part.trim();
        if let Some(level) = part.strip_prefix("优先级") {
            node.priority = match level.trim() {
                "低" => 1,
                "高" => 3,
                _ => 2,
            };
        } else if let Some(due) = part.strip_prefix("截止") {
            let due = due.trim();
            if !due.is_empty() {
                node.due = Some(due.to_owned());
            }
        } else if let Some(progress) = part.strip_prefix("进度") {
            let digits: String = progress.chars().filter(char::is_ascii_digit).collect();
            if let Ok(value) = digits.parse::<u8>() {
                node.progress = value.min(100);
            }
        }
    }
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
fn md_human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// 附件超过这个体积就不塞进 Markdown：base64 会把文本再胀三分之一，
/// 几 MB 的附件足以让编辑器卡住；只在清单里留名字与体积。
const MD_ATTACHMENT_EMBED_LIMIT: usize = 4 * 1024 * 1024;

fn md_mime(asset: &om_core::BinaryAsset) -> &str {
    if asset.mime.trim().is_empty() {
        "application/octet-stream"
    } else {
        asset.mime.as_str()
    }
}

/// 外链附件文件名：保留原名的字母、数字、中文与常见符号，其余替换成下划线；
/// 前缀序号保证同名附件不会互相覆盖。
fn md_safe_filename(name: &str, number: usize) -> String {
    let trimmed = name.trim();
    let mut clean = String::new();
    for ch in trimmed.chars() {
        if ch.is_alphanumeric() || matches!(ch, '.' | '-' | '_' | '(' | ')' | ' ') {
            clean.push(ch);
        } else {
            clean.push('_');
        }
    }
    if clean.is_empty() || clean == "." || clean == ".." {
        clean = "附件.bin".to_owned();
    }
    format!("{number:02}-{clean}")
}

/// `📎 文件：name（size）[下载](data:<mime>;base64,<data>)`
fn parse_attachment_line(line: &str) -> Option<om_core::BinaryAsset> {
    let rest = line.strip_prefix("📎 文件：")?;
    let marker = "[下载](data:";
    let at = rest.find(marker)?;
    let head = &rest[..at];
    let open = head.rfind('（')?;
    let name = head[..open].trim();
    if name.is_empty() {
        return None;
    }
    let uri = rest[at + marker.len()..].strip_suffix(')')?;
    let (mime, data) = uri.split_once(";base64,")?;
    if data.is_empty() {
        return None;
    }
    let mime = if mime.trim().is_empty() {
        "application/octet-stream".to_owned()
    } else {
        mime.to_owned()
    };
    Some(om_core::BinaryAsset {
        name: name.to_owned(),
        mime,
        data: data.to_owned(),
        width: None,
        height: None,
    })
}
