//! 文档外观样式：形状、连线、背景与预设。

use serde::{Deserialize, Serialize};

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
    /// 渐变终点色（批9）：与填充色组成自上而下的线性渐变，None 表示纯色。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<String>,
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

pub(crate) fn is_false(value: &bool) -> bool {
    !*value
}

/// 连线线型（M14-02）：实线 / 虚线 / 点线 / 点划线。
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeDash {
    #[default]
    Solid,
    Dashed,
    Dotted,
    DashDot,
}

impl EdgeDash {
    pub const ALL: [Self; 4] = [Self::Solid, Self::Dashed, Self::Dotted, Self::DashDot];

    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "实线",
            Self::Dashed => "虚线",
            Self::Dotted => "点线",
            Self::DashDot => "点划线",
        }
    }

    /// 一个周期内的「画/空」长度（相对线宽倍数），None 表示实线。
    pub fn pattern(self) -> Option<[f32; 4]> {
        match self {
            Self::Solid => None,
            Self::Dashed => Some([6.0, 3.5, 6.0, 3.5]),
            Self::Dotted => Some([2.0, 3.0, 2.0, 3.0]),
            Self::DashDot => Some([7.0, 3.0, 2.0, 3.0]),
        }
    }
}

/// 连线箭头（M14-02）。
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeArrow {
    #[default]
    None,
    End,
    Both,
}

impl EdgeArrow {
    pub const ALL: [Self; 3] = [Self::None, Self::End, Self::Both];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "无箭头",
            Self::End => "末端箭头",
            Self::Both => "两端箭头",
        }
    }
}

/// 背景图案（M14-03）：在画布底色之上叠加的轻量纹理，随画布平移缩放。
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundPattern {
    #[default]
    None,
    /// 交错圆点阵
    Dots,
    /// 正交网格
    Grid,
    /// 横条纹
    Stripes,
    /// 斜向点纹（轴对齐小点按对角线排布）
    Diagonal,
    /// 交叉网纹
    Crosshatch,
    /// 棋盘格
    Checker,
}

impl BackgroundPattern {
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Dots,
        Self::Grid,
        Self::Stripes,
        Self::Diagonal,
        Self::Crosshatch,
        Self::Checker,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "无图案",
            Self::Dots => "圆点阵",
            Self::Grid => "网格",
            Self::Stripes => "横条纹",
            Self::Diagonal => "斜点纹",
            Self::Crosshatch => "交叉网纹",
            Self::Checker => "棋盘格",
        }
    }
}

/// 节点外观（M14-01）：文档级默认，节点自己的 `TopicStyle` 覆盖优先。
///
/// 字段全部是 `Option`：`None` 表示跟随主题，所以旧文件读进来仍是原来的观感。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<NodeShape>,
    /// 普通节点填充色 `#RRGGBB`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    /// 根节点填充色
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_fill: Option<String>,
    /// 文字色 / 根节点文字色
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_text: Option<String>,
    /// 描边色与描边宽度（0 表示不描边）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_width: Option<f32>,
    /// 圆角半径（仅圆角矩形 / 胶囊形状生效）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corner_radius: Option<f32>,
    /// 选中态是否用强调色描边代替整块变色
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_outline: Option<bool>,
}

impl NodeStyle {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// 连线外观（M14-02）：颜色、粗细、线型、箭头。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EdgeStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<EdgeDash>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow: Option<EdgeArrow>,
}

impl EdgeStyle {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// 背景外观（M14-03）：底色 + 图案 + 图案色 + 间距 + 浓度。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BackgroundStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<BackgroundPattern>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern_color: Option<String>,
    /// 图案间距（世界坐标像素，8~120）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f32>,
    /// 图案浓度（0~1）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
}

impl BackgroundStyle {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// 文档外观（M14）：节点 / 连线 / 背景三层默认值，跟随文档保存。
///
/// 老文件没有 `style` 字段，读进来是三层全 `None`，渲染退化成原主题观感；
/// 新文档用 [`DocumentStyle::modern`] 这套默认值。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DocumentStyle {
    #[serde(default, skip_serializing_if = "NodeStyle::is_default")]
    pub node: NodeStyle,
    #[serde(default, skip_serializing_if = "EdgeStyle::is_default")]
    pub edge: EdgeStyle,
    #[serde(default, skip_serializing_if = "BackgroundStyle::is_default")]
    pub background: BackgroundStyle,
}

impl DocumentStyle {
    /// 新版默认外观：浅色玻璃画布，品牌蓝根节点 + 白底细描边节点 + 浅灰点阵。
    ///
    /// 设计目标是「浅底清晰 + 品牌色点亮」：根节点用品牌蓝实心、普通节点白底细描边，
    /// 连线用中间调蓝灰，背景浅蓝点阵提供层次又不抢内容，与浅色外壳无缝衔接。
    pub fn modern() -> Self {
        Self {
            node: NodeStyle {
                shape: Some(NodeShape::RoundedRect),
                fill: Some("#FFFFFF".to_owned()),
                root_fill: Some("#2F6BD8".to_owned()),
                text: Some("#1A2230".to_owned()),
                root_text: Some("#FFFFFF".to_owned()),
                border_color: Some("#D3DCE8".to_owned()),
                border_width: Some(1.0),
                corner_radius: Some(10.0),
                selection_outline: Some(true),
            },
            edge: EdgeStyle {
                color: Some("#A9B8CC".to_owned()),
                width: Some(2.0),
                dash: Some(EdgeDash::Solid),
                arrow: Some(EdgeArrow::None),
            },
            background: BackgroundStyle {
                color: Some("#F6F8FB".to_owned()),
                pattern: Some(BackgroundPattern::Dots),
                pattern_color: Some("#DCE4EE".to_owned()),
                spacing: Some(26.0),
                opacity: Some(0.55),
            },
        }
    }

    /// 深色玻璃：暗底 + 亮字，夜间或投屏时对比更强。
    pub fn glass_dark() -> Self {
        Self {
            node: NodeStyle {
                shape: Some(NodeShape::RoundedRect),
                fill: Some("#1A2027".to_owned()),
                root_fill: Some("#3E8EF7".to_owned()),
                text: Some("#E8EDF4".to_owned()),
                root_text: Some("#FFFFFF".to_owned()),
                border_color: Some("#2E3A4D".to_owned()),
                border_width: Some(1.0),
                corner_radius: Some(10.0),
                selection_outline: Some(true),
            },
            edge: EdgeStyle {
                color: Some("#5A6B85".to_owned()),
                width: Some(2.0),
                dash: Some(EdgeDash::Solid),
                arrow: Some(EdgeArrow::None),
            },
            background: BackgroundStyle {
                color: Some("#0D1117".to_owned()),
                pattern: Some(BackgroundPattern::Dots),
                pattern_color: Some("#263041".to_owned()),
                spacing: Some(26.0),
                opacity: Some(0.55),
            },
        }
    }

    /// 内置外观预设：覆盖「浅色玻璃 / 深色玻璃 / 纸质 / 夜幕绿松」四种使用场景。
    ///
    /// 预设只是把三层字段填满，之后用户仍可在外观面板里单独改任一字段。
    pub fn presets() -> [(&'static str, Self); 4] {
        [
            ("浅色玻璃（默认）", Self::modern()),
            ("深色玻璃", Self::glass_dark()),
            ("纸质暖色", Self::paper()),
            ("夜幕绿松", Self::midnight()),
        ]
    }

    /// 纸质暖色：米黄底 + 细网格，适合长时间阅读与打印。
    pub fn paper() -> Self {
        Self {
            node: NodeStyle {
                shape: Some(NodeShape::RoundedRect),
                fill: Some("#FFFDF5".to_owned()),
                root_fill: Some("#A8763C".to_owned()),
                text: Some("#3A3125".to_owned()),
                root_text: Some("#FFFFFF".to_owned()),
                border_color: Some("#D9C9A6".to_owned()),
                border_width: Some(1.0),
                corner_radius: Some(6.0),
                selection_outline: Some(true),
            },
            edge: EdgeStyle {
                color: Some("#A98B5E".to_owned()),
                width: Some(1.6),
                dash: Some(EdgeDash::Solid),
                arrow: Some(EdgeArrow::None),
            },
            background: BackgroundStyle {
                color: Some("#F4EEDD".to_owned()),
                pattern: Some(BackgroundPattern::Grid),
                pattern_color: Some("#E0D4B6".to_owned()),
                spacing: Some(30.0),
                opacity: Some(0.5),
            },
        }
    }

    /// 夜幕深色：暗底 + 低对比点阵，深色环境长时间使用。
    pub fn midnight() -> Self {
        Self {
            node: NodeStyle {
                shape: Some(NodeShape::RoundedRect),
                fill: Some("#26312C".to_owned()),
                root_fill: Some("#3D7A57".to_owned()),
                text: Some("#E6EFE8".to_owned()),
                root_text: Some("#FFFFFF".to_owned()),
                border_color: Some("#3C4C44".to_owned()),
                border_width: Some(1.0),
                corner_radius: Some(10.0),
                selection_outline: Some(true),
            },
            edge: EdgeStyle {
                color: Some("#5E8A75".to_owned()),
                width: Some(2.0),
                dash: Some(EdgeDash::Solid),
                arrow: Some(EdgeArrow::None),
            },
            background: BackgroundStyle {
                color: Some("#1B2320".to_owned()),
                pattern: Some(BackgroundPattern::Dots),
                pattern_color: Some("#2E3B35".to_owned()),
                spacing: Some(26.0),
                opacity: Some(0.7),
            },
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// 三层都退回「跟随主题」。
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
