//! 离线文本美化与规则化校对（批6）。
//!
//! 不依赖大模型，只做确定性规则：标题排版规整、内置高置信度误用纠正、
//! 用户术语表一致性检查。AI 语义润色不在本模块范围。

/// 美化结果。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BeautifyReport {
    pub text: String,
    pub changed: bool,
}

/// 一条校对建议：原片段、推荐写法与理由。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProofreadNote {
    /// 在原文本中的字节偏移。
    pub offset: usize,
    pub span: String,
    pub suggestion: String,
    pub reason: String,
}

fn is_cjk(ch: char) -> bool {
    matches!(
        ch,
        '\u{4E00}'..='\u{9FFF}' | '\u{3000}'..='\u{303F}' | '\u{FF00}'..='\u{FFEF}'
    )
}

fn is_ascii_word(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
}

/// 规整标题：去首尾空白、折叠连续空白、补中英间距、收敛句末重复标点。
pub fn beautify_title(input: &str) -> BeautifyReport {
    let trimmed = input.trim_matches(|c: char| c.is_whitespace() || c == '\u{3000}');
    let folded = fold_whitespace(trimmed);
    let no_internal = drop_cjk_internal_spaces(&folded);
    let spaced = add_cjk_ascii_spacing(&no_internal);
    let punctuated = collapse_trailing_punctuation(&spaced);
    let changed = punctuated != input;
    BeautifyReport {
        text: punctuated,
        changed,
    }
}

/// 删除两个中文字符之间的空格（中文不分词，标题里不保留词间空格）。
fn drop_cjk_internal_spaces(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    for (index, &ch) in chars.iter().enumerate() {
        let left = index.checked_sub(1).and_then(|i| chars.get(i).copied());
        let right = chars.get(index + 1).copied();
        let internal = ch == ' ' && left.is_some_and(is_cjk) && right.is_some_and(is_cjk);
        if !internal {
            out.push(ch);
        }
    }
    out
}

/// 把连续空白（含全角空格）折叠为单个普通空格。
fn fold_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = false;
    for ch in input.chars() {
        let space = ch.is_whitespace() || ch == '\u{3000}';
        if space {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out
}

/// 在中文字符与 ASCII 字母/数字相邻的边界补空格。
fn add_cjk_ascii_spacing(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len() + chars.len());
    for (index, &ch) in chars.iter().enumerate() {
        if index > 0 {
            let left = chars[index - 1];
            let boundary =
                (is_cjk(left) && is_ascii_word(ch)) || (is_ascii_word(left) && is_cjk(ch));
            if boundary {
                out.push(' ');
            }
        }
        out.push(ch);
    }
    out
}

/// 句末连续重复的句末标点收敛为一个（优先中文标点）。
fn collapse_trailing_punctuation(input: &str) -> String {
    let end_punct = ['。', '！', '？', '.', '!', '?', '，', ',', '、'];
    let mut chars: Vec<char> = input.chars().collect();
    let mut tail = Vec::new();
    while let Some(last) = chars.last().copied() {
        if end_punct.contains(&last) {
            tail.push(chars.pop().expect("last exists"));
        } else {
            break;
        }
    }
    if tail.is_empty() {
        return input.to_owned();
    }
    let preferred = tail
        .iter()
        .find(|&&p| matches!(p, '。' | '！' | '？'))
        .copied()
        .unwrap_or(tail[0]);
    chars.push(preferred);
    chars.into_iter().collect()
}

/// 内置高置信度误用表：错误写法 →（推荐写法，理由）。只收录无歧义的形近/音近误写。
const COMMON_TYPOS: &[(&str, &str, &str)] = &[
    ("帐号", "账号", "户头、货币用「账」"),
    ("做为", "作为", "规范写法为「作为」"),
    ("按装", "安装", "形近误写"),
    ("既使", "即使", "形近误写"),
    ("布署", "部署", "形近误写"),
    ("其它", "其他", "兼指事物时规范用「其他」"),
];

/// 应用内置常见误用纠正，返回纠正后的文本与全部建议。
pub fn correct_common_typos(input: &str) -> (String, Vec<ProofreadNote>) {
    let mut text = input.to_owned();
    let mut notes = Vec::new();
    for (wrong, right, reason) in COMMON_TYPOS {
        if let Some(relative) = text.find(wrong) {
            notes.push(ProofreadNote {
                offset: relative,
                span: (*wrong).to_owned(),
                suggestion: (*right).to_owned(),
                reason: (*reason).to_owned(),
            });
            text = text.replace(wrong, right);
        }
    }
    (text, notes)
}

/// 术语规则：出现 `variants` 中的任一写法时，建议统一为 `preferred`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermRule {
    pub preferred: String,
    pub variants: Vec<String>,
}

/// 按术语表检查文本，返回不一致写法的建议（不改动文本）。
pub fn check_terms(text: &str, rules: &[TermRule]) -> Vec<ProofreadNote> {
    let mut notes = Vec::new();
    for rule in rules {
        for variant in &rule.variants {
            if variant.is_empty() {
                continue;
            }
            if let Some(offset) = text.find(variant) {
                notes.push(ProofreadNote {
                    offset,
                    span: variant.clone(),
                    suggestion: rule.preferred.clone(),
                    reason: "术语统一".to_owned(),
                });
            }
        }
    }
    notes
}

#[cfg(test)]
mod tests;
