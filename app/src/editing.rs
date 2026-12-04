//! 文本编辑与会话访问：进入/提交编辑、键盘分发、选择清理。

use super::*;

impl MindMapApp {
    pub fn document(&self) -> &Document {
        self.documents.document()
    }

    /// 同时拿到文档与文本引擎，供渲染层在不克隆文档的前提下取字形。
    pub fn document_and_text(&mut self) -> (&Document, &mut TextEngine) {
        (self.documents.document(), &mut self.text)
    }

    /// 选中某个节点（点击命中）。会先提交正在进行的编辑。
    pub fn select(&mut self, id: TopicId) -> Result<(), CoreError> {
        if self.documents.document().topic(id).is_none() {
            return Err(CoreError::UnknownTopic(id));
        }
        self.commit_edit()?;
        self.selected = id;
        self.multi.clear();
        Ok(())
    }

    pub fn documents(&self) -> &DocumentEditor {
        &self.documents
    }

    pub fn text(&self) -> &TextEngine {
        &self.text
    }

    pub fn text_mut(&mut self) -> &mut TextEngine {
        &mut self.text
    }

    pub fn selected(&self) -> TopicId {
        self.selected
    }

    pub fn is_editing(&self) -> bool {
        self.active_edit.is_some()
    }

    pub fn begin_edit(&mut self) {
        self.begin_edit_with_current_title();
    }

    fn begin_edit_with_current_title(&mut self) {
        if self.active_edit.is_some() {
            return;
        }
        let original = self
            .document()
            .topic(self.selected)
            .expect("selected topic exists")
            .title
            .clone();
        let editor = self
            .text
            .create_editor(&original, self.layout_config.max_text_width);
        self.active_edit = Some(ActiveEdit {
            topic: self.selected,
            editor,
        });
    }

    fn begin_replacing_title(&mut self) {
        self.begin_edit_with_current_title();
        let active = self.active_edit.as_mut().expect("edit just started");
        active.editor = self
            .text
            .create_editor("", self.layout_config.max_text_width);
    }

    pub fn commit_edit(&mut self) -> Result<(), CoreError> {
        let Some(active) = self.active_edit.take() else {
            return Ok(());
        };
        let text = active.editor.text();
        let changed = self
            .documents
            .document()
            .topic(active.topic)
            .is_some_and(|topic| topic.title != text);
        self.documents.set_title(active.topic, text)?;
        if changed {
            self.dirty = true;
        }
        Ok(())
    }

    pub fn input_text(&mut self, value: &str) -> Result<(), CoreError> {
        for character in value.chars() {
            self.handle_key(Key::Character(character))?;
        }
        Ok(())
    }

    pub fn handle_key(&mut self, key: Key) -> Result<(), CoreError> {
        match key {
            Key::Character(character) => {
                if self.active_edit.is_none() {
                    self.begin_replacing_title();
                }
                let active = self.active_edit.as_mut().expect("edit just started");
                self.text
                    .edit(&mut active.editor, TextInput::Insert(character));
            }
            Key::Backspace | Key::ArrowLeft | Key::ArrowRight => {
                self.begin_edit_with_current_title();
                let input = match key {
                    Key::Backspace => TextInput::Backspace,
                    Key::ArrowLeft => TextInput::Left,
                    Key::ArrowRight => TextInput::Right,
                    _ => unreachable!(),
                };
                let active = self.active_edit.as_mut().expect("edit just started");
                self.text.edit(&mut active.editor, input);
            }
            Key::Tab => {
                self.commit_edit()?;
                let id = self.documents.insert_topic(self.selected, "")?;
                self.selected = id;
                self.dirty = true;
                self.begin_edit_with_current_title();
            }
            Key::Enter => {
                if self.active_edit.is_some() {
                    self.commit_edit()?;
                } else {
                    let selected = self
                        .document()
                        .topic(self.selected)
                        .expect("selected exists");
                    let parent = selected.parent.unwrap_or(self.selected);
                    let id = self.documents.insert_topic(parent, "")?;
                    self.selected = id;
                    self.dirty = true;
                    self.begin_edit_with_current_title();
                }
            }
            Key::Delete => {
                if let Some(active) = self.active_edit.as_mut() {
                    self.text.edit(&mut active.editor, TextInput::Delete);
                } else {
                    self.delete_selection()?;
                }
            }
            Key::Escape => {
                self.active_edit = None;
            }
            Key::Undo => {
                self.commit_edit()?;
                if self.documents.undo()? {
                    self.dirty = true;
                }
                self.ensure_selection_exists();
            }
            Key::Redo => {
                self.commit_edit()?;
                if self.documents.redo()? {
                    self.dirty = true;
                }
                self.ensure_selection_exists();
            }
            Key::ArrowUp | Key::ArrowDown => {
                if self.active_edit.is_none() {
                    let delta = if matches!(key, Key::ArrowUp) { -1 } else { 1 };
                    self.move_selection_sibling(delta);
                }
            }
            Key::FocusParent => {
                self.commit_edit()?;
                if let Some(parent) = self
                    .document()
                    .topic(self.selected)
                    .expect("selected exists")
                    .parent
                {
                    self.selected = parent;
                    self.multi.clear();
                }
            }
            Key::ToggleCollapse => {
                self.toggle_collapsed_selection()?;
            }
            Key::Outdent => {
                self.outdent_selection()?;
            }
            Key::SelectAll => {
                self.commit_edit()?;
                let ids = self
                    .document()
                    .topics()
                    .map(|topic| topic.id)
                    .collect::<Vec<_>>();
                self.select_many(&ids);
            }
            Key::Copy => {
                self.copy_selection()?;
            }
            Key::Paste => {
                self.paste_clipboard()?;
            }
        }
        Ok(())
    }

    fn ensure_selection_exists(&mut self) {
        if self.document().topic(self.selected).is_none() {
            self.selected = self.document().root();
        }
    }

    /// 在同级兄弟间上下移动选中（批7 全键盘导航）。根节点无兄弟，保持不动。
    fn move_selection_sibling(&mut self, delta: isize) {
        let doc = self.document();
        let Some(topic) = doc.topic(self.selected) else {
            return;
        };
        let siblings = match topic.parent {
            Some(parent) => doc
                .topic(parent)
                .map(|parent| parent.children.clone())
                .unwrap_or_default(),
            None => return,
        };
        let Some(index) = siblings.iter().position(|id| *id == self.selected) else {
            return;
        };
        let len = siblings.len();
        let next = ((index as isize + delta).clamp(0, len as isize - 1)) as usize;
        self.selected = siblings[next];
        self.multi.clear();
    }
}
