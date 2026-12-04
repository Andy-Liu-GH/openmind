//! 文案拼装：标题、选区提示、放映/表格/甘特与统计行。

use super::*;

pub(crate) fn edit_text_title(heading: &str) -> String {
    if crate::i18n::language() == Language::En {
        format!("Edit {heading} text")
    } else {
        format!("编辑{heading}文字")
    }
}
/// 局部文字样式：未选中文字时的提示。
pub(crate) fn rich_no_selection_hint(chars: usize) -> String {
    if crate::i18n::language() == Language::En {
        format!("No selection · apply covers the whole title ({chars} chars)")
    } else {
        format!("未选择 · 应用时覆盖整条标题（{chars} 字）")
    }
}
/// 局部文字样式：已选中一段文字时的提示。
pub(crate) fn rich_selection_hint(start: usize, end: usize, chars: usize) -> String {
    if crate::i18n::language() == Language::En {
        format!("Chars {start}-{end} of {chars} selected")
    } else {
        format!("已选第 {start}-{end} 个字符 / 共 {chars} 字")
    }
}
/// 搜索面板的结果数量提示。
pub(crate) fn search_results_hint(hits: usize) -> String {
    if crate::i18n::language() == Language::En {
        format!("{hits} results · ↑↓ to move · Enter to jump")
    } else {
        format!("{hits} 个结果 · ↑↓ 切换 · 回车跳转")
    }
}
/// 演示模式的页码提示。
pub(crate) fn slide_status(page: usize, total: usize) -> String {
    if crate::i18n::language() == Language::En {
        format!("Slide {page}/{total} · ←/→ or Space to page · Esc to exit")
    } else {
        format!("演示 {page}/{total} · ←/→ 或空格翻页 · Esc 退出")
    }
}
/// 演示计时：从进入演示开始累加，显示 mm:ss。
pub(crate) fn presentation_elapsed_text(elapsed: std::time::Duration) -> String {
    let total = elapsed.as_secs();
    let (minutes, seconds) = (total / 60, total % 60);
    if crate::i18n::language() == Language::En {
        format!("{minutes:02}:{seconds:02} elapsed")
    } else {
        format!("已用时 {minutes:02}:{seconds:02}")
    }
}
/// 演示浮层的下一节提示。
pub(crate) fn presentation_next_text(title: &str) -> String {
    if crate::i18n::language() == Language::En {
        format!("Next: {title}")
    } else {
        format!("下一节：{title}")
    }
}
/// 树形表格底部的行数提示。
pub(crate) fn table_hint(rows: usize) -> String {
    if crate::i18n::language() == Language::En {
        format!("{rows} rows · click a title to select, ▸/▾ to collapse or expand")
    } else {
        format!("共 {rows} 行 · 点标题选中节点，▸/▾ 折叠或展开")
    }
}
/// 甘特视图底部的行数提示。
pub(crate) fn gantt_hint(rows: usize) -> String {
    if crate::i18n::language() == Language::En {
        format!("{rows} rows · only topics with start and due dates get bars · red line is today")
    } else {
        format!("{rows} 行 · 只有填了开始与截止日期的节点才有任务条 · 红线为今天")
    }
}
/// 历史版本列表的一行。
pub(crate) fn snapshot_line(time: String, topics: usize) -> String {
    if crate::i18n::language() == Language::En {
        format!("{time} · {topics} topics")
    } else {
        format!("{time} · {topics} 节点")
    }
}
/// 辅助面板的统计行。
pub(crate) fn stats_line(nodes: usize, depth: usize, chars: usize) -> String {
    if crate::i18n::language() == Language::En {
        format!("Stats: {nodes} topics · depth {depth} · {chars} chars")
    } else {
        format!("统计（M10-05）：节点 {nodes} · 最大层级 {depth} · 字数 {chars}")
    }
}
/// 树形表格里的优先级文案（批8）：0 表示未设置。
pub(crate) fn priority_label(priority: u8) -> &'static str {
    match priority {
        1 => t("低"),
        2 => t("中"),
        3 => t("高"),
        _ => "—",
    }
}
