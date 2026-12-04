//! 节点结构编辑：增删、移动、折叠、缩进、合并拆分等整体树操作。

use super::*;

impl MindMapApp {
    /// 新建自由主题并选中，`position` 是节点中心的世界坐标；不参与树布局（M02-07）。
    pub fn insert_floating(&mut self, position: [f32; 2]) -> Result<TopicId, CoreError> {
        self.commit_edit()?;
        let id = self.documents.insert_floating("自由主题", position)?;
        self.selected = id;
        self.multi.clear();
        self.dirty = true;
        Ok(id)
    }

    /// 拖动自由主题后更新位置；只对无父节点的节点生效。
    pub fn move_floating(&mut self, id: TopicId, position: [f32; 2]) -> Result<(), CoreError> {
        self.documents.set_position(id, position)?;
        self.dirty = true;
        Ok(())
    }

    pub fn is_floating(&self, id: TopicId) -> bool {
        self.documents.document().is_floating(id)
    }

    pub fn delete_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let fallback = self
            .document()
            .topic(self.selected)
            .and_then(|topic| topic.parent)
            .unwrap_or(self.document().root());
        let removed = self.documents.delete_topics(&ids)?;
        if removed > 0 {
            self.dirty = true;
            self.multi.clear();
            self.selected = if self.documents.document().topic(fallback).is_some() {
                fallback
            } else {
                self.documents.document().root()
            };
        }
        Ok(removed)
    }

    pub fn toggle_collapsed_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let mut changed = 0;
        for id in ids {
            let Some(topic) = self.documents.document().topic(id) else {
                continue;
            };
            if topic.children.is_empty() {
                continue;
            }
            let next = !topic.collapsed;
            self.documents.set_collapsed(id, next)?;
            changed += 1;
        }
        if changed > 0 {
            self.dirty = true;
        }
        Ok(changed)
    }

    /// 大纲视图的折叠箭头：只切换该节点的展开状态，不改变选中。
    pub fn toggle_collapsed(&mut self, id: TopicId) -> Result<bool, CoreError> {
        self.commit_edit()?;
        let Some(topic) = self.documents.document().topic(id) else {
            return Err(CoreError::UnknownTopic(id));
        };
        if topic.children.is_empty() {
            return Ok(false);
        }
        let next = !topic.collapsed;
        self.documents.set_collapsed(id, next)?;
        self.dirty = true;
        Ok(true)
    }

    /// Shift+Tab：把选中节点提升一级，插到原父节点后面（M05-01）。
    pub fn outdent_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let root = self.documents.document().root();
        let mut changed = 0;
        for id in self.selection() {
            let Some(parent) = self
                .documents
                .document()
                .topic(id)
                .and_then(|topic| topic.parent)
            else {
                continue;
            };
            if parent == root {
                continue;
            }
            let Some(grand) = self
                .documents
                .document()
                .topic(parent)
                .and_then(|topic| topic.parent)
            else {
                continue;
            };
            let index = self
                .documents
                .document()
                .topic(grand)
                .and_then(|topic| {
                    topic
                        .children
                        .iter()
                        .position(|child| *child == parent)
                        .map(|position| position + 1)
                })
                .unwrap_or(0);
            self.documents.move_topic(id, grand, index)?;
            changed += 1;
        }
        if changed > 0 {
            self.dirty = true;
        }
        Ok(changed)
    }

    /// 拖动落点提交：把当前选中节点移动到目标父节点/位置。
    pub fn move_selected_to(
        &mut self,
        to_parent: TopicId,
        to_index: usize,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids: Vec<TopicId> = self
            .selection()
            .into_iter()
            .filter(|id| {
                *id != self.documents.document().root()
                    && !self.documents.document().is_floating(*id)
            })
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        // 整批移动合成一次撤销：拖动多个节点后按一次 Ctrl+Z 就全回来
        self.documents.move_topics(&ids, to_parent, to_index)?;
        self.dirty = true;
        Ok(())
    }

    /// 大纲拖拽落点提交：把 `id` 移到 `target` 之前/之后或作为其第一个子节点（批2）。
    pub fn move_topic_to(
        &mut self,
        id: TopicId,
        target: TopicId,
        position: DropPosition,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        let document = self.documents.document();
        if id == document.root()
            || id == target
            || document.is_floating(id)
            || document.is_floating(target)
        {
            return Ok(());
        }
        // 不能把节点拖进自己的后代
        if self.documents.is_ancestor(id, target).unwrap_or(false) {
            return Ok(());
        }
        let target_is_root = target == document.root();
        match position {
            DropPosition::Child => {
                let index = document.topic(target).unwrap().children.len();
                self.documents.move_topic(id, target, index)?;
            }
            DropPosition::Before | DropPosition::After if target_is_root => return Ok(()),
            DropPosition::Before | DropPosition::After => {
                let parent = document
                    .topic(target)
                    .and_then(|topic| topic.parent)
                    .ok_or(CoreError::UnknownTopic(target))?;
                let base = document
                    .topic(parent)
                    .and_then(|topic| topic.children.iter().position(|child| *child == target))
                    .ok_or(CoreError::UnknownTopic(target))?;
                let index = match position {
                    DropPosition::Before => base,
                    DropPosition::After => base + 1,
                    DropPosition::Child => unreachable!(),
                };
                self.documents.move_topic(id, parent, index)?;
            }
        }
        self.dirty = true;
        Ok(())
    }

    /// 大纲内联重命名：标题改为纯文本，并清掉富文本区间（批2）。
    pub fn rename_topic(&mut self, id: TopicId, title: String) -> Result<(), CoreError> {
        self.set_title_with_runs(id, title, Vec::new())
    }

    /// 在当前节点下新增子节点，选中新节点并返回其 id（批2）。
    pub fn insert_child(&mut self, id: TopicId) -> Result<TopicId, CoreError> {
        self.commit_edit()?;
        let child = self.documents.insert_topic(id, "")?;
        self.dirty = true;
        self.selected = child;
        self.multi.clear();
        Ok(child)
    }

    /// 在当前节点后新增兄弟节点（父节点下），选中新节点并返回其 id（批2）。
    pub fn insert_sibling(&mut self, id: TopicId) -> Result<TopicId, CoreError> {
        self.commit_edit()?;
        let document = self.documents.document();
        if id == document.root() {
            return Ok(id);
        }
        let parent = document
            .topic(id)
            .and_then(|topic| topic.parent)
            .ok_or(CoreError::UnknownTopic(id))?;
        let sibling = self.documents.insert_topic(parent, "")?;
        // 追加后调整到目标节点的正后方，保证大纲顺序符合直觉
        if let Some(topic) = self.documents.document().topic(parent) {
            let index = topic
                .children
                .iter()
                .position(|child| *child == id)
                .map(|position| position + 1)
                .unwrap_or(topic.children.len());
            self.documents.move_topic(sibling, parent, index)?;
        }
        self.dirty = true;
        self.selected = sibling;
        self.multi.clear();
        Ok(sibling)
    }

    /// 删除指定节点及其子树；根节点不会被删除（批2）。
    pub fn delete_topic(&mut self, id: TopicId) -> Result<usize, CoreError> {
        self.commit_edit()?;
        if id == self.documents.document().root() {
            return Ok(0);
        }
        let removed = self.documents.delete_topics(&[id])?;
        if removed > 0 {
            self.dirty = true;
            if self.selected == id || self.multi.contains(&id) {
                self.selected = self.documents.document().root();
                self.multi.clear();
            }
        }
        Ok(removed)
    }

    /// Tab：把节点降级为其前一个兄弟的子节点（批2）。
    pub fn indent_topic(&mut self, id: TopicId) -> Result<(), CoreError> {
        self.commit_edit()?;
        let document = self.documents.document();
        if id == document.root() {
            return Ok(());
        }
        let parent = document
            .topic(id)
            .and_then(|topic| topic.parent)
            .ok_or(CoreError::UnknownTopic(id))?;
        let position = document
            .topic(parent)
            .and_then(|topic| topic.children.iter().position(|child| *child == id));
        let Some(position) = position else {
            return Ok(());
        };
        if position == 0 {
            return Ok(());
        }
        let previous = document.topic(parent).unwrap().children[position - 1];
        let index = document.topic(previous).unwrap().children.len();
        self.documents.move_topic(id, previous, index)?;
        self.dirty = true;
        Ok(())
    }

    /// 一键整理自由主题：按网格重排到原点右下方（批3）。
    pub fn tidy_floating_topics(&mut self, spacing: f32) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let floating: Vec<TopicId> = self
            .documents
            .document()
            .floating_roots()
            .map(|topic| topic.id)
            .collect();
        if floating.is_empty() {
            return Ok(0);
        }
        let spacing = spacing.max(32.0);
        let columns = 4usize;
        for (index, id) in floating.into_iter().enumerate() {
            let row = (index / columns) as f32;
            let column = (index % columns) as f32;
            self.documents
                .set_position(id, [column * spacing, row * spacing])?;
        }
        self.dirty = true;
        Ok(self.documents.document().floating_roots().count())
    }
}
