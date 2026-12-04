//! 纯函数辅助：拖入分类、布局与导出取景、字符索引、内联样式、图片类型、快捷键与键位描述。

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DroppedKind {
    /// `.omd`（含旧版 `.omind`）/ `.json`：按原生文档打开
    Document,
    /// Markdown / OPML / XMind 等：走导入
    Import,
}

pub(crate) fn dropped_kind(path: &Path) -> Option<DroppedKind> {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())?
        .to_ascii_lowercase();
    match extension.as_str() {
        "omd" | "omind" | "json" => Some(DroppedKind::Document),
        "md" | "markdown" | "opml" | "xmind" | "mm" | "mmd" => Some(DroppedKind::Import),
        _ => None,
    }
}

/// 生成当前应用应显示的布局：筛选与聚焦生效，隐藏的节点不参与绘制与命中测试。
pub(crate) fn visible_layout(app: &mut crate::MindMapApp) -> Result<Layout, om_core::CoreError> {
    let mut layout = app.layout()?;
    if let Some(keep) = app.visible_topics() {
        layout.retain_topics(&keep);
    }
    Ok(layout)
}

/// 导出用布局：按导出范围裁剪（M08-07），不影响画布上的筛选状态。
pub(crate) fn export_layout(
    app: &mut crate::MindMapApp,
    scope: crate::ExportScope,
) -> Result<Layout, om_core::CoreError> {
    let mut layout = app.layout()?;
    if let Some(keep) = app.export_topics(scope) {
        layout.retain_topics(&keep);
    }
    Ok(layout)
}

/// 字符下标换算成字节偏移；越界按末尾处理，避免中文标题里切到半个字符。
pub(crate) fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(offset, _)| offset)
        .unwrap_or(text.len())
}

/// 在已有区间上写入一段样式：与 `[start, end)` 重叠的旧区间被切开，
/// 新样式非空时追加为最后一段（与核心层「后写入覆盖前者」的规则一致）。
pub(crate) fn apply_run_style(
    base: &[TextRun],
    start: usize,
    end: usize,
    bold: bool,
    color: Option<String>,
) -> Vec<TextRun> {
    let mut runs = Vec::new();
    for run in base {
        if run.end <= start || run.start >= end {
            runs.push(run.clone());
            continue;
        }
        if run.start < start {
            runs.push(TextRun {
                end: start,
                ..run.clone()
            });
        }
        if run.end > end {
            runs.push(TextRun {
                start: end,
                ..run.clone()
            });
        }
    }
    if start < end && (bold || color.is_some()) {
        runs.push(TextRun {
            start,
            end,
            bold,
            color,
        });
    }
    runs
}

/// 图片扩展名 → MIME；未知类型交给渲染层判定失败并跳过。
/// 把坐标吸附到 `step` 的网格交点（批3）。
pub(crate) fn snap_to_grid(point: [f32; 2], step: f32) -> [f32; 2] {
    if step <= 0.0 {
        return point;
    }
    [
        (point[0] / step).round() * step,
        (point[1] / step).round() * step,
    ]
}

/// 极简 Markdown 预览：标题、列表、粗体、斜体、行内代码（批2）。
pub(crate) fn markdown_preview(ui: &mut egui::Ui, text: &str) {
    for raw_line in text.lines() {
        let line = raw_line.trim_end();
        if line.trim().is_empty() {
            ui.add_space(4.0);
            continue;
        }
        if let Some(rest) = line.strip_prefix("### ") {
            ui.label(egui::RichText::new(rest).size(15.0).strong());
        } else if let Some(rest) = line.strip_prefix("## ") {
            ui.label(egui::RichText::new(rest).size(17.0).strong());
        } else if let Some(rest) = line.strip_prefix("# ") {
            ui.label(egui::RichText::new(rest).size(20.0).strong());
        } else if let Some(rest) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            ui.horizontal_wrapped(|ui| {
                ui.label("•");
                render_inline_markdown(ui, rest);
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                render_inline_markdown(ui, line);
            });
        }
    }
}

pub(crate) fn render_inline_markdown(ui: &mut egui::Ui, text: &str) {
    let mut index = 0;
    while index < text.len() {
        let rest = &text[index..];
        if let Some(after_bold) = rest.strip_prefix("**") {
            if let Some(end) = after_bold.find("**") {
                ui.label(egui::RichText::new(&after_bold[..end]).strong());
                index += 2 + end + 2;
                continue;
            }
        }
        if let Some(after_code) = rest.strip_prefix('`') {
            if let Some(end) = after_code.find('`') {
                ui.label(egui::RichText::new(&after_code[..end]).monospace());
                index += 1 + end + 1;
                continue;
            }
        }
        if let Some(after_italic) = rest.strip_prefix('*') {
            if let Some(end) = after_italic.find('*') {
                ui.label(egui::RichText::new(&after_italic[..end]).italics());
                index += 1 + end + 1;
                continue;
            }
        }
        let next = rest.find(&['*', '`'][..]).unwrap_or(rest.len());
        let plain = &rest[..next];
        if !plain.is_empty() {
            ui.label(plain);
        }
        index += next.max(1);
    }
}

pub(crate) fn image_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        _ => "application/octet-stream",
    }
}

pub(crate) fn image_filters() -> Vec<FileFilter> {
    vec![
        FileFilter::new(
            "图片 (*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp)",
            "*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp",
        ),
        FileFilter::new(t("所有文件 (*.*)"), "*.*"),
    ]
}

/// 标记键转中文名，未知键原样显示（跨版本文件里的自定义标记）。
pub(crate) fn marker_label(key: &str) -> String {
    om_core::MARKER_PRESETS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, label)| (*label).to_owned())
        .unwrap_or_else(|| key.to_owned())
}

/// 自定义动作 ↔ 文档按键：除了「重命名」都能直接复用既有键位处理。
pub(crate) fn shortcut_key(action: ShortcutAction) -> Key {
    match action {
        ShortcutAction::NewChild => Key::Tab,
        ShortcutAction::NewSibling => Key::Enter,
        ShortcutAction::Rename => Key::Escape,
        ShortcutAction::Delete => Key::Delete,
        ShortcutAction::Collapse => Key::ToggleCollapse,
        ShortcutAction::Outdent => Key::Outdent,
        ShortcutAction::Undo => Key::Undo,
        ShortcutAction::Redo => Key::Redo,
        ShortcutAction::Copy => Key::Copy,
        ShortcutAction::Paste => Key::Paste,
        ShortcutAction::SelectAll => Key::SelectAll,
    }
}

/// 默认键位对应的自定义动作；用于判断某个默认键位是否已被用户改派。
pub(crate) fn shortcut_action_for_key(key: Key) -> Option<ShortcutAction> {
    match key {
        Key::Tab => Some(ShortcutAction::NewChild),
        Key::Enter => Some(ShortcutAction::NewSibling),
        Key::Delete => Some(ShortcutAction::Delete),
        Key::ToggleCollapse => Some(ShortcutAction::Collapse),
        Key::Outdent => Some(ShortcutAction::Outdent),
        Key::Undo => Some(ShortcutAction::Undo),
        Key::Redo => Some(ShortcutAction::Redo),
        Key::Copy => Some(ShortcutAction::Copy),
        Key::Paste => Some(ShortcutAction::Paste),
        Key::SelectAll => Some(ShortcutAction::SelectAll),
        _ => None,
    }
}

/// 键名归一化：只保留能写进配置的常用键，其余返回 None（不参与录制）。
pub(crate) fn named_key_name(key: NamedKey) -> Option<&'static str> {
    Some(match key {
        NamedKey::Tab => "Tab",
        NamedKey::Enter => "Enter",
        NamedKey::Space => "Space",
        NamedKey::Backspace => "Backspace",
        NamedKey::Delete => "Delete",
        NamedKey::Insert => "Insert",
        NamedKey::Home => "Home",
        NamedKey::End => "End",
        NamedKey::PageUp => "PageUp",
        NamedKey::PageDown => "PageDown",
        NamedKey::ArrowLeft => "Left",
        NamedKey::ArrowRight => "Right",
        NamedKey::ArrowUp => "Up",
        NamedKey::ArrowDown => "Down",
        NamedKey::Escape => "Escape",
        NamedKey::F1 => "F1",
        NamedKey::F2 => "F2",
        NamedKey::F3 => "F3",
        NamedKey::F4 => "F4",
        NamedKey::F5 => "F5",
        NamedKey::F6 => "F6",
        NamedKey::F7 => "F7",
        NamedKey::F8 => "F8",
        NamedKey::F9 => "F9",
        NamedKey::F10 => "F10",
        NamedKey::F11 => "F11",
        NamedKey::F12 => "F12",
        _ => return None,
    })
}

/// 把键盘事件归一化成 `Ctrl+Shift+Z` 形式的绑定串；单独按修饰键返回 None。
pub(crate) fn key_spec(
    event: &winit::event::KeyEvent,
    modifiers: ModifiersState,
) -> Option<String> {
    let base = match &event.logical_key {
        WinitKey::Named(named) => named_key_name(*named)?.to_owned(),
        WinitKey::Character(text) => text.to_uppercase(),
        _ => return None,
    };
    if base.is_empty() {
        return None;
    }
    let mut spec = String::new();
    if modifiers.control_key() {
        spec.push_str("Ctrl+");
    }
    if modifiers.alt_key() {
        spec.push_str("Alt+");
    }
    if modifiers.shift_key() {
        spec.push_str("Shift+");
    }
    spec.push_str(&base);
    Some(spec)
}

/// 把 winit 逻辑按键翻译成应用语义按键。
/// 独立成纯函数，便于在没有窗口的环境里单测按键路由。
pub fn map_logical_key(logical: &WinitKey, control: bool, shift: bool) -> Option<Key> {
    match logical {
        WinitKey::Named(NamedKey::Tab) => Some(if shift { Key::Outdent } else { Key::Tab }),
        WinitKey::Named(NamedKey::Enter) => Some(Key::Enter),
        WinitKey::Named(NamedKey::Backspace) => Some(Key::Backspace),
        WinitKey::Named(NamedKey::Delete) => Some(Key::Delete),
        WinitKey::Named(NamedKey::ArrowLeft) => Some(Key::ArrowLeft),
        WinitKey::Named(NamedKey::ArrowRight) => Some(Key::ArrowRight),
        WinitKey::Named(NamedKey::ArrowUp) => Some(Key::ArrowUp),
        WinitKey::Named(NamedKey::ArrowDown) => Some(Key::ArrowDown),
        WinitKey::Named(NamedKey::Escape) => Some(Key::Escape),
        WinitKey::Named(NamedKey::Space) => Some(Key::ToggleCollapse),
        WinitKey::Character(character) if control => match character.to_lowercase().as_str() {
            "z" if shift => Some(Key::Redo),
            "z" => Some(Key::Undo),
            "y" => Some(Key::Redo),
            "a" => Some(Key::SelectAll),
            "c" => Some(Key::Copy),
            "v" => Some(Key::Paste),
            _ => None,
        },
        _ => None,
    }
}
