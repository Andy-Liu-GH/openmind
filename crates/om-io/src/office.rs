//! Office / 网页互操作（M15）：把思维导图导出成 Word、Excel 与单文件交互式 HTML。
//!
//! Word 与 Excel 都是 OOXML zip 包：不依赖第三方 Office 库，用已有的 `zip` 依赖
//! 手写最小包结构，生成的文件能被 Microsoft Office / WPS 打开。
//! HTML 是零依赖单文件，双击即可离线浏览、折叠与搜索，用于把导图发给没有本软件的人。

use om_core::{Document, Topic, TopicId};
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use super::{commit_temp, IoError};

mod embedded;
mod excel;
mod html;
mod pptx;
mod word;

pub use excel::export_excel_file;
pub use html::export_html_file;
pub use pptx::{export_pptx, export_pptx_file};
pub use word::export_word_file;

fn stored() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)
}

fn escape_xml(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            other => out.push(other),
        }
    }
    out
}

/// 任务摘要（优先级 / 截止 / 进度），空字段自动省略。
fn topic_task_text(topic: &Topic) -> String {
    let mut parts: Vec<String> = Vec::new();
    if topic.priority > 0 {
        let level = match topic.priority {
            1 => "低",
            2 => "中",
            _ => "高",
        };
        parts.push(format!("优先级 {level}"));
    }
    if let Some(due) = topic.due.as_deref().map(str::trim) {
        if !due.is_empty() {
            parts.push(format!("截止 {due}"));
        }
    }
    if topic.progress > 0 {
        parts.push(format!("进度 {}%", topic.progress.min(100)));
    }
    parts.join(" · ")
}

fn temporary_path(path: &Path) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests;
