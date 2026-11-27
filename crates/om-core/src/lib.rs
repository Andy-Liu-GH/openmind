use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash, Serialize, Deserialize)]
pub struct TopicId(pub u64);

/// 布局骨架类型（M03-02~08）；放在核心层，节点可以按分支覆盖整图布局（M03-16）。
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutKind {
    /// 向右树（默认，经典思维导图）
    #[default]
    Right,
    Left,
    Down,
    Up,
    LogicRight,
    LogicLeft,
    OrgDown,
    OrgUp,
    Fishbone,
    TimelineHorizontal,
    TimelineVertical,
}

impl LayoutKind {
    pub const ALL: [Self; 11] = [
        Self::Right,
        Self::Left,
        Self::Down,
        Self::Up,
        Self::LogicRight,
        Self::LogicLeft,
        Self::OrgDown,
        Self::OrgUp,
        Self::Fishbone,
        Self::TimelineHorizontal,
        Self::TimelineVertical,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Right => "思维导图·向右树",
            Self::Left => "思维导图·向左树",
            Self::Down => "思维导图·向下树",
            Self::Up => "思维导图·向上树",
            Self::LogicRight => "逻辑图·向右",
            Self::LogicLeft => "逻辑图·向左",
            Self::OrgDown => "组织架构图·向下",
            Self::OrgUp => "组织架构图·向上",
            Self::Fishbone => "鱼骨图",
            Self::TimelineHorizontal => "时间轴·水平",
            Self::TimelineVertical => "时间轴·垂直",
        }
    }
}

/// 节点形状（M04-05）：屏幕渲染用 SDF，PDF 导出用几何近似。
/// 默认直角矩形，旧文件缺字段时按默认值读入。
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeShape {
    #[default]
    Rect,
    RoundedRect,
    Ellipse,
    Capsule,
    Diamond,
    Underline,
}

impl NodeShape {
    pub const ALL: [Self; 6] = [
        Self::Rect,
        Self::RoundedRect,
        Self::Ellipse,
        Self::Capsule,
        Self::Diamond,
        Self::Underline,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rect => "直角矩形",
            Self::RoundedRect => "圆角矩形",
            Self::Ellipse => "椭圆",
            Self::Capsule => "胶囊",
            Self::Diamond => "菱形",
            Self::Underline => "下划线",
        }
    }
}

/// 节点样式覆盖（M04-01/03）：None 表示跟随主题默认值。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TopicStyle {
    /// 填充色 `#RRGGBB`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// 文字色 `#RRGGBB`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// 字号倍率（0.5~3.0）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_scale: Option<f32>,
}

impl TopicStyle {
    /// 全默认时序列化可以整段省略。
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// 未知字段透传表。读取时收集本版本不认识的键，保存时原样写回，
/// 保证用新版本写入的文件被旧版本打开再保存后不丢数据。
pub type ExtraMap = BTreeMap<String, serde_json::Value>;

/// 标记预设（M06-04）：优先级、进度、旗标、星标、笑脸等，键名写进文件，
/// 未知键按灰色圆点渲染，保证跨版本可读。
pub const MARKER_PRESETS: [(&str, &str); 8] = [
    ("priority-1", "优先级 1"),
    ("priority-2", "优先级 2"),
    ("priority-3", "优先级 3"),
    ("progress-0", "进度 0%"),
    ("progress-50", "进度 50%"),
    ("progress-100", "进度 100%"),
    ("flag", "旗标"),
    ("star", "星标"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Topic {
    pub id: TopicId,
    pub title: String,
    pub parent: Option<TopicId>,
    pub children: Vec<TopicId>,
    pub collapsed: bool,
    /// 自由主题的世界坐标中心；树内节点与根节点为 None，不参与树布局。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 2]>,
    /// 该节点子树单独使用的布局骨架；None 表示继承父级（M03-16 混合结构）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutKind>,
    /// 节点外观形状（M04-05）。
    #[serde(default)]
    pub shape: NodeShape,
    /// 节点样式覆盖（M04-01/03），缺省跟随主题。
    #[serde(default, skip_serializing_if = "TopicStyle::is_default")]
    pub style: TopicStyle,
    /// 备注（M06-03）：多行附注，独立面板编辑，不参与节点布局以外的排版。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// 标记（M06-04）：存预设键名而不是枚举，旧版本读入新标记也不会失败。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<String>,
    /// 标签（M06-05）：自定义文字标签，可多个。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    /// 超链接（M06-06）：URL 或本地文件路径。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hyperlink: Option<String>,
    #[serde(flatten)]
    pub extra: ExtraMap,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TopicSnapshot {
    pub id: TopicId,
    pub title: String,
    pub collapsed: bool,
    pub children: Vec<TopicSnapshot>,
    /// 自由主题的位置，随快照一起保存，撤销/复制粘贴才能还原。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 2]>,
    /// 分支布局覆盖也要随快照一起保存。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutKind>,
    /// 形状随快照保存，删除撤销与复制粘贴才能保留外观。
    #[serde(default)]
    pub shape: NodeShape,
    /// 样式覆盖随快照保存。
    #[serde(default, skip_serializing_if = "TopicStyle::is_default")]
    pub style: TopicStyle,
    /// 备注、标记、标签、超链接都随快照保存，删除撤销与复制粘贴不能丢内容（M06）。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hyperlink: Option<String>,
    /// 删除后撤销需要连同未知字段一起恢复，否则一次撤销会静默丢数据。
    pub extra: ExtraMap,
}

/// 高级结构元素的稳定 ID，与节点 ID 分开分配，删除节点不会让元素 ID 复用。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash, Serialize, Deserialize)]
pub struct ElementId(pub u64);

/// 联系线（M11-01）：任意两节点之间的连线，可带文字标签。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: ElementId,
    pub from: TopicId,
    pub to: TopicId,
    #[serde(default)]
    pub label: String,
}

/// 外框（M11-02）：包裹某个节点及其整个子树，可带标题。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Boundary {
    pub id: ElementId,
    pub topic: TopicId,
    #[serde(default)]
    pub title: String,
}

/// 概要（M11-03）：对同一父节点下的多个子节点汇总，生成概要节点并连线。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub id: ElementId,
    pub parent: TopicId,
    pub children: Vec<TopicId>,
    #[serde(default)]
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    root: TopicId,
    next_id: u64,
    topics: BTreeMap<TopicId, Topic>,
    /// 联系线、外框、概要都是文档级元素；旧文件缺这些字段时按空集合读入。
    #[serde(default)]
    relationships: Vec<Relationship>,
    #[serde(default)]
    boundaries: Vec<Boundary>,
    #[serde(default)]
    summaries: Vec<Summary>,
    #[serde(default)]
    next_element_id: u64,
    #[serde(flatten)]
    extra: ExtraMap,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditOp {
    InsertTopic {
        parent: TopicId,
        index: usize,
        subtree: TopicSnapshot,
    },
    DeleteTopic {
        parent: TopicId,
        index: usize,
        subtree: TopicSnapshot,
    },
    SetTitle {
        id: TopicId,
        old: String,
        new: String,
    },
    SetCollapsed {
        id: TopicId,
        old: bool,
        new: bool,
    },
    /// `to_index` 指「把节点摘下来之后」目标父节点中的位置，避免同父移动时歧义。
    MoveTopic {
        id: TopicId,
        from_parent: TopicId,
        from_index: usize,
        to_parent: TopicId,
        to_index: usize,
    },
    /// 新增一个自由主题（连同可能已有的子树）。
    InsertFloating {
        subtree: TopicSnapshot,
    },
    /// 删除一个自由主题；子树随快照一起保留以便撤销。
    DeleteFloating {
        subtree: TopicSnapshot,
    },
    /// 自由主题拖动后的位置变更。
    SetPosition {
        id: TopicId,
        old: [f32; 2],
        new: [f32; 2],
    },
    /// 分支布局覆盖；None = 继承父级。
    SetLayout {
        id: TopicId,
        old: Option<LayoutKind>,
        new: Option<LayoutKind>,
    },
    /// 节点形状（M04-05）。
    SetShape {
        id: TopicId,
        old: NodeShape,
        new: NodeShape,
    },
    /// 节点样式覆盖（M04-01/03）。
    SetStyle {
        id: TopicId,
        old: TopicStyle,
        new: TopicStyle,
    },
    /// 备注（M06-03）。
    SetNotes {
        id: TopicId,
        old: String,
        new: String,
    },
    /// 标记集合（M06-04）。
    SetMarkers {
        id: TopicId,
        old: Vec<String>,
        new: Vec<String>,
    },
    /// 标签集合（M06-05）。
    SetLabels {
        id: TopicId,
        old: Vec<String>,
        new: Vec<String>,
    },
    /// 超链接（M06-06）；None = 没有链接。
    SetHyperlink {
        id: TopicId,
        old: Option<String>,
        new: Option<String>,
    },
    /// 高级结构元素（M11）：增删都带完整元素，撤销/重做无需再查文档。
    AddRelationship {
        relationship: Relationship,
    },
    RemoveRelationship {
        relationship: Relationship,
    },
    AddBoundary {
        boundary: Boundary,
    },
    RemoveBoundary {
        boundary: Boundary,
    },
    AddSummary {
        summary: Summary,
    },
    RemoveSummary {
        summary: Summary,
    },
    SetRelationshipLabel {
        id: ElementId,
        old: String,
        new: String,
    },
    SetBoundaryTitle {
        id: ElementId,
        old: String,
        new: String,
    },
    SetSummaryTitle {
        id: ElementId,
        old: String,
        new: String,
    },
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum CoreError {
    UnknownTopic(TopicId),
    UnknownElement(ElementId),
    CannotDeleteRoot,
    DuplicateTopic(TopicId),
    InvalidChildPosition,
    InvalidMove(TopicId),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTopic(id) => write!(f, "unknown topic {}", id.0),
            Self::UnknownElement(id) => write!(f, "unknown element {}", id.0),
            Self::CannotDeleteRoot => f.write_str("the root topic cannot be deleted"),
            Self::DuplicateTopic(id) => write!(f, "duplicate topic {}", id.0),
            Self::InvalidChildPosition => f.write_str("invalid child position"),
            Self::InvalidMove(id) => write!(f, "topic {} cannot be moved there", id.0),
        }
    }
}

impl Error for CoreError {}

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
            extra: ExtraMap::new(),
        }
    }

    pub fn root(&self) -> TopicId {
        self.root
    }

    /// 文档级未知字段，供格式层做前后兼容断言。
    pub fn extra(&self) -> &ExtraMap {
        &self.extra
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

    fn relationship_mut(&mut self, id: ElementId) -> Result<&mut Relationship, CoreError> {
        self.relationships
            .iter_mut()
            .find(|element| element.id == id)
            .ok_or(CoreError::UnknownElement(id))
    }

    fn boundary_mut(&mut self, id: ElementId) -> Result<&mut Boundary, CoreError> {
        self.boundaries
            .iter_mut()
            .find(|element| element.id == id)
            .ok_or(CoreError::UnknownElement(id))
    }

    fn summary_mut(&mut self, id: ElementId) -> Result<&mut Summary, CoreError> {
        self.summaries
            .iter_mut()
            .find(|element| element.id == id)
            .ok_or(CoreError::UnknownElement(id))
    }

    pub fn topic(&self, id: TopicId) -> Option<&Topic> {
        self.topics.get(&id)
    }

    /// 取出未知字段透传表，供格式层断言前后兼容。
    pub fn topic_extra(&self, id: TopicId) -> Option<&ExtraMap> {
        self.topics.get(&id).map(|topic| &topic.extra)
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

    fn child_location(&self, id: TopicId) -> Result<(TopicId, usize), CoreError> {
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

    fn snapshot(&self, id: TopicId) -> Result<TopicSnapshot, CoreError> {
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
            extra: topic.extra.clone(),
        })
    }

    fn unlink_from_parent(&mut self, id: TopicId) -> Result<(), CoreError> {
        let (parent, index) = self.child_location(id)?;
        self.topics
            .get_mut(&parent)
            .ok_or(CoreError::UnknownTopic(parent))?
            .children
            .remove(index);
        Ok(())
    }

    fn detach_subtree(&mut self, id: TopicId) -> Result<TopicSnapshot, CoreError> {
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
            extra: topic.extra,
        })
    }

    /// 挂回一个快照；`parent` 为 None 时按自由主题挂回，位置取自快照。
    fn attach_snapshot(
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
                extra: snapshot.extra.clone(),
            },
        );
        for (child_index, child) in snapshot.children.iter().enumerate() {
            self.attach_snapshot(Some(snapshot.id), child_index, child)?;
        }
        Ok(())
    }

    fn detach_floating(&mut self, id: TopicId) -> Result<TopicSnapshot, CoreError> {
        if !self.is_floating(id) {
            return Err(CoreError::InvalidMove(id));
        }
        self.detach_subtree(id)
    }

    pub fn apply(&mut self, op: &EditOp) -> Result<(), CoreError> {
        match op {
            EditOp::InsertTopic {
                parent,
                index,
                subtree,
            } => self.attach_snapshot(Some(*parent), *index, subtree),
            EditOp::InsertFloating { subtree } => self.attach_snapshot(None, 0, subtree),
            EditOp::DeleteFloating { subtree } => {
                self.detach_floating(subtree.id)?;
                Ok(())
            }
            EditOp::SetPosition { id, new, .. } => {
                if !self.is_floating(*id) {
                    return Err(CoreError::InvalidMove(*id));
                }
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .position = Some(*new);
                Ok(())
            }
            EditOp::SetLayout { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .layout = *new;
                Ok(())
            }
            EditOp::SetShape { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .shape = *new;
                Ok(())
            }
            EditOp::SetStyle { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .style = new.clone();
                Ok(())
            }
            EditOp::SetNotes { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .notes = new.clone();
                Ok(())
            }
            EditOp::SetMarkers { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .markers = new.clone();
                Ok(())
            }
            EditOp::SetLabels { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .labels = new.clone();
                Ok(())
            }
            EditOp::SetHyperlink { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .hyperlink = new.clone();
                Ok(())
            }
            EditOp::AddRelationship { relationship } => {
                if self
                    .relationships
                    .iter()
                    .all(|element| element.id != relationship.id)
                {
                    self.next_element_id = self.next_element_id.max(relationship.id.0 + 1);
                    self.relationships.push(relationship.clone());
                }
                Ok(())
            }
            EditOp::RemoveRelationship { relationship } => {
                self.relationships
                    .retain(|element| element.id != relationship.id);
                Ok(())
            }
            EditOp::AddBoundary { boundary } => {
                if self
                    .boundaries
                    .iter()
                    .all(|element| element.id != boundary.id)
                {
                    self.next_element_id = self.next_element_id.max(boundary.id.0 + 1);
                    self.boundaries.push(boundary.clone());
                }
                Ok(())
            }
            EditOp::RemoveBoundary { boundary } => {
                self.boundaries.retain(|element| element.id != boundary.id);
                Ok(())
            }
            EditOp::AddSummary { summary } => {
                if self
                    .summaries
                    .iter()
                    .all(|element| element.id != summary.id)
                {
                    self.next_element_id = self.next_element_id.max(summary.id.0 + 1);
                    self.summaries.push(summary.clone());
                }
                Ok(())
            }
            EditOp::RemoveSummary { summary } => {
                self.summaries.retain(|element| element.id != summary.id);
                Ok(())
            }
            EditOp::SetRelationshipLabel { id, new, .. } => {
                self.relationship_mut(*id)?.label = new.clone();
                Ok(())
            }
            EditOp::SetBoundaryTitle { id, new, .. } => {
                self.boundary_mut(*id)?.title = new.clone();
                Ok(())
            }
            EditOp::SetSummaryTitle { id, new, .. } => {
                self.summary_mut(*id)?.title = new.clone();
                Ok(())
            }
            EditOp::DeleteTopic { subtree, .. } => {
                self.unlink_from_parent(subtree.id)?;
                self.detach_subtree(subtree.id)?;
                Ok(())
            }
            EditOp::SetTitle { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .title = new.clone();
                Ok(())
            }
            EditOp::SetCollapsed { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .collapsed = *new;
                Ok(())
            }
            EditOp::MoveTopic {
                id,
                to_parent,
                to_index,
                ..
            } => {
                if self.is_self_or_descendant(*to_parent, *id)? {
                    return Err(CoreError::InvalidMove(*id));
                }
                self.unlink_from_parent(*id)?;
                let parent_topic = self
                    .topics
                    .get_mut(to_parent)
                    .ok_or(CoreError::UnknownTopic(*to_parent))?;
                let index = (*to_index).min(parent_topic.children.len());
                parent_topic.children.insert(index, *id);
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .parent = Some(*to_parent);
                Ok(())
            }
        }
    }

    /// 判断 `candidate` 是否是 `id` 自身或其后代，用于阻止把节点拖进自己的子树。
    fn is_self_or_descendant(&self, candidate: TopicId, id: TopicId) -> Result<bool, CoreError> {
        let mut current = Some(candidate);
        let mut guard = 0usize;
        while let Some(topic_id) = current {
            if topic_id == id {
                return Ok(true);
            }
            guard += 1;
            if guard > self.topics.len() {
                break;
            }
            current = self
                .topics
                .get(&topic_id)
                .ok_or(CoreError::UnknownTopic(topic_id))?
                .parent;
        }
        Ok(false)
    }

    fn allocate_id(&mut self) -> TopicId {
        let id = TopicId(self.next_id);
        self.next_id += 1;
        id
    }

    pub fn revert(&mut self, op: &EditOp) -> Result<(), CoreError> {
        match op {
            EditOp::InsertTopic { subtree, .. } => {
                self.unlink_from_parent(subtree.id)?;
                self.detach_subtree(subtree.id)?;
                Ok(())
            }
            EditOp::InsertFloating { subtree } => {
                self.detach_floating(subtree.id)?;
                Ok(())
            }
            EditOp::DeleteFloating { subtree } => self.attach_snapshot(None, 0, subtree),
            EditOp::SetPosition { id, old, .. } => {
                let topic = self
                    .topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?;
                topic.position = Some(*old);
                Ok(())
            }
            EditOp::SetLayout { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .layout = *old;
                Ok(())
            }
            EditOp::SetShape { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .shape = *old;
                Ok(())
            }
            EditOp::SetStyle { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .style = old.clone();
                Ok(())
            }
            EditOp::SetNotes { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .notes = old.clone();
                Ok(())
            }
            EditOp::SetMarkers { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .markers = old.clone();
                Ok(())
            }
            EditOp::SetLabels { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .labels = old.clone();
                Ok(())
            }
            EditOp::SetHyperlink { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .hyperlink = old.clone();
                Ok(())
            }
            EditOp::AddRelationship { relationship } => {
                self.relationships
                    .retain(|element| element.id != relationship.id);
                Ok(())
            }
            EditOp::RemoveRelationship { relationship } => {
                if self
                    .relationships
                    .iter()
                    .all(|element| element.id != relationship.id)
                {
                    self.relationships.push(relationship.clone());
                }
                Ok(())
            }
            EditOp::AddBoundary { boundary } => {
                self.boundaries.retain(|element| element.id != boundary.id);
                Ok(())
            }
            EditOp::RemoveBoundary { boundary } => {
                if self
                    .boundaries
                    .iter()
                    .all(|element| element.id != boundary.id)
                {
                    self.boundaries.push(boundary.clone());
                }
                Ok(())
            }
            EditOp::AddSummary { summary } => {
                self.summaries.retain(|element| element.id != summary.id);
                Ok(())
            }
            EditOp::RemoveSummary { summary } => {
                if self
                    .summaries
                    .iter()
                    .all(|element| element.id != summary.id)
                {
                    self.summaries.push(summary.clone());
                }
                Ok(())
            }
            EditOp::SetRelationshipLabel { id, old, .. } => {
                self.relationship_mut(*id)?.label = old.clone();
                Ok(())
            }
            EditOp::SetBoundaryTitle { id, old, .. } => {
                self.boundary_mut(*id)?.title = old.clone();
                Ok(())
            }
            EditOp::SetSummaryTitle { id, old, .. } => {
                self.summary_mut(*id)?.title = old.clone();
                Ok(())
            }
            EditOp::DeleteTopic {
                parent,
                index,
                subtree,
            } => {
                // 批量撤销时兄弟节点可能还没回来，位置按当前长度收敛
                let capacity = self
                    .topics
                    .get(parent)
                    .map(|topic| topic.children.len())
                    .unwrap_or(0);
                self.attach_snapshot(Some(*parent), (*index).min(capacity), subtree)
            }
            EditOp::SetTitle { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .title = old.clone();
                Ok(())
            }
            EditOp::SetCollapsed { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .collapsed = *old;
                Ok(())
            }
            EditOp::MoveTopic {
                id,
                from_parent,
                from_index,
                ..
            } => {
                self.unlink_from_parent(*id)?;
                let parent_topic = self
                    .topics
                    .get_mut(from_parent)
                    .ok_or(CoreError::UnknownTopic(*from_parent))?;
                let index = (*from_index).min(parent_topic.children.len());
                parent_topic.children.insert(index, *id);
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .parent = Some(*from_parent);
                Ok(())
            }
        }
    }
}

#[derive(Debug)]
pub struct DocumentEditor {
    document: Document,
    /// 一个栈帧 = 一次用户操作，可能含多条原子 op（批量删除/移动）。
    undo: Vec<Vec<EditOp>>,
    redo: Vec<Vec<EditOp>>,
}

impl DocumentEditor {
    pub fn new(root_title: impl Into<String>) -> Self {
        Self {
            document: Document::new(root_title),
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// 从已加载的文档接管编辑，撤销栈清空（打开文件不应能撤销到上一个文件）。
    pub fn from_document(document: Document) -> Self {
        Self {
            document,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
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
        self.undo.push(ops);
        self.redo.clear();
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

    pub fn set_title(&mut self, id: TopicId, new: String) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .title
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetTitle { id, old, new })
    }

    pub fn set_collapsed(&mut self, id: TopicId, new: bool) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .collapsed;
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetCollapsed { id, old, new })
    }

    /// 设置某个分支的布局覆盖；`None` 表示重新继承父级（M03-16）。
    pub fn set_layout(&mut self, id: TopicId, new: Option<LayoutKind>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .layout;
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetLayout { id, old, new })
    }

    /// 设置节点形状（M04-05）。
    pub fn set_shape(&mut self, id: TopicId, new: NodeShape) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .shape;
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetShape { id, old, new })
    }

    /// 节点样式覆盖（M04-01/03）；全默认值表示恢复主题默认。
    pub fn set_style(&mut self, id: TopicId, new: TopicStyle) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .style
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetStyle { id, old, new })
    }

    /// 备注（M06-03）；空串表示清除备注。
    pub fn set_notes(&mut self, id: TopicId, new: String) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .notes
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetNotes { id, old, new })
    }

    /// 标记集合（M06-04）。
    pub fn set_markers(&mut self, id: TopicId, new: Vec<String>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .markers
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetMarkers { id, old, new })
    }

    /// 标签集合（M06-05）。
    pub fn set_labels(&mut self, id: TopicId, new: Vec<String>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .labels
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetLabels { id, old, new })
    }

    /// 超链接（M06-06）；空字符串按「没有链接」处理，避免文件里留下空字段。
    pub fn set_hyperlink(&mut self, id: TopicId, new: Option<String>) -> Result<(), CoreError> {
        let new = new.filter(|value| !value.trim().is_empty());
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .hyperlink
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetHyperlink { id, old, new })
    }

    fn allocate_element_id(&mut self) -> ElementId {
        let id = ElementId(self.document.next_element_id);
        self.document.next_element_id += 1;
        id
    }

    /// 建立联系线（M11-01）；两端节点必须存在且不相同。
    pub fn add_relationship(
        &mut self,
        from: TopicId,
        to: TopicId,
        label: impl Into<String>,
    ) -> Result<ElementId, CoreError> {
        if from == to {
            return Err(CoreError::InvalidMove(from));
        }
        if self.document.topic(from).is_none() {
            return Err(CoreError::UnknownTopic(from));
        }
        if self.document.topic(to).is_none() {
            return Err(CoreError::UnknownTopic(to));
        }
        if let Some(existing) = self.document.relationships.iter().find(|element| {
            (element.from == from && element.to == to) || (element.from == to && element.to == from)
        }) {
            return Ok(existing.id);
        }
        let relationship = Relationship {
            id: self.allocate_element_id(),
            from,
            to,
            label: label.into(),
        };
        let id = relationship.id;
        self.execute(EditOp::AddRelationship { relationship })?;
        Ok(id)
    }

    /// 给节点加外框（M11-02）；同一节点只保留一个外框。
    pub fn add_boundary(
        &mut self,
        topic: TopicId,
        title: impl Into<String>,
    ) -> Result<ElementId, CoreError> {
        if self.document.topic(topic).is_none() {
            return Err(CoreError::UnknownTopic(topic));
        }
        if let Some(existing) = self
            .document
            .boundaries
            .iter()
            .find(|element| element.topic == topic)
        {
            return Ok(existing.id);
        }
        let boundary = Boundary {
            id: self.allocate_element_id(),
            topic,
            title: title.into(),
        };
        let id = boundary.id;
        self.execute(EditOp::AddBoundary { boundary })?;
        Ok(id)
    }

    /// 给同一父节点下的多个子节点生成概要（M11-03）。
    pub fn add_summary(
        &mut self,
        parent: TopicId,
        children: Vec<TopicId>,
        title: impl Into<String>,
    ) -> Result<ElementId, CoreError> {
        if self.document.topic(parent).is_none() {
            return Err(CoreError::UnknownTopic(parent));
        }
        let mut ordered = self
            .document
            .topic(parent)
            .ok_or(CoreError::UnknownTopic(parent))?
            .children
            .clone();
        ordered.retain(|child| children.contains(child));
        if ordered.len() < 2 {
            return Err(CoreError::InvalidMove(parent));
        }
        let summary = Summary {
            id: self.allocate_element_id(),
            parent,
            children: ordered,
            title: title.into(),
        };
        let id = summary.id;
        self.execute(EditOp::AddSummary { summary })?;
        Ok(id)
    }

    /// 按元素类型删除；撤销后元素连同文字原样恢复。
    pub fn remove_element(&mut self, id: ElementId) -> Result<(), CoreError> {
        let op = self
            .element_remove_op(id)
            .ok_or(CoreError::UnknownElement(id))?;
        self.execute(op)
    }

    fn element_remove_op(&self, id: ElementId) -> Option<EditOp> {
        if let Some(element) = self.document.relationship(id) {
            Some(EditOp::RemoveRelationship {
                relationship: element.clone(),
            })
        } else if let Some(element) = self.document.boundary(id) {
            Some(EditOp::RemoveBoundary {
                boundary: element.clone(),
            })
        } else {
            self.document
                .summary(id)
                .map(|element| EditOp::RemoveSummary {
                    summary: element.clone(),
                })
        }
    }

    /// 批量删除元素，合并为一次撤销（M11-05 引用清理）。
    pub fn remove_elements(&mut self, ids: &[ElementId]) -> Result<usize, CoreError> {
        let ops = ids
            .iter()
            .filter_map(|id| self.element_remove_op(*id))
            .collect::<Vec<_>>();
        if ops.is_empty() {
            return Ok(0);
        }
        let count = ops.len();
        self.execute_batch(ops)?;
        Ok(count)
    }

    /// 一次用户操作建立多条联系线（多选串联），合并为一次撤销。
    pub fn add_relationships(
        &mut self,
        pairs: &[(TopicId, TopicId)],
        label: &str,
    ) -> Result<Vec<ElementId>, CoreError> {
        let mut ops = Vec::new();
        let mut created = Vec::new();
        for (from, to) in pairs {
            if from == to {
                continue;
            }
            if self.document.topic(*from).is_none() {
                return Err(CoreError::UnknownTopic(*from));
            }
            if self.document.topic(*to).is_none() {
                return Err(CoreError::UnknownTopic(*to));
            }
            if let Some(existing) = self.document.relationships.iter().find(|element| {
                (element.from == *from && element.to == *to)
                    || (element.from == *to && element.to == *from)
            }) {
                created.push(existing.id);
                continue;
            }
            let relationship = Relationship {
                id: self.allocate_element_id(),
                from: *from,
                to: *to,
                label: label.to_owned(),
            };
            created.push(relationship.id);
            ops.push(EditOp::AddRelationship { relationship });
        }
        if !ops.is_empty() {
            self.execute_batch(ops)?;
        }
        Ok(created)
    }

    /// 一次用户操作给多个节点加外框，合并为一次撤销。
    pub fn add_boundaries(
        &mut self,
        topics: &[TopicId],
        title: &str,
    ) -> Result<Vec<ElementId>, CoreError> {
        let mut ops = Vec::new();
        let mut created = Vec::new();
        for topic in topics {
            if self.document.topic(*topic).is_none() {
                return Err(CoreError::UnknownTopic(*topic));
            }
            if let Some(existing) = self
                .document
                .boundaries
                .iter()
                .find(|element| element.topic == *topic)
            {
                created.push(existing.id);
                continue;
            }
            let boundary = Boundary {
                id: self.allocate_element_id(),
                topic: *topic,
                title: title.to_owned(),
            };
            created.push(boundary.id);
            ops.push(EditOp::AddBoundary { boundary });
        }
        if !ops.is_empty() {
            self.execute_batch(ops)?;
        }
        Ok(created)
    }

    /// 一次用户操作按父节点分组生成多个概要，合并为一次撤销。
    pub fn add_summaries(
        &mut self,
        groups: &[(TopicId, Vec<TopicId>)],
        title: &str,
    ) -> Result<Vec<ElementId>, CoreError> {
        let mut ops = Vec::new();
        let mut created = Vec::new();
        for (parent, children) in groups {
            let Some(topic) = self.document.topic(*parent) else {
                return Err(CoreError::UnknownTopic(*parent));
            };
            let mut ordered = topic.children.clone();
            ordered.retain(|child| children.contains(child));
            if ordered.len() < 2 {
                continue;
            }
            let summary = Summary {
                id: self.allocate_element_id(),
                parent: *parent,
                children: ordered,
                title: title.to_owned(),
            };
            created.push(summary.id);
            ops.push(EditOp::AddSummary { summary });
        }
        if !ops.is_empty() {
            self.execute_batch(ops)?;
        }
        Ok(created)
    }

    pub fn set_relationship_label(&mut self, id: ElementId, new: String) -> Result<(), CoreError> {
        let old = self.document.relationship_mut(id)?.label.clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetRelationshipLabel { id, old, new })
    }

    pub fn set_boundary_title(&mut self, id: ElementId, new: String) -> Result<(), CoreError> {
        let old = self.document.boundary_mut(id)?.title.clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetBoundaryTitle { id, old, new })
    }

    pub fn set_summary_title(&mut self, id: ElementId, new: String) -> Result<(), CoreError> {
        let old = self.document.summary_mut(id)?.title.clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetSummaryTitle { id, old, new })
    }

    /// 删除节点时自动清理引用它的联系线/外框/概要，并与删除合并成一次撤销。
    fn element_cleanup_ops(&self, removed: &[TopicSnapshot]) -> Vec<EditOp> {
        let mut ids = Vec::new();
        let mut stack: Vec<&TopicSnapshot> = removed.iter().collect();
        while let Some(snapshot) = stack.pop() {
            ids.push(snapshot.id);
            stack.extend(snapshot.children.iter());
        }
        let touches = |topic: TopicId| ids.contains(&topic);
        let mut ops = Vec::new();
        for element in self.document.relationships.iter() {
            if touches(element.from) || touches(element.to) {
                ops.push(EditOp::RemoveRelationship {
                    relationship: element.clone(),
                });
            }
        }
        for element in self.document.boundaries.iter() {
            if touches(element.topic) {
                ops.push(EditOp::RemoveBoundary {
                    boundary: element.clone(),
                });
            }
        }
        for element in self.document.summaries.iter() {
            if touches(element.parent) || element.children.iter().any(|child| touches(*child)) {
                ops.push(EditOp::RemoveSummary {
                    summary: element.clone(),
                });
            }
        }
        ops
    }

    /// 移动/改父。`to_index` 是摘下节点后目标父节点中的下标。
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_undo_redo_keeps_stable_ids() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "子节点").unwrap();
        assert_eq!(editor.document().topic(child).unwrap().title, "子节点");

        assert!(editor.undo().unwrap());
        assert!(editor.document().topic(child).is_none());
        assert!(editor.redo().unwrap());
        assert_eq!(editor.document().topic(child).unwrap().id, child);
        assert_eq!(editor.document().topic(root).unwrap().children, vec![child]);
    }

    #[test]
    fn delete_and_undo_restores_whole_subtree_at_original_index() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let first = editor.insert_topic(root, "一").unwrap();
        let second = editor.insert_topic(root, "二").unwrap();
        let leaf = editor.insert_topic(first, "叶子").unwrap();
        editor.set_title(leaf, "已修改".into()).unwrap();

        editor.delete_topic(first).unwrap();
        assert_eq!(editor.document().topic_count(), 2);
        assert!(editor.undo().unwrap());
        assert_eq!(editor.document().topic_count(), 4);
        assert_eq!(editor.document().topic(leaf).unwrap().title, "已修改");
        assert_eq!(
            editor.document().topic(root).unwrap().children,
            vec![first, second]
        );
        assert_eq!(editor.document().topic(first).unwrap().children, vec![leaf]);
    }

    #[test]
    fn title_edits_are_coalesced_by_the_caller_into_one_command() {
        let mut editor = DocumentEditor::new("原标题");
        let root = editor.document().root();
        editor.set_title(root, "一次完整输入".into()).unwrap();
        assert_eq!(editor.undo_len(), 1);
        editor.undo().unwrap();
        assert_eq!(editor.document().topic(root).unwrap().title, "原标题");
        editor.redo().unwrap();
        assert_eq!(editor.document().topic(root).unwrap().title, "一次完整输入");
    }

    #[test]
    fn batch_delete_is_one_undo_step_and_skips_nested_selection() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let a = editor.insert_topic(root, "A").unwrap();
        let b = editor.insert_topic(root, "B").unwrap();
        let a_leaf = editor.insert_topic(a, "A 的子").unwrap();
        let undo_before = editor.undo_len();

        let removed = editor.delete_topics(&[a, a_leaf, b]).unwrap();
        assert_eq!(removed, 2, "祖先被选中时应跳过其后代");
        assert_eq!(editor.document().topic_count(), 1, "只剩根节点");
        assert_eq!(
            editor.undo_len(),
            undo_before + 1,
            "一次用户操作只占一个撤销帧"
        );

        assert!(editor.undo().unwrap());
        assert_eq!(editor.document().topic_count(), 4);
        assert_eq!(editor.document().topic(root).unwrap().children, vec![a, b]);
        assert_eq!(editor.document().topic(a).unwrap().children, vec![a_leaf]);
    }

    #[test]
    fn floating_topic_is_an_independent_root_with_position() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let floating = editor.insert_floating("浮动", [320.0, 180.0]).unwrap();
        assert!(editor.document().is_floating(floating));
        assert_eq!(editor.document().topic(floating).unwrap().parent, None);
        assert_eq!(
            editor.document().topic(floating).unwrap().position,
            Some([320.0, 180.0])
        );
        assert_eq!(editor.document().floating_roots().count(), 1);
        assert_eq!(editor.document().depth(floating), Some(1));
        assert!(!editor
            .document()
            .topic(root)
            .unwrap()
            .children
            .contains(&floating));
    }

    #[test]
    fn floating_move_and_delete_are_undoable() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let floating = editor.insert_floating("浮动", [0.0, 0.0]).unwrap();
        let child = editor.insert_topic(floating, "子").unwrap();
        assert_eq!(
            editor.set_position(root, [1.0, 1.0]),
            Err(CoreError::InvalidMove(root)),
            "树内节点不能改自由位置"
        );
        editor.set_position(floating, [90.0, 40.0]).unwrap();
        assert_eq!(
            editor.document().topic(floating).unwrap().position,
            Some([90.0, 40.0])
        );

        editor.delete_topic(floating).unwrap();
        assert!(editor.document().topic(floating).is_none());
        assert!(editor.document().topic(child).is_none());
        assert_eq!(editor.document().topic_count(), 1);

        // 一次撤销删回整棵浮动子树，位置也跟着回来
        assert!(editor.undo().unwrap());
        assert_eq!(
            editor.document().topic(floating).unwrap().position,
            Some([90.0, 40.0])
        );
        assert_eq!(
            editor.document().topic(floating).unwrap().children,
            vec![child]
        );
        // 再撤销位置变更
        assert!(editor.undo().unwrap());
        assert_eq!(
            editor.document().topic(floating).unwrap().position,
            Some([0.0, 0.0])
        );
    }

    #[test]
    fn root_is_never_deleted_by_batch_delete() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        assert_eq!(editor.delete_topics(&[root]).unwrap(), 0);
        assert_eq!(editor.document().topic_count(), 1);
    }

    #[test]
    fn root_cannot_be_deleted() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        assert_eq!(editor.delete_topic(root), Err(CoreError::CannotDeleteRoot));
    }

    #[test]
    fn undo_restores_unknown_fields_collected_from_file() {
        let future = serde_json::json!({
            "root": 1,
            "next_id": 4,
            "topics": {
                "1": {
                    "id": 1,
                    "title": "根",
                    "parent": null,
                    "children": [2],
                    "collapsed": false
                },
                "2": {
                    "id": 2,
                    "title": "带未来字段的分支",
                    "parent": 1,
                    "children": [3],
                    "collapsed": false,
                    "futureMarker": {"priority": 7}
                },
                "3": {
                    "id": 3,
                    "title": "叶子",
                    "parent": 2,
                    "children": [],
                    "collapsed": false
                }
            }
        });
        let document: Document = serde_json::from_value(future).unwrap();
        let mut editor = DocumentEditor::from_document(document);
        editor.delete_topic(TopicId(2)).unwrap();
        assert!(editor.document().topic(TopicId(2)).is_none());

        assert!(editor.undo().unwrap());
        assert_eq!(
            editor
                .document()
                .topic_extra(TopicId(2))
                .unwrap()
                .get("futureMarker"),
            Some(&serde_json::json!({"priority": 7}))
        );
        assert_eq!(editor.document().topic_count(), 3);
    }

    #[test]
    fn move_within_parent_reorders_and_undoes() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let a = editor.insert_topic(root, "A").unwrap();
        let b = editor.insert_topic(root, "B").unwrap();
        let c = editor.insert_topic(root, "C").unwrap();
        assert_eq!(
            editor.document().topic(root).unwrap().children,
            vec![a, b, c]
        );

        editor.move_topic(c, root, 0).unwrap();
        assert_eq!(
            editor.document().topic(root).unwrap().children,
            vec![c, a, b]
        );

        assert!(editor.undo().unwrap());
        assert_eq!(
            editor.document().topic(root).unwrap().children,
            vec![a, b, c]
        );
        assert!(editor.redo().unwrap());
        assert_eq!(
            editor.document().topic(root).unwrap().children,
            vec![c, a, b]
        );
    }

    #[test]
    fn move_across_parents_updates_both_sides_and_undoes() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let a = editor.insert_topic(root, "A").unwrap();
        let b = editor.insert_topic(root, "B").unwrap();
        let leaf = editor.insert_topic(a, "叶子").unwrap();

        editor.move_topic(leaf, b, 0).unwrap();
        assert!(editor.document().topic(a).unwrap().children.is_empty());
        assert_eq!(editor.document().topic(b).unwrap().children, vec![leaf]);
        assert_eq!(editor.document().topic(leaf).unwrap().parent, Some(b));

        editor.undo().unwrap();
        assert_eq!(editor.document().topic(a).unwrap().children, vec![leaf]);
        assert!(editor.document().topic(b).unwrap().children.is_empty());
        assert_eq!(editor.document().topic(leaf).unwrap().parent, Some(a));
    }

    #[test]
    fn cannot_move_topic_into_its_own_descendant() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let a = editor.insert_topic(root, "A").unwrap();
        let leaf = editor.insert_topic(a, "叶子").unwrap();
        assert_eq!(
            editor.move_topic(a, leaf, 0),
            Err(CoreError::InvalidMove(a))
        );
        assert_eq!(
            editor.move_topic(root, a, 0),
            Err(CoreError::InvalidMove(root))
        );
        assert_eq!(editor.document().topic_count(), 3);
    }

    #[test]
    fn copied_subtree_gets_fresh_ids_and_keeps_text() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let branch = editor.insert_topic(root, "原分支").unwrap();
        let leaf = editor.insert_topic(branch, "叶子").unwrap();
        editor.set_title(leaf, "叶子正文".into()).unwrap();

        let snapshot = editor.snapshot_of(branch).unwrap();
        let copy = editor.insert_copy(root, 1, &snapshot).unwrap();
        assert_ne!(copy, branch);

        let copied = editor.document().topic(copy).unwrap();
        assert_eq!(copied.title, "原分支");
        assert_eq!(copied.children.len(), 1);
        let copied_leaf = copied.children[0];
        assert_ne!(copied_leaf, leaf);
        assert_eq!(
            editor.document().topic(copied_leaf).unwrap().title,
            "叶子正文"
        );
        assert_eq!(
            editor.document().topic(root).unwrap().children,
            vec![branch, copy]
        );
        assert_eq!(editor.document().topic_count(), 5);
    }

    #[test]
    fn branch_layout_override_is_undoable_and_copied_with_subtree() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let branch = editor.insert_topic(root, "分支").unwrap();

        editor.set_layout(branch, Some(LayoutKind::Down)).unwrap();
        assert_eq!(
            editor.document().topic(branch).unwrap().layout,
            Some(LayoutKind::Down)
        );
        assert!(editor.undo().unwrap());
        assert_eq!(editor.document().topic(branch).unwrap().layout, None);
        assert!(editor.redo().unwrap());
        assert_eq!(
            editor.document().topic(branch).unwrap().layout,
            Some(LayoutKind::Down)
        );

        // 删除后再撤销，布局覆盖随快照一起回来
        editor.delete_topic(branch).unwrap();
        assert!(editor.undo().unwrap());
        assert_eq!(
            editor.document().topic(branch).unwrap().layout,
            Some(LayoutKind::Down)
        );

        // 复制粘贴保留分支布局
        let snapshot = editor.snapshot_of(branch).unwrap();
        let copy = editor.insert_copy(root, 0, &snapshot).unwrap();
        assert_eq!(
            editor.document().topic(copy).unwrap().layout,
            Some(LayoutKind::Down)
        );

        // 清除覆盖 = 重新继承
        editor.set_layout(copy, None).unwrap();
        assert_eq!(editor.document().topic(copy).unwrap().layout, None);
    }

    #[test]
    fn layout_override_round_trips_through_json() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        editor
            .set_layout(root, Some(LayoutKind::TimelineHorizontal))
            .unwrap();
        let json = serde_json::to_string(editor.document()).unwrap();
        assert!(json.contains("\"layout\":\"timeline_horizontal\""));
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(
            back.topic(root).unwrap().layout,
            Some(LayoutKind::TimelineHorizontal)
        );

        // 旧文件没有 layout 字段时按继承处理
        let legacy: Document = serde_json::from_value(serde_json::json!({
            "root": 1,
            "next_id": 2,
            "topics": {
                "1": {
                    "id": 1,
                    "title": "根",
                    "parent": null,
                    "children": [],
                    "collapsed": false
                }
            }
        }))
        .unwrap();
        assert_eq!(legacy.topic(legacy.root()).unwrap().layout, None);
    }

    #[test]
    fn node_shape_is_undoable_copied_and_defaults_for_old_files() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let branch = editor.insert_topic(root, "分支").unwrap();
        assert_eq!(
            editor.document().topic(branch).unwrap().shape,
            NodeShape::Rect,
            "默认直角矩形"
        );

        editor.set_shape(branch, NodeShape::Diamond).unwrap();
        assert_eq!(
            editor.document().topic(branch).unwrap().shape,
            NodeShape::Diamond
        );
        assert!(editor.undo().unwrap());
        assert_eq!(
            editor.document().topic(branch).unwrap().shape,
            NodeShape::Rect
        );
        assert!(editor.redo().unwrap());
        assert_eq!(
            editor.document().topic(branch).unwrap().shape,
            NodeShape::Diamond
        );

        // 删除撤销与复制粘贴都要保留形状
        editor.delete_topic(branch).unwrap();
        assert!(editor.undo().unwrap());
        assert_eq!(
            editor.document().topic(branch).unwrap().shape,
            NodeShape::Diamond
        );
        let snapshot = editor.snapshot_of(branch).unwrap();
        let copy = editor.insert_copy(root, 0, &snapshot).unwrap();
        assert_eq!(
            editor.document().topic(copy).unwrap().shape,
            NodeShape::Diamond
        );

        // JSON 往返保留形状；旧文件缺字段时按默认值读入
        let json = serde_json::to_string(editor.document()).unwrap();
        assert!(json.contains("\"shape\":\"diamond\""));
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(back.topic(branch).unwrap().shape, NodeShape::Diamond);
        let legacy: Document = serde_json::from_value(serde_json::json!({
            "root": 1,
            "next_id": 2,
            "topics": {
                "1": {
                    "id": 1,
                    "title": "根",
                    "parent": null,
                    "children": [],
                    "collapsed": false
                }
            }
        }))
        .unwrap();
        assert_eq!(legacy.topic(legacy.root()).unwrap().shape, NodeShape::Rect);
    }

    #[test]
    fn relationship_boundary_and_summary_are_undoable() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let first = editor.insert_topic(root, "甲").unwrap();
        let second = editor.insert_topic(root, "乙").unwrap();

        let relationship = editor.add_relationship(first, second, "关联").unwrap();
        assert_eq!(editor.document().relationships().len(), 1);
        assert_eq!(
            editor.document().relationship(relationship).unwrap().label,
            "关联"
        );
        // 同一对节点重复创建返回已有元素，不产生第二条线
        assert_eq!(
            editor.add_relationship(second, first, "").unwrap(),
            relationship
        );

        let boundary = editor.add_boundary(first, "分组").unwrap();
        assert_eq!(editor.document().boundaries()[0].topic, first);
        assert_eq!(editor.document().boundary(boundary).unwrap().title, "分组");

        let summary = editor
            .add_summary(root, vec![second, first], "概要")
            .unwrap();
        assert_eq!(
            editor.document().summary(summary).unwrap().children,
            vec![first, second],
            "概要子节点按父节点顺序排列"
        );

        editor
            .set_relationship_label(relationship, "强关联".to_owned())
            .unwrap();
        assert_eq!(
            editor.document().relationship(relationship).unwrap().label,
            "强关联"
        );
        assert!(editor.undo().unwrap());
        assert_eq!(
            editor.document().relationship(relationship).unwrap().label,
            "关联"
        );

        assert!(editor.undo().unwrap());
        assert!(editor.document().summary(summary).is_none());
        assert!(editor.undo().unwrap());
        assert!(editor.document().boundary(boundary).is_none());
        assert!(editor.undo().unwrap());
        assert!(editor.document().relationship(relationship).is_none());
    }

    #[test]
    fn deleting_topic_cleans_elements_and_undo_restores_them() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let first = editor.insert_topic(root, "甲").unwrap();
        let second = editor.insert_topic(root, "乙").unwrap();

        let relationship = editor.add_relationship(first, second, "关联").unwrap();
        let boundary = editor.add_boundary(first, "分组").unwrap();
        let summary = editor
            .add_summary(root, vec![first, second], "概要")
            .unwrap();

        editor.delete_topic(first).unwrap();
        assert!(editor.document().topic(first).is_none());
        assert!(editor.document().relationship(relationship).is_none());
        assert!(editor.document().boundary(boundary).is_none());
        assert!(editor.document().summary(summary).is_none());

        // 一次撤销同时恢复节点与全部关联元素
        assert!(editor.undo().unwrap());
        assert!(editor.document().topic(first).is_some());
        assert!(editor.document().relationship(relationship).is_some());
        assert!(editor.document().boundary(boundary).is_some());
        assert!(editor.document().summary(summary).is_some());

        // 手动删除元素也能撤销
        editor.remove_element(summary).unwrap();
        assert!(editor.document().summary(summary).is_none());
        assert!(editor.undo().unwrap());
        assert!(editor.document().summary(summary).is_some());
    }

    #[test]
    fn elements_round_trip_and_default_for_old_files() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "分支").unwrap();
        editor.add_relationship(root, child, "关联").unwrap();
        editor.add_boundary(child, "分组").unwrap();
        let third = editor.insert_topic(root, "另一支").unwrap();
        editor
            .add_summary(root, vec![child, third], "概要")
            .unwrap();

        let json = serde_json::to_string(editor.document()).unwrap();
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(back.relationships().len(), 1);
        assert_eq!(back.relationships()[0].label, "关联");
        assert_eq!(back.boundaries().len(), 1);
        assert_eq!(back.summaries().len(), 1);

        let legacy: Document = serde_json::from_value(serde_json::json!({
            "root": 1,
            "next_id": 2,
            "topics": {
                "1": {
                    "id": 1,
                    "title": "根",
                    "parent": null,
                    "children": [],
                    "collapsed": false
                }
            }
        }))
        .unwrap();
        assert!(legacy.relationships().is_empty());
        assert!(legacy.boundaries().is_empty());
        assert!(legacy.summaries().is_empty());

        // 外部文件元素 ID 偏大时修复分配计数器，避免复用
        let mut loaded: Document = serde_json::from_value(serde_json::json!({
            "root": 1,
            "next_id": 2,
            "topics": {
                "1": {
                    "id": 1,
                    "title": "根",
                    "parent": null,
                    "children": [],
                    "collapsed": false
                }
            },
            "relationships": [{"id": 9, "from": 1, "to": 1, "label": ""}]
        }))
        .unwrap();
        loaded.repair_next_id();
        let mut editor = DocumentEditor::from_document(loaded);
        let root = editor.document().root();
        let created = editor.add_boundary(root, "").unwrap();
        assert!(created.0 > 9);
    }

    #[test]
    fn node_metadata_is_undoable_copied_and_default_for_old_files() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "分支").unwrap();
        editor
            .set_notes(child, "第一行\n第二行".to_owned())
            .unwrap();
        editor
            .set_markers(child, vec!["priority-1".into(), "star".into()])
            .unwrap();
        editor.set_labels(child, vec!["重要".into()]).unwrap();
        editor
            .set_hyperlink(child, Some("https://example.com".into()))
            .unwrap();
        // 空白链接按「没有链接」处理，不会在文件里留下空字段
        editor.set_hyperlink(child, Some("   ".into())).unwrap();
        assert_eq!(editor.document().topic(child).unwrap().hyperlink, None);

        // 撤销顺序：链接（含清空那一步）→ 标签 → 标记 → 备注
        editor.undo().unwrap();
        assert_eq!(
            editor.document().topic(child).unwrap().hyperlink.as_deref(),
            Some("https://example.com")
        );
        editor.undo().unwrap();
        assert_eq!(editor.document().topic(child).unwrap().hyperlink, None);
        editor.undo().unwrap();
        assert!(editor.document().topic(child).unwrap().labels.is_empty());
        editor.undo().unwrap();
        assert!(editor.document().topic(child).unwrap().markers.is_empty());
        editor.undo().unwrap();
        assert_eq!(editor.document().topic(child).unwrap().notes, "");
        // 重做整批：备注、标记、标签、链接依次回来
        for _ in 0..5 {
            editor.redo().unwrap();
        }
        assert_eq!(
            editor.document().topic(child).unwrap().notes,
            "第一行\n第二行"
        );
        assert_eq!(
            editor.document().topic(child).unwrap().labels,
            vec!["重要".to_owned()]
        );
        // 清空链接那一步重做后仍是「没有链接」，重新挂上链接再做快照断言
        assert_eq!(editor.document().topic(child).unwrap().hyperlink, None);
        editor
            .set_hyperlink(child, Some("https://example.com".into()))
            .unwrap();

        let snapshot = editor.snapshot_of(child).unwrap();
        assert_eq!(snapshot.labels, vec!["重要".to_owned()]);
        assert_eq!(snapshot.hyperlink.as_deref(), Some("https://example.com"));
        let copy = editor.insert_copy(root, 0, &snapshot).unwrap();
        let copied = editor.document().topic(copy).unwrap();
        assert_eq!(copied.notes, "第一行\n第二行");
        assert_eq!(
            copied.markers,
            vec!["priority-1".to_owned(), "star".to_owned()]
        );

        // 删除后撤销要连备注一起回来
        editor.delete_topic(copy).unwrap();
        editor.undo().unwrap();
        assert_eq!(
            editor.document().topic(copy).unwrap().notes,
            "第一行\n第二行"
        );

        let json = serde_json::to_string(editor.document()).unwrap();
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(back.topic(child).unwrap().labels, vec!["重要".to_owned()]);

        // 旧文件没有这些字段时按空值读入
        let legacy: Document = serde_json::from_value(serde_json::json!({
            "root": 1,
            "next_id": 2,
            "topics": {
                "1": {
                    "id": 1,
                    "title": "根",
                    "parent": null,
                    "children": [],
                    "collapsed": false
                }
            }
        }))
        .unwrap();
        let topic = legacy.topic(legacy.root()).unwrap();
        assert!(topic.notes.is_empty());
        assert!(topic.markers.is_empty());
        assert!(topic.labels.is_empty());
        assert_eq!(topic.hyperlink, None);
    }

    #[test]
    fn node_style_is_undoable_and_saved_in_snapshots() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "分支").unwrap();
        let style = TopicStyle {
            fill: Some("#ffcc00".to_owned()),
            text: Some("#333333".to_owned()),
            font_scale: Some(1.4),
        };
        editor.set_style(child, style.clone()).unwrap();
        assert_eq!(editor.document().topic(child).unwrap().style, style);

        editor.undo().unwrap();
        assert!(editor.document().topic(child).unwrap().style.is_default());
        editor.redo().unwrap();
        assert_eq!(editor.snapshot_of(child).unwrap().style, style);

        let json = serde_json::to_string(editor.document()).unwrap();
        let back: Document = serde_json::from_str(&json).unwrap();
        assert_eq!(back.topic(child).unwrap().style.font_scale, Some(1.4));
    }
}
