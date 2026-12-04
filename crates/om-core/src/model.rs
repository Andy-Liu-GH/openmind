//! 文档模型：节点、元素、文档与编辑错误。

use crate::*;
use serde::{Deserialize, Serialize};

/// `skip_serializing_if` 用的小判据：空值不写盘，旧文件读入由 `default` 兜底。
fn is_zero(value: &u8) -> bool {
    *value == 0
}

fn is_default_shape(value: &NodeShape) -> bool {
    *value == NodeShape::default()
}

/// 检查清单的一项（批12）：节点体里逐行画勾选框，`done` 决定打勾与置灰。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckItem {
    pub text: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub done: bool,
}

impl CheckItem {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            done: false,
        }
    }

    /// 一行一条：`[x] 已完成` / `[ ] 未完成` / 纯文本按未完成处理。
    pub fn parse_lines(input: &str) -> Vec<Self> {
        input
            .lines()
            .filter_map(|line| {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    return None;
                }
                let (done, text) = match trimmed.strip_prefix("[x]") {
                    Some(rest) => (true, rest.trim()),
                    None => match trimmed.strip_prefix("[X]") {
                        Some(rest) => (true, rest.trim()),
                        None => match trimmed.strip_prefix("[ ]") {
                            Some(rest) => (false, rest.trim()),
                            None => (false, trimmed),
                        },
                    },
                };
                Some(Self {
                    text: text.to_owned(),
                    done,
                })
            })
            .collect()
    }

    /// 反向格式化，供编辑框回填。
    pub fn to_lines(items: &[Self]) -> String {
        items
            .iter()
            .map(|item| {
                if item.done {
                    format!("[x] {}", item.text)
                } else {
                    format!("[ ] {}", item.text)
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// 表格节点（批13）：节点体里画一张等宽网格表，第一行按表头样式处理。
///
/// 存的是纯文本单元格，不存列宽——列宽每次由布局/渲染按内容重新量出来，
/// 这样换字体、缩放、导出都不会出现"表格对不齐"的旧几何。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table {
    pub rows: Vec<Vec<String>>,
}

impl Table {
    pub const MAX_ROWS: usize = 60;
    pub const MAX_COLS: usize = 12;
    pub const MAX_CELL: usize = 120;

    pub fn new(rows: Vec<Vec<String>>) -> Self {
        Self { rows }
    }

    /// 从 TSV 文本解析：优先按制表符分列，没有制表符时退回用 `|` 分列。
    /// 空行整行丢掉，单元格两侧空白修剪，超长截断；非矩形表按最长行补齐空格。
    pub fn parse_tsv(input: &str) -> Self {
        let mut rows: Vec<Vec<String>> = Vec::new();
        for line in input.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let split: Vec<&str> = if line.contains('\t') {
                line.split('\t').collect()
            } else {
                line.split('|').collect()
            };
            let row: Vec<String> = split
                .iter()
                .map(|cell| cell.trim().chars().take(Self::MAX_CELL).collect())
                .collect();
            if row.iter().all(|cell| cell.is_empty()) {
                continue;
            }
            rows.push(row);
            if rows.len() >= Self::MAX_ROWS {
                break;
            }
        }
        let cols = rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .min(Self::MAX_COLS);
        for row in &mut rows {
            row.truncate(cols);
            while row.len() < cols {
                row.push(String::new());
            }
        }
        Self { rows }
    }

    /// 反向格式化成 TSV，供编辑框回填（每行一条，列间一个制表符）。
    pub fn to_tsv(&self) -> String {
        self.rows
            .iter()
            .map(|row| row.join("\t"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn cols(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() || self.cols() == 0
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Topic {
    pub id: TopicId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<TopicId>,
    /// 默认字段一律不写盘：20k 文档里 `collapsed`/`shape`/`priority` 这些空值
    /// 每个节点要占几十字节，省下来存盘与读取都能快一截
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TopicId>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
    /// 自由主题的世界坐标中心；树内节点与根节点为 None，不参与树布局。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 2]>,
    /// 该节点子树单独使用的布局骨架；None 表示继承父级（M03-16 混合结构）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutKind>,
    /// 节点外观形状（M04-05）。
    #[serde(default, skip_serializing_if = "is_default_shape")]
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
    /// 富文本局部样式（M13-02）：标题按区间加粗/变色，区间为空表示纯文本。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<TextRun>,
    /// 节点图标（M13-01）：预设键名列表，画在标记左侧。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<String>,
    /// 公式（M13-03）：LaTeX 子集源码，渲染层转成近似 Unicode 排版。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// 内嵌图片（M13-04）：base64 存在文档里，随文件一起走。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<BinaryAsset>,
    /// 内嵌附件（M13-04）：不参与画布排版，只在节点上挂一个回形针标记。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<BinaryAsset>,
    /// 任务优先级（批8）：0 无、1 低、2 中、3 高。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub priority: u8,
    /// 任务完成进度（批8）：0..=100。
    #[serde(default, skip_serializing_if = "is_zero")]
    pub progress: u8,
    /// 截止日期（批8）：ISO `YYYY-MM-DD` 字符串，留空表示无。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    /// 开始日期（批8 甘特）：ISO `YYYY-MM-DD`，留空表示无。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// 里程碑（批11）：只占一个日期点，甘特上画菱形、不画工期条。
    #[serde(default, skip_serializing_if = "is_false")]
    pub milestone: bool,
    /// 前置依赖（批11）：这些任务完成之前，本任务不应开始。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deps: Vec<TopicId>,
    /// 检查清单（批12）：画在节点体里，参与节点高度测量。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checklist: Vec<CheckItem>,
    /// 表格（批13）：画在节点体里，参与节点宽高测量。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<Table>,
    /// 演说备注（批8）：演示模式下展示，不参与画布排版。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub speaker_notes: String,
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
    /// 富文本 run、图标、公式、图片、附件都随快照保存（M13），
    /// 否则删除撤销或复制粘贴会静默丢样式。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<TextRun>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub icons: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<BinaryAsset>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<BinaryAsset>,
    /// 任务属性随快照保存，删除撤销与复制粘贴不能丢（批8）。
    #[serde(default)]
    pub priority: u8,
    #[serde(default)]
    pub progress: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    /// 开始日期随快照保存（批8 甘特）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    /// 里程碑与前置依赖随快照保存（批11）：删除撤销与复制粘贴不能丢。
    #[serde(default, skip_serializing_if = "is_false")]
    pub milestone: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deps: Vec<TopicId>,
    /// 检查清单随快照保存（批12）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checklist: Vec<CheckItem>,
    /// 表格随快照保存（批13）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<Table>,
    /// 演说备注随快照保存（批8）：删除撤销与复制粘贴不能丢讲稿。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub speaker_notes: String,
    /// 删除后撤销需要连同未知字段一起恢复，否则一次撤销会静默丢数据。
    pub extra: ExtraMap,
}

/// 高级结构元素的稳定 ID，与节点 ID 分开分配，删除节点不会让元素 ID 复用。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash, Serialize, Deserialize)]
pub struct ElementId(pub u64);

/// 联系线独立样式（批9）：None 表示跟随全局联系线样式。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RelationshipStyle {
    /// 颜色 `#RRGGBB`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// 线宽（0.5~8）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    /// 线型
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<EdgeDash>,
}

impl RelationshipStyle {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// 联系线（M11-01）：任意两节点之间的连线，可带文字标签。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relationship {
    pub id: ElementId,
    pub from: TopicId,
    pub to: TopicId,
    #[serde(default)]
    pub label: String,
    /// 独立样式（批9）：颜色/线宽/线型可单条设置。
    #[serde(default, skip_serializing_if = "RelationshipStyle::is_default")]
    pub style: RelationshipStyle,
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
