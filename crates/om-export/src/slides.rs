//! 幻灯片 PDF：每个节点一页，标题在上、演说备注在下，支持中英两套固定文案。

use super::*;
use crate::slides_plan::{descendant_count, slide_topics};

/// 幻灯片 PDF：每个节点一页，标题在上、演说备注在下。
#[derive(Clone, Copy, Debug)]
pub struct SlideOptions {
    pub page_width: f32,
    pub page_height: f32,
    pub margin: f32,
    /// 英文模式：空备注占位等固定文案用英文。
    pub english: bool,
}

impl Default for SlideOptions {
    fn default() -> Self {
        Self {
            page_width: 960.0,
            page_height: 540.0,
            margin: 48.0,
            english: false,
        }
    }
}

#[derive(Debug)]
pub struct SlideExport {
    pub bytes: Vec<u8>,
    pub pages: usize,
    pub glyph_count: usize,
    pub curve_count: usize,
}

/// 导出幻灯片式 PDF（批8）：一节点一页，页面含标题与演说备注。
pub fn export_slide_pdf(
    document: &Document,
    text: &mut TextEngine,
    options: SlideOptions,
) -> Result<SlideExport, String> {
    let face = Face::parse(om_text::EMBEDDED_FONT, 0)
        .map_err(|error| format!("内置字体解析失败: {error}"))?;
    let units_per_em = f32::from(face.units_per_em().max(1));
    let page_width = options.page_width.max(160.0);
    let page_height = options.page_height.max(120.0);
    let margin = options.margin.clamp(8.0, page_width.min(page_height) / 3.0);
    let mut outlines = HashMap::new();
    let mut glyph_count = 0usize;
    let mut curve_count = 0usize;
    let topics = slide_topics(document);
    let total = topics.len().max(1);
    let root_title = document
        .topic(document.root())
        .map(|topic| topic.title.clone())
        .unwrap_or_default();
    let map_x = |x: f32| x;
    let map_y = |y: f32| page_height - y;

    let mut contents = Vec::with_capacity(topics.len());
    let mut page_titles: Vec<String> = Vec::with_capacity(topics.len());
    // 每页最多一张节点配图：编码后的对象与「该页用了哪张」
    let mut slide_images: Vec<(u32, u32, Vec<u8>)> = Vec::new();
    let mut page_image_slots: Vec<Option<usize>> = Vec::with_capacity(topics.len());
    for (index, id) in topics.iter().enumerate() {
        let Some(topic) = document.topic(*id) else {
            continue;
        };
        page_titles.push(if topic.title.trim().is_empty() {
            if options.english {
                "(untitled)".to_string()
            } else {
                "（未命名）".to_string()
            }
        } else {
            topic.title.clone()
        });
        let mut content = String::new();
        // 页面底色
        let _ = writeln!(content, "1 1 1 rg");
        let _ = writeln!(content, "0 0 {page_width:.3} {page_height:.3} re f");
        // 页眉：文档名 + 页码
        write_text_scaled(
            &mut content,
            &face,
            units_per_em,
            text,
            &mut outlines,
            &root_title,
            [margin, margin * 0.5],
            page_width - margin * 2.0,
            [0.45, 0.48, 0.51],
            false,
            false,
            &map_x,
            &map_y,
            &mut glyph_count,
            &mut curve_count,
            0.55,
        );
        write_text_scaled(
            &mut content,
            &face,
            units_per_em,
            text,
            &mut outlines,
            &format!("{} / {total}", index + 1),
            [page_width - margin, margin * 0.5],
            page_width * 0.5,
            [0.45, 0.48, 0.51],
            true,
            false,
            &map_x,
            &map_y,
            &mut glyph_count,
            &mut curve_count,
            0.55,
        );
        // 导航路径（面包屑）：根到父节点，帮助放映时定位上下文
        let mut crumbs: Vec<&str> = Vec::new();
        let mut cursor = topic.parent;
        while let Some(parent) = cursor {
            let Some(node) = document.topic(parent) else {
                break;
            };
            // 根节点已出现在页眉，不再重复进导航路径
            if node.parent.is_none() {
                break;
            }
            crumbs.push(node.title.as_str());
            cursor = node.parent;
        }
        crumbs.reverse();
        let content_width = page_width - margin * 2.0;
        // 子节点卡片（右侧）：一级子主题目录，放不下就统计剩余条数
        let children: Vec<&Topic> = topic
            .children
            .iter()
            .filter_map(|child| document.topic(*child))
            .collect();
        let card_width = (content_width * 0.32).clamp(140.0, 280.0);
        let card_gap = 22.0;
        let has_card = !children.is_empty() && page_height >= 300.0;
        let left_width = if has_card {
            content_width - card_width - card_gap
        } else {
            content_width
        };
        let crumb_scale = 0.5;
        let crumb_top = margin * 1.55;
        if has_card {
            let card_top = margin * 3.0;
            let card_x = page_width - margin - card_width;
            let inner_x = card_x + 14.0;
            let inner_width = card_width - 28.0;
            let heading = if options.english {
                format!("Children ({})", children.len())
            } else {
                format!("子节点（{}）", children.len())
            };
            let heading_top = card_top + 14.0;
            let heading_height = text
                .layout_scaled(&heading, inner_width, 0.62)
                .size
                .height
                .max(12.0);
            let divider_y = heading_top + heading_height + 8.0;
            let list_top = divider_y + 10.0;
            let hard_limit = page_height - margin;
            let item_scale = 0.66;
            let line_gap = 6.0;
            // 先量一遍条目，卡片高度随条目收口，避免右侧一大片空白
            let mut entries: Vec<(String, f32)> = Vec::new();
            let mut cursor_y = list_top;
            let mut hidden = 0usize;
            for (index, child) in children.iter().enumerate() {
                let label = if child.title.trim().is_empty() {
                    if options.english {
                        "(untitled)".to_string()
                    } else {
                        "（未命名）".to_string()
                    }
                } else {
                    format!("• {}", child.title)
                };
                let height = text
                    .layout_scaled(&label, inner_width, item_scale)
                    .size
                    .height;
                // 预留“另有 N 项”的位置
                if cursor_y + height > hard_limit - 26.0 {
                    hidden = children.len() - index;
                    break;
                }
                entries.push((label, height));
                cursor_y += height + line_gap;
            }
            let mut card_bottom = (cursor_y + 14.0).min(hard_limit);
            if hidden > 0 {
                let more = if options.english {
                    format!("+{hidden} more")
                } else {
                    format!("另有 {hidden} 项")
                };
                let more_height = text.layout_scaled(&more, inner_width, 0.55).size.height;
                card_bottom = card_bottom
                    .max(cursor_y + more_height + 18.0)
                    .min(hard_limit);
                entries.push((more, 0.0));
            }
            card_bottom = card_bottom
                .max(card_top + 108.0)
                .min(page_height - margin.max(16.0));
            // 卡片底与描边
            write_color(&mut content, "rg", [0.955, 0.965, 0.975]);
            let _ = writeln!(
                content,
                "{card_x:.3} {:.3} {card_width:.3} {:.3} re f",
                page_height - card_bottom,
                card_bottom - card_top
            );
            write_color(&mut content, "RG", [0.80, 0.83, 0.87]);
            let _ = writeln!(content, "0.75 w");
            let _ = writeln!(
                content,
                "{card_x:.3} {:.3} {card_width:.3} {:.3} re S",
                page_height - card_bottom,
                card_bottom - card_top
            );
            // 卡片标题
            write_text_scaled(
                &mut content,
                &face,
                units_per_em,
                text,
                &mut outlines,
                &heading,
                [inner_x, heading_top],
                inner_width,
                [0.12, 0.15, 0.18],
                false,
                false,
                &map_x,
                &map_y,
                &mut glyph_count,
                &mut curve_count,
                0.62,
            );
            // 分隔细线
            write_color(&mut content, "RG", [0.85, 0.87, 0.90]);
            let _ = writeln!(content, "0.5 w");
            let _ = writeln!(
                content,
                "{inner_x:.3} {:.3} m {:.3} {:.3} l S",
                page_height - divider_y,
                inner_x + inner_width,
                page_height - divider_y
            );
            // 逐条列出一级子主题
            let mut item_top = list_top;
            let shown_items = entries.len() - usize::from(hidden > 0);
            for (label, height) in entries.iter().take(shown_items) {
                write_text_scaled(
                    &mut content,
                    &face,
                    units_per_em,
                    text,
                    &mut outlines,
                    label,
                    [inner_x, item_top],
                    inner_width,
                    [0.24, 0.29, 0.33],
                    false,
                    false,
                    &map_x,
                    &map_y,
                    &mut glyph_count,
                    &mut curve_count,
                    item_scale,
                );
                item_top += height + line_gap;
            }
            if hidden > 0 {
                if let Some((more, _)) = entries.last() {
                    write_text_scaled(
                        &mut content,
                        &face,
                        units_per_em,
                        text,
                        &mut outlines,
                        more,
                        [inner_x, item_top],
                        inner_width,
                        [0.45, 0.49, 0.53],
                        false,
                        false,
                        &map_x,
                        &map_y,
                        &mut glyph_count,
                        &mut curve_count,
                        0.55,
                    );
                }
            }
        }
        // 标题（36pt 量级）
        let title_scale = 1.75;
        let title_top = if crumbs.is_empty() {
            margin * 2.2
        } else {
            write_text_scaled(
                &mut content,
                &face,
                units_per_em,
                text,
                &mut outlines,
                &crumbs.join("  /  "),
                [margin, crumb_top],
                left_width,
                [0.55, 0.58, 0.61],
                false,
                false,
                &map_x,
                &map_y,
                &mut glyph_count,
                &mut curve_count,
                crumb_scale,
            );
            margin * 3.0
        };
        let title_layout = text.layout_scaled(&topic.title, left_width, title_scale);
        let title_height = title_layout.size.height.max(40.0);
        write_text_scaled(
            &mut content,
            &face,
            units_per_em,
            text,
            &mut outlines,
            &topic.title,
            [margin, title_top],
            left_width,
            TEXT_COLOR,
            false,
            false,
            &map_x,
            &map_y,
            &mut glyph_count,
            &mut curve_count,
            title_scale,
        );
        // 标题下的分隔线
        let rule_y = title_top + title_height + 10.0;
        write_color(&mut content, "RG", [0.78, 0.80, 0.82]);
        let _ = writeln!(content, "1 w");
        let _ = writeln!(
            content,
            "{margin:.3} {:.3} m {:.3} {:.3} l S",
            page_height - rule_y,
            margin + left_width,
            page_height - rule_y
        );
        // 任务信息行（优先级 / 截止 / 进度）
        let meta = slide_meta_text(topic, options.english);
        let mut body_top = rule_y + 26.0;
        if !meta.is_empty() {
            let meta_top = rule_y + 14.0;
            write_text_scaled(
                &mut content,
                &face,
                units_per_em,
                text,
                &mut outlines,
                &meta,
                [margin, meta_top],
                left_width,
                [0.42, 0.46, 0.50],
                false,
                false,
                &map_x,
                &map_y,
                &mut glyph_count,
                &mut curve_count,
                0.55,
            );
            let meta_height = text.layout_scaled(&meta, left_width, 0.55).size.height;
            body_top = meta_top + meta_height + 14.0;
        }
        // 节点配图：标题分隔线下方、备注上方；小页面或剩余高度不够就不放
        let mut page_image_slot = None;
        if let Some(asset) = topic.image.as_ref() {
            if let Some(size) =
                asset.display_size(om_layout::IMAGE_MAX_WIDTH, om_layout::IMAGE_MAX_HEIGHT)
            {
                let max_width = left_width.min(320.0);
                let max_height = 150.0_f32.min(page_height - body_top - margin - 40.0);
                if max_height >= 40.0 {
                    let scale = (max_width / size[0]).min(max_height / size[1]).min(1.0);
                    let width = size[0] * scale;
                    let height = size[1] * scale;
                    if let Some((pixel_width, pixel_height, bytes)) =
                        encode_node_image(asset, [width, height])
                    {
                        let slot = slide_images.len();
                        let _ = writeln!(
                            content,
                            "q {width:.3} 0 0 {height:.3} {margin:.3} {:.3} cm /I{slot} Do Q",
                            page_height - body_top - height
                        );
                        slide_images.push((pixel_width, pixel_height, bytes));
                        page_image_slot = Some(slot);
                        body_top += height + 14.0;
                    }
                }
            }
        }
        // 演说备注：长备注先按可用高度缩字号，缩到底仍放不下就截断加省略号
        let notes = topic.speaker_notes.trim();
        if !notes.is_empty() {
            let notes_top = body_top;
            let available = (page_height - margin - notes_top).max(60.0);
            let (fitted, scale) = fit_notes(text, notes, left_width, available);
            write_text_scaled(
                &mut content,
                &face,
                units_per_em,
                text,
                &mut outlines,
                &fitted,
                [margin, notes_top],
                left_width,
                [0.22, 0.26, 0.29],
                false,
                false,
                &map_x,
                &map_y,
                &mut glyph_count,
                &mut curve_count,
                scale,
            );
        } else {
            write_text_scaled(
                &mut content,
                &face,
                units_per_em,
                text,
                &mut outlines,
                if options.english {
                    "(no speaker notes)"
                } else {
                    "（无演说备注）"
                },
                [margin, body_top],
                left_width,
                [0.70, 0.73, 0.76],
                false,
                false,
                &map_x,
                &map_y,
                &mut glyph_count,
                &mut curve_count,
                0.7,
            );
        }
        contents.push(content);
        page_image_slots.push(page_image_slot);
    }
    let pages = contents.len().max(1);
    if contents.is_empty() {
        contents.push(String::new());
    }
    while page_titles.len() < contents.len() {
        page_titles.push(root_title.clone());
    }

    // 对象编号：1 catalog，2 pages，之后每页一对（page、content）；末尾是书签与信息对象
    let mut kids = Vec::with_capacity(contents.len());
    for index in 0..contents.len() {
        kids.push(format!("{} 0 R", 3 + index * 2));
    }
    let pages_object = 2usize;
    let outline_object = 2 + contents.len() * 2 + 1;
    let first_item_object = outline_object + 1;
    let mut objects = vec![
        format!(
            "<< /Type /Catalog /Pages {pages_object} 0 R /Outlines {outline_object} 0 R \
             /PageMode /UseOutlines >>"
        ),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            contents.len()
        ),
    ];
    let mut page_placeholders: Vec<String> = Vec::with_capacity(contents.len());
    for (index, content) in contents.iter().enumerate() {
        let page_object = objects.len() + 1;
        // 图片对象编号要等所有页面/书签对象排完才知道，先用占位符
        let placeholder = format!("RES_{index}_PLACEHOLDER");
        page_placeholders.push(placeholder.clone());
        objects.push(format!(
            "<< /Type /Page /Parent {pages_object} 0 R /MediaBox [0 0 {page_width:.3} {page_height:.3}] \
             /Contents {} 0 R /Resources << {placeholder} >> >>",
            page_object + 1
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}endstream",
            content.len()
        ));
    }
    // 书签：按主题父子关系挂成多级目录，阅读器侧栏可直接逐级跳页
    let mut page_of: HashMap<TopicId, usize> = HashMap::new();
    for (index, id) in topics.iter().enumerate().take(contents.len()) {
        page_of.insert(*id, index);
    }
    let mut children_pages: Vec<Vec<usize>> = vec![Vec::new(); contents.len()];
    let mut roots: Vec<usize> = Vec::new();
    for (index, id) in topics.iter().enumerate().take(contents.len()) {
        let parent = document
            .topic(*id)
            .and_then(|topic| topic.parent)
            .and_then(|parent| page_of.get(&parent).copied());
        match parent {
            Some(parent) => children_pages[parent].push(index),
            None => roots.push(index),
        }
    }
    if roots.is_empty() {
        objects.push("<< /Type /Outlines /Count 0 >>".to_owned());
    } else {
        let item_object = |index: usize| first_item_object + index;
        objects.push(format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
            item_object(roots[0]),
            item_object(*roots.last().unwrap()),
            contents.len()
        ));
        for index in 0..contents.len() {
            let (parent_object, siblings): (usize, &[usize]) =
                match topics.get(index).and_then(|id| {
                    document
                        .topic(*id)
                        .and_then(|topic| topic.parent)
                        .and_then(|parent| page_of.get(&parent).copied())
                }) {
                    Some(parent) => (item_object(parent), &children_pages[parent]),
                    None => (outline_object, &roots),
                };
            let position = siblings
                .iter()
                .position(|entry| *entry == index)
                .unwrap_or(0);
            let mut item = format!(
                "<< /Title {} /Parent {parent_object} 0 R /Dest [{} 0 R /Fit]",
                pdf_text_string(&page_titles[index]),
                3 + index * 2
            );
            if position > 0 {
                let _ = write!(item, " /Prev {} 0 R", item_object(siblings[position - 1]));
            }
            if position + 1 < siblings.len() {
                let _ = write!(item, " /Next {} 0 R", item_object(siblings[position + 1]));
            }
            if !children_pages[index].is_empty() {
                let _ = write!(
                    item,
                    " /First {} 0 R /Last {} 0 R /Count {}",
                    item_object(children_pages[index][0]),
                    item_object(*children_pages[index].last().unwrap()),
                    descendant_count(&children_pages, index)
                );
            }
            item.push_str(" >>");
            objects.push(item);
        }
    }

    // 图片对象排在书签之后：回填每页资源字典，再追加图像流
    let first_image_object = objects.len() + 1;
    for (index, placeholder) in page_placeholders.iter().enumerate() {
        let replacement = match page_image_slots.get(index).copied().flatten() {
            Some(slot) => format!("/XObject << /I{slot} {} 0 R >>", first_image_object + slot),
            None => String::new(),
        };
        for object in objects.iter_mut() {
            if object.contains(placeholder.as_str()) {
                *object = object.replace(placeholder.as_str(), &replacement);
            }
        }
    }
    let mut objects_bytes: Vec<Vec<u8>> = objects.into_iter().map(String::into_bytes).collect();
    for (width, height, data) in &slide_images {
        let mut body = format!(
            "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            data.len()
        )
        .into_bytes();
        body.extend_from_slice(data);
        body.extend_from_slice(b"\nendstream");
        objects_bytes.push(body);
    }

    Ok(SlideExport {
        bytes: assemble_bytes(objects_bytes),
        pages,
        glyph_count,
        curve_count,
    })
}

/// 幻灯片 PDF 写入文件。
pub fn export_slide_pdf_file(
    path: impl AsRef<Path>,
    document: &Document,
    text: &mut TextEngine,
    options: SlideOptions,
) -> Result<SlideExport, String> {
    let export = export_slide_pdf(document, text, options)?;
    std::fs::write(path.as_ref(), &export.bytes)
        .map_err(|error| format!("写入 {} 失败: {error}", path.as_ref().display()))?;
    Ok(export)
}
