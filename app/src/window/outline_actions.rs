//! 大纲列表的动作落实：选中居中、展开收起、增删改、缩进提级与拖拽重排。

use super::*;

impl Shell {
    /// 落实大纲列表的操作：选中并居中，或切换展开状态。
    pub(crate) fn apply_outline_actions(&mut self, actions: Vec<OutlineAction>) {
        if actions.is_empty() {
            return;
        }
        for action in actions {
            match action {
                OutlineAction::Select(id) => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.select(id) {
                            eprintln!("大纲选中失败: {error}");
                            continue;
                        }
                    }
                    self.rebuild_layout();
                    self.center_on(id);
                }
                OutlineAction::Toggle(id) => {
                    if let Some(state) = self.state.as_mut() {
                        match state.app.toggle_collapsed(id) {
                            Ok(true) => {}
                            Ok(false) => continue,
                            Err(error) => {
                                eprintln!("大纲折叠失败: {error}");
                                continue;
                            }
                        }
                    }
                    self.rebuild_layout();
                }
                OutlineAction::Rename(id, title) => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.rename_topic(id, title) {
                            eprintln!("大纲重命名失败: {error}");
                            continue;
                        }
                    }
                    self.rebuild_layout();
                }
                OutlineAction::AddChild(id) => {
                    if let Some(state) = self.state.as_mut() {
                        match state.app.insert_child(id) {
                            Ok(child) => {
                                self.rebuild_layout();
                                self.center_on(child);
                            }
                            Err(error) => {
                                eprintln!("大纲新增子节点失败: {error}");
                                continue;
                            }
                        }
                    }
                }
                OutlineAction::AddSibling(id) => {
                    if let Some(state) = self.state.as_mut() {
                        match state.app.insert_sibling(id) {
                            Ok(sibling) => {
                                self.rebuild_layout();
                                self.center_on(sibling);
                            }
                            Err(error) => {
                                eprintln!("大纲新增兄弟节点失败: {error}");
                                continue;
                            }
                        }
                    }
                }
                OutlineAction::Delete(id) => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.delete_topic(id) {
                            eprintln!("大纲删除节点失败: {error}");
                            continue;
                        }
                    }
                    self.rebuild_layout();
                }
                OutlineAction::Indent(id) => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.indent_topic(id) {
                            eprintln!("大纲缩进失败: {error}");
                            continue;
                        }
                    }
                    self.rebuild_layout();
                }
                OutlineAction::Outdent(id) => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.select(id) {
                            eprintln!("大纲提升层级失败: {error}");
                            continue;
                        }
                        if let Err(error) = state.app.outdent_selection() {
                            eprintln!("大纲提升层级失败: {error}");
                            continue;
                        }
                    }
                    self.rebuild_layout();
                }
                OutlineAction::Move {
                    id,
                    target,
                    position,
                } => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.move_topic_to(id, target, position) {
                            eprintln!("大纲拖拽重排失败: {error}");
                            continue;
                        }
                    }
                    self.rebuild_layout();
                }
            }
        }
        self.update_ime_area();
        self.request_redraw();
    }
}
