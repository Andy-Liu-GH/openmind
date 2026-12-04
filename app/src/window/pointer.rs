//! 指针手势：按下时的命中判定与选中语义、拖动/框选的状态推进、松开时的落盘动作。

use super::*;

impl Shell {
    pub(crate) fn on_press(&mut self) {
        let Some(viewport) = self.viewport() else {
            return;
        };
        if self.pointer_in_chrome() {
            self.context_menu = None;
            self.eyedropper = false;
            return;
        }
        // 吸管取色：这一次左键不选中、不拖拽，只读鼠标下的屏幕像素
        if self.eyedropper {
            self.eyedropper = false;
            match crate::screen_pick::cursor_color_hex() {
                Some(hex) => {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.set_fill_for_selection(Some(hex.clone())) {
                            eprintln!("吸管取色失败: {error}");
                        } else {
                            eprintln!("吸管取色: {hex}");
                        }
                    }
                }
                None => eprintln!("吸管取色失败：读不到屏幕像素"),
            }
            self.request_redraw();
            return;
        }
        // 左键落下去先关掉右键菜单，避免菜单盖住画布还继续响应手势
        self.context_menu = None;
        // 画布上点一下视为离开搜索，收起面板与高亮
        if self.search_open {
            self.close_search();
        }
        let world = self.view.screen_to_world(self.cursor, viewport);
        let tolerance = BADGE_HIT_PADDING / self.view.zoom;
        let (badge, hit) = {
            let Some(state) = self.state.as_ref() else {
                return;
            };
            let badge = state
                .layout
                .collapse_badge_hit(state.app.document(), world, tolerance);
            let hit = state.layout.hit_test(world).filter(|id| Some(*id) != badge);
            (badge, hit)
        };

        if let Some(topic) = badge {
            self.toggle_badge(topic);
            return;
        }

        let Some(topic) = hit else {
            let blank_double = self.last_blank_click.is_some_and(|(at, at_cursor)| {
                at.elapsed() <= DOUBLE_CLICK
                    && (at_cursor[0] - self.cursor[0]).abs() <= DRAG_THRESHOLD
                    && (at_cursor[1] - self.cursor[1]).abs() <= DRAG_THRESHOLD
            });
            if blank_double && !self.modifiers.shift_key() {
                self.last_blank_click = None;
                self.insert_floating_at(world);
                return;
            }
            self.last_blank_click = Some((Instant::now(), self.cursor));
            // 空白处按下 = 框选起点；平移改用中键（见 on_middle_press）
            self.pointer = Pointer::Marquee {
                start_world: world,
                current_world: world,
            };
            return;
        };
        self.last_blank_click = None;

        if self.format_brush.is_some() {
            // 格式刷就绪：点节点只套样式，不改选区；刷子留在手上，可连续刷
            self.last_click_at = None;
            self.paint_format_at(topic);
            return;
        }

        // 清单直点：点在某一行上就切换该行完成状态，不再要求先双击进节点
        let checklist_row = self.state.as_ref().and_then(|state| {
            state.layout.node(topic).and_then(|node| {
                node.checklist_rows.iter().position(|row| {
                    world[0] >= row.x
                        && world[0] <= row.right()
                        && world[1] >= row.y - 1.5
                        && world[1] <= row.bottom() + 1.5
                })
            })
        });
        if let Some(index) = checklist_row {
            if let Some(state) = self.state.as_mut() {
                let mut meta = state.app.node_meta(topic);
                if let Some(item) = meta.checklist.get_mut(index) {
                    item.done = !item.done;
                    if let Err(error) = state.app.set_node_meta(topic, meta) {
                        eprintln!("切换清单失败: {error}");
                    }
                    let _ = state.app.select(topic);
                    // 勾选只改颜色和删除线，不改变任何盒子尺寸；内容号虽然变了，
                    // 几何仍然有效，把排版键同步到新号，跳过这一次整份重排。
                    self.layout_key =
                        Some((state.app.documents().revision(), state.app.view_epoch()));
                }
            }
            self.last_click_at = None;
            self.request_redraw();
            return;
        }

        let additive = self.modifiers.control_key() || self.modifiers.shift_key();
        let already_selected = self
            .state
            .as_ref()
            .is_some_and(|state| state.app.selected() == topic);
        if already_selected && !additive {
            // 同一节点上的快速二次点击 = 就地编辑
            let double_click = self
                .last_click_at
                .is_some_and(|at| at.elapsed() <= DOUBLE_CLICK)
                && self.last_clicked_topic == Some(topic);
            if double_click {
                if let Some(state) = self.state.as_mut() {
                    state.app.begin_edit();
                }
                self.last_click_at = None;
                self.update_ime_area();
                self.request_redraw();
                return;
            }
        }

        if let Some(state) = self.state.as_mut() {
            let result = if additive {
                state.app.toggle_select(topic)
            } else {
                state.app.select(topic)
            };
            if let Err(error) = result {
                eprintln!("选中失败: {error}");
                return;
            }
        }
        self.last_click_at = Some(Instant::now());
        self.last_clicked_topic = Some(topic);
        // 先 arm 拖拽，真正位移超过阈值才算移动，否则保留点击语义
        self.pointer = Pointer::Drag {
            topic,
            start: self.cursor,
            last: self.cursor,
            moved: false,
        };
        self.rebuild_layout();
        self.update_ime_area();
        self.request_redraw();
    }

    /// 中键按下：无论落在节点还是空白，都直接进入平移手势，
    /// 不改变选中、也不判定双击，避免误触。
    pub(crate) fn on_middle_press(&mut self) {
        if self.pointer_in_chrome() {
            return;
        }
        // 已有拖动/框选/平移在推进时忽略，防止两键交叉把状态搞乱
        if matches!(self.pointer, Pointer::Idle) {
            self.pointer = Pointer::Pan {
                last: self.cursor,
                button: MouseButton::Middle,
            };
        }
    }

    /// 左键抬起：提交拖拽落点或框选结果。
    /// 右键：命中节点则选中并打开上下文菜单，空白处只关菜单。
    pub(crate) fn on_right_press(&mut self) {
        let Some(viewport) = self.viewport() else {
            return;
        };
        if self.pointer_in_chrome() {
            self.context_menu = None;
            return;
        }
        if self.search_open {
            self.close_search();
        }
        let world = self.view.screen_to_world(self.cursor, viewport);
        let hit = self
            .state
            .as_ref()
            .and_then(|state| state.layout.hit_test(world));
        let Some(topic) = hit else {
            self.context_menu = None;
            self.request_redraw();
            return;
        };
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.select(topic) {
                eprintln!("右键选中失败: {error}");
                return;
            }
        }
        self.rebuild_layout();
        self.context_menu = Some(self.cursor);
        self.request_redraw();
    }

    pub(crate) fn on_release(&mut self, button: MouseButton) {
        // 只有发起手势的那个键抬起才收尾：中键平移期间左键抬起不能把它中断
        let expected = match &self.pointer {
            Pointer::Pan { button, .. } => *button,
            _ => MouseButton::Left,
        };
        if button != expected {
            return;
        }
        let pointer = std::mem::replace(&mut self.pointer, Pointer::Idle);
        let Some(viewport) = self.viewport() else {
            return;
        };
        let world = self.view.screen_to_world(self.cursor, viewport);
        match pointer {
            Pointer::Drag {
                topic, moved: true, ..
            } => {
                // 自由主题：落点不看树结构，松手时把当前中心写回文档
                let floating = self
                    .state
                    .as_ref()
                    .is_some_and(|state| state.app.is_floating(topic));
                if floating {
                    let center = self
                        .state
                        .as_ref()
                        .and_then(|state| state.layout.node(topic))
                        .map(|node| {
                            [
                                node.rect.x + node.rect.width * 0.5,
                                node.rect.y + node.rect.height * 0.5,
                            ]
                        });
                    let Some(center) = center else {
                        self.request_redraw();
                        return;
                    };
                    let center = snap_to_grid(center, GRID_SNAP);
                    let Some(state) = self.state.as_mut() else {
                        return;
                    };
                    if let Err(error) = state.app.move_floating(topic, center) {
                        eprintln!("移动自由主题失败: {error}");
                        return;
                    }
                    self.rebuild_layout();
                    self.update_ime_area();
                    self.request_redraw();
                    return;
                }
                let target = {
                    let Some(state) = self.state.as_ref() else {
                        return;
                    };
                    state
                        .layout
                        .resolve_drop(state.app.document(), topic, world)
                };
                let Some(target) = target else {
                    self.request_redraw();
                    return;
                };
                let Some(state) = self.state.as_mut() else {
                    return;
                };
                // 拖动节点已在按下时被选中，多选时整批移动
                if let Err(error) = state.app.move_selected_to(target.parent, target.index) {
                    eprintln!("移动失败: {error}");
                    return;
                }
                self.rebuild_layout();
                self.update_ime_area();
                self.request_redraw();
            }
            Pointer::Marquee {
                start_world,
                current_world,
            } => {
                let region = Rect::from_points(start_world, current_world);
                let ids = self
                    .state
                    .as_ref()
                    .map(|state| state.layout.topics_in(region))
                    .unwrap_or_default();
                if ids.is_empty() {
                    self.request_redraw();
                    return;
                }
                if let Some(state) = self.state.as_mut() {
                    state.app.select_many(&ids);
                }
                self.rebuild_layout();
                self.update_ime_area();
                self.request_redraw();
            }
            _ => {}
        }
    }

    /// 指针移动：按当前手势更新平移量、拖拽阈值或橡皮筋矩形。
    pub(crate) fn on_pointer_move(&mut self) {
        let Some(viewport) = self.viewport() else {
            return;
        };
        let cursor = self.cursor;
        let mut dirty = false;
        let mut floating_drag = None;
        match &mut self.pointer {
            Pointer::Idle => {}
            Pointer::Pan { last, .. } => {
                let delta = [cursor[0] - last[0], cursor[1] - last[1]];
                *last = cursor;
                self.view.pan_by_screen(delta);
                dirty = true;
            }
            Pointer::Drag {
                topic,
                start,
                last,
                moved,
            } => {
                if !*moved {
                    let dx = cursor[0] - start[0];
                    let dy = cursor[1] - start[1];
                    *moved = dx * dx + dy * dy >= DRAG_THRESHOLD * DRAG_THRESHOLD;
                }
                if *moved {
                    let delta = [cursor[0] - last[0], cursor[1] - last[1]];
                    *last = cursor;
                    floating_drag = Some((*topic, delta));
                }
                dirty = true;
            }
            Pointer::Marquee { current_world, .. } => {
                *current_world = self.view.screen_to_world(cursor, viewport);
                dirty = true;
            }
        }
        // 自由主题拖动时直接挪布局里的子树，松手才落一次可撤销的位置变更
        if let Some((topic, delta)) = floating_drag {
            if self
                .state
                .as_ref()
                .is_some_and(|state| state.app.is_floating(topic))
            {
                self.shift_floating_layout(topic, delta);
            }
        }
        if dirty {
            self.request_redraw();
        }
    }
}
