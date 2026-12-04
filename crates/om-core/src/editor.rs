//! 编辑接口：在 `Document` 之上维护撤销/重做与批量操作。

use crate::*;
use std::sync::atomic::{AtomicU64, Ordering};

/// 全局递增的文档版本号：跨文档、跨标签都不会重复。
pub(crate) fn next_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug)]
pub struct DocumentEditor {
    pub(crate) document: Document,
    /// 文档内容的分水岭编号：每次真正改动文档就取一个全局唯一的号。
    ///
    /// 全局递增而不是从 1 数起：窗口层拿它判断"这份文档自上次排版后有没有变过"，
    /// 换文档、切标签时新旧编号绝不能撞上，否则会误判成"没变"而沿用旧几何。
    pub(crate) revision: u64,
    /// 一个栈帧 = 一次用户操作，可能含多条原子 op（批量删除/移动）。
    pub(crate) undo: Vec<Vec<EditOp>>,
    pub(crate) redo: Vec<Vec<EditOp>>,
}

/// 撤销栈最多保留多少帧：一帧可能是一次整批删除/移动，帧数不封顶时
/// 长时间编辑会让历史只涨不落。超出的最旧帧直接丢弃（标准编辑器的做法）。
pub const MAX_UNDO_FRAMES: usize = 200;

impl DocumentEditor {
    pub fn new(root_title: impl Into<String>) -> Self {
        Self {
            document: Document::new(root_title),
            revision: next_revision(),
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// 从已加载的文档接管编辑，撤销栈清空（打开文件不应能撤销到上一个文件）。
    pub fn from_document(document: Document) -> Self {
        let mut editor = Self {
            document,
            revision: next_revision(),
            undo: Vec::new(),
            redo: Vec::new(),
        };
        // 老文件里的书签可能指向已删除的节点：接管时静默清掉，不产生撤销帧。
        editor.prune_bookmarks();
        editor
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// 入栈并把超限的最旧帧丢掉，保证 `undo_len() <= MAX_UNDO_FRAMES`。
    fn push_undo(&mut self, batch: Vec<EditOp>) {
        self.undo.push(batch);
        if self.undo.len() > MAX_UNDO_FRAMES {
            let overflow = self.undo.len() - MAX_UNDO_FRAMES;
            self.undo.drain(0..overflow);
        }
    }

    /// 文档内容的版本号：只要内容真的被改过就换新号，只改选择/视图不变。
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn execute(&mut self, op: EditOp) -> Result<(), CoreError> {
        self.execute_batch(vec![op])
    }

    /// 把多条原子操作合并成一次撤销。任一步失败会回滚已执行部分。
    pub fn execute_batch(&mut self, ops: Vec<EditOp>) -> Result<(), CoreError> {
        if ops.is_empty() {
            return Ok(());
        }
        let mut applied: Vec<&EditOp> = Vec::with_capacity(ops.len());
        for op in &ops {
            if let Err(error) = self.document.apply(op) {
                for done in applied.iter().rev() {
                    let _ = self.document.revert(done);
                }
                return Err(error);
            }
            applied.push(op);
        }
        self.push_undo(ops);
        self.redo.clear();
        self.revision = next_revision();
        Ok(())
    }

    pub fn insert_topic(
        &mut self,
        parent: TopicId,
        title: impl Into<String>,
    ) -> Result<TopicId, CoreError> {
        let index = self
            .document
            .topic(parent)
            .ok_or(CoreError::UnknownTopic(parent))?
            .children
            .len();
        let id = TopicId(self.document.next_id);
        self.execute(EditOp::InsertTopic {
            parent,
            index,
            subtree: TopicSnapshot {
                id,
                title: title.into(),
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
            },
        })?;
        Ok(id)
    }

    /// 新建自由主题，位置是节点中心的世界坐标；不参与树布局。
    pub fn insert_floating(
        &mut self,
        title: impl Into<String>,
        position: [f32; 2],
    ) -> Result<TopicId, CoreError> {
        let id = TopicId(self.document.next_id);
        self.execute(EditOp::InsertFloating {
            subtree: TopicSnapshot {
                id,
                title: title.into(),
                collapsed: false,
                children: Vec::new(),
                position: Some(position),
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
            },
        })?;
        Ok(id)
    }

    /// 移动自由主题；只接受非根、无父节点的节点。
    pub fn set_position(&mut self, id: TopicId, position: [f32; 2]) -> Result<(), CoreError> {
        let topic = self.document.topic(id).ok_or(CoreError::UnknownTopic(id))?;
        if !self.document.is_floating(id) {
            return Err(CoreError::InvalidMove(id));
        }
        let old = topic.position.unwrap_or_default();
        if old == position {
            return Ok(());
        }
        self.execute(EditOp::SetPosition {
            id,
            old,
            new: position,
        })
    }

    pub fn delete_topic(&mut self, id: TopicId) -> Result<(), CoreError> {
        if id == self.document.root {
            return Err(CoreError::CannotDeleteRoot);
        }
        if self.document.is_floating(id) {
            let subtree = self.document.snapshot(id)?;
            let mut ops = vec![EditOp::DeleteFloating {
                subtree: subtree.clone(),
            }];
            ops.extend(self.element_cleanup_ops(std::slice::from_ref(&subtree)));
            return self.execute_batch(ops);
        }
        let (parent, index) = self.document.child_location(id)?;
        let subtree = self.document.snapshot(id)?;
        let mut ops = vec![EditOp::DeleteTopic {
            parent,
            index,
            subtree: subtree.clone(),
        }];
        ops.extend(self.element_cleanup_ops(std::slice::from_ref(&subtree)));
        self.execute_batch(ops)
    }

    /// 把节点移到另一个父节点下的指定下标；进撤销栈。
    pub fn move_topic(
        &mut self,
        id: TopicId,
        to_parent: TopicId,
        to_index: usize,
    ) -> Result<(), CoreError> {
        if id == self.document.root {
            return Err(CoreError::InvalidMove(id));
        }
        let (from_parent, from_index) = self.document.child_location(id)?;
        if from_parent == to_parent && from_index == to_index {
            return Ok(());
        }
        self.execute(EditOp::MoveTopic {
            id,
            from_parent,
            from_index,
            to_parent,
            to_index,
        })
    }

    /// 批量移动：整批合并成一次撤销（拖动多选时用）。
    ///
    /// 逐个按当前位置摘取并插入到 `to_parent` 的 `to_index` 起，插入位置随插入递增；
    /// 中途失败按已执行的逆序回滚，不留下半截改动。
    pub fn move_topics(
        &mut self,
        ids: &[TopicId],
        to_parent: TopicId,
        to_index: usize,
    ) -> Result<usize, CoreError> {
        let mut ops: Vec<EditOp> = Vec::new();
        let mut index = to_index;
        for id in ids {
            if *id == self.document.root || *id == to_parent {
                continue;
            }
            let (from_parent, from_index) = match self.document.child_location(*id) {
                Ok(location) => location,
                Err(error) => {
                    for done in ops.iter().rev() {
                        let _ = self.document.revert(done);
                    }
                    return Err(error);
                }
            };
            if from_parent == to_parent && from_index == index {
                index += 1;
                continue;
            }
            let op = EditOp::MoveTopic {
                id: *id,
                from_parent,
                from_index,
                to_parent,
                to_index: index,
            };
            if let Err(error) = self.document.apply(&op) {
                for done in ops.iter().rev() {
                    let _ = self.document.revert(done);
                }
                return Err(error);
            }
            ops.push(op);
            index += 1;
        }
        let moved = ops.len();
        if moved > 0 {
            self.push_undo(ops);
            self.redo.clear();
        }
        Ok(moved)
    }

    pub fn snapshot_of(&self, id: TopicId) -> Result<TopicSnapshot, CoreError> {
        self.document.snapshot(id)
    }

    /// 复制子树（含后代），返回新子树根 ID。用于复制粘贴与拖拽复制。
    pub fn insert_copy(
        &mut self,
        parent: TopicId,
        index: usize,
        snapshot: &TopicSnapshot,
    ) -> Result<TopicId, CoreError> {
        let copy = self.remap_snapshot(snapshot);
        let new_id = copy.id;
        self.execute(EditOp::InsertTopic {
            parent,
            index,
            subtree: copy,
        })?;
        Ok(new_id)
    }

    fn remap_snapshot(&mut self, snapshot: &TopicSnapshot) -> TopicSnapshot {
        let id = self.document.allocate_id();
        let children = snapshot
            .children
            .iter()
            .map(|child| self.remap_snapshot(child))
            .collect();
        TopicSnapshot {
            id,
            title: snapshot.title.clone(),
            collapsed: snapshot.collapsed,
            children,
            position: snapshot.position,
            layout: snapshot.layout,
            shape: snapshot.shape,
            style: snapshot.style.clone(),
            notes: snapshot.notes.clone(),
            markers: snapshot.markers.clone(),
            labels: snapshot.labels.clone(),
            hyperlink: snapshot.hyperlink.clone(),
            runs: snapshot.runs.clone(),
            icons: snapshot.icons.clone(),
            formula: snapshot.formula.clone(),
            image: snapshot.image.clone(),
            attachments: snapshot.attachments.clone(),
            priority: snapshot.priority,
            progress: snapshot.progress,
            due: snapshot.due.clone(),
            start: snapshot.start.clone(),
            milestone: snapshot.milestone,
            deps: snapshot.deps.clone(),
            checklist: snapshot.checklist.clone(),
            table: snapshot.table.clone(),
            speaker_notes: snapshot.speaker_notes.clone(),
            extra: snapshot.extra.clone(),
        }
    }

    pub fn undo(&mut self) -> Result<bool, CoreError> {
        let Some(batch) = self.undo.pop() else {
            return Ok(false);
        };
        for op in batch.iter().rev() {
            if let Err(error) = self.document.revert(op) {
                self.undo.push(batch);
                return Err(error);
            }
        }
        self.redo.push(batch);
        self.revision = next_revision();
        Ok(true)
    }

    pub fn redo(&mut self) -> Result<bool, CoreError> {
        let Some(batch) = self.redo.pop() else {
            return Ok(false);
        };
        for op in &batch {
            if let Err(error) = self.document.apply(op) {
                self.redo.push(batch);
                return Err(error);
            }
        }
        self.undo.push(batch);
        self.revision = next_revision();
        Ok(true)
    }

    /// 批量删除：自动跳过祖先也被选中的节点，并合并为一次撤销。
    pub fn delete_topics(&mut self, ids: &[TopicId]) -> Result<usize, CoreError> {
        let mut targets = Vec::new();
        for id in ids {
            if *id == self.document.root() {
                continue;
            }
            if self.document.topic(*id).is_none() {
                continue;
            }
            let has_selected_ancestor = ids
                .iter()
                .any(|other| *other != *id && self.is_ancestor(*other, *id).unwrap_or(false));
            if !has_selected_ancestor {
                targets.push(*id);
            }
        }
        if targets.is_empty() {
            return Ok(0);
        }
        let mut ops = Vec::with_capacity(targets.len());
        let mut removed = Vec::with_capacity(targets.len());
        for id in &targets {
            let subtree = self.document.snapshot(*id)?;
            let op = if self.document.is_floating(*id) {
                EditOp::DeleteFloating {
                    subtree: subtree.clone(),
                }
            } else {
                let (parent, index) = self.document.child_location(*id)?;
                EditOp::DeleteTopic {
                    parent,
                    index,
                    subtree: subtree.clone(),
                }
            };
            removed.push(subtree);
            ops.push(op);
        }
        ops.extend(self.element_cleanup_ops(&removed));
        let count = targets.len();
        self.execute_batch(ops)?;
        Ok(count)
    }

    /// `ancestor` 是否是 `descendant` 的祖先（不含自身）。
    pub fn is_ancestor(&self, ancestor: TopicId, descendant: TopicId) -> Result<bool, CoreError> {
        let mut current = self
            .document
            .topic(descendant)
            .ok_or(CoreError::UnknownTopic(descendant))?
            .parent;
        let mut guard = 0usize;
        while let Some(id) = current {
            if id == ancestor {
                return Ok(true);
            }
            guard += 1;
            if guard > self.document.topics.len() {
                break;
            }
            current = self
                .document
                .topic(id)
                .ok_or(CoreError::UnknownTopic(id))?
                .parent;
        }
        Ok(false)
    }
}

/// 外观预览（含拖动中的每帧写入）也算内容变过，好让窗口层重新排版。
pub(crate) fn next_revision_for_style() -> u64 {
    next_revision()
}
