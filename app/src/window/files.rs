//! 文件命令：新建/打开/保存/另存、导入、导出图片与文档、密码对话框、崩溃兜底与延迟布局。

use super::*;

impl Shell {
    /// 把当前活动标签的未保存内容兜底：有路径就保存，未命名进自动保存。
    pub(crate) fn preserve_unsaved(&mut self) {
        if let Some(state) = self.state.as_mut() {
            save_or_stash(&mut state.app);
        }
    }

    /// 退出前处理所有标签：活动文档与挂起的标签都走同一套兜底。
    pub(crate) fn preserve_all(&mut self) {
        if let Some(state) = self.state.as_mut() {
            save_or_stash(&mut state.app);
        }
        for slot in &mut self.tabs.slots {
            if let Some(tab) = slot.take() {
                let mut app = tab.app;
                save_or_stash(&mut app);
            }
        }
    }

    pub(crate) fn run_file_command(&mut self, command: FileCommand) {
        match command {
            FileCommand::New => self.new_tab(),
            FileCommand::Open => {
                if let Some(path) = dialogs::open_file("打开思维导图", &document_filters()) {
                    self.open_path(path);
                }
            }
            FileCommand::Save => self.save_current(false),
            FileCommand::SaveAs => self.save_current(true),
            FileCommand::SaveEncrypted => self.save_encrypted_as(),
            FileCommand::Import => {
                if let Some(path) = dialogs::open_file("导入思维导图", &import_filters()) {
                    self.import_path(path);
                }
            }
            FileCommand::ExportMarkdown => self.export_interop(InteropExport::Markdown),
            FileCommand::ExportOpml => self.export_interop(InteropExport::Opml),
            FileCommand::ExportFreeMind => self.export_interop(InteropExport::FreeMind),
            FileCommand::ExportXMind => self.export_interop(InteropExport::XMind),
            FileCommand::ExportWord => self.export_interop(InteropExport::Word),
            FileCommand::ExportExcel => self.export_interop(InteropExport::Excel),
            FileCommand::ExportHtml => self.export_interop(InteropExport::Html),
            FileCommand::ExportPptx => self.export_interop(InteropExport::Pptx),
            FileCommand::ExportPng => {
                self.png_options_open = true;
                self.request_redraw();
            }
            FileCommand::ExportSharePng => self.export_image(ImageExport::SharePng),
            FileCommand::ExportPdf => self.export_image(ImageExport::Pdf),
            FileCommand::ExportPdfA4 => self.export_image(ImageExport::PdfA4),
            FileCommand::ExportSvg => self.export_image(ImageExport::Svg),
            FileCommand::ExportSlides => self.export_image(ImageExport::Slides),
        }
    }

    pub(crate) fn new_document(&mut self) {
        self.new_document_with(om_core::Document::new("中心主题"));
    }

    /// 用一份现成文档（模板骨架）替换当前文档；自动保存与历史从零开始。
    pub(crate) fn new_document_with(&mut self, mut document: om_core::Document) {
        // 画布跟随外壳：深色外壳下新文档出生就是深色玻璃，免得深框套白纸
        if let Some(style) = crate::panel_prefs::shell_canvas_style() {
            document.adopt_style(style);
        }
        self.preserve_unsaved();
        let outline_points = self.outline_points();
        let appearance_points = self.appearance_points();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let mut app = MindMapApp::from_document(document);
        app.enable_autosave(
            autosave_directory(),
            AUTOSAVE_KEY_UNTITLED,
            AUTOSAVE_INTERVAL,
        );
        app.enable_history(history_directory(), AUTOSAVE_KEY_UNTITLED);
        let layout = match app.layout() {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("新文档布局失败: {error}");
                return;
            }
        };
        let viewport = [state.config.width as f32, state.config.height as f32];
        self.view = fit_view(
            layout.bounds,
            viewport,
            state.window.scale_factor(),
            outline_points,
            appearance_points,
        );
        state.layout = layout;
        state.app = app;
        state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.pointer = Pointer::Idle;
        self.preedit.clear();
        self.refresh_reminders();
        self.update_ime_area();
        self.request_redraw();
    }

    pub(crate) fn open_path(&mut self, path: PathBuf) {
        // 加密文件先走密码对话框；识别不了（读失败）则按普通文件打开，让其报错。
        if let Ok(bytes) = std::fs::read(&path) {
            if classify(&bytes) == Container::Encrypted {
                self.password_dialog = Some(PasswordDialog {
                    mode: PasswordMode::Open,
                    path,
                    password: String::new(),
                    confirm: String::new(),
                    error: String::new(),
                });
                return;
            }
        }
        self.preserve_unsaved();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.open(&path) {
            Ok(loaded) => self.finish_open(&path, &loaded),
            Err(error) => eprintln!("打开 {} 失败: {error}", path.display()),
        }
    }

    /// 打开文档成功后的通用收尾：自动保存键、最近文件、布局视口与重绘。
    pub(crate) fn finish_open(&mut self, path: &Path, loaded: &LoadedDocument) {
        let outline_points = self.outline_points();
        let appearance_points = self.appearance_points();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        state.app.enable_autosave(
            autosave_directory(),
            &autosave_key(state.app.current_path()),
            AUTOSAVE_INTERVAL,
        );
        state
            .app
            .enable_history(history_directory(), &autosave_key(state.app.current_path()));
        if let Err(error) = self.recent.record(path) {
            eprintln!("记录最近文件失败: {error}");
        }
        let node_count = state.app.documents().document().topic_count();
        let deferred = node_count >= DEFERRED_LAYOUT_NODES;
        let viewport = [state.config.width as f32, state.config.height as f32];
        if !deferred {
            match visible_layout(&mut state.app) {
                Ok(layout) => {
                    self.view = fit_view(
                        layout.bounds,
                        viewport,
                        state.window.scale_factor(),
                        outline_points,
                        appearance_points,
                    );
                    state.layout = layout;
                }
                Err(error) => eprintln!("打开后布局失败: {error}"),
            }
        }
        state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
        self.pointer = Pointer::Idle;
        self.preedit.clear();
        println!(
            "已打开 {}（{} 节点，{} 字节）",
            path.display(),
            loaded.document.topic_count(),
            loaded.bytes
        );
        // 大文档：骨架先占屏，完整排版交给后台线程，窗口不会卡住
        if deferred {
            self.start_deferred_layout();
        }
        self.refresh_reminders();
        self.update_ime_area();
        self.request_redraw();
    }

    /// 大文档打开：先用浅层骨架占屏，再把整份文档的排版交给后台线程。
    pub(crate) fn start_deferred_layout(&mut self) {
        let outline_points = self.outline_points();
        let appearance_points = self.appearance_points();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let document = state.app.documents().document().clone();
        let topics = document.topic_count();
        let snapshot = state.app.text().font_snapshot();
        let config = state.app.layout_config();
        let kind = state.app.layout_kind();
        let viewport = [state.config.width as f32, state.config.height as f32];
        let scale = state.window.scale_factor();
        // 骨架只排前两层，通常几十到几百个节点，主线程几十毫秒内就能画出来
        let trunk = document.trunk(DEFERRED_TRUNK_DEPTH);
        let layout = om_layout::layout(&trunk, state.app.text_mut(), config, kind);
        let view = fit_view(
            layout.bounds,
            viewport,
            scale,
            outline_points,
            appearance_points,
        );
        state.layout = layout;
        self.view = view;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut text = om_text::TextEngine::from_snapshot(snapshot);
            let layout = om_layout::layout(&document, &mut text, config, kind);
            let _ = sender.send(layout);
        });
        self.pending_layout = Some(PendingLayout { receiver, topics });
    }

    /// 后台排版完成就替换画布并适配视图；未完成时保留骨架。
    pub(crate) fn poll_deferred_layout(&mut self) {
        let Some(pending) = self.pending_layout.as_ref() else {
            return;
        };
        let layout = match pending.receiver.try_recv() {
            Ok(layout) => layout,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.pending_layout = None;
                return;
            }
        };
        self.pending_layout = None;
        let outline_points = self.outline_points();
        let appearance_points = self.appearance_points();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        state.layout = layout;
        let viewport = [state.config.width as f32, state.config.height as f32];
        let scale = state.window.scale_factor();
        let bounds = state.layout.bounds;
        self.view = fit_view(bounds, viewport, scale, outline_points, appearance_points);
        self.request_redraw();
    }

    /// 加密另存为：先选保存位置，再弹密码框。
    pub(crate) fn save_encrypted_as(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let suggested =
            documents_directory().join(state.app.suggested_file_name_with(om_io::EXTENSION));
        let filters = [FileFilter::new("加密思维导图 (*.omd)", "*.omd")];
        let Some(path) = dialogs::save_file("加密另存为", &suggested, &filters) else {
            return;
        };
        self.password_dialog = Some(PasswordDialog {
            mode: PasswordMode::Save,
            path,
            password: String::new(),
            confirm: String::new(),
            error: String::new(),
        });
    }

    /// 落实密码对话框的确认动作：加密保存或加密打开。失败保留对话框并回显错误。
    pub(crate) fn confirm_password(&mut self, action: PasswordDialogAction) {
        match action.mode {
            PasswordMode::Save => {
                let Some(state) = self.state.as_mut() else {
                    return;
                };
                match state.app.save_to_encrypted(&action.path, &action.password) {
                    Ok(report) => {
                        state.app.enable_autosave(
                            autosave_directory(),
                            &autosave_key(state.app.current_path()),
                            AUTOSAVE_INTERVAL,
                        );
                        state.app.enable_history(
                            history_directory(),
                            &autosave_key(state.app.current_path()),
                        );
                        if let Err(error) = self.recent.record(&action.path) {
                            eprintln!("记录最近文件失败: {error}");
                        }
                        println!(
                            "已加密保存 {}（{} 节点，{} 字节）",
                            report.path.display(),
                            report.topic_count,
                            report.bytes
                        );
                        self.password_dialog = None;
                        self.update_title();
                        self.request_redraw();
                    }
                    Err(error) => {
                        if let Some(dialog) = self.password_dialog.as_mut() {
                            dialog.error = error.to_string();
                        }
                        self.request_redraw();
                    }
                }
            }
            PasswordMode::Open => {
                self.preserve_unsaved();
                let Some(state) = self.state.as_mut() else {
                    return;
                };
                match state.app.open_encrypted(&action.path, &action.password) {
                    Ok(loaded) => {
                        self.password_dialog = None;
                        self.finish_open(&action.path, &loaded);
                    }
                    Err(error) => {
                        if let Some(dialog) = self.password_dialog.as_mut() {
                            dialog.error = error.to_string();
                        }
                        self.request_redraw();
                    }
                }
            }
        }
    }

    /// 回滚到指定历史快照；成功后重算布局与视口。
    pub(crate) fn rollback_history(&mut self, path: PathBuf) {
        let outline_points = self.outline_points();
        let appearance_points = self.appearance_points();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.rollback_history(&path) {
            Ok(()) => {
                let viewport = [state.config.width as f32, state.config.height as f32];
                match visible_layout(&mut state.app) {
                    Ok(layout) => {
                        self.view = fit_view(
                            layout.bounds,
                            viewport,
                            state.window.scale_factor(),
                            outline_points,
                            appearance_points,
                        );
                        state.layout = layout;
                    }
                    Err(error) => eprintln!("回滚后布局失败: {error}"),
                }
                self.pointer = Pointer::Idle;
                self.preedit.clear();
                self.history_open = false;
                self.update_title();
                self.update_ime_area();
                self.request_redraw();
            }
            Err(error) => eprintln!("回滚历史版本失败: {error}"),
        }
    }

    /// 保存当前文档；`force_dialog` 为真时总是询问保存位置（另存为）。
    pub(crate) fn save_current(&mut self, force_dialog: bool) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let existing = if force_dialog {
            None
        } else {
            state.app.current_path().map(Path::to_path_buf)
        };
        let suggested = default_save_path(state);
        let path = match existing {
            Some(path) => path,
            None => match dialogs::save_file("保存思维导图", &suggested, &document_filters())
            {
                Some(path) => path,
                None => return,
            },
        };
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.save_to(&path) {
            Ok(report) => {
                state.app.enable_autosave(
                    autosave_directory(),
                    &autosave_key(state.app.current_path()),
                    AUTOSAVE_INTERVAL,
                );
                state
                    .app
                    .enable_history(history_directory(), &autosave_key(state.app.current_path()));
                if let Err(error) = self.recent.record(&path) {
                    eprintln!("记录最近文件失败: {error}");
                }
                println!(
                    "已保存 {}（{} 节点，{} 字节）",
                    report.path.display(),
                    report.topic_count,
                    report.bytes
                );
                // 落盘之后就不再是"恢复出来的"了
                self.recovered = false;
                self.update_title();
                self.request_redraw();
            }
            Err(error) => eprintln!("保存 {} 失败: {error}", path.display()),
        }
    }
}
