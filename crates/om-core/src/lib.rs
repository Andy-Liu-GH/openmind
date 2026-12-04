use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash, Serialize, Deserialize)]
pub struct TopicId(pub u64);

/// 全文替换的命中统计（批10；批18 补清单与表格，批31 演说备注，批32 链接与标签）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplaceReport {
    pub titles: usize,
    pub notes: usize,
    pub formulas: usize,
    pub checklists: usize,
    pub tables: usize,
    /// 演说备注（批31）：搜索结果一直能命中它，替换到这一批才跟上
    pub speaker: usize,
    /// 超链接（批32）：搜索命中范围早就含 `hyperlink`，替换本次补齐
    pub hyperlinks: usize,
    /// 标签（批32）：同上，按标签条目计
    pub labels: usize,
}

impl ReplaceReport {
    pub fn total(&self) -> usize {
        self.titles
            + self.notes
            + self.formulas
            + self.checklists
            + self.tables
            + self.speaker
            + self.hyperlinks
            + self.labels
    }
}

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

mod asset;
mod document;
mod edit_apply;
mod edit_op;
mod edit_ops;
mod edit_revert;
mod editor;
mod editor_elements;
mod editor_props;
mod error;
mod model;
mod style;

pub use asset::*;
pub use document::*;
pub use edit_op::*;
pub use editor::*;
pub use error::*;
pub use model::*;
pub(crate) use style::is_false;
pub use style::*;
pub mod proofread;

#[cfg(test)]
#[cfg(test)]
mod tests;
