//! 外观设置面板的行级控件与「最近用色」缓存。
//! 面板本身在 `window` 里组装，这里只放可复用的行与取色历史。

use crate::i18n::t;
use crate::paths::config_directory;
use std::path::PathBuf;

/// `#RRGGBB` → egui 颜色；解析失败按白色处理。
pub(crate) fn hex_to_color32(hex: &str) -> egui::Color32 {
    let body = hex.trim().trim_start_matches('#');
    if body.len() != 6 {
        return egui::Color32::WHITE;
    }
    let parse = |range: std::ops::Range<usize>| u8::from_str_radix(&body[range], 16).unwrap_or(255);
    egui::Color32::from_rgb(parse(0..2), parse(2..4), parse(4..6))
}

pub(crate) fn color32_to_hex(color: egui::Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r(), color.g(), color.b())
}

/// 最近使用过的颜色（外观面板取色器下方一排色块），跨会话记得。
fn recent_colors_path() -> PathBuf {
    config_directory().join("recent_colors.json")
}

fn load_recent_colors() -> Vec<String> {
    std::fs::read_to_string(recent_colors_path())
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        .map(|mut colors| {
            colors.truncate(RECENT_COLOR_LIMIT);
            colors
        })
        .unwrap_or_default()
}

const RECENT_COLOR_LIMIT: usize = 10;

thread_local! {
    static RECENT_COLORS: std::cell::RefCell<Vec<String>> =
        std::cell::RefCell::new(load_recent_colors());
}

/// 记一次用色：新颜色排最前，重复的挪到头，最多保留 10 个。
fn remember_color(hex: &str) {
    RECENT_COLORS.with(|slot| {
        let mut colors = slot.borrow_mut();
        colors.retain(|existing| existing != hex);
        colors.insert(0, hex.to_owned());
        colors.truncate(RECENT_COLOR_LIMIT);
    });
}

/// 面板交互结束时落盘一次，避免拖动取色器时每帧写文件。
pub(crate) fn persist_recent_colors() {
    RECENT_COLORS.with(|slot| {
        if let Ok(text) = serde_json::to_string(&*slot.borrow()) {
            let _ = std::fs::write(recent_colors_path(), text);
        }
    });
}

/// 外观面板的标签列：固定宽度、右对齐，让右侧控件成一列。
/// 外观面板的标签列：固定宽度、右对齐，让右侧控件成一列。
pub(crate) const STYLE_LABEL_WIDTH: f32 = 84.0;

fn style_label(ui: &mut egui::Ui, text: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(STYLE_LABEL_WIDTH, ui.spacing().interact_size.y),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.label(text);
        },
    );
    ui.add_space(2.0);
}

// 取色器是否还在「一次选取」的过程里：点开调色板拖动的这段时间，改动只预览。
static COLOR_PICK_ARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn style_color_row(
    ui: &mut egui::Ui,
    label: &str,
    field: &mut Option<String>,
    fallback: &str,
) -> (bool, bool) {
    let mut changed = false;
    let mut released = false;
    ui.horizontal(|ui| {
        style_label(ui, label);
        let mut color = field
            .as_deref()
            .map(hex_to_color32)
            .unwrap_or_else(|| hex_to_color32(fallback));
        let pointer_down = ui.input(|input| input.pointer.any_down());
        if ui.color_edit_button_srgba(&mut color).changed() {
            let hex = color32_to_hex(color);
            remember_color(&hex);
            *field = Some(hex);
            changed = true;
        }
        // 拖动调色板时还在按着键，等松开才算这一笔选完
        let armed = COLOR_PICK_ARMED.load(std::sync::atomic::Ordering::Relaxed);
        let (armed_next, just_released) = color_touch(pointer_down, changed, armed);
        COLOR_PICK_ARMED.store(armed_next, std::sync::atomic::Ordering::Relaxed);
        released |= just_released;
        ui.label(
            egui::RichText::new(field.as_deref().unwrap_or("跟随主题"))
                .monospace()
                .weak(),
        );
        if field.is_some() && crate::ui_theme::secondary_button(ui, t("跟随主题")) {
            *field = None;
            changed = true;
        }
        // 最近用色：跟在「跟随主题」后面，点一下直接套用
        let recent = RECENT_COLORS.with(|slot| slot.borrow().clone());
        if !recent.is_empty() {
            ui.add_space(6.0);
            ui.weak(t("最近"));
            for hex in recent.into_iter().take(6) {
                let response = ui.add(
                    egui::Button::new("")
                        .fill(hex_to_color32(&hex))
                        .min_size(egui::vec2(14.0, 14.0))
                        .stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(160))),
                );
                if response.on_hover_text(hex.clone()).clicked() {
                    remember_color(&hex);
                    *field = Some(hex);
                    changed = true;
                }
            }
        }
    });
    (changed, released)
}

/// 外观面板通用行：滑块 + 「跟随」清除。
///
/// 返回 `(值变了, 滑块松手)`：拖动过程中只做预览，松手才把整段变化合并成一条撤销。
pub(crate) fn style_slider_row(
    ui: &mut egui::Ui,
    label: &str,
    field: &mut Option<f32>,
    range: std::ops::RangeInclusive<f32>,
    fallback: f32,
) -> (bool, bool) {
    let mut changed = false;
    let mut released = false;
    ui.horizontal(|ui| {
        style_label(ui, label);
        let mut value = field.unwrap_or(fallback);
        let response = ui.add(egui::Slider::new(&mut value, range).fixed_decimals(1));
        if response.changed() {
            *field = Some(value);
            changed = true;
        }
        if response.drag_stopped() {
            released = true;
        }
        if field.is_some() && crate::ui_theme::secondary_button(ui, t("跟随")) {
            *field = None;
            changed = true;
        }
    });
    (changed, released)
}

/// 一次取色器帧的判定：返回（这一帧后是否仍算「按着」, 这一笔是否结束）。
///
/// 取色器不像滑块有 `drag_stopped`：调色板是在弹出层里拖的，外层按钮拿不到松手事件。
/// 所以用「有改动时看指针是否还按着」记状态，等指针抬起来那帧再判定这一笔完成，
/// 这样点选一次颜色就只进一条撤销，而不是每帧一条或干脆不进撤销栈。
fn color_touch(pointer_down: bool, changed: bool, armed: bool) -> (bool, bool) {
    if changed {
        (pointer_down, !pointer_down)
    } else if armed && !pointer_down {
        (false, true)
    } else {
        (armed, false)
    }
}

/// 外观面板通用行：一组可选按钮，取消选中即回到「跟随主题」。
pub(crate) fn choice_row<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    current: &mut Option<T>,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        style_label(ui, label);
        for (value, name) in options {
            let active = current.as_ref() == Some(value);
            if ui.selectable_label(active, *name).clicked() && !active {
                *current = Some(*value);
                changed = true;
            }
        }
        if current.is_some() && crate::ui_theme::secondary_button(ui, t("跟随主题")) {
            *current = None;
            changed = true;
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_touch_arms_while_dragging_and_releases_on_lift() {
        // 第一帧按下并改色：记成「按着」，还不能提交
        assert_eq!(color_touch(true, true, false), (true, false));
        // 拖动过程中继续改色：仍按着
        assert_eq!(color_touch(true, true, true), (true, false));
        // 松手那一帧没有改动：这一笔结束
        assert_eq!(color_touch(false, false, true), (false, true));
        // 没有改动也没有按着：什么都不做
        assert_eq!(color_touch(false, false, false), (false, false));
        // 点选调色板（改动时指针已经抬起）：当场就算结束
        assert_eq!(color_touch(false, true, false), (false, true));
    }
}
