//! 样式面板（节点 / 连线 / 背景 三页）与密码对话框。
//!
//! 节点页把原来右侧属性面板的内容并进来，作用于选中节点（即时生效、进撤销栈）；
//! 同一页下半段是全文默认节点样式（走草稿预览，完成时合并成一条撤销）。

use super::*;

/// 三个页签的静态标签（`t()` 只收 `&'static str`，不能拼接）。
const APPEARANCE_TABS: [&str; 3] = ["节点", "连线", "背景"];
const APPEARANCE_TAB_ID: &str = "appearance-tab";

pub(crate) fn read_tab(ctx: &egui::Context) -> usize {
    let id = egui::Id::unique(APPEARANCE_TAB_ID);
    ctx.data_mut(|data| data.get_persisted::<usize>(id).unwrap_or(0))
}

pub(crate) fn write_tab(ctx: &egui::Context, tab: usize) {
    let id = egui::Id::unique(APPEARANCE_TAB_ID);
    ctx.data_mut(|data| data.insert_persisted(id, tab));
}

/// 面板头：标题 + 右上角小号关闭键（停靠面板没有系统叉号）。
fn panel_header(ui: &mut egui::Ui) -> bool {
    let mut close = false;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(t("样式面板"))
                .size(13.5)
                .strong()
                .color(crate::ui_theme::text()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            close = small_close_button(ui);
        });
    });
    close
}

/// 22 见方的小号关闭键：只画两条斜线，不占一整个按钮的宽度。
fn small_close_button(ui: &mut egui::Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::click());
    let radius = egui::CornerRadius::same(6);
    let painter = ui.painter().clone();
    if response.hovered() {
        painter.rect_filled(rect, radius, crate::ui_theme::hover_bg());
    }
    let center = rect.center();
    let color = if response.hovered() {
        crate::ui_theme::text()
    } else {
        crate::ui_theme::muted()
    };
    let stroke = egui::Stroke::new(1.3, color);
    let arm = 4.0;
    painter.line_segment(
        [
            egui::pos2(center.x - arm, center.y - arm),
            egui::pos2(center.x + arm, center.y + arm),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(center.x + arm, center.y - arm),
            egui::pos2(center.x - arm, center.y + arm),
        ],
        stroke,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(t("收起样式面板"))
        .clicked()
}

/// 主题区：标题一行可见，点开才是预设与自制主题库。
fn theme_section(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    draft: &mut om_core::DocumentStyle,
    changed: &mut bool,
) {
    let id = egui::Id::unique("appearance-theme-expanded");
    let mut expanded = ctx.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 26.0), egui::Sense::click());
    let painter = ui.painter().clone();
    if response.hovered() {
        painter.rect_filled(
            rect.shrink2(egui::vec2(0.0, 1.0)),
            egui::CornerRadius::same(6),
            crate::ui_theme::hover_bg(),
        );
    }
    // 折叠三角：展开朝下，收起朝右
    let tip = egui::pos2(rect.left() + 9.0, rect.center().y);
    let triangle = if expanded {
        vec![
            egui::pos2(tip.x - 4.0, tip.y - 2.0),
            egui::pos2(tip.x + 4.0, tip.y - 2.0),
            egui::pos2(tip.x, tip.y + 3.0),
        ]
    } else {
        vec![
            egui::pos2(tip.x - 2.0, tip.y - 4.0),
            egui::pos2(tip.x + 3.0, tip.y),
            egui::pos2(tip.x - 2.0, tip.y + 4.0),
        ]
    };
    painter.add(egui::Shape::convex_polygon(
        triangle,
        crate::ui_theme::muted(),
        egui::Stroke::NONE,
    ));
    painter.text(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        t("主题"),
        egui::FontId::proportional(12.0),
        crate::ui_theme::text(),
    );
    painter.text(
        egui::pos2(rect.right() - 2.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        t("预设与自制主题"),
        egui::FontId::proportional(crate::ui_theme::FONT_SMALL),
        crate::ui_theme::muted(),
    );
    if response.clicked() {
        expanded = !expanded;
    }
    let _ = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if expanded {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
            for (name, preset) in om_core::DocumentStyle::presets() {
                if preset_chip(ui, name) {
                    *draft = preset;
                    *changed = true;
                }
            }
        });
        ui.add_space(4.0);
        theme_library_rows(ui, draft, changed);
        ui.add_space(4.0);
    }
    ctx.data_mut(|data| data.insert_temp(id, expanded));
}

/// 无边框文字按钮：面板底部左侧的次要动作，不抢主按钮的视觉重量。
fn flat_button(ui: &mut egui::Ui, label: &str, hint: &str) -> bool {
    ui.add(
        egui::Button::new(
            egui::RichText::new(label)
                .size(crate::ui_theme::FONT_SMALL)
                .color(crate::ui_theme::muted()),
        )
        .frame(false)
        .min_size(egui::vec2(0.0, 22.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(hint)
    .clicked()
}

/// 预设胶囊：描边 + 悬停淡蓝，密度比通用次按钮紧凑得多。
fn preset_chip(ui: &mut egui::Ui, label: &str) -> bool {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::FontId::proportional(12.0),
        crate::ui_theme::text(),
    );
    let size = egui::vec2(galley.size().x + 20.0, 26.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
    let painter = ui.painter().clone();
    if response.hovered() {
        painter.rect_filled(rect, radius, crate::ui_theme::accent_faint());
    }
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(
            1.0,
            if response.hovered() {
                crate::ui_theme::accent_soft()
            } else {
                crate::ui_theme::border()
            },
        ),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        crate::ui_theme::text(),
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// 三页签：一条整体分段控件（浅色轨道 + 选中段滑块感），左右不留碎边。
fn tab_strip(ui: &mut egui::Ui, current: &mut usize) {
    let width = ui.available_width();
    let height = 30.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let painter = ui.painter().clone();
    let track_radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
    painter.rect_filled(rect, track_radius, crate::ui_theme::bar_bg());
    let inner = rect.shrink(3.0);
    let segment = inner.width() / APPEARANCE_TABS.len() as f32;
    for (index, label) in APPEARANCE_TABS.iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            egui::pos2(inner.left() + index as f32 * segment, inner.top()),
            egui::vec2(segment, inner.height()),
        )
        .shrink2(egui::vec2(1.0, 0.0));
        let id = ui.scope_id().with(("appearance-tab-segment", index));
        let response = ui.interact(cell, id, egui::Sense::click());
        let active = index == *current;
        if active {
            painter.rect_filled(
                cell,
                egui::CornerRadius::same(6),
                crate::ui_theme::accent_faint(),
            );
            painter.rect_stroke(
                cell,
                egui::CornerRadius::same(6),
                egui::Stroke::new(1.0, crate::ui_theme::accent_soft()),
                egui::StrokeKind::Inside,
            );
        } else if response.hovered() {
            painter.rect_filled(
                cell,
                egui::CornerRadius::same(6),
                crate::ui_theme::hover_bg(),
            );
        }
        painter.text(
            cell.center(),
            egui::Align2::CENTER_CENTER,
            t(label),
            egui::FontId::proportional(12.5),
            if active {
                crate::ui_theme::accent_dark()
            } else {
                crate::ui_theme::muted()
            },
        );
        if response.clicked() {
            *current = index;
        }
        let _ = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    ui.add_space(8.0);
}

/// 全文默认节点样式：文档级草稿，作用于所有节点。
fn document_node_rows(
    ui: &mut egui::Ui,
    draft: &mut om_core::DocumentStyle,
    changed: &mut bool,
    released: &mut bool,
) {
    *changed |= choice_row(
        ui,
        "形状",
        &mut draft.node.shape,
        &NodeShape::ALL.map(|shape| (shape, t(shape.label()))),
    );
    let outcome = style_color_row(ui, t("填充"), &mut draft.node.fill, "#FFFFFF");
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_color_row(ui, t("根节点填充"), &mut draft.node.root_fill, "#3D7A57");
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_color_row(ui, t("文字"), &mut draft.node.text, "#22302A");
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_color_row(ui, t("根节点文字"), &mut draft.node.root_text, "#FFFFFF");
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_color_row(ui, t("描边"), &mut draft.node.border_color, "#D3DFD6");
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_slider_row(
        ui,
        t("描边宽度"),
        &mut draft.node.border_width,
        0.0..=4.0,
        1.0,
    );
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_slider_row(
        ui,
        t("圆角"),
        &mut draft.node.corner_radius,
        0.0..=28.0,
        10.0,
    );
    *changed |= outcome.0;
    *released |= outcome.1;
    ui.horizontal(|ui| {
        let mut selected = draft.node.selection_outline.unwrap_or(false);
        if ui.checkbox(&mut selected, t("选中时用描边高亮")).changed() {
            draft.node.selection_outline = Some(selected);
            *changed = true;
        }
    });
}

/// 连线页：文档级连线样式。
fn edge_rows(
    ui: &mut egui::Ui,
    draft: &mut om_core::DocumentStyle,
    changed: &mut bool,
    released: &mut bool,
) {
    let outcome = style_color_row(ui, t("颜色"), &mut draft.edge.color, "#8FB49E");
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_slider_row(ui, t("粗细"), &mut draft.edge.width, 0.5..=6.0, 2.0);
    *changed |= outcome.0;
    *released |= outcome.1;
    *changed |= choice_row(
        ui,
        "线型",
        &mut draft.edge.dash,
        &om_core::EdgeDash::ALL.map(|dash| (dash, t(dash.label()))),
    );
    *changed |= choice_row(
        ui,
        "箭头",
        &mut draft.edge.arrow,
        &om_core::EdgeArrow::ALL.map(|arrow| (arrow, t(arrow.label()))),
    );
}

/// 背景页：画布底色与图案。
fn background_rows(
    ui: &mut egui::Ui,
    draft: &mut om_core::DocumentStyle,
    changed: &mut bool,
    released: &mut bool,
) {
    *changed |= choice_row(
        ui,
        "图案",
        &mut draft.background.pattern,
        &om_core::BackgroundPattern::ALL.map(|pattern| (pattern, t(pattern.label()))),
    );
    let outcome = style_color_row(ui, t("底色"), &mut draft.background.color, "#F7F9F5");
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_color_row(
        ui,
        t("图案色"),
        &mut draft.background.pattern_color,
        "#DCE6DD",
    );
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_slider_row(
        ui,
        t("图案间距"),
        &mut draft.background.spacing,
        8.0..=120.0,
        26.0,
    );
    *changed |= outcome.0;
    *released |= outcome.1;
    let outcome = style_slider_row(
        ui,
        t("图案浓度"),
        &mut draft.background.opacity,
        0.0..=1.0,
        0.55,
    );
    *changed |= outcome.0;
    *released |= outcome.1;
}
/// 自制主题一行：已存主题的快捷键按钮（点即套用，尾部 × 删除）+ 命名输入 + 保存。
///
/// 列表缓存在 egui 的 temp data 里，按需首次读盘；每次增删改都写回缓存并落盘，
/// 这样面板每帧都不会去碰磁盘。
/// 一行自制主题：整行左段是应用区，最右边是独立 28 宽的删除热区，
/// 中间留 4px 空白，避免再把「×」紧贴名字导致误点。
fn theme_row(ui: &mut egui::Ui, index: usize, name: &str) -> (bool, bool) {
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
    let radius = egui::CornerRadius::same(crate::ui_theme::RADIUS_BUTTON);
    let painter = ui.painter().clone();
    let close_width = 28.0;
    let apply_rect = egui::Rect::from_min_max(
        rect.min,
        egui::pos2(rect.right() - close_width - 4.0, rect.bottom()),
    );
    let close_rect = egui::Rect::from_min_size(
        egui::pos2(rect.right() - close_width, rect.top()),
        egui::vec2(close_width, rect.height()),
    );
    let apply = ui.interact(
        apply_rect,
        ui.scope_id().with(("theme-apply", index)),
        egui::Sense::click(),
    );
    let remove = ui.interact(
        close_rect,
        ui.scope_id().with(("theme-remove", index)),
        egui::Sense::click(),
    );
    let hovered = apply.hovered() || remove.hovered();
    let fill = if remove.hovered() {
        crate::ui_theme::faint_bg()
    } else if hovered {
        crate::ui_theme::hover_bg()
    } else {
        crate::ui_theme::surface()
    };
    painter.rect_filled(rect, radius, fill);
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(
            1.0,
            if hovered {
                crate::ui_theme::accent_soft()
            } else {
                crate::ui_theme::border()
            },
        ),
        egui::StrokeKind::Inside,
    );
    painter.text(
        egui::pos2(apply_rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(12.5),
        crate::ui_theme::text(),
    );
    let ink = if remove.hovered() {
        crate::ui_theme::error()
    } else {
        crate::ui_theme::muted()
    };
    let center = close_rect.center();
    let arm = 5.0;
    let stroke = egui::Stroke::new(1.2, ink);
    painter.line_segment(
        [
            egui::pos2(center.x - arm, center.y - arm),
            egui::pos2(center.x + arm, center.y + arm),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(center.x - arm, center.y + arm),
            egui::pos2(center.x + arm, center.y - arm),
        ],
        stroke,
    );
    let apply = apply
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(t("点击套用这套主题"));
    let remove = remove
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(t("删除这套自制主题"));
    (apply.clicked(), remove.clicked())
}

fn theme_library_rows(ui: &mut egui::Ui, draft: &mut om_core::DocumentStyle, changed: &mut bool) {
    use crate::style_library;
    let list_id = egui::Id::unique("appearance-theme-library");
    let name_id = egui::Id::unique("appearance-theme-name");
    let mut themes = ui
        .ctx()
        .data(|data| data.get_temp::<Vec<style_library::SavedTheme>>(list_id))
        .unwrap_or_else(style_library::load);
    let mut name = ui
        .ctx()
        .data(|data| data.get_temp::<String>(name_id))
        .unwrap_or_default();
    let mut apply_index: Option<usize> = None;
    let mut delete_index: Option<usize> = None;

    if themes.is_empty() {
        ui.label(
            egui::RichText::new(t("暂无自制主题：调好后在下面命名保存"))
                .size(crate::ui_theme::FONT_SMALL)
                .color(crate::ui_theme::muted()),
        );
    } else {
        for (index, theme) in themes.iter().enumerate() {
            if index > 0 {
                ui.add_space(4.0);
            }
            let (apply, delete) = theme_row(ui, index, &theme.name);
            if apply {
                apply_index = Some(index);
            }
            if delete {
                delete_index = Some(index);
            }
        }
    }
    ui.horizontal(|ui| {
        ui.scope(|ui| {
            // 输入框跟着面板宽度走，但不至于挤掉右边的保存按钮
            let width = (ui.available_width() - 92.0).max(96.0);
            ui.add_sized(
                [width, 24.0],
                egui::TextEdit::singleline(&mut name).hint_text(t("主题名称")),
            );
        });
        if crate::ui_theme::secondary_button(ui, t("保存为主题"))
            && style_library::upsert(&mut themes, &name, draft)
        {
            {
                style_library::save(&themes);
                ui.ctx()
                    .data_mut(|data| data.insert_temp(list_id, themes.clone()));
                name.clear();
            }
        }
        // 主题文件导入/导出：与 themes.json 同一结构，方便在机器间搬主题
        if crate::ui_theme::secondary_button(ui, t("导入")) {
            let filters = [FileFilter::new("主题 (*.json)", "*.json")];
            if let Some(path) = dialogs::open_file(t("导入主题"), &filters) {
                match std::fs::read(&path).ok().and_then(|bytes| {
                    serde_json::from_slice::<style_library::SavedTheme>(&bytes).ok()
                }) {
                    Some(theme) => {
                        *draft = theme.style;
                        *changed = true;
                    }
                    None => eprintln!("导入主题失败：文件不是有效主题 JSON"),
                }
            }
        }
        if crate::ui_theme::secondary_button(ui, t("导出")) {
            let suggested = crate::paths::documents_directory().join("主题.json");
            let filters = [FileFilter::new("主题 (*.json)", "*.json")];
            if let Some(path) = dialogs::save_file(t("导出主题"), &suggested, &filters) {
                let theme = style_library::SavedTheme {
                    name: "导出主题".to_owned(),
                    style: draft.clone(),
                };
                match serde_json::to_vec_pretty(&theme) {
                    Ok(bytes) => {
                        if let Err(error) = std::fs::write(&path, bytes) {
                            eprintln!("导出主题失败: {error}");
                        }
                    }
                    Err(error) => eprintln!("导出主题失败: {error}"),
                }
            }
        }
    });

    if let Some(index) = apply_index {
        // 套用是草稿级动作：仍走「完成」提交，可整体取消
        *draft = themes[index].style.clone();
        *changed = true;
    }
    if let Some(index) = delete_index {
        let label = themes[index].name.clone();
        style_library::remove(&mut themes, &label);
        style_library::save(&themes);
        ui.ctx().data_mut(|data| data.insert_temp(list_id, themes));
    }
    ui.ctx().data_mut(|data| data.insert_temp(name_id, name));
}
/// 样式面板：节点页内含选中节点与全文默认两段，连线、背景各一页。
/// 现在停靠在画布右侧，由 `window.rs` 的右侧 `Panel` 提供 `ui`，面板内部不再自建窗口。
#[allow(clippy::too_many_arguments)]
pub(crate) fn panel_appearance(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    still_open: bool,
    draft_in: &om_core::DocumentStyle,
    snapshot: &om_core::DocumentStyle,
    selection: &NodeStyleState,
) -> AppearanceOutcome {
    let mut actions = Vec::new();
    let open = still_open;
    let mut draft = draft_in.clone();
    let mut changed = false;
    let mut released = false;
    let mut cancel = false;
    let mut commit_clicked = false;
    let mut close_clicked = false;
    let mut tab = read_tab(ctx);
    // 标题栏：面板名 + 收起；停靠面板不靠窗口自带的叉号收起来
    if panel_header(ui) {
        close_clicked = true;
    }
    ui.add_space(8.0);
    tab_strip(ui, &mut tab);
    // 主题区：预设与自制主题，默认收起，给节点内容让出滚动高度
    theme_section(ui, ctx, &mut draft, &mut changed);
    hairline_bottom(ui);
    // 滚动区吃掉面板剩余高度，底部按钮钉在下沿，面板拉高拉矮都稳
    // 底部只剩一行按钮（说明收进悬停提示），预留 44 就够
    let footer_height = 44.0;
    let scroll_height = (ui.available_height() - footer_height).max(140.0);
    egui::ScrollArea::vertical()
        .id_salt("appearance-scroll")
        .max_height(scroll_height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            match tab {
                0 => {
                    // 上半：选中节点（即时生效）
                    ui.add_space(2.0);
                    actions.extend(node_tab(ui, selection));
                    // 下半：全文默认节点样式（草稿预览）
                    ui.add_space(10.0);
                    hairline_bottom(ui);
                    ui.label(
                        egui::RichText::new(t("全文默认节点样式"))
                            .size(12.5)
                            .strong()
                            .color(crate::ui_theme::text()),
                    );
                    ui.label(
                        egui::RichText::new(t("改动作用于所有节点；单个节点以上面选中区为准"))
                            .size(crate::ui_theme::FONT_SMALL)
                            .color(crate::ui_theme::muted()),
                    );
                    document_node_rows(ui, &mut draft, &mut changed, &mut released);
                }
                1 => {
                    ui.add_space(4.0);
                    edge_rows(ui, &mut draft, &mut changed, &mut released);
                }
                _ => {
                    ui.add_space(4.0);
                    background_rows(ui, &mut draft, &mut changed, &mut released);
                }
            }
            // 文档级重置放到内容末尾：底部只留「完成 / 取消」，窄面板也不会挤
            ui.add_space(14.0);
            hairline_bottom(ui);
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if flat_button(ui, t("恢复默认外观"), t("把全文样式恢复到内置默认"))
                {
                    draft = om_core::DocumentStyle::modern();
                    changed = true;
                }
                if flat_button(ui, t("跟随主题"), t("清空自定义样式，改用外壳主题色"))
                {
                    draft = om_core::DocumentStyle::default();
                    changed = true;
                }
            });
        });
    hairline_bottom(ui);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::ui_theme::primary_button(ui, t("完成")) {
                commit_clicked = true;
                close_clicked = true;
            }
            if crate::ui_theme::secondary_button(ui, t("取消")) {
                cancel = true;
                close_clicked = true;
            }
        });
    })
    .response
    .on_hover_text(t(
        "全文默认改动即时预览，「取消」回到打开时的样式；选中节点的改动直接生效。",
    ));
    ui.add_space(2.0);
    if tab != read_tab(ctx) {
        write_tab(ctx, tab);
    }
    if changed {
        // 拖动中只预览，画布即时更新但不写撤销栈
        actions.push(MenuAction::PreviewDocumentStyle(Box::new(draft.clone())));
    }
    if released || commit_clicked {
        // 松手 / 完成时把整段预览合并成一条撤销
        actions.push(MenuAction::CommitDocumentStyle);
    }
    if cancel {
        actions.push(MenuAction::CancelDocumentStyle(Box::new(snapshot.clone())));
    }
    AppearanceOutcome {
        open: open && !close_clicked,
        draft,
        actions,
    }
}

/// 密码对话框：确定时交出要执行的加密/解密动作，取消回 true。
pub(crate) fn panel_password(
    ctx: &egui::Context,
    dialog: &mut PasswordDialog,
) -> (Option<PasswordDialogAction>, bool) {
    let mut action = None;
    let mut cancel = false;
    let title = match dialog.mode {
        PasswordMode::Save => t("加密保存"),
        PasswordMode::Open => t("输入密码打开"),
    };
    let path_label = dialog.path.display().to_string();
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.weak(format!("{}: {path_label}", t("文件")));
            ui.add_space(4.0);
            ui.label(t("密码"));
            ui.add(
                egui::TextEdit::singleline(&mut dialog.password)
                    .password(true)
                    .desired_width(320.0),
            );
            if dialog.mode == PasswordMode::Save {
                ui.add_space(4.0);
                ui.label(t("确认密码"));
                ui.add(
                    egui::TextEdit::singleline(&mut dialog.confirm)
                        .password(true)
                        .desired_width(320.0),
                );
            }
            if !dialog.error.is_empty() {
                ui.colored_label(crate::ui_theme::error(), &dialog.error);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::ui_theme::primary_button(ui, t("确定")) {
                    action = Some(PasswordDialogAction {
                        mode: dialog.mode,
                        path: dialog.path.clone(),
                        password: dialog.password.clone(),
                    });
                }
                if crate::ui_theme::secondary_button(ui, t("取消")) {
                    cancel = true;
                }
            });
        });
    (action, cancel)
}
