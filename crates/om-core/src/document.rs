//! 文档容器：根节点、节点表、文档级元素集合、外观与未知字段，以及全部只读访问与构造入口。

use crate::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub(crate) root: TopicId,
    pub(crate) next_id: u64,
    pub(crate) topics: BTreeMap<TopicId, Topic>,
    /// 联系线、外框、概要都是文档级元素；旧文件缺这些字段时按空集合读入。
    #[serde(default)]
    pub(crate) relationships: Vec<Relationship>,
    #[serde(default)]
    pub(crate) boundaries: Vec<Boundary>,
    #[serde(default)]
    pub(crate) summaries: Vec<Summary>,
    #[serde(default)]
    pub(crate) next_element_id: u64,
    /// 书签（批10）：收藏的节点，按加入顺序排列；旧文件缺字段时为空。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) bookmarks: Vec<TopicId>,
    /// 文档外观（M14）：节点 / 连线 / 背景的默认样式。
    ///
    /// 始终序列化：老文件没有这个字段才视为「未设置」，读入时补默认外观；
    /// 用户主动清空样式（跟随主题）后保存会写入空对象，不会被误判成老文件。
    #[serde(default)]
    pub(crate) style: DocumentStyle,
    #[serde(flatten)]
    pub(crate) extra: ExtraMap,
}

impl Document {
    /// 老文件没有 `style` 字段（读进来全为空）时补上新默认外观。
    ///
    /// 只在「完全没样式」时补，用户主动选过「跟随主题」的文档不会被覆盖。
    pub fn adopt_default_style(&mut self) {
        if self.style.is_default() {
            self.style = DocumentStyle::modern();
        }
    }

    /// 只写样式、不记历史；供外观面板拖动时的即时预览。
    pub(crate) fn preview_style(&mut self, style: DocumentStyle) {
        self.style = style;
    }

    /// 给刚建出来的空文档定初始外观（外壳联动用）。
    ///
    /// 只允许在没有编辑历史的时刻调用：它不进撤销栈，等同于"出生时就是这套样子"。
    pub fn adopt_style(&mut self, style: DocumentStyle) {
        self.style = style;
    }
}

impl Document {
    pub fn new(root_title: impl Into<String>) -> Self {
        let root = TopicId(1);
        let topic = Topic {
            id: root,
            title: root_title.into(),
            parent: None,
            children: Vec::new(),
            collapsed: false,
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
        };
        Self {
            root,
            next_id: 2,
            topics: BTreeMap::from([(root, topic)]),
            relationships: Vec::new(),
            boundaries: Vec::new(),
            summaries: Vec::new(),
            next_element_id: 1,
            bookmarks: Vec::new(),
            style: DocumentStyle::modern(),
            extra: ExtraMap::new(),
        }
    }

    pub fn root(&self) -> TopicId {
        self.root
    }

    /// 只保留从根往下 `keep_depth` 层主题（0 表示只有根），其余节点与外部元素全部丢弃。
    ///
    /// 大文档打开时先用它在主线程排一个骨架，整份文档的完整排版放到后台线程做。
    pub fn trunk(&self, keep_depth: usize) -> Document {
        let mut kept: BTreeMap<TopicId, Topic> = BTreeMap::new();
        let mut queue = std::collections::VecDeque::from([(self.root, 0usize)]);
        while let Some((id, depth)) = queue.pop_front() {
            // 根始终保留；其它节点只在深浅于 `keep_depth` 时保留
            if depth > 0 && depth >= keep_depth {
                continue;
            }
            let Some(topic) = self.topics.get(&id) else {
                continue;
            };
            let mut copy = topic.clone();
            if topic.collapsed || depth + 1 >= keep_depth {
                copy.children.clear();
            } else {
                copy.children
                    .retain(|child| self.topics.contains_key(child));
                for child in &copy.children {
                    queue.push_back((*child, depth + 1));
                }
            }
            kept.insert(id, copy);
        }
        Document {
            root: self.root,
            next_id: self.next_id,
            topics: kept,
            relationships: Vec::new(),
            boundaries: Vec::new(),
            summaries: Vec::new(),
            next_element_id: self.next_element_id,
            bookmarks: self.bookmarks.clone(),
            style: self.style.clone(),
            extra: self.extra.clone(),
        }
    }

    /// 文档级未知字段，供格式层做前后兼容断言。
    pub fn extra(&self) -> &ExtraMap {
        &self.extra
    }

    /// 取走一个文档级未知字段：读写层把 `schemaVersion` 暂存在 extra 里做版本
    /// 校验，校验完必须摘掉，否则下次保存会把版本号当业务字段再写一遍。
    pub fn take_extra(&mut self, key: &str) -> Option<serde_json::Value> {
        self.extra.remove(key)
    }

    /// 让下一个分配的 ID 大于当前最大 ID，防止外部文件里的 next_id 偏小导致 ID 复用。
    pub fn repair_next_id(&mut self) {
        let max_id = self
            .topics
            .keys()
            .map(|id| id.0)
            .max()
            .unwrap_or(self.root.0);
        self.next_id = self.next_id.max(max_id + 1);
        let max_element = self
            .relationships
            .iter()
            .map(|element| element.id.0)
            .chain(self.boundaries.iter().map(|element| element.id.0))
            .chain(self.summaries.iter().map(|element| element.id.0))
            .max()
            .unwrap_or(0);
        self.next_element_id = self.next_element_id.max(max_element + 1);
    }

    pub fn relationships(&self) -> &[Relationship] {
        &self.relationships
    }

    pub fn boundaries(&self) -> &[Boundary] {
        &self.boundaries
    }

    pub fn summaries(&self) -> &[Summary] {
        &self.summaries
    }

    pub fn relationship(&self, id: ElementId) -> Option<&Relationship> {
        self.relationships.iter().find(|element| element.id == id)
    }

    pub fn boundary(&self, id: ElementId) -> Option<&Boundary> {
        self.boundaries.iter().find(|element| element.id == id)
    }

    pub fn summary(&self, id: ElementId) -> Option<&Summary> {
        self.summaries.iter().find(|element| element.id == id)
    }

    pub(crate) fn relationship_mut(
        &mut self,
        id: ElementId,
    ) -> Result<&mut Relationship, CoreError> {
        self.relationships
            .iter_mut()
            .find(|element| element.id == id)
            .ok_or(CoreError::UnknownElement(id))
    }

    pub(crate) fn boundary_mut(&mut self, id: ElementId) -> Result<&mut Boundary, CoreError> {
        self.boundaries
            .iter_mut()
            .find(|element| element.id == id)
            .ok_or(CoreError::UnknownElement(id))
    }

    pub(crate) fn summary_mut(&mut self, id: ElementId) -> Result<&mut Summary, CoreError> {
        self.summaries
            .iter_mut()
            .find(|element| element.id == id)
            .ok_or(CoreError::UnknownElement(id))
    }

    /// 文档书签（批10）。
    pub fn bookmarks(&self) -> &[TopicId] {
        &self.bookmarks
    }

    pub fn topic(&self, id: TopicId) -> Option<&Topic> {
        self.topics.get(&id)
    }

    /// 取出未知字段透传表，供格式层断言前后兼容。
    pub fn topic_extra(&self, id: TopicId) -> Option<&ExtraMap> {
        self.topics.get(&id).map(|topic| &topic.extra)
    }

    /// 文档外观（M14）：节点 / 连线 / 背景的默认样式。
    pub fn style(&self) -> &DocumentStyle {
        &self.style
    }

    pub fn topics(&self) -> impl Iterator<Item = &Topic> {
        self.topics.values()
    }

    /// 自由主题：没有父节点且不是根节点，位置由 `position` 决定，不参与树布局。
    pub fn is_floating(&self, id: TopicId) -> bool {
        id != self.root
            && self
                .topics
                .get(&id)
                .is_some_and(|topic| topic.parent.is_none())
    }

    /// 所有自由主题的根，布局时逐个按自身位置摆放到树旁边。
    pub fn floating_roots(&self) -> impl Iterator<Item = &Topic> {
        self.topics
            .values()
            .filter(move |topic| topic.parent.is_none() && topic.id != self.root)
    }

    pub fn topic_count(&self) -> usize {
        self.topics.len()
    }

    pub fn depth(&self, id: TopicId) -> Option<usize> {
        let mut current = self.topic(id)?;
        let mut depth = 1;
        while let Some(parent) = current.parent {
            current = self.topic(parent)?;
            depth += 1;
        }
        Some(depth)
    }

    pub(crate) fn child_location(&self, id: TopicId) -> Result<(TopicId, usize), CoreError> {
        let topic = self.topics.get(&id).ok_or(CoreError::UnknownTopic(id))?;
        let parent = topic.parent.ok_or(CoreError::CannotDeleteRoot)?;
        let index = self
            .topics
            .get(&parent)
            .ok_or(CoreError::UnknownTopic(parent))?
            .children
            .iter()
            .position(|child| *child == id)
            .ok_or(CoreError::InvalidChildPosition)?;
        Ok((parent, index))
    }

    pub(crate) fn snapshot(&self, id: TopicId) -> Result<TopicSnapshot, CoreError> {
        let topic = self.topics.get(&id).ok_or(CoreError::UnknownTopic(id))?;
        let children = topic
            .children
            .iter()
            .map(|child| self.snapshot(*child))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(TopicSnapshot {
            id,
            title: topic.title.clone(),
            collapsed: topic.collapsed,
            children,
            position: topic.position,
            layout: topic.layout,
            shape: topic.shape,
            style: topic.style.clone(),
            notes: topic.notes.clone(),
            markers: topic.markers.clone(),
            labels: topic.labels.clone(),
            hyperlink: topic.hyperlink.clone(),
            runs: topic.runs.clone(),
            icons: topic.icons.clone(),
            formula: topic.formula.clone(),
            image: topic.image.clone(),
            attachments: topic.attachments.clone(),
            priority: topic.priority,
            progress: topic.progress,
            due: topic.due.clone(),
            start: topic.start.clone(),
            milestone: topic.milestone,
            deps: topic.deps.clone(),
            checklist: topic.checklist.clone(),
            table: topic.table.clone(),
            speaker_notes: topic.speaker_notes.clone(),
            extra: topic.extra.clone(),
        })
    }

    pub(crate) fn unlink_from_parent(&mut self, id: TopicId) -> Result<(), CoreError> {
        let (parent, index) = self.child_location(id)?;
        self.topics
            .get_mut(&parent)
            .ok_or(CoreError::UnknownTopic(parent))?
            .children
            .remove(index);
        Ok(())
    }

    pub(crate) fn detach_subtree(&mut self, id: TopicId) -> Result<TopicSnapshot, CoreError> {
        let topic = self.topics.remove(&id).ok_or(CoreError::UnknownTopic(id))?;
        let children = topic
            .children
            .iter()
            .map(|child| self.detach_subtree(*child))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(TopicSnapshot {
            id,
            title: topic.title,
            collapsed: topic.collapsed,
            children,
            position: topic.position,
            layout: topic.layout,
            shape: topic.shape,
            style: topic.style.clone(),
            notes: topic.notes,
            markers: topic.markers,
            labels: topic.labels,
            hyperlink: topic.hyperlink,
            runs: topic.runs,
            icons: topic.icons,
            formula: topic.formula,
            image: topic.image,
            attachments: topic.attachments,
            priority: topic.priority,
            progress: topic.progress,
            due: topic.due,
            start: topic.start,
            milestone: topic.milestone,
            deps: topic.deps,
            checklist: topic.checklist,
            table: topic.table,
            speaker_notes: topic.speaker_notes,
            extra: topic.extra,
        })
    }

    /// 挂回一个快照；`parent` 为 None 时按自由主题挂回，位置取自快照。
    pub(crate) fn attach_snapshot(
        &mut self,
        parent: Option<TopicId>,
        index: usize,
        snapshot: &TopicSnapshot,
    ) -> Result<(), CoreError> {
        if self.topics.contains_key(&snapshot.id) {
            return Err(CoreError::DuplicateTopic(snapshot.id));
        }
        if let Some(parent) = parent {
            let parent_topic = self
                .topics
                .get_mut(&parent)
                .ok_or(CoreError::UnknownTopic(parent))?;
            if index > parent_topic.children.len() {
                return Err(CoreError::InvalidChildPosition);
            }
            parent_topic.children.insert(index, snapshot.id);
        }
        self.next_id = self.next_id.max(snapshot.id.0 + 1);
        self.topics.insert(
            snapshot.id,
            Topic {
                id: snapshot.id,
                title: snapshot.title.clone(),
                parent,
                children: Vec::new(),
                collapsed: snapshot.collapsed,
                // 只有自由主题根保留位置，挂进树里的节点位置无意义
                position: if parent.is_none() {
                    snapshot.position
                } else {
                    None
                },
                layout: snapshot.layout,
                shape: snapshot.shape,
                style: snapshot.style.clone(),
                notes: snapshot.notes.clone(),
                markers: snapshot.markers.clone(),
                labels: snapshot.labels.clone(),
                hyperlink: snapshot.hyperlink.clone(),
                runs: normalize_runs(&snapshot.runs, snapshot.title.len()),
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
            },
        );
        for (child_index, child) in snapshot.children.iter().enumerate() {
            self.attach_snapshot(Some(snapshot.id), child_index, child)?;
        }
        Ok(())
    }

    pub(crate) fn detach_floating(&mut self, id: TopicId) -> Result<TopicSnapshot, CoreError> {
        if !self.is_floating(id) {
            return Err(CoreError::InvalidMove(id));
        }
        self.detach_subtree(id)
    }
}
