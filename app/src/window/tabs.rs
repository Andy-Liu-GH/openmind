//! 标签页：切换、新建、关闭与切换后的视口恢复。
use super::*;
impl Shell {
    pub(crate) fn apply_tab_actions(&mut self, actions: Vec<TabAction>) {
        for action in actions {
            match action {
                TabAction::Activate(index) => self.switch_tab(index),
                TabAction::Close(index) => self.close_tab(index),
                TabAction::New => self.new_tab(),
            }
        }
    }
    /// 切换标签：当前文档存回原槽位，把目标标签连同布局/视口一起装进窗口。
    pub(crate) fn switch_tab(&mut self, index: usize) {
        if index == self.tabs.active() || index >= self.tabs.len() {
            return;
        }
        // 离开前先把活动文档的未保存内容兜底
        self.preserve_unsaved();
        let Some(target) = self.tabs.take(index) else {
            return;
        };
        let active = self.tabs.active();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let Tab { app, layout, view } = target;
        let current = Tab {
            app: std::mem::replace(&mut state.app, app),
            layout: std::mem::replace(&mut state.layout, layout),
            view: std::mem::replace(&mut self.view, view),
        };
        self.tabs.store(active, current);
        self.tabs.set_active(index);
        state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.after_tab_change();
    }
    /// 在当前标签后新开一个空白标签，原标签挂起到容器里。
    pub(crate) fn new_tab(&mut self) {
        self.preserve_unsaved();
        self.untitled_seq += 1;
        let mut app = MindMapApp::new("中心主题");
        app.enable_autosave(
            autosave_directory(),
            &format!("untitled-{}", self.untitled_seq),
            AUTOSAVE_INTERVAL,
        );
        app.enable_history(
            history_directory(),
            &format!("untitled-{}", self.untitled_seq),
        );
        let layout = match app.layout() {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("新建标签布局失败: {error}");
                return;
            }
        };
        let outline_points = self.outline_points();
        let appearance_points = self.appearance_points();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let viewport = [state.config.width as f32, state.config.height as f32];
        let view = fit_view(
            layout.bounds,
            viewport,
            state.window.scale_factor(),
            outline_points,
            appearance_points,
        );
        let current = Tab {
            app: std::mem::replace(&mut state.app, app),
            layout: std::mem::replace(&mut state.layout, layout),
            view: std::mem::replace(&mut self.view, view),
        };
        let active = self.tabs.active();
        self.tabs.store(active, current);
        self.tabs.insert_after_active();
        state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.after_tab_change();
    }
    /// 关闭指定的标签；关掉活动标签时把相邻标签装进窗口。
    pub(crate) fn close_tab(&mut self, index: usize) {
        if self.state.is_none() || index >= self.tabs.len() {
            return;
        }
        if index != self.tabs.active() {
            if let Some(mut tab) = self.tabs.remove(index) {
                save_or_stash(&mut tab.app);
            }
            self.request_redraw();
            return;
        }
        if self.tabs.len() == 1 {
            // 只剩一个标签：不清空窗口，换成新的空白文档
            self.new_document();
            return;
        }
        self.preserve_unsaved();
        let Some(next) = self.tabs.close_active() else {
            return;
        };
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let Tab { app, layout, view } = next;
        state.app = app;
        state.layout = layout;
        self.view = view;
        state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.after_tab_change();
    }
    pub(crate) fn close_active_tab(&mut self) {
        self.close_tab(self.tabs.active());
    }
    /// Ctrl+Tab / Ctrl+Shift+Tab：循环切换标签。
    pub(crate) fn cycle_tab(&mut self, delta: isize) {
        let length = self.tabs.len() as isize;
        if length <= 1 {
            return;
        }
        let next = (self.tabs.active() as isize + delta).rem_euclid(length) as usize;
        self.switch_tab(next);
    }
    /// 切换标签后的公共收尾：清手势、关搜索、刷新标题与 IME 锚点。
    pub(crate) fn after_tab_change(&mut self) {
        self.pointer = Pointer::Idle;
        self.preedit.clear();
        self.close_search();
        self.update_title();
        self.update_ime_area();
        self.request_redraw();
    }
}
