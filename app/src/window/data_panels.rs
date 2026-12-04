//! 数据视图类弹窗：树形表格、任务编辑、甘特图——三个都是"把文档读成表格/时间轴"的只读视图 + 动作回传。

use super::*;

/// 表格行高：`show_rows` 按固定行高算可视区，行内容按同一高度排
const TABLE_ROW_HEIGHT: f32 = 24.0;

/// 树形表格视图：折叠与选中都推回菜单动作队列。
pub(crate) fn panel_tree_table(
    ctx: &egui::Context,
    rows: &[crate::TreeRow],
    selected: TopicId,
    actions: &mut Vec<MenuAction>,
) {
    egui::Window::new(t("树形表格视图"))
        .collapsible(false)
        .resizable(true)
        .default_width(760.0)
        .default_height(460.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.strong(t("标题"));
                ui.add_space(280.0);
                ui.weak(t("优先级"));
                ui.add_space(8.0);
                ui.weak(t("进度"));
                ui.add_space(20.0);
                ui.weak(t("截止"));
            });
            ui.separator();
            egui::ScrollArea::both()
                .id_salt("tree-table-scroll")
                .max_height(400.0)
                // 只画可视区的行：20k 文档整表铺开要每帧建两万个控件
                .show_rows(ui, TABLE_ROW_HEIGHT, rows.len(), |ui, range| {
                    for row in &rows[range] {
                        ui.horizontal(|ui| {
                            ui.add_space(row.depth as f32 * 16.0);
                            if row.has_children {
                                let arrow = if row.collapsed { "▸" } else { "▾" };
                                if ui.small_button(arrow).clicked() {
                                    actions.push(MenuAction::ToggleTableRow(row.id));
                                }
                            } else {
                                ui.add_space(24.0);
                            }
                            let is_selected = row.id == selected;
                            let label = if row.floating {
                                format!("◇ {}", row.title)
                            } else {
                                row.title.clone()
                            };
                            let text = if is_selected {
                                egui::RichText::new(label).strong()
                            } else {
                                egui::RichText::new(label)
                            };
                            if ui.selectable_label(is_selected, text).clicked() {
                                actions.push(MenuAction::SelectFromTable(row.id));
                            }
                            ui.add_space(6.0);
                            ui.label(priority_label(row.priority));
                            ui.add_space(6.0);
                            // 进度条要一眼看出填了多少：槽是凹槽灰，填充用品牌蓝，
                            // 文字在蓝段上走白字、还没填到文字时走正文色，两种底上都读得清
                            let on_blue = row.progress >= 15;
                            let ink = if on_blue {
                                egui::Color32::WHITE
                            } else {
                                crate::ui_theme::text()
                            };
                            ui.add(
                                egui::ProgressBar::new(row.progress as f32 / 100.0)
                                    .desired_width(96.0)
                                    .desired_height(16.0)
                                    .fill(crate::ui_theme::accent())
                                    .text(
                                        egui::RichText::new(format!("{}%", row.progress))
                                            .color(ink)
                                            .size(crate::ui_theme::FONT_SMALL),
                                    ),
                            );
                            ui.add_space(6.0);
                            ui.label(row.due.as_deref().unwrap_or("—"));
                            if !row.labels.is_empty() {
                                ui.add_space(4.0);
                                ui.weak(format!("[{}]", row.labels.join(" ")));
                            }
                        });
                    }
                });
            ui.add_space(4.0);
            ui.weak(table_hint(rows.len()));
            ui.horizontal(|ui| {
                if crate::ui_theme::secondary_button(ui, t("关闭")) {
                    actions.push(MenuAction::ToggleTableView);
                }
            });
        });
}

/// 任务属性：返回（应用，取消）；日期校验就地提示，不阻塞输入。
pub(crate) fn panel_task_editor(ctx: &egui::Context, editor: &mut TaskEditor) -> (bool, bool) {
    let mut apply = false;
    let mut cancel = false;
    egui::Window::new(t("任务属性"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(t("优先级"));
            ui.horizontal(|ui| {
                for (value, label) in [(0u8, t("无")), (1, t("低")), (2, t("中")), (3, t("高"))]
                {
                    if ui
                        .selectable_label(editor.priority == value, label)
                        .clicked()
                    {
                        editor.priority = value;
                    }
                }
            });
            ui.add_space(6.0);
            ui.label(t("完成进度"));
            ui.add(egui::Slider::new(&mut editor.progress, 0..=100).suffix("%"));
            ui.add_space(6.0);
            ui.checkbox(&mut editor.milestone, t("里程碑（甘特上画菱形，不占工期）"));
            ui.add_space(6.0);
            ui.label(t("前置依赖（这些任务完成后本任务才开始）"));
            // 已选依赖：胶囊 + × 就地移除
            let mut remove_dep: Option<TopicId> = None;
            if editor.deps.is_empty() {
                ui.weak(t("暂无前置任务"));
            } else {
                ui.horizontal_wrapped(|ui| {
                    for dep in &editor.deps {
                        let label = editor
                            .dep_options
                            .iter()
                            .find(|(id, _)| id == dep)
                            .map(|(_, title)| title.trim().to_owned())
                            .unwrap_or_else(|| format!("#{}", dep.0));
                        if crate::ui_theme::secondary_button(ui, &format!("{label} ×")) {
                            remove_dep = Some(*dep);
                        }
                    }
                });
            }
            if let Some(dep) = remove_dep {
                editor.deps.retain(|value| *value != dep);
            }
            // 新增依赖：下拉里只列还没选中的候选
            let candidates: Vec<(TopicId, String)> = editor
                .dep_options
                .iter()
                .filter(|(id, _)| !editor.deps.contains(id))
                .cloned()
                .collect();
            if candidates.is_empty() {
                ui.weak(t("没有可添加的前置任务"));
            } else {
                egui::ComboBox::from_id_salt("task-dep-picker")
                    .selected_text(t("添加前置任务…"))
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for (id, title) in &candidates {
                            if ui.selectable_label(false, title).clicked() {
                                editor.deps.push(*id);
                            }
                        }
                    });
            }
            ui.add_space(6.0);
            ui.label(t("开始日期（YYYY-MM-DD，留空表示无）"));
            ui.add(egui::TextEdit::singleline(&mut editor.start).desired_width(200.0));
            ui.add_space(6.0);
            ui.label(t("截止日期（YYYY-MM-DD，留空表示无）"));
            ui.add(egui::TextEdit::singleline(&mut editor.due).desired_width(200.0));
            let start_ok =
                editor.start.trim().is_empty() || crate::parse_iso_day(&editor.start).is_some();
            let due_ok =
                editor.due.trim().is_empty() || crate::parse_iso_day(&editor.due).is_some();
            if !start_ok || !due_ok {
                ui.colored_label(
                    crate::ui_theme::error(),
                    t("日期需要写成 YYYY-MM-DD，例如 2026-12-31"),
                );
            }
            if start_ok
                && due_ok
                && !editor.start.trim().is_empty()
                && !editor.due.trim().is_empty()
            {
                if let (Some(start), Some(due)) = (
                    crate::parse_iso_day(&editor.start),
                    crate::parse_iso_day(&editor.due),
                ) {
                    if due < start {
                        ui.colored_label(crate::ui_theme::error(), t("截止日期早于开始日期"));
                    }
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if crate::ui_theme::primary_button(ui, t("应用")) {
                    apply = true;
                }
                if crate::ui_theme::secondary_button(ui, t("取消")) {
                    cancel = true;
                }
            });
        });
    (apply, cancel)
}

/// 甘特视图：按月分组画表头、品牌蓝甘特条与进度，点条即选中节点。
pub(crate) fn panel_gantt(
    ctx: &egui::Context,
    rows: &[crate::TreeRow],
    selected: TopicId,
    actions: &mut Vec<MenuAction>,
) {
    let today_day = crate::today_iso_day();
    egui::Window::new(t("甘特视图"))
        .collapsible(false)
        .resizable(true)
        .default_width(900.0)
        .default_height(460.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            let mut min_day = i64::MAX;
            let mut max_day = i64::MIN;
            for row in rows {
                for value in [row.start.as_deref(), row.due.as_deref()]
                    .into_iter()
                    .flatten()
                {
                    if let Some(day) = crate::parse_iso_day(value) {
                        min_day = min_day.min(day);
                        max_day = max_day.max(day);
                    }
                }
            }
            if min_day > max_day {
                min_day = today_day - 7;
                max_day = today_day + 21;
            }
            min_day -= 3;
            max_day += 3;
            let label_width = 210.0f32;
            let day_width = 22.0f32;
            let row_height = 26.0f32;
            let header_height = 32.0f32;
            let days = (max_day - min_day + 1) as f32;
            let chart_width = days * day_width;
            let chart_height = header_height + rows.len() as f32 * row_height + 8.0;
            egui::ScrollArea::both()
                .id_salt("gantt-scroll")
                .max_height(400.0)
                .show(ui, |ui| {
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(label_width + chart_width, chart_height),
                        egui::Sense::click(),
                    );
                    let painter = ui.painter_at(rect);
                    let font = egui::FontId::proportional(12.0);
                    let strong = ui.visuals().strong_text_color();
                    // 表头：月份 + 月内刻度
                    let mut last_month = String::new();
                    let mut day = min_day;
                    while day <= max_day {
                        let date = crate::format_iso_day(day);
                        let month = date[..7].to_owned();
                        let x = rect.left() + label_width + (day - min_day) as f32 * day_width;
                        if month != last_month {
                            painter.text(
                                egui::pos2(x + 3.0, rect.top() + 4.0),
                                egui::Align2::LEFT_TOP,
                                &month,
                                font.clone(),
                                strong,
                            );
                            painter.line_segment(
                                [
                                    egui::pos2(x, rect.top() + header_height - 6.0),
                                    egui::pos2(x, rect.top() + chart_height),
                                ],
                                egui::Stroke::new(
                                    1.0,
                                    ui.visuals()
                                        .widgets
                                        .noninteractive
                                        .bg_stroke
                                        .color
                                        .gamma_multiply(0.5),
                                ),
                            );
                            last_month = month;
                        }
                        day += 1;
                    }
                    painter.line_segment(
                        [
                            egui::pos2(rect.left() + label_width, rect.top() + header_height - 2.0),
                            egui::pos2(rect.right(), rect.top() + header_height - 2.0),
                        ],
                        egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
                    );
                    // 今天竖线
                    if (min_day..=max_day).contains(&today_day) {
                        let x = rect.left()
                            + label_width
                            + (today_day - min_day) as f32 * day_width
                            + day_width * 0.5;
                        painter.line_segment(
                            [
                                egui::pos2(x, rect.top() + header_height - 2.0),
                                egui::pos2(x, rect.bottom()),
                            ],
                            egui::Stroke::new(1.5, crate::ui_theme::error()),
                        );
                    }
                    // 甘特条与进度段：品牌蓝系，浅底上对比足够，也不抢节点文字
                    let bar_color = crate::ui_theme::accent();
                    let progress_color = crate::ui_theme::accent_dark();
                    // 只画可视区的甘特条：滚动区外的行不建文字与矩形
                    let clip = ui.clip_rect();
                    let first = (((clip.top() - rect.top() - header_height) / row_height)
                        .floor()
                        .max(0.0)) as usize;
                    let last =
                        ((((clip.bottom() - rect.top() - header_height) / row_height).ceil())
                            .max(0.0) as usize
                            + 1)
                        .min(rows.len());
                    // 行 ID → 行位置、每行条形的水平跨度，画依赖箭头时要用
                    let row_index: std::collections::HashMap<TopicId, usize> = rows
                        .iter()
                        .enumerate()
                        .map(|(index, row)| (row.id, index))
                        .collect();
                    let mut row_spans: Vec<Option<egui::Rect>> = vec![None; rows.len()];
                    for (index, row) in rows.iter().enumerate().skip(first).take(last - first) {
                        let top = rect.top() + header_height + index as f32 * row_height;
                        let center_y = top + row_height * 0.5;
                        painter.text(
                            egui::pos2(rect.left() + 8.0 + row.depth as f32 * 12.0, center_y),
                            egui::Align2::LEFT_CENTER,
                            &row.title,
                            font.clone(),
                            if row.id == selected {
                                strong
                            } else {
                                ui.visuals().text_color()
                            },
                        );
                        let start = row.start.as_deref().and_then(crate::parse_iso_day);
                        let due = row.due.as_deref().and_then(crate::parse_iso_day);
                        if row.milestone {
                            // 里程碑：只画一个菱形，锚在开始日（没有开始日就用截止日）
                            if let Some(day) = start.or(due) {
                                let center_x = rect.left()
                                    + label_width
                                    + (day - min_day) as f32 * day_width
                                    + day_width * 0.5;
                                let radius = (row_height - 12.0) * 0.5;
                                let points = vec![
                                    egui::pos2(center_x, center_y - radius),
                                    egui::pos2(center_x + radius, center_y),
                                    egui::pos2(center_x, center_y + radius),
                                    egui::pos2(center_x - radius, center_y),
                                ];
                                painter.add(egui::Shape::convex_polygon(
                                    points,
                                    bar_color,
                                    egui::Stroke::new(1.0, progress_color),
                                ));
                                row_spans[index] = Some(egui::Rect::from_center_size(
                                    egui::pos2(center_x, center_y),
                                    egui::vec2(radius * 2.0, radius * 2.0),
                                ));
                                if response.clicked() {
                                    if let Some(pos) = response.interact_pointer_pos() {
                                        if (pos.x - center_x).abs() <= radius
                                            && (pos.y - center_y).abs() <= radius
                                        {
                                            actions.push(MenuAction::SelectFromGantt(row.id));
                                        }
                                    }
                                }
                            }
                        } else if let (Some(start), Some(due)) = (start, due) {
                            let (from, to) = if due >= start {
                                (start, due)
                            } else {
                                (due, start)
                            };
                            let x = rect.left()
                                + label_width
                                + (from - min_day) as f32 * day_width
                                + 1.0;
                            let width = ((to - from + 1) as f32 * day_width - 2.0).max(6.0);
                            let bar = egui::Rect::from_min_size(
                                egui::pos2(x, top + 5.0),
                                egui::vec2(width, row_height - 10.0),
                            );
                            painter.rect_filled(bar, 4.0, bar_color.gamma_multiply(0.55));
                            row_spans[index] = Some(bar);
                            let filled = width * (row.progress as f32 / 100.0);
                            if filled > 0.0 {
                                painter.rect_filled(
                                    egui::Rect::from_min_size(
                                        bar.min,
                                        egui::vec2(filled, bar.height()),
                                    ),
                                    4.0,
                                    progress_color,
                                );
                            }
                            if response.clicked() {
                                if let Some(pos) = response.interact_pointer_pos() {
                                    if bar.contains(pos) {
                                        actions.push(MenuAction::SelectFromGantt(row.id));
                                    }
                                }
                            }
                        }
                    }
                    // 依赖箭头：从前驱条尾拉肘形折线到后继条首，带一个小箭头
                    let arrow_color = crate::ui_theme::muted();
                    for row in rows.iter().skip(first).take(last - first) {
                        let Some(target) =
                            row_index.get(&row.id).and_then(|index| row_spans[*index])
                        else {
                            continue;
                        };
                        for dep in &row.deps {
                            let Some(source) =
                                row_index.get(dep).and_then(|index| row_spans[*index])
                            else {
                                continue;
                            };
                            let from = egui::pos2(source.right() + 2.0, source.center().y);
                            let to = egui::pos2(target.left() - 3.0, target.center().y);
                            let elbow_x = if to.x - from.x > 18.0 {
                                from.x + (to.x - from.x) * 0.5
                            } else {
                                from.x + 10.0
                            };
                            let stroke = egui::Stroke::new(1.0, arrow_color);
                            painter.line_segment([from, egui::pos2(elbow_x, from.y)], stroke);
                            painter.line_segment(
                                [egui::pos2(elbow_x, from.y), egui::pos2(elbow_x, to.y)],
                                stroke,
                            );
                            painter.line_segment([egui::pos2(elbow_x, to.y), to], stroke);
                            painter.add(egui::Shape::convex_polygon(
                                vec![
                                    to,
                                    egui::pos2(to.x - 6.0, to.y - 3.5),
                                    egui::pos2(to.x - 6.0, to.y + 3.5),
                                ],
                                arrow_color,
                                egui::Stroke::NONE,
                            ));
                        }
                    }
                });
            ui.add_space(4.0);
            ui.weak(gantt_hint(rows.len()));
            ui.horizontal(|ui| {
                if crate::ui_theme::secondary_button(ui, t("关闭")) {
                    actions.push(MenuAction::ToggleGantt);
                }
            });
        });
}

/// 日历视图：按月排格，格子里列出当天有排期的节点（发布会/截止/里程碑）。
///
/// 只读视图：点格子把当天第一条任务推给选中队列，不改任何数据。
pub(crate) fn panel_calendar(
    ctx: &egui::Context,
    rows: &[crate::TreeRow],
    selected: TopicId,
    year_month: &mut (i32, u32),
    actions: &mut Vec<MenuAction>,
) {
    let today = crate::today_iso_day();
    let mut close = false;
    egui::Window::new(t("日历视图"))
        .collapsible(false)
        .resizable(true)
        .default_width(880.0)
        .default_height(540.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                if crate::ui_theme::secondary_button(ui, "‹") {
                    *year_month = crate::calendar::shift_month(year_month.0, year_month.1, -1);
                }
                if crate::ui_theme::secondary_button(ui, "›") {
                    *year_month = crate::calendar::shift_month(year_month.0, year_month.1, 1);
                }
                ui.add_space(6.0);
                ui.strong(format!("{} 年 {} 月", year_month.0, year_month.1));
                ui.add_space(10.0);
                if crate::ui_theme::secondary_button(ui, t("今天")) {
                    *year_month = crate::calendar::month_of(today);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::ui_theme::secondary_button(ui, t("关闭")) {
                        close = true;
                    }
                });
            });
            ui.separator();
            // 星期表头
            let available = ui.available_width();
            let cell = (available / 7.0).max(72.0);
            let head = 22.0f32;
            let (head_rect, _) =
                ui.allocate_exact_size(egui::vec2(available, head), egui::Sense::hover());
            let p = ui.painter_at(head_rect);
            const WEEKDAYS: [&str; 7] = ["日", "一", "二", "三", "四", "五", "六"];
            for (index, name) in WEEKDAYS.iter().enumerate() {
                p.text(
                    egui::pos2(
                        head_rect.left() + index as f32 * cell + cell * 0.5,
                        head_rect.center().y,
                    ),
                    egui::Align2::CENTER_CENTER,
                    t(name),
                    egui::FontId::proportional(12.0),
                    crate::ui_theme::muted(),
                );
            }

            let (lead, days) = crate::calendar::month_cells(year_month.0, year_month.1);
            let weeks = ((lead as usize + days.len()).div_ceil(7)).max(1);
            let row_h = 64.0f32;
            let (grid_rect, _) = ui.allocate_exact_size(
                egui::vec2(available, weeks as f32 * row_h + 2.0),
                egui::Sense::hover(),
            );
            let painter = ui.painter_at(grid_rect);
            let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
            // 先画格线，再画日期数字与条目
            for week in 0..=weeks {
                let y = grid_rect.top() + week as f32 * row_h;
                painter.line_segment(
                    [
                        egui::pos2(grid_rect.left(), y),
                        egui::pos2(grid_rect.right(), y),
                    ],
                    egui::Stroke::new(1.0, line.gamma_multiply(0.5)),
                );
            }
            for column in 0..=7 {
                let x = grid_rect.left() + column as f32 * cell;
                painter.line_segment(
                    [
                        egui::pos2(x, grid_rect.top()),
                        egui::pos2(x, grid_rect.bottom()),
                    ],
                    egui::Stroke::new(1.0, line.gamma_multiply(0.5)),
                );
            }
            // 当天有排期的节点：里程碑只占一天，普通任务覆盖开始~截止
            let active = |day: i64| -> Vec<(usize, TopicId, bool)> {
                let mut hits = Vec::new();
                for (index, row) in rows.iter().enumerate() {
                    let start = row.start.as_deref().and_then(crate::parse_iso_day);
                    let due = row.due.as_deref().and_then(crate::parse_iso_day);
                    if row.milestone {
                        if start.or(due) == Some(day) {
                            hits.push((index, row.id, true));
                        }
                        continue;
                    }
                    match (start, due) {
                        (Some(from), Some(to)) if day >= from.min(to) && day <= from.max(to) => {
                            hits.push((index, row.id, false))
                        }
                        (Some(single), None) | (None, Some(single)) if single == day => {
                            hits.push((index, row.id, false))
                        }
                        _ => {}
                    }
                }
                hits
            };
            for (offset, day) in days.iter().enumerate() {
                let slot = lead as usize + offset;
                let week = slot / 7;
                let column = slot % 7;
                let rect = egui::Rect::from_min_size(
                    egui::pos2(
                        grid_rect.left() + column as f32 * cell,
                        grid_rect.top() + week as f32 * row_h,
                    ),
                    egui::vec2(cell, row_h),
                );
                let is_today = *day == today;
                if is_today {
                    painter.rect_filled(
                        rect.shrink(2.0),
                        6.0,
                        crate::ui_theme::accent().gamma_multiply(0.12),
                    );
                }
                let date = crate::paths::civil_from_days(*day).2;
                painter.text(
                    egui::pos2(rect.left() + 6.0, rect.top() + 4.0),
                    egui::Align2::LEFT_TOP,
                    date.to_string(),
                    egui::FontId::proportional(12.0),
                    if is_today {
                        crate::ui_theme::accent_dark()
                    } else {
                        crate::ui_theme::muted()
                    },
                );
                let entries = active(*day);
                let mut y = rect.top() + 20.0;
                for (row_index, _id, milestone) in entries.iter().take(3) {
                    let row = &rows[*row_index];
                    let color = if *milestone {
                        crate::ui_theme::error()
                    } else if row.progress >= 100 {
                        crate::ui_theme::muted()
                    } else {
                        crate::ui_theme::accent()
                    };
                    painter.rect_filled(
                        egui::Rect::from_min_size(
                            egui::pos2(rect.left() + 6.0, y + 1.0),
                            egui::vec2(3.0, 12.0),
                        ),
                        1.5,
                        color,
                    );
                    painter.text(
                        egui::pos2(rect.left() + 12.0, y),
                        egui::Align2::LEFT_TOP,
                        &row.title,
                        egui::FontId::proportional(11.0),
                        if row.id == selected {
                            ui.visuals().strong_text_color()
                        } else {
                            ui.visuals().text_color()
                        },
                    );
                    y += 15.0;
                }
                if entries.len() > 3 {
                    painter.text(
                        egui::pos2(rect.left() + 12.0, y),
                        egui::Align2::LEFT_TOP,
                        format!("+{}", entries.len() - 3),
                        egui::FontId::proportional(10.5),
                        crate::ui_theme::muted(),
                    );
                }
                // 点格子 → 选中当天第一条任务（先按里程碑优先）
                let response = ui.interact(
                    rect,
                    egui::Id::unique(("calendar-cell", *day)),
                    egui::Sense::click(),
                );
                if response.clicked() {
                    if let Some((_, id, _)) = entries
                        .iter()
                        .find(|(_, _, milestone)| *milestone)
                        .or_else(|| entries.first())
                    {
                        actions.push(MenuAction::SelectFromCalendar(*id));
                    }
                }
            }
            ui.add_space(1.0);
            ui.add_space(6.0);
            ui.weak(t(
                "格子里最多列三条；点格子选中当天第一条任务，红条是里程碑。",
            ));
        });
    if close {
        actions.push(MenuAction::ToggleCalendar);
    }
}
