//! 剪贴板与大纲文本互转：整棵子树走私有标记格式，纯文本走缩进大纲。

use om_core::{ExtraMap, NodeShape, TopicId, TopicSnapshot, TopicStyle};

/// 系统剪贴板里的私有载荷标记：同一应用跨进程复制整棵子树时使用。
pub(crate) const OPENMIND_CLIPBOARD_MARKER: &str = "application/x-openmind-nodes;version=1";

pub(crate) fn write_openmind_clipboard(snapshots: &[TopicSnapshot]) -> Result<(), String> {
    let json = serde_json::to_string(snapshots).map_err(|error| error.to_string())?;
    let text = format!("{OPENMIND_CLIPBOARD_MARKER}\n{json}");
    let mut clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
    clipboard.set_text(text).map_err(|error| error.to_string())
}

pub(crate) fn read_openmind_clipboard() -> Option<Vec<TopicSnapshot>> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let text = clipboard.get_text().ok()?;
    let json = text.strip_prefix(OPENMIND_CLIPBOARD_MARKER)?;
    let json = json.strip_prefix('\n').unwrap_or(json);
    serde_json::from_str(json).ok()
}

/// 去掉标题开头的 `1.`、`2)`、`3、` 等编号与随后的空白，自动编号时可安全重排。
pub(crate) fn strip_leading_number(title: &str) -> String {
    let trimmed = title.trim_start();
    let digit_count = trimmed
        .bytes()
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    if digit_count == 0 {
        return title.to_owned();
    }
    trimmed[digit_count..]
        .trim_start_matches(|character: char| {
            matches!(character, '.' | ')' | '）' | '、' | ' ' | '\t')
        })
        .to_owned()
}

pub(crate) fn read_system_text() -> Option<String> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    clipboard.get_text().ok()
}

/// 计算一行文本的缩进层级：Tab 按 4 空格、空格按 1 空格，最后每 2 个空格算一级。
pub(crate) fn outline_depth(line: &str) -> usize {
    let width: usize = line
        .bytes()
        .take_while(|byte| *byte == b' ' || *byte == b'\t')
        .map(|byte| if byte == b'\t' { 4 } else { 1 })
        .sum();
    width / 2
}

pub(crate) fn empty_snapshot(title: String) -> TopicSnapshot {
    TopicSnapshot {
        id: TopicId(0),
        title,
        collapsed: false,
        children: Vec::new(),
        position: None,
        layout: None,
        shape: NodeShape::default(),
        style: TopicStyle::default(),
        notes: String::new(),
        markers: Vec::new(),
        labels: Vec::new(),
        hyperlink: None,
        runs: Vec::new(),
        icons: Vec::new(),
        formula: None,
        image: None,
        attachments: Vec::new(),
        priority: 0,
        progress: 0,
        due: None,
        start: None,
        milestone: false,
        deps: Vec::new(),
        checklist: Vec::new(),
        table: None,
        speaker_notes: String::new(),
        extra: ExtraMap::new(),
    }
}

pub(crate) fn build_outline_nodes(
    lines: &[(usize, String)],
    start: usize,
    depth: usize,
) -> (Vec<TopicSnapshot>, usize) {
    let mut nodes = Vec::new();
    let mut index = start;
    while index < lines.len() {
        let (line_depth, title) = &lines[index];
        if *line_depth < depth {
            break;
        }
        if *line_depth > depth {
            index += 1;
            continue;
        }
        let mut node = empty_snapshot(title.clone());
        index += 1;
        if index < lines.len() && lines[index].0 > depth {
            let (children, next) = build_outline_nodes(lines, index, depth + 1);
            node.children = children;
            index = next;
        }
        nodes.push(node);
    }
    (nodes, index)
}

pub(crate) fn parse_indented_outline(text: &str) -> Vec<TopicSnapshot> {
    let lines: Vec<(usize, String)> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let depth = outline_depth(line);
            (depth, line.trim_start().to_owned())
        })
        .collect();
    if lines.is_empty() {
        return Vec::new();
    }
    build_outline_nodes(&lines, 0, 0).0
}

/// 读系统剪贴板里的位图（批10）：转成 PNG 字节与像素尺寸，供直接挂成节点图片。
pub(crate) fn read_system_image() -> Option<(Vec<u8>, u32, u32)> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let image = clipboard.get_image().ok()?;
    let width = image.width as u32;
    let height = image.height as u32;
    if width == 0 || height == 0 {
        return None;
    }
    let buffer = image::RgbaImage::from_raw(width, height, image.bytes.into_owned())?;
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(buffer)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .ok()?;
    Some((png, width, height))
}
