//! 原子编辑操作：一次编辑拆成可正可反的最小步骤，撤销/重做与协作都按它记。

use crate::*;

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
    /// 任务优先级（批8）：0 无、1 低、2 中、3 高。
    SetPriority {
        id: TopicId,
        old: u8,
        new: u8,
    },
    /// 任务完成进度（批8）：0..=100。
    SetProgress {
        id: TopicId,
        old: u8,
        new: u8,
    },
    /// 截止日期（批8）；None = 无。
    SetDue {
        id: TopicId,
        old: Option<String>,
        new: Option<String>,
    },
    /// 开始日期（批8 甘特）；None = 无。
    SetStart {
        id: TopicId,
        old: Option<String>,
        new: Option<String>,
    },
    /// 里程碑（批11）：一个日期点，甘特上画菱形。
    SetMilestone {
        id: TopicId,
        old: bool,
        new: bool,
    },
    /// 前置依赖集合（批11）：整表替换，撤销/重做无需再查文档。
    SetDeps {
        id: TopicId,
        old: Vec<TopicId>,
        new: Vec<TopicId>,
    },
    /// 检查清单（批12）：整表替换，撤销/重做不用再查文档。
    SetChecklist {
        id: TopicId,
        old: Vec<CheckItem>,
        new: Vec<CheckItem>,
    },
    /// 表格（批13）：整表替换；`None` 表示把表格从节点上摘掉。
    SetTable {
        id: TopicId,
        old: Option<Table>,
        new: Option<Table>,
    },
    /// 演说备注（批8）：演示模式下展示，空串表示清除。
    SetSpeakerNotes {
        id: TopicId,
        old: String,
        new: String,
    },
    /// 标题的富文本局部样式（M13-02）。
    SetRuns {
        id: TopicId,
        old: Vec<TextRun>,
        new: Vec<TextRun>,
    },
    /// 节点图标集合（M13-01）。
    SetIcons {
        id: TopicId,
        old: Vec<String>,
        new: Vec<String>,
    },
    /// 公式源码（M13-03）；None = 没有公式。
    SetFormula {
        id: TopicId,
        old: Option<String>,
        new: Option<String>,
    },
    /// 内嵌图片（M13-04）；None = 移除图片。
    SetImage {
        id: TopicId,
        old: Option<BinaryAsset>,
        new: Option<BinaryAsset>,
    },
    /// 内嵌附件集合（M13-04）。
    SetAttachments {
        id: TopicId,
        old: Vec<BinaryAsset>,
        new: Vec<BinaryAsset>,
    },
    /// 高级结构元素（M11）：增删都带完整元素，撤销/重做无需再查文档。
    AddRelationship {
        relationship: Relationship,
    },
    RemoveRelationship {
        relationship: Relationship,
    },
    /// 联系线独立样式（批9）
    SetRelationshipStyle {
        id: ElementId,
        old: RelationshipStyle,
        new: RelationshipStyle,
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
    /// 书签集合（批10）：整表替换，撤销/重做无需再查文档。
    SetBookmarks {
        old: Vec<TopicId>,
        new: Vec<TopicId>,
    },
    /// 文档外观（节点 / 连线 / 背景）整体替换（M14）。
    SetDocumentStyle {
        old: DocumentStyle,
        new: DocumentStyle,
    },
}
