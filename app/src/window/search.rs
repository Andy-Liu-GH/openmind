//! 全文搜索面板的键位与翻页：打开/关闭、结果刷新、上下跳转、Esc 与回车处理。

use super::*;

impl Shell {
    /// 打开/关闭全文搜索面板；关闭时清掉高亮，避免画布留着绿色节点。
    pub(crate) fn toggle_search(&mut self) {
        if self.search_open {
            self.close_search();
            return;
        }
        self.search_open = true;
        self.search_query.clear();
        self.search_replace_active = false;
        self.search_replace_note.clear();
        self.search_hits.clear();
        self.search_index = 0;
        self.search_highlight = None;
        self.request_redraw();
    }

    pub(crate) fn close_search(&mut self) {
        if !self.search_open && self.search_highlight.is_none() {
            return;
        }
        self.search_open = false;
        self.search_highlight = None;
        self.request_redraw();
    }

    /// 按当前关键字重算结果；第一条约命中直接高亮，回车/箭头才移动画布。
    pub(crate) fn refresh_search(&mut self) {
        self.search_hits = self
            .state
            .as_ref()
            .map(|state| state.app.search(&self.search_query))
            .unwrap_or_default();
        self.search_index = 0;
        self.search_highlight = self.search_hits.first().map(|hit| hit.id);
        self.request_redraw();
    }

    /// ↑↓ 在结果间循环，选中并居中到该节点。
    pub(crate) fn step_search(&mut self, delta: isize) {
        if self.search_hits.is_empty() {
            return;
        }
        let length = self.search_hits.len() as isize;
        let next = (self.search_index as isize + delta).rem_euclid(length) as usize;
        self.search_index = next;
        let id = self.search_hits[next].id;
        self.jump_search_to(id);
    }

    /// 跳转到某个搜索结果：同步大纲选中、居中并把画布高亮切过去。
    pub(crate) fn jump_search_to(&mut self, id: TopicId) {
        if let Some(index) = self.search_hits.iter().position(|hit| hit.id == id) {
            self.search_index = index;
        }
        self.search_highlight = Some(id);
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if let Err(error) = state.app.select(id) {
            eprintln!("搜索跳转失败: {error}");
            return;
        }
        self.rebuild_layout();
        self.center_on(id);
        self.update_ime_area();
        self.request_redraw();
    }

    /// 重算到期提醒（批10）；有逾期项时自动打开面板。
    pub(crate) fn refresh_reminders(&mut self) {
        let today = crate::paths::today_string();
        let rows = self
            .state
            .as_ref()
            .map(|state| state.app.due_items(&today, 7))
            .unwrap_or_default();
        let has_overdue = rows.iter().any(|(.., overdue)| *overdue);
        self.reminders = rows;
        if has_overdue {
            self.reminders_open = true;
        }
    }

    /// 把当前关键字在全文里一次性替换掉（标题 / 备注 / 公式），一次撤销。
    pub(crate) fn replace_all_search(&mut self) {
        let needle = self.search_query.trim().to_owned();
        if needle.is_empty() {
            return;
        }
        let replacement = self.search_replace.clone();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.replace_text(&needle, &replacement) {
            Ok(report) => {
                let note = format!(
                    "{} {} 处标题 / {} 处备注 / {} 处公式 / {} 处清单 / {} 处表格 / {} 处演说备注 / {} 处链接 / {} 个标签",
                    t("已替换"),
                    report.titles,
                    report.notes,
                    report.formulas,
                    report.checklists,
                    report.tables,
                    report.speaker,
                    report.hyperlinks,
                    report.labels
                );
                self.search_replace_note = note;
                if report.total() > 0 {
                    self.rebuild_layout();
                    self.refresh_search();
                }
                self.request_redraw();
            }
            Err(error) => {
                eprintln!("替换失败: {error}");
            }
        }
    }

    /// 搜索面板打开时接管键盘；返回 false 表示交给常规快捷键（如 Ctrl+S）。
    pub(crate) fn handle_search_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        match &event.logical_key {
            WinitKey::Named(NamedKey::Escape) => self.close_search(),
            WinitKey::Named(NamedKey::Tab) => {
                self.search_replace_active = !self.search_replace_active;
                self.request_redraw();
            }
            WinitKey::Named(NamedKey::Backspace) => {
                if self.search_replace_active {
                    self.search_replace.pop();
                } else {
                    self.search_query.pop();
                    self.refresh_search();
                }
            }
            WinitKey::Named(NamedKey::ArrowDown) => self.step_search(1),
            WinitKey::Named(NamedKey::ArrowUp) => self.step_search(-1),
            WinitKey::Named(NamedKey::Enter) => {
                if let Some(hit) = self.search_hits.get(self.search_index) {
                    let id = hit.id;
                    self.jump_search_to(id);
                }
            }
            WinitKey::Named(NamedKey::Space) => {
                if self.search_replace_active {
                    self.search_replace.push(' ');
                } else {
                    self.search_query.push(' ');
                    self.refresh_search();
                }
            }
            _ => {
                if let Some(text) = event.text.as_ref() {
                    if !text.is_empty() {
                        if self.search_replace_active {
                            self.search_replace.push_str(text);
                        } else {
                            self.search_query.push_str(text);
                            self.refresh_search();
                        }
                    }
                }
            }
        }
        true
    }
}
