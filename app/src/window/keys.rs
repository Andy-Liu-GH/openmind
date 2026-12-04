//! 键输入与快捷键：自定义快捷键落盘、动作分发、按键/文本落到文档、标题与 IME 区同步。

use super::*;

impl Shell {
    /// 快捷键配置写盘；失败只记日志，不打断操作。
    pub(crate) fn save_shortcuts(&self) {
        if let Err(error) = self.shortcuts.save(&self.shortcuts_path) {
            eprintln!("保存快捷键设置失败: {error}");
        }
    }

    /// 落实一个自定义快捷键动作。
    pub(crate) fn dispatch_shortcut(&mut self, action: ShortcutAction) {
        match action {
            ShortcutAction::Rename => {
                self.typing_topic = None;
                if let Some(state) = self.state.as_mut() {
                    state.app.begin_edit();
                }
                self.update_ime_area();
                self.request_redraw();
            }
            other => self.apply_key(shortcut_key(other)),
        }
    }

    pub(crate) fn apply_key(&mut self, key: Key) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let Err(error) = state.app.handle_key(key.clone()) {
            eprintln!("按键处理失败: {error}");
            return;
        }
        // 只有继续删改文字时保持「连续输入」会话，其余按键都结束这一轮
        if !matches!(
            key,
            Key::Backspace | Key::Delete | Key::ArrowLeft | Key::ArrowRight
        ) {
            self.typing_topic = None;
        }
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    pub(crate) fn apply_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let Some(state) = self.state.as_mut() else {
            return;
        };
        // 布局每帧都会提交编辑并结束编辑态；同一节点的连续字符要接着已有标题写，
        // 否则每个字符都会从空标题重新开始（中文逐字输入/逐键输入都会中招）
        if !state.app.is_editing() && self.typing_topic == Some(state.app.selected()) {
            state.app.begin_edit();
        }
        if let Err(error) = state.app.input_text(text) {
            eprintln!("输入失败: {error}");
            return;
        }
        self.typing_topic = Some(state.app.selected());
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    /// 把节点右下方设为 IME 候选框锚点，避免候选框跑到窗口角落。
    pub(crate) fn update_ime_area(&self) {
        let (Some(state), Some(viewport)) = (self.state.as_ref(), self.viewport()) else {
            return;
        };
        let Some(rect) = state
            .layout
            .screen_rect(state.app.selected(), &self.view, viewport)
        else {
            return;
        };
        // screen_rect 已经是物理像素，winit 的 IME 锚点也用物理像素，不能再乘缩放比
        state.window.set_ime_cursor_area(
            PhysicalPosition::new(rect.right() as f64, rect.bottom() as f64),
            PhysicalSize::new(4, (rect.height as u32).max(8)),
        );
    }

    /// 文件路径与脏标记都反映到标题栏，避免用户不知道当前编辑的是哪份文档。
    pub(crate) fn update_title(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let title = window_title(
            state.app.current_path(),
            state.app.is_dirty(),
            self.recovered,
        );
        if title != self.title {
            state.window.set_title(&title);
            self.title = title;
        }
    }
}

/// 中文输入法组字期间，普通键归系统输入法所有：字母/数字/空格先组进候选框，
/// 方向键与 Enter 用来在候选里选字，Backspace 用来删候选，应用不能顺手当成导航或编辑。
///
/// 只让出「无 Ctrl / Alt 修饰、且不是 Esc」的键：
/// - Ctrl/Alt 组合（Ctrl+S、Ctrl+Z）始终是命令，输入法不吃这些；
/// - Esc 留给应用——组字时按 Esc 是「放下格式刷 / 取消拖拽」，而不是悄悄吞掉。
pub(crate) fn ime_owns_key(preedit: &str, ctrl: bool, alt: bool, key: &WinitKey) -> bool {
    if preedit.is_empty() || ctrl || alt {
        return false;
    }
    !matches!(key, WinitKey::Named(NamedKey::Escape))
}
