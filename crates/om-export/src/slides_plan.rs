//! 幻灯片分页规划：按演示顺序取每页节点，并统计书签树里的后代页数。

use super::*;

/// 按演示顺序（广度优先、折叠节点的后代不参与）取每页对应的节点。
pub(crate) fn slide_topics(document: &Document) -> Vec<TopicId> {
    let mut order = Vec::new();
    let mut queue = vec![document.root()];
    while let Some(id) = queue.first().copied() {
        queue.remove(0);
        let Some(topic) = document.topic(id) else {
            continue;
        };
        order.push(id);
        if topic.collapsed {
            continue;
        }
        queue.extend(topic.children.iter().copied());
    }
    order
}

/// 幻灯片标题下的任务信息行：优先级 / 截止 / 进度，空项自动省略。
pub(crate) fn slide_meta_text(topic: &Topic, english: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if topic.priority > 0 {
        let level = match topic.priority {
            1 => {
                if english {
                    "Low"
                } else {
                    "低"
                }
            }
            2 => {
                if english {
                    "Medium"
                } else {
                    "中"
                }
            }
            _ => {
                if english {
                    "High"
                } else {
                    "高"
                }
            }
        };
        parts.push(if english {
            format!("Priority: {level}")
        } else {
            format!("优先级：{level}")
        });
    }
    if let Some(due) = topic.due.as_deref().map(str::trim) {
        if !due.is_empty() {
            parts.push(if english {
                format!("Due {due}")
            } else {
                format!("截止 {due}")
            });
        }
    }
    if topic.progress > 0 {
        parts.push(if english {
            format!("{}% done", topic.progress.min(100))
        } else {
            format!("进度 {}%", topic.progress.min(100))
        });
    }
    parts.join("   ·   ")
}

/// 备注自适应排版：优先缩字号（下限 0.55），仍超出则按字符截断并补省略号。
pub(crate) fn fit_notes(
    text: &mut TextEngine,
    notes: &str,
    width: f32,
    available: f32,
) -> (String, f32) {
    const BASE: f32 = 0.95;
    const MIN: f32 = 0.55;
    let height = text.layout_scaled(notes, width, BASE).size.height;
    if height <= available {
        return (notes.to_string(), BASE);
    }
    let scale = (BASE * available / height).clamp(MIN, BASE);
    if text.layout_scaled(notes, width, scale).size.height <= available {
        return (notes.to_string(), scale);
    }
    let chars: Vec<char> = notes.chars().collect();
    let mut keep = chars.len();
    while keep > 0 {
        keep = keep.saturating_sub((keep / 20).max(1));
        let mut candidate: String = chars[..keep].iter().collect();
        candidate.push('…');
        if text.layout_scaled(&candidate, width, MIN).size.height <= available {
            return (candidate, MIN);
        }
    }
    ("…".to_string(), MIN)
}

pub(crate) fn descendant_count(children_pages: &[Vec<usize>], node: usize) -> usize {
    children_pages[node]
        .iter()
        .map(|child| 1 + descendant_count(children_pages, *child))
        .sum()
}
