//! 应用数据模型：大纲行、节点元信息、任务属性、筛选条件、搜索结果与导出范围。

use om_core::{ElementId, TopicId};
/// 大纲拖拽落点：目标节点之前 / 作为其第一个子节点 / 之后。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DropPosition {
    Before,
    Child,
    After,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Key {
    Character(char),
    Tab,
    Enter,
    Backspace,
    Delete,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Escape,
    Undo,
    Redo,
    FocusParent,
    ToggleCollapse,
    /// Shift+Tab：把选中节点提升到父节点的同级
    Outdent,
    SelectAll,
    Copy,
    Paste,
}

/// 全文搜索命中的节点：标题与层级用于结果列表缩进展示。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchHit {
    pub id: TopicId,
    pub title: String,
    pub depth: usize,
}

/// 高级结构元素的引用（M11），菜单编辑/删除时定位。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ElementTarget {
    Relationship(ElementId),
    Boundary(ElementId),
    Summary(ElementId),
}

/// 元素列表项：菜单里展示的说明文字与可操作目标。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElementEntry {
    pub target: ElementTarget,
    pub label: String,
}

/// 节点元信息（M06）：备注、标记、标签、超链接，一次编辑合并成一次撤销。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeMeta {
    pub notes: String,
    pub markers: Vec<String>,
    pub labels: Vec<String>,
    pub hyperlink: Option<String>,
    /// 演说备注（批8）：演示模式下显示在当前节点旁的讲稿。
    pub speaker_notes: String,
    /// 检查清单（批12）：节点体里逐行画的待办。
    pub checklist: Vec<om_core::CheckItem>,
    /// 表格（批13）：节点体里的网格表，None 表示不是表格节点。
    pub table: Option<om_core::Table>,
}

/// 辅助视图筛选条件（M10-03）：按标记和/或标签只看命中节点及其上下文。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodeFilter {
    pub marker: Option<String>,
    pub label: Option<String>,
}

/// 解析 `YYYY-MM-DD` 为自 1970-01-01 起的天数；格式不对返回 None（批8 甘特）。
pub fn parse_iso_day(value: &str) -> Option<i64> {
    let mut parts = value.trim().split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day > max_day {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

/// 天数转 `YYYY-MM-DD`。
pub fn format_iso_day(day: i64) -> String {
    let (year, month, date) = civil_from_days(day);
    format!("{year:04}-{month:02}-{date:02}")
}

/// 今天（本地近似 UTC+8）对应的天数序号。
pub fn today_iso_day() -> i64 {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    (seconds + 8 * 3600) / 86_400
}

/// Howard Hinnant 的 days_from_civil。
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Howard Hinnant 的 civil_from_days。
fn civil_from_days(day: i64) -> (i64, i64, i64) {
    let day = day + 719_468;
    let era = if day >= 0 { day } else { day - 146_096 } / 146_097;
    let day_of_era = day - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let date = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = month_index + if month_index < 10 { 3 } else { -9 };
    let year = year + i64::from(month <= 2);
    (year, month, date)
}

/// 任务属性（批8）：优先级、进度、起止日期一次编辑合并成一次撤销。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TaskAttrs {
    pub priority: u8,
    pub progress: u8,
    pub start: Option<String>,
    pub due: Option<String>,
    /// 里程碑（批11）：只占一个日期点，甘特画菱形。
    pub milestone: bool,
    /// 前置依赖（批11）：这些任务完成后本任务才开始。
    pub deps: Vec<TopicId>,
}

/// 树形表格的一行（批8）：层级、任务属性与折叠状态一起给出，供表格视图渲染。
#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow {
    pub id: TopicId,
    pub depth: usize,
    pub title: String,
    pub priority: u8,
    pub progress: u8,
    pub due: Option<String>,
    pub start: Option<String>,
    /// 里程碑（批11）：甘特上画菱形而不是工期条。
    pub milestone: bool,
    /// 前置依赖（批11）：甘特上从前驱条尾部拉箭头到本条起点。
    pub deps: Vec<TopicId>,
    pub labels: Vec<String>,
    pub has_children: bool,
    pub collapsed: bool,
    /// 自由主题（不在根树里），表格里单独一段
    pub floating: bool,
}

/// 统计信息（M10-05）：节点数、最大层级、标题与备注字数，以及清单/表格规模。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DocStats {
    pub nodes: usize,
    pub depth: usize,
    pub chars: usize,
    /// 带清单的节点数
    pub checklists: usize,
    /// 全部清单条目数
    pub checklist_items: usize,
    /// 已完成的清单条目数
    pub checklist_done: usize,
    /// 带表格的节点数
    pub tables: usize,
    /// 附件总数（按文件个数，不按节点）
    pub attachments: usize,
    /// 带图片的节点数
    pub images: usize,
    /// 附件原始字节合计
    pub attachment_bytes: usize,
}

/// 附件超过这个原始体积就提示保存/导出会变慢（base64 后约再涨三分之一）。
pub const ATTACHMENT_HEAVY_BYTES: usize = 8 * 1024 * 1024;

/// 超过这个量级就不只是「慢」，而是建议拆分文档。
pub const ATTACHMENT_VERY_HEAVY_BYTES: usize = 32 * 1024 * 1024;

/// 附件体积分级：正常 / 偏大 / 很大。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttachmentWeight {
    Normal,
    Heavy,
    VeryHeavy,
}

impl DocStats {
    /// 附件体积分级；阈值只卡「超过」，正好等于阈值仍算轻一级。
    pub fn attachment_weight(&self) -> AttachmentWeight {
        if self.attachment_bytes > ATTACHMENT_VERY_HEAVY_BYTES {
            AttachmentWeight::VeryHeavy
        } else if self.attachment_bytes > ATTACHMENT_HEAVY_BYTES {
            AttachmentWeight::Heavy
        } else {
            AttachmentWeight::Normal
        }
    }

    /// 附件是否已到「值得提醒」的量级。
    pub fn attachments_are_heavy(&self) -> bool {
        self.attachment_weight() != AttachmentWeight::Normal
    }
}

/// 导出范围（M08-07）：整图 / 当前分支 / 仅选中节点。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ExportScope {
    #[default]
    Whole,
    Branch,
    Selection,
}

impl ExportScope {
    pub fn label(self) -> &'static str {
        match self {
            Self::Whole => "整图",
            Self::Branch => "当前分支",
            Self::Selection => "选中节点",
        }
    }
}

/// 格式刷快照：一个节点的形状、样式覆盖与图标，用来刷到其他节点。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FormatBrush {
    pub shape: om_core::NodeShape,
    pub style: om_core::TopicStyle,
    pub icons: Vec<String>,
}

/// 格式刷作用范围：整包（形状/填充/文字/图标）或只改文字（文字色与字号倍率）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum FormatScope {
    #[default]
    All,
    Text,
}
