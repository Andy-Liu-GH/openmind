//! M08-02 PDF 导出：复用同一份布局，图形走 PDF 矢量，文字用内置字体轮廓转成曲线。
//!
//! 按 D-06 一期不嵌入字体：文字不可搜索，但缩放绝对清晰、不依赖客户端字体。
//! 页面尺寸由布局包围盒决定，超过阅读器友好上限时整体等比缩小。

use om_core::{Document, NodeShape, Topic, TopicId};
use om_layout::{Layout, LayoutConfig};
use om_text::TextEngine;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use ttf_parser::Face;

mod background;
mod pdf;
mod pdf_primitives;
mod slides;
mod slides_plan;
pub(crate) use slides_plan::*;
mod svg;

use background::*;
use pdf_primitives::*;

/// 页面四周留白（世界坐标）。
const MARGIN: f32 = 32.0;
/// PDF 单边上限；超过时整体缩小，避免阅读器对大页面的兼容问题。
const MAX_PAGE_SIDE: f32 = 14_000.0;
/// 与渲染层一致的节点圆角。
const NODE_RADIUS: f32 = 9.0;
/// 三次贝塞尔逼近圆弧的系数。
const KAPPA: f32 = 0.552_284_8;

const PAPER: [f32; 3] = [0.965, 0.972, 0.955];
const ROOT_FILL: [f32; 3] = [0.12, 0.38, 0.48];
const NODE_FILL: [f32; 3] = [1.0, 1.0, 1.0];
const EDGE_COLOR: [f32; 3] = [0.43, 0.58, 0.62];
const TEXT_COLOR: [f32; 3] = [0.10, 0.15, 0.18];
const BADGE_COLLAPSED: [f32; 3] = [0.16, 0.36, 0.78];
const BADGE_OPEN: [f32; 3] = [0.62, 0.72, 0.76];
const BOUNDARY_FILL: [f32; 3] = [0.90, 0.94, 0.99];
const BOUNDARY_STROKE: [f32; 3] = [0.36, 0.55, 0.78];
const RELATIONSHIP_COLOR: [f32; 3] = [0.80, 0.48, 0.24];

/// 节点内容块（标题 → 公式 → 图片）在世界坐标里的排布，公式与渲染层一致：
/// 块整体在节点内居中，标签固定在底部，图片从标题下方顺排。
#[derive(Clone, Debug)]
struct ContentBlock {
    top: f32,
    title_height: f32,
    checklist: Option<ChecklistBlock>,
    /// 表格顶边，None 表示这个节点没有表格（批13）
    table_top: Option<f32>,
    image: Option<ContentImage>,
}

/// 检查清单在导出图里的一行（批12）：勾选框 + 文本，坐标已在世界坐标里排好。
#[derive(Clone, Debug)]
struct ContentCheck {
    text: String,
    done: bool,
    x: f32,
    /// 文本行的竖直中线
    center_y: f32,
    width: f32,
}

#[derive(Clone, Debug)]
struct ChecklistBlock {
    rows: Vec<ContentCheck>,
}

#[derive(Clone, Copy, Debug)]
struct ContentImage {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

fn content_blocks(
    document: &Document,
    layout: &Layout,
    text: &mut TextEngine,
    config: LayoutConfig,
) -> HashMap<TopicId, ContentBlock> {
    let mut blocks = HashMap::new();
    for node in layout.nodes.values() {
        let Some(topic) = document.topic(node.id) else {
            continue;
        };
        let font_scale = topic.style.font_scale.unwrap_or(1.0).clamp(0.5, 3.0);
        let title =
            text.layout_scaled(&topic.title, config.max_text_width * font_scale, font_scale);
        let label_height = if topic.labels.is_empty() {
            0.0
        } else {
            text.layout(&topic.labels.join(" · "), config.max_text_width)
                .size
                .height
        };
        let formula_height = topic
            .formula
            .as_deref()
            .map(om_core::formula_display)
            .filter(|value| !value.is_empty())
            .map(|value| {
                text.layout(&value, config.max_text_width).size.height + om_layout::FORMULA_GAP
            })
            .unwrap_or(0.0);
        // 检查清单（批12）：先说清占多高，再把每行位置排出来
        let mut checklist_height = 0.0f32;
        let mut checklist_rows: Vec<(String, bool, f32, f32)> = Vec::new();
        for item in &topic.checklist {
            let line = text.layout(&item.text, (config.max_text_width - 20.0).max(40.0));
            let row = line.size.height.max(16.0);
            checklist_rows.push((item.text.clone(), item.done, line.size.width, row));
            checklist_height += row + 3.0;
        }
        // 表格（批13）：列宽/行高与渲染层同一套常量，先算高再排坐标
        let table_metrics = topic
            .table
            .as_ref()
            .filter(|table| !table.is_empty())
            .map(|table| table_metrics(table, text));
        let table_height = table_metrics
            .as_ref()
            .map(|(_, heights)| heights.iter().sum::<f32>() + om_layout::TABLE_GAP)
            .unwrap_or(0.0);
        let image_size = topic.image.as_ref().and_then(|asset| {
            asset.display_size(om_layout::IMAGE_MAX_WIDTH, om_layout::IMAGE_MAX_HEIGHT)
        });
        let image_height = image_size
            .map(|size| size[1] + om_layout::IMAGE_GAP)
            .unwrap_or(0.0);
        let block_height =
            title.size.height + checklist_height + table_height + formula_height + image_height;
        let top = node.rect.y + (node.rect.height - label_height - block_height) * 0.5;
        let table_top = table_metrics
            .as_ref()
            .map(|_| top + title.size.height + checklist_height);
        let mut rows = Vec::with_capacity(checklist_rows.len());
        let mut cursor = top + title.size.height;
        for (text, done, width, row) in checklist_rows {
            rows.push(ContentCheck {
                text,
                done,
                x: node.rect.x + config.horizontal_padding,
                center_y: cursor + row * 0.5,
                width,
            });
            cursor += row + 3.0;
        }
        let checklist = if rows.is_empty() {
            None
        } else {
            Some(ChecklistBlock { rows })
        };
        let image = image_size.map(|size| ContentImage {
            x: node.rect.x + config.horizontal_padding,
            y: top
                + title.size.height
                + checklist_height
                + table_height
                + formula_height
                + om_layout::IMAGE_GAP,
            width: size[0],
            height: size[1],
        });
        blocks.insert(
            node.id,
            ContentBlock {
                top,
                title_height: title.size.height,
                checklist,
                table_top,
                image,
            },
        );
    }
    blocks
}

/// 节点图片转 PDF 可用的 JPEG：按显示尺寸重采样，透明区域合成白底，
/// 走 `/DCTDecode` 原始流，避免引入额外压缩依赖。
fn encode_node_image(asset: &om_core::BinaryAsset, size: [f32; 2]) -> Option<(u32, u32, Vec<u8>)> {
    let bytes = asset.decode().ok()?;
    let decoded = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let width = (size[0].round() as u32).clamp(1, 480);
    let height = (size[1].round() as u32).clamp(1, 480);
    let resized = image::imageops::resize(
        &decoded,
        width,
        height,
        image::imageops::FilterType::Triangle,
    );
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for pixel in resized.pixels() {
        let alpha = f32::from(pixel[3]) / 255.0;
        for channel in 0..3 {
            let value = f32::from(pixel[channel]) * alpha + 255.0 * (1.0 - alpha);
            rgb.push(value.round().clamp(0.0, 255.0) as u8);
        }
    }
    let mut encoded = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 82);
    encoder
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some((width, height, encoded))
}

#[derive(Clone, Copy, Debug)]
pub struct PdfOptions {
    /// 页面留白
    pub margin: f32,
    /// 单边像素上限，超出则整体缩小
    pub max_page_side: f32,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            margin: MARGIN,
            max_page_side: MAX_PAGE_SIDE,
        }
    }
}

/// 分页纸张：只给"多页 PDF / 打印"用，单页导出仍按内容自适应。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PdfSheet {
    A4,
    A3,
    Letter,
}

impl PdfSheet {
    /// 纵向纸面尺寸（单位 pt，1pt = 1/72 英寸）：A4 210×297mm、A3 297×420mm、Letter 8.5×11in。
    pub fn size(self) -> (f32, f32) {
        match self {
            PdfSheet::A4 => (595.276, 841.89),
            PdfSheet::A3 => (841.89, 1190.551),
            PdfSheet::Letter => (612.0, 792.0),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PdfSheet::A4 => "A4",
            PdfSheet::A3 => "A3",
            PdfSheet::Letter => "Letter",
        }
    }
}

#[derive(Debug)]
pub struct PdfExport {
    pub bytes: Vec<u8>,
    /// 页数：单页导出恒为 1，分页导出为瓦片数
    pub pages: usize,
    pub page_width: f32,
    pub page_height: f32,
    /// 实际写入轮廓的字形数
    pub glyph_count: usize,
    /// 写入的三次贝塞尔曲线段数（中文轮廓的主要成本）
    pub curve_count: usize,
}

pub use pdf::*;
pub use slides::*;
pub use svg::*;

#[cfg(test)]
#[cfg(test)]
mod tests;

/// 表格列宽与行高（批13）：导出与画布共用一套测量规则，保证导出图和屏幕一致。
fn table_metrics(table: &om_core::Table, text: &mut TextEngine) -> (Vec<f32>, Vec<f32>) {
    let cols = table.cols();
    let mut widths = vec![om_layout::TABLE_COL_MIN; cols];
    for row in &table.rows {
        for (index, cell) in row.iter().enumerate().take(cols) {
            if cell.is_empty() {
                continue;
            }
            let width = text
                .layout(cell, om_layout::TABLE_CELL_MAX_WIDTH)
                .size
                .width;
            widths[index] = widths[index].max(width + om_layout::TABLE_CELL_PADDING * 2.0);
        }
    }
    let heights = table
        .rows
        .iter()
        .map(|row| {
            let mut height = 0.0f32;
            for cell in row {
                if cell.is_empty() {
                    continue;
                }
                height = height.max(
                    text.layout(cell, om_layout::TABLE_CELL_MAX_WIDTH)
                        .size
                        .height
                        + om_layout::TABLE_CELL_PADDING,
                );
            }
            height.max(om_layout::TABLE_ROW_MIN)
        })
        .collect();
    (widths, heights)
}
