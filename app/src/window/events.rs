//! winit 事件循环：初始化窗口与 GPU、窗口事件分发、空闲心跳。

use super::*;

impl ApplicationHandler<UserEvent> for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        resume::initialize(self, event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        // egui 只参与指针类事件；键盘与 IME 始终归自研编辑器，
        // 否则 Tab/Enter 会被 egui 的焦点系统吃掉。
        let mut consumed = false;
        if let Some(state) = self.state.as_mut() {
            // 有 egui 输入框获得焦点（弹窗里的文本框）时，键盘与 IME 交给 egui，
            // 否则汉字和按键会同时落进节点标题。
            // RedrawRequested 不转发给 egui：它返回的 repaint 会让我们在重绘里再
            // 请求一次重绘，形成空闲时的重绘死循环（实测能稳定烧 10%+ CPU）。
            let egui_typing = state.egui_ctx.egui_wants_keyboard_input();
            let forward_to_egui = !matches!(
                &event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::Ime(_)
                    | WindowEvent::RedrawRequested
            );
            if egui_typing || forward_to_egui {
                let response = state.egui_winit.on_window_event(&state.window, &event);
                consumed = response.consumed;
                if response.repaint {
                    state.window.request_redraw();
                }
            }
        }
        match event {
            WindowEvent::CloseRequested => {
                if let Some(ready) = self.ready.as_ref() {
                    ready.mark_stopping();
                }
                if let Some(state) = self.state.as_mut() {
                    // 记住窗口大小、位置与最大化状态，下次启动原样恢复
                    let mut placement = state.placement;
                    placement.maximized = state.window.is_maximized();
                    save_placement(&placement);
                }
                crate::panel_prefs::save_panel_widths(self.outline_width, self.appearance_width);
                // 所有标签的未保存内容落盘或进自动保存，下次启动可恢复
                self.preserve_all();
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                let Some(state) = self.state.as_mut() else {
                    return;
                };
                if size.width == 0 || size.height == 0 {
                    return;
                }
                state.config.width = size.width.max(MIN_WINDOW_SIZE);
                state.config.height = size.height.max(MIN_WINDOW_SIZE);
                state.surface.configure(&state.device, &state.config);
                if !state.window.is_maximized()
                    && size.width >= MIN_RESTORED_WIDTH
                    && size.height >= MIN_RESTORED_HEIGHT
                {
                    state.placement.width = size.width;
                    state.placement.height = size.height;
                }
                state.window.request_redraw();
            }
            WindowEvent::DroppedFile(path) => self.open_dropped(path),
            WindowEvent::Moved(position) => {
                if let Some(state) = self.state.as_mut() {
                    if !state.window.is_maximized() {
                        state.placement.x = position.x;
                        state.placement.y = position.y;
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(state) = self.state.as_mut() {
                    let size = state.window.inner_size();
                    state.config.width = size.width.max(MIN_WINDOW_SIZE);
                    state.config.height = size.height.max(MIN_WINDOW_SIZE);
                    state.surface.configure(&state.device, &state.config);
                    state.window.request_redraw();
                }
                self.update_ime_area();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
            }
            WindowEvent::Ime(ime) => {
                if consumed {
                    return;
                }
                match ime {
                    Ime::Preedit(text, _cursor) => {
                        self.preedit = text;
                        self.request_redraw();
                    }
                    Ime::Commit(text) => {
                        self.preedit.clear();
                        self.apply_text(&text);
                    }
                    Ime::Enabled | Ime::Disabled => {
                        self.preedit.clear();
                        self.request_redraw();
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed || consumed {
                    return;
                }
                // 快捷键录制：下一组按键直接写进配置，Esc 取消
                if let Some(action) = self.shortcut_recording {
                    if matches!(event.logical_key, WinitKey::Named(NamedKey::Escape)) {
                        self.shortcut_recording = None;
                        self.request_redraw();
                        return;
                    }
                    if let Some(spec) = key_spec(&event, self.modifiers) {
                        self.shortcuts.set(action, spec);
                        self.shortcut_recording = None;
                        self.save_shortcuts();
                        self.request_redraw();
                    }
                    return;
                }
                // 演示模式独占键盘（M09-02）：翻页与退出
                if self.presentation.is_some() {
                    match &event.logical_key {
                        WinitKey::Named(NamedKey::Escape) | WinitKey::Named(NamedKey::F5) => {
                            self.exit_presentation();
                        }
                        WinitKey::Named(NamedKey::ArrowRight)
                        | WinitKey::Named(NamedKey::Space)
                        | WinitKey::Named(NamedKey::PageDown)
                        | WinitKey::Named(NamedKey::Enter) => self.step_presentation(true),
                        WinitKey::Named(NamedKey::ArrowLeft)
                        | WinitKey::Named(NamedKey::PageUp)
                        | WinitKey::Named(NamedKey::Backspace) => self.step_presentation(false),
                        // 演示增强：A 自动放映、Z 镜头聚焦、N 备注窗
                        WinitKey::Character(character) if character.eq_ignore_ascii_case("a") => {
                            self.toggle_presentation_auto();
                        }
                        WinitKey::Character(character) if character.eq_ignore_ascii_case("z") => {
                            self.toggle_presentation_focus();
                        }
                        WinitKey::Character(character) if character.eq_ignore_ascii_case("n") => {
                            self.toggle_presentation_notes();
                        }
                        // 激光笔：鼠标位置画红点，遥控器场景当教鞭用
                        WinitKey::Character(character) if character.eq_ignore_ascii_case("l") => {
                            self.toggle_presentation_laser();
                        }
                        _ => {}
                    }
                    return;
                }
                // Zen 专注模式：Esc 退出（批3）
                if self.zen_mode && matches!(event.logical_key, WinitKey::Named(NamedKey::Escape)) {
                    self.zen_mode = false;
                    self.request_redraw();
                    return;
                }
                // F5 开始演示（M09）
                if matches!(event.logical_key, WinitKey::Named(NamedKey::F5)) {
                    self.start_presentation();
                    return;
                }
                // Ctrl+B：切换当前节点的书签（批10）
                if self.modifiers.control_key()
                    && matches!(&event.logical_key, WinitKey::Character(text) if text.eq_ignore_ascii_case("b"))
                {
                    if let Some(state) = self.state.as_mut() {
                        if let Err(error) = state.app.toggle_bookmark_selected() {
                            eprintln!("切换书签失败: {error}");
                        }
                    }
                    self.request_redraw();
                    return;
                }
                // Ctrl+F：打开/关闭全文搜索；面板打开期间键盘优先归搜索框
                if self.modifiers.control_key()
                    && matches!(&event.logical_key, WinitKey::Character(text) if text.eq_ignore_ascii_case("f"))
                {
                    self.toggle_search();
                    return;
                }
                if self.search_open
                    && !self.modifiers.control_key()
                    && self.handle_search_key(&event)
                {
                    return;
                }
                // 中文组字期间普通键归输入法：不派快捷键、不当导航、不插原文，
                // 等 Ime::Commit 一次性上屏（Ctrl/Alt 组合与 Esc 仍然归应用）
                if ime_owns_key(
                    &self.preedit,
                    self.modifiers.control_key(),
                    self.modifiers.alt_key(),
                    &event.logical_key,
                ) {
                    return;
                }
                // 自定义快捷键优先于默认键位；搜索面板打开时不抢字符输入
                if !self.search_open {
                    if let Some(spec) = key_spec(&event, self.modifiers) {
                        if let Some(action) = self.shortcuts.action_for(&spec) {
                            let editing = self
                                .state
                                .as_ref()
                                .is_some_and(|state| state.app.is_editing());
                            let plain = !self.modifiers.control_key() && !self.modifiers.alt_key();
                            // 编辑标题时空格仍是正文
                            let is_text = editing && plain && action == ShortcutAction::Collapse;
                            if !is_text {
                                self.dispatch_shortcut(action);
                                return;
                            }
                        }
                    }
                }
                // 格式刷优先级最高：Esc 先放下刷子，再轮到取消手势
                if matches!(event.logical_key, WinitKey::Named(NamedKey::Escape))
                    && self.format_brush.take().is_some()
                {
                    self.request_redraw();
                    return;
                }
                // 拖拽/框选进行中按 Esc 直接放弃本次手势
                if matches!(event.logical_key, WinitKey::Named(NamedKey::Escape))
                    && !matches!(self.pointer, Pointer::Idle)
                {
                    self.pointer = Pointer::Idle;
                    self.request_redraw();
                    return;
                }
                if self.modifiers.control_key() {
                    // 格式刷：Ctrl+Shift+F 复制样式 / 放下刷子
                    if self.modifiers.shift_key()
                        && matches!(&event.logical_key, WinitKey::Character(text) if text.eq_ignore_ascii_case("f"))
                    {
                        self.menu_copy_format(FormatScope::All);
                        return;
                    }
                    // 吸管取色：Ctrl+Shift+C 武装，下一次画布左键采样
                    if self.modifiers.shift_key()
                        && matches!(&event.logical_key, WinitKey::Character(text) if text.eq_ignore_ascii_case("c"))
                    {
                        self.eyedropper = true;
                        self.request_redraw();
                        return;
                    }
                    // 样式面板开关：Ctrl+Shift+I 与工具条、菜单同一个动作
                    if self.modifiers.shift_key()
                        && matches!(&event.logical_key, WinitKey::Character(text) if text.eq_ignore_ascii_case("i"))
                    {
                        self.menu_open_appearance();
                        return;
                    }
                    // 标签快捷键优先于文档键位：Ctrl+Tab 切标签，Ctrl+W 关标签
                    match &event.logical_key {
                        WinitKey::Named(NamedKey::Tab) => {
                            let delta = if self.modifiers.shift_key() { -1 } else { 1 };
                            self.cycle_tab(delta);
                            return;
                        }
                        WinitKey::Character(text) if text.eq_ignore_ascii_case("w") => {
                            self.close_active_tab();
                            return;
                        }
                        _ => {}
                    }
                    if let Some(command) =
                        map_file_command(&event.logical_key, self.modifiers.shift_key())
                    {
                        self.run_file_command(command);
                        return;
                    }
                }
                if let Some(key) = self.map_key(&event) {
                    self.apply_key(key);
                    return;
                }
                // 组字期间不重复插入原始按键，等 Ime::Commit 统一上屏
                if self.preedit.is_empty() && !self.modifiers.control_key() {
                    if let Some(text) = event.text.as_ref() {
                        let text = text.to_string();
                        self.apply_text(&text);
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
                // 拖拽/框选一旦开始，越过侧栏也要继续跟手
                if !consumed || !matches!(self.pointer, Pointer::Idle) {
                    self.on_pointer_move();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                match (button, state) {
                    (MouseButton::Left, ElementState::Pressed) => {
                        if consumed {
                            return;
                        }
                        self.on_press();
                    }
                    // 松开不判 consumed：拖拽从画布越到侧栏时仍要正常收尾
                    (MouseButton::Left, ElementState::Released) => {
                        self.on_release(MouseButton::Left)
                    }
                    (MouseButton::Middle, ElementState::Pressed) => {
                        if consumed {
                            return;
                        }
                        self.on_middle_press();
                    }
                    (MouseButton::Middle, ElementState::Released) => {
                        self.on_release(MouseButton::Middle);
                    }
                    (MouseButton::Right, ElementState::Pressed) => {
                        if consumed {
                            return;
                        }
                        self.on_right_press();
                    }
                    _ => {}
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // 侧栏上的滚轮用于滚动列表，不缩放画布
                if consumed {
                    return;
                }
                // Ctrl+滚轮和双指捏合交给 egui 的 zoom_delta 统一处理，避免一次手势缩放两次
                if self.modifiers.control_key() {
                    return;
                }
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(position) => position.y as f32 / 60.0,
                };
                if amount.abs() > f32::EPSILON {
                    self.zoom_at_cursor(if amount > 0.0 { 1.12 } else { 1.0 / 1.12 });
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                if let Some(state) = self.state.as_mut() {
                    if !state.first_frame_logged {
                        state.first_frame_logged = true;
                        let ms = state.startup.elapsed().as_secs_f64() * 1000.0;
                        om_platform::logging::log(format!("首帧渲染完成，启动耗时 {ms:.1} ms"));
                    }
                    if now >= state.next_autosave {
                        if let Err(error) = state.app.tick_autosave(now) {
                            eprintln!("自动保存失败: {error}");
                        }
                        state.next_autosave = now + AUTOSAVE_INTERVAL;
                    }
                }
                self.redraw();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // 菜单里的「退出」走与关闭窗口相同的收尾路径
        if self.quit_requested {
            self.quit_requested = false;
            if let Some(ready) = self.ready.as_ref() {
                ready.mark_stopping();
            }
            if let Some(state) = self.state.as_mut() {
                let mut placement = state.placement;
                placement.maximized = state.window.is_maximized();
                save_placement(&placement);
            }
            crate::panel_prefs::save_panel_widths(self.outline_width, self.appearance_width);
            self.preserve_all();
            event_loop.exit();
            return;
        }
        // 空闲时等到下一次自动保存或 egui 安排的重绘时刻；到点后补一次重绘，
        // 避免 WaitUntil 拿到一个已过期的时间而空转
        if let Some(state) = self.state.as_ref() {
            let now = Instant::now();
            let due = match self.next_repaint {
                Some(at) if at <= now => {
                    self.next_repaint = None;
                    true
                }
                _ => false,
            };
            let autosave_due = now >= state.next_autosave;
            if due || autosave_due {
                state.window.request_redraw();
                event_loop.set_control_flow(ControlFlow::Wait);
            } else {
                let mut deadline = state.next_autosave;
                if let Some(at) = self.next_repaint {
                    deadline = deadline.min(at);
                }
                event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
            }
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }

    /// 另一个进程把文件路径转发过来：打开它并把窗口提到前台。
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        let UserEvent::Open(path) = event;
        if !path.as_os_str().is_empty() {
            self.open_path(path);
        }
        if let Some(state) = self.state.as_ref() {
            state.window.focus_window();
        }
    }
}
