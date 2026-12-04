//! 互转工具：Markdown / OPML / FreeMind / XMind 导入，加 HTML / Word / Excel / PPTX 导出。

use super::{cache, opt_password, path_arg, ToolError, WriteLock};
use om_io::{freemind, markdown, office, opml, xmind};
use serde_json::Value;
use std::path::Path;

fn normalize_format(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "markdown" | "md" => Some("markdown"),
        "opml" => Some("opml"),
        "freemind" | "mm" => Some("freemind"),
        "xmind" => Some("xmind"),
        "html" | "htm" => Some("html"),
        "word" | "docx" => Some("word"),
        "excel" | "xlsx" => Some("excel"),
        "pptx" | "ppt" | "powerpoint" => Some("pptx"),
        _ => None,
    }
}

fn guess_format(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    normalize_format(&extension)
}

fn resolve_format(args: &Value, path: &Path) -> Result<&'static str, ToolError> {
    match args.get("format").and_then(Value::as_str) {
        Some(raw) => {
            normalize_format(raw).ok_or_else(|| ToolError::invalid(format!("不支持的格式: {raw}")))
        }
        None => guess_format(path).ok_or_else(|| {
            ToolError::invalid(format!(
                "无法从 {} 的后缀推断格式，请显式传 format",
                path.display()
            ))
        }),
    }
}

pub(crate) fn import(args: &Value) -> Result<String, ToolError> {
    let input = path_arg(args, "input_path")?;
    let output = path_arg(args, "output_path")?;
    let format = resolve_format(args, &input)?;
    let password = opt_password(args);
    let document = match format {
        "markdown" => {
            let text = std::fs::read_to_string(&input)
                .map_err(|error| format!("读取失败 {}: {error}", input.display()))?;
            markdown::import_markdown(&text)
        }
        "opml" => {
            let text = std::fs::read_to_string(&input)
                .map_err(|error| format!("读取失败 {}: {error}", input.display()))?;
            opml::import_opml(&text)
        }
        "freemind" => {
            let text = std::fs::read_to_string(&input)
                .map_err(|error| format!("读取失败 {}: {error}", input.display()))?;
            freemind::import_freemind(&text)
        }
        "xmind" => xmind::import_xmind(&input),
        other => return Err(ToolError::invalid(format!("{other} 不支持导入"))),
    }
    .map_err(|error| format!("解析失败: {error}"))?;
    let _lock = WriteLock::acquire(&output)?;
    let report = match password.as_deref() {
        Some(password) => om_io::save_document_encrypted(&output, &document, password),
        None => om_io::save_document(&output, &document),
    }
    .map_err(|error| format!("写入失败 {}: {error}", output.display()))?;
    cache::refresh(&output, &document, report.container, password.as_deref());
    Ok(format!(
        "已把 {}（{format}）导入为 {}，{} 个节点，{} 字节{}",
        input.display(),
        report.path.display(),
        report.topic_count,
        report.bytes,
        if password.is_some() {
            "（加密）"
        } else {
            ""
        }
    ))
}

pub(crate) fn export(args: &Value) -> Result<String, ToolError> {
    let path = path_arg(args, "path")?;
    let output = path_arg(args, "output_path")?;
    let password = opt_password(args);
    let cached = cache::load(&path, password.as_deref())?;
    let document = cached.document.as_ref();
    let format = resolve_format(args, &output)?;
    let detail = match format {
        "markdown" => markdown::export_markdown_file(&output, document).map(|()| String::new()),
        "opml" => opml::export_opml_file(&output, document).map(|()| String::new()),
        "freemind" => freemind::export_freemind_file(&output, document).map(|()| String::new()),
        "xmind" => xmind::export_xmind(&output, document).map(|()| String::new()),
        "html" => office::export_html_file(&output, document).map(|()| String::new()),
        "word" => office::export_word_file(&output, document).map(|()| String::new()),
        "excel" => office::export_excel_file(&output, document).map(|()| String::new()),
        "pptx" => {
            office::export_pptx_file(&output, document).map(|pages| format!("，{pages} 张幻灯片"))
        }
        other => return Err(ToolError::invalid(format!("{other} 不支持导出"))),
    }
    .map_err(|error| format!("导出失败: {error}"))?;
    let bytes = std::fs::metadata(&output)
        .map(|meta| meta.len())
        .unwrap_or(0);
    Ok(format!(
        "已导出 {format} 到 {}（{bytes} 字节{detail}）",
        output.display()
    ))
}
