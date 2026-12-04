//! 节点附属内容：富文本区间、二进制附件、公式、Base64 与图标预设。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 富文本局部样式（M13-02）：按字节区间覆盖标题的加粗与颜色。
///
/// 区间存的是 `title` 的字节偏移，落在这段里的字符按 `bold`/`color` 渲染；
/// 旧文件没有这个字段时按纯文本处理，标题改动后超出范围的区间会被裁掉。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextRun {
    pub start: usize,
    pub end: usize,
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub bold: bool,
    /// 文字色 `#RRGGBB`；None 表示跟随节点/主题文字色。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

impl TextRun {
    pub fn covers(&self, offset: usize) -> bool {
        offset >= self.start && offset < self.end
    }

    fn has_style(&self) -> bool {
        self.bold || self.color.is_some()
    }

    fn clamp_to(&mut self, len: usize) -> bool {
        self.start = self.start.min(len);
        self.end = self.end.min(len);
        self.start < self.end
    }
}

/// 把 run 列表规整成有序、互不重叠、无空样式的区间。
/// 标题变短后越界的区间直接丢弃，避免保存后渲染出奇怪的颜色块。
pub fn normalize_runs(runs: &[TextRun], title_len: usize) -> Vec<TextRun> {
    let mut kept: Vec<TextRun> = Vec::new();
    for run in runs {
        let mut run = run.clone();
        if !run.clamp_to(title_len) || !run.has_style() {
            continue;
        }
        // 与已有区间重叠时让后写入的样式覆盖前者：先截断，再把新样式追加进去
        kept = kept
            .into_iter()
            .flat_map(|existing| subtract_run(existing, &run))
            .collect();
        kept.push(run);
    }
    kept.sort_by_key(|run| (run.start, run.end));
    kept
}

/// 用 `cut` 挖掉 `source` 覆盖的部分，返回剩下的片段。
fn subtract_run(source: TextRun, cut: &TextRun) -> Vec<TextRun> {
    if source.end <= cut.start || source.start >= cut.end {
        return vec![source];
    }
    let mut pieces = Vec::new();
    if source.start < cut.start {
        pieces.push(TextRun {
            end: cut.start,
            ..source.clone()
        });
    }
    if source.end > cut.end {
        pieces.push(TextRun {
            start: cut.end,
            ..source
        });
    }
    pieces.retain(TextRun::has_style);
    pieces
}

/// 内嵌二进制资源（M13-04）：图片与附件都按 base64 塞进 `.omind`，
/// 文档可以单文件拷贝分享，不依赖外部路径。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BinaryAsset {
    /// 原始文件名，导出附件时作为默认名。
    pub name: String,
    /// MIME 类型，例如 `image/png`。
    #[serde(default)]
    pub mime: String,
    /// base64（标准字母表，带 `=` 补齐）。
    pub data: String,
    /// 图片像素宽高；写进文件后布局不必解码就能按比例留位。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

impl BinaryAsset {
    pub fn new(name: impl Into<String>, mime: impl Into<String>, bytes: &[u8]) -> Self {
        Self {
            name: name.into(),
            mime: mime.into(),
            data: base64::encode(bytes),
            width: None,
            height: None,
        }
    }

    /// 记录图片像素尺寸（仅对图片有意义），布局层按它算显示比例。
    pub fn with_size(mut self, width: u32, height: u32) -> Self {
        self.width = Some(width);
        self.height = Some(height);
        self
    }

    pub fn decode(&self) -> Result<Vec<u8>, String> {
        base64::decode(&self.data)
    }

    /// 解码后的字节数；用于界面显示与大小提示，不解析内容。
    pub fn byte_len(&self) -> usize {
        base64::decoded_len(&self.data)
    }

    pub fn is_image(&self) -> bool {
        self.mime.starts_with("image/")
    }

    /// 图片在画布上的显示尺寸（已按最大宽高约束等比缩放）；
    /// 没有像素尺寸的（旧文件或附件）返回 None，由渲染层跳过。
    pub fn display_size(&self, max_width: f32, max_height: f32) -> Option<[f32; 2]> {
        let (width, height) = match (self.width, self.height) {
            (Some(width), Some(height)) if width > 0 && height > 0 => (width as f32, height as f32),
            _ => return None,
        };
        let ratio = (max_width / width).min(max_height / height).min(1.0);
        Some([width * ratio, height * ratio])
    }
}

/// 公式源码转可显示的 Unicode 近似文本（M13-03）。
///
/// 不引入 TeX 排版引擎：把常用的希腊字母、运算符、上下标换成 Unicode 字符，
/// 分数写成 `a/b`，其余保留原样，保证节点里能直接看懂。
pub fn formula_display(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '$' => {}
            '\\' => {
                let mut name = String::new();
                while let Some(next) = chars.peek().copied() {
                    if next.is_ascii_alphabetic() {
                        name.push(next);
                        chars.next();
                    } else {
                        break;
                    }
                }
                match name.as_str() {
                    "alpha" => out.push('α'),
                    "beta" => out.push('β'),
                    "gamma" => out.push('γ'),
                    "delta" => out.push('δ'),
                    "theta" => out.push('θ'),
                    "lambda" => out.push('λ'),
                    "mu" => out.push('μ'),
                    "pi" => out.push('π'),
                    "sigma" => out.push('σ'),
                    "phi" => out.push('φ'),
                    "omega" => out.push('ω'),
                    "sum" => out.push('∑'),
                    "prod" => out.push('∏'),
                    "int" => out.push('∫'),
                    "infty" => out.push('∞'),
                    "times" => out.push('×'),
                    "div" => out.push('÷'),
                    "pm" => out.push('±'),
                    "leq" | "le" => out.push('≤'),
                    "geq" | "ge" => out.push('≥'),
                    "neq" | "ne" => out.push('≠'),
                    "approx" => out.push('≈'),
                    "sqrt" => out.push('√'),
                    "cdot" => out.push('·'),
                    "degree" => out.push('°'),
                    "rightarrow" | "to" => out.push('→'),
                    "leftarrow" => out.push('←'),
                    "left" | "right" | "text" | "mathrm" | "mathbf" | "quad" | "qquad" => {}
                    "frac" => {
                        // \frac{a}{b} → a/b
                        let numerator = take_braced(&mut chars);
                        let denominator = take_braced(&mut chars);
                        if numerator.is_empty() && denominator.is_empty() {
                            out.push('/');
                        } else {
                            out.push_str(&numerator);
                            out.push('/');
                            out.push_str(&denominator);
                        }
                    }
                    "" => out.push(character),
                    other => {
                        // 未知命令按原文保留，避免静默丢内容
                        out.push('\\');
                        out.push_str(other);
                    }
                }
            }
            '^' => {
                if let Some(next) = chars.peek().copied() {
                    let superscript = match next {
                        '0' => Some('⁰'),
                        '1' => Some('¹'),
                        '2' => Some('²'),
                        '3' => Some('³'),
                        '4' => Some('⁴'),
                        '5' => Some('⁵'),
                        '6' => Some('⁶'),
                        '7' => Some('⁷'),
                        '8' => Some('⁸'),
                        '9' => Some('⁹'),
                        'n' => Some('ⁿ'),
                        '+' => Some('⁺'),
                        '-' => Some('⁻'),
                        _ => None,
                    };
                    if let Some(superscript) = superscript {
                        out.push(superscript);
                        chars.next();
                    } else {
                        out.push('^');
                    }
                } else {
                    out.push('^');
                }
            }
            other => out.push(other),
        }
    }
    out.trim().to_owned()
}

/// 从 `{...}` 里取内容；没有花括号时取一个字符。
fn take_braced(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    while matches!(chars.peek(), Some(character) if character.is_whitespace()) {
        chars.next();
    }
    match chars.next() {
        Some('{') => {
            let mut depth = 1;
            let mut content = String::new();
            for character in chars.by_ref() {
                match character {
                    '{' => {
                        depth += 1;
                        content.push(character);
                    }
                    '}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                        content.push(character);
                    }
                    other => content.push(other),
                }
            }
            content
        }
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

/// 最小 base64 实现：只为了不引入额外依赖，也不依赖网络拉包。
pub mod base64 {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    pub fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[(triple >> 18) as usize & 0x3f] as char);
            out.push(ALPHABET[(triple >> 12) as usize & 0x3f] as char);
            out.push(if chunk.len() > 1 {
                ALPHABET[(triple >> 6) as usize & 0x3f] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                ALPHABET[triple as usize & 0x3f] as char
            } else {
                '='
            });
        }
        out
    }

    pub fn decode(text: &str) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(decoded_len(text));
        let mut buffer: u32 = 0;
        let mut bits = 0;
        for byte in text.bytes() {
            if byte.is_ascii_whitespace() || byte == b'=' {
                continue;
            }
            let value = match byte {
                b'A'..=b'Z' => byte - b'A',
                b'a'..=b'z' => byte - b'a' + 26,
                b'0'..=b'9' => byte - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err(format!("base64 含非法字符: {}", byte as char)),
            } as u32;
            buffer = (buffer << 6) | value;
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buffer >> bits) as u8);
                buffer &= (1 << bits) - 1;
            }
        }
        Ok(out)
    }

    /// 不解码也能算出字节数，用于界面上的体积提示。
    pub fn decoded_len(text: &str) -> usize {
        let symbols = text
            .bytes()
            .filter(|byte| !byte.is_ascii_whitespace() && *byte != b'=')
            .count();
        symbols * 3 / 4
    }
}

/// 图标的一笔。坐标是单位方框内的 `-1.0..=1.0`（原点居中、y 向下），
/// 画的时候乘上半边长再平移，两个渲染端（wgpu 画布与 egui 界面）共用同一份几何。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IconPrim {
    /// 实心圆。
    Disc { center: (f32, f32), radius: f32 },
    /// 实心圆角矩形，`radius` 取半短边即胶囊。
    Box {
        center: (f32, f32),
        half: (f32, f32),
        radius: f32,
    },
    /// 折线描边（不闭合，需要闭合就首尾点重复一次）。`width` 也是单位值。
    Stroke {
        points: &'static [(f32, f32)],
        width: f32,
    },
}

/// 一个图标的矢量定义。
#[derive(Clone, Copy, Debug)]
pub struct IconGlyph {
    pub key: &'static str,
    pub label: &'static str,
    prims: &'static [IconPrim],
}

impl IconGlyph {
    /// 图标的笔画序列；空表示纯几何占位。
    pub fn prims(&self) -> &'static [IconPrim] {
        self.prims
    }
}

/// 圆点外框：16 边形采样，用来画空心圆（描边圆比实心圆更适合钟表、邮戳这类图标）。
const RING: &[(f32, f32)] = &[
    (0.55, 0.0),
    (0.508, 0.211),
    (0.389, 0.389),
    (0.211, 0.508),
    (0.0, 0.55),
    (-0.211, 0.508),
    (-0.389, 0.389),
    (-0.508, 0.211),
    (-0.55, 0.0),
    (-0.508, -0.211),
    (-0.389, -0.389),
    (-0.211, -0.508),
    (0.0, -0.55),
    (0.211, -0.508),
    (0.389, -0.389),
    (0.508, -0.211),
    (0.55, 0.0),
];

/// 五角星轮廓（外接半径 0.7、内接 0.3），首尾重合用于闭合。
const STAR: &[(f32, f32)] = &[
    (0.0, -0.7),
    (0.176, -0.243),
    (0.666, -0.216),
    (0.285, 0.093),
    (0.412, 0.566),
    (0.0, 0.3),
    (-0.412, 0.566),
    (-0.285, 0.093),
    (-0.666, -0.216),
    (-0.176, -0.243),
    (0.0, -0.7),
];

/// 菱形轮廓（闭合）。
const DIAMOND: &[(f32, f32)] = &[
    (0.0, -0.72),
    (0.62, 0.0),
    (0.0, 0.72),
    (-0.62, 0.0),
    (0.0, -0.72),
];

/// 三角轮廓（闭合）。
const TRIANGLE: &[(f32, f32)] = &[(0.0, -0.65), (0.62, 0.5), (-0.62, 0.5), (0.0, -0.65)];

/// 四角星（重点标记），闭合。
const SPARKLE: &[(f32, f32)] = &[
    (0.0, -0.72),
    (0.2, -0.2),
    (0.72, 0.0),
    (0.2, 0.2),
    (0.0, 0.72),
    (-0.2, 0.2),
    (-0.72, 0.0),
    (-0.2, -0.2),
    (0.0, -0.72),
];

/// 节点图标库（M13-01）：键名写进文件，未知键按灰色圆点兜底。
/// 全部是矢量笔画而非字体符号——早年用符号字符，内置中文字体缺字形时
/// 整排图标会一起变成「方框里一个叉」，用户根本分不出是哪种。
pub const ICON_PRESETS: [IconGlyph; 20] = [
    IconGlyph {
        key: "star",
        label: "星标",
        prims: &[IconPrim::Stroke {
            points: STAR,
            width: 0.16,
        }],
    },
    IconGlyph {
        key: "check",
        label: "完成",
        prims: &[IconPrim::Stroke {
            points: &[(-0.5, -0.05), (-0.12, 0.42), (0.55, -0.5)],
            width: 0.22,
        }],
    },
    IconGlyph {
        key: "cross",
        label: "未完成",
        prims: &[
            IconPrim::Stroke {
                points: &[(-0.42, -0.42), (0.42, 0.42)],
                width: 0.2,
            },
            IconPrim::Stroke {
                points: &[(-0.42, 0.42), (0.42, -0.42)],
                width: 0.2,
            },
        ],
    },
    IconGlyph {
        key: "flag",
        label: "旗标",
        prims: &[
            IconPrim::Stroke {
                points: &[(-0.45, -0.72), (-0.45, 0.72)],
                width: 0.16,
            },
            IconPrim::Box {
                center: (0.05, -0.42),
                half: (0.46, 0.26),
                radius: 0.05,
            },
        ],
    },
    IconGlyph {
        key: "warn",
        label: "警告",
        prims: &[
            IconPrim::Stroke {
                points: &[(-0.6, 0.5), (0.0, -0.62), (0.6, 0.5), (-0.6, 0.5)],
                width: 0.16,
            },
            IconPrim::Stroke {
                points: &[(0.0, -0.28), (0.0, 0.14)],
                width: 0.16,
            },
            IconPrim::Disc {
                center: (0.0, 0.34),
                radius: 0.1,
            },
        ],
    },
    IconGlyph {
        key: "heart",
        label: "喜欢",
        prims: &[
            IconPrim::Disc {
                center: (-0.26, -0.2),
                radius: 0.3,
            },
            IconPrim::Disc {
                center: (0.26, -0.2),
                radius: 0.3,
            },
            IconPrim::Stroke {
                points: &[(-0.52, -0.05), (0.0, 0.62), (0.52, -0.05), (-0.52, -0.05)],
                width: 0.14,
            },
        ],
    },
    IconGlyph {
        key: "idea",
        label: "想法",
        prims: &[
            IconPrim::Stroke {
                points: &[(-0.5, 0.5), (0.4, -0.5)],
                width: 0.26,
            },
            IconPrim::Disc {
                center: (0.5, 0.55),
                radius: 0.16,
            },
        ],
    },
    IconGlyph {
        key: "plus",
        label: "补充",
        prims: &[
            IconPrim::Stroke {
                points: &[(-0.45, 0.0), (0.45, 0.0)],
                width: 0.2,
            },
            IconPrim::Stroke {
                points: &[(0.0, -0.45), (0.0, 0.45)],
                width: 0.2,
            },
        ],
    },
    IconGlyph {
        key: "arrow",
        label: "指向",
        prims: &[
            IconPrim::Stroke {
                points: &[(-0.55, 0.0), (0.42, 0.0)],
                width: 0.18,
            },
            IconPrim::Stroke {
                points: &[(0.1, -0.36), (0.5, 0.0), (0.1, 0.36)],
                width: 0.18,
            },
        ],
    },
    IconGlyph {
        key: "circle",
        label: "圆点",
        prims: &[IconPrim::Disc {
            center: (0.0, 0.0),
            radius: 0.44,
        }],
    },
    IconGlyph {
        key: "square",
        label: "方块",
        prims: &[IconPrim::Box {
            center: (0.0, 0.0),
            half: (0.42, 0.42),
            radius: 0.08,
        }],
    },
    IconGlyph {
        key: "diamond",
        label: "菱形",
        prims: &[IconPrim::Stroke {
            points: DIAMOND,
            width: 0.14,
        }],
    },
    IconGlyph {
        key: "triangle",
        label: "三角",
        prims: &[IconPrim::Stroke {
            points: TRIANGLE,
            width: 0.14,
        }],
    },
    IconGlyph {
        key: "one",
        label: "1",
        prims: &[IconPrim::Stroke {
            points: &[(-0.42, 0.0), (0.42, 0.0)],
            width: 0.24,
        }],
    },
    IconGlyph {
        key: "two",
        label: "2",
        prims: &[
            IconPrim::Stroke {
                points: &[(-0.42, -0.22), (0.42, -0.22)],
                width: 0.22,
            },
            IconPrim::Stroke {
                points: &[(-0.42, 0.22), (0.42, 0.22)],
                width: 0.22,
            },
        ],
    },
    IconGlyph {
        key: "three",
        label: "3",
        prims: &[
            IconPrim::Stroke {
                points: &[(-0.42, -0.38), (0.42, -0.38)],
                width: 0.2,
            },
            IconPrim::Stroke {
                points: &[(-0.42, 0.0), (0.42, 0.0)],
                width: 0.2,
            },
            IconPrim::Stroke {
                points: &[(-0.42, 0.38), (0.42, 0.38)],
                width: 0.2,
            },
        ],
    },
    IconGlyph {
        key: "sun",
        label: "天气",
        prims: &[
            IconPrim::Disc {
                center: (0.0, 0.0),
                radius: 0.26,
            },
            IconPrim::Stroke {
                points: &[(0.44, 0.0), (0.7, 0.0)],
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(-0.44, 0.0), (-0.7, 0.0)],
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(0.0, 0.44), (0.0, 0.7)],
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(0.0, -0.44), (0.0, -0.7)],
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(0.31, 0.31), (0.5, 0.5)],
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(-0.31, 0.31), (-0.5, 0.5)],
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(0.31, -0.31), (0.5, -0.5)],
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(-0.31, -0.31), (-0.5, -0.5)],
                width: 0.14,
            },
        ],
    },
    IconGlyph {
        key: "mail",
        label: "邮件",
        prims: &[
            IconPrim::Stroke {
                points: &[
                    (-0.55, -0.38),
                    (0.55, -0.38),
                    (0.55, 0.38),
                    (-0.55, 0.38),
                    (-0.55, -0.38),
                ],
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(-0.5, -0.3), (0.0, 0.12), (0.5, -0.3)],
                width: 0.12,
            },
        ],
    },
    IconGlyph {
        key: "clock",
        label: "时间",
        prims: &[
            IconPrim::Stroke {
                points: RING,
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(0.0, 0.0), (0.0, -0.36)],
                width: 0.14,
            },
            IconPrim::Stroke {
                points: &[(0.0, 0.0), (0.26, 0.14)],
                width: 0.14,
            },
        ],
    },
    IconGlyph {
        key: "pin",
        label: "重点",
        prims: &[IconPrim::Stroke {
            points: SPARKLE,
            width: 0.13,
        }],
    },
];

/// 图标键 → 矢量定义；未知键返回 `None`，渲染层按兜底圆点处理。
pub fn icon_glyph(key: &str) -> Option<&'static IconGlyph> {
    ICON_PRESETS.iter().find(|preset| preset.key == key)
}

/// 图标键 → 中文名。
pub fn icon_label(key: &str) -> Option<&'static str> {
    ICON_PRESETS
        .iter()
        .find(|preset| preset.key == key)
        .map(|preset| preset.label)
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
