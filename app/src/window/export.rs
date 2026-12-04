//! 导入导出：八种互通格式、PNG/PDF 图片导出、选区复制为图片。

use super::*;

impl Shell {
    /// 导入外部格式后替换当前文档：没有保存路径，需要另存为 `.omd`。
    pub(crate) fn import_path(&mut self, path: PathBuf) {
        self.preserve_unsaved();
        let outline_points = self.outline_points();
        let appearance_points = self.appearance_points();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match state.app.import(&path) {
            Ok(count) => {
                state.app.enable_autosave(
                    autosave_directory(),
                    AUTOSAVE_KEY_UNTITLED,
                    AUTOSAVE_INTERVAL,
                );
                state
                    .app
                    .enable_history(history_directory(), AUTOSAVE_KEY_UNTITLED);
                let deferred =
                    state.app.documents().document().topic_count() >= DEFERRED_LAYOUT_NODES;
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
                        Err(error) => eprintln!("导入后布局失败: {error}"),
                    }
                }
                state.next_autosave = Instant::now() + AUTOSAVE_INTERVAL;
                self.pointer = Pointer::Idle;
                self.preedit.clear();
                self.close_search();
                self.update_title();
                println!("已导入 {}（{} 节点）", path.display(), count);
                if deferred {
                    self.start_deferred_layout();
                }
                self.update_ime_area();
                self.request_redraw();
            }
            Err(error) => eprintln!("导入 {} 失败: {error}", path.display()),
        }
    }

    pub(crate) fn export_interop(&mut self, format: InteropExport) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let suggested =
            documents_directory().join(state.app.suggested_file_name_with(format.extension()));
        let filters = [format.filter()];
        let Some(path) = dialogs::save_file(format.dialog_title(), &suggested, &filters) else {
            return;
        };
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let result = match format {
            InteropExport::Markdown => state.app.export_markdown(&path),
            InteropExport::Opml => state.app.export_opml(&path),
            InteropExport::FreeMind => state.app.export_freemind(&path),
            InteropExport::XMind => state.app.export_xmind(&path),
            InteropExport::Word => state.app.export_word(&path),
            InteropExport::Excel => state.app.export_excel(&path),
            InteropExport::Html => state.app.export_html(&path),
            InteropExport::Pptx => state.app.export_pptx(&path),
        };
        match result {
            Ok(count) => println!("已导出 {}（{} 节点）", path.display(), count),
            Err(error) => eprintln!("导出 {} 失败: {error}", path.display()),
        }
        self.request_redraw();
    }

    /// 导出 PNG（2x，分块渲染拼接）或 PDF（矢量 + 字形轮廓），复用当前布局。
    pub(crate) fn export_image(&mut self, format: ImageExport) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let suggested =
            documents_directory().join(state.app.suggested_file_name_with(format.extension()));
        let filters = [format.filter()];
        let Some(path) = dialogs::save_file(format.dialog_title(), &suggested, &filters) else {
            return;
        };
        let theme = self.theme();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        // 按导出范围裁剪布局（M08-07）；整图时与画布一致
        let layout = match export_layout(&mut state.app, self.export_scope) {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("导出布局失败: {error}");
                return;
            }
        };
        let (document, text) = state.app.document_and_text();
        let outcome = match format {
            ImageExport::Png => state
                .renderer
                .render_scaled(
                    document,
                    &layout,
                    text,
                    RenderOptions {
                        layout: LayoutConfig::default(),
                        selected: None,
                        extra_selected: Vec::new(),
                        width: EXPORT_WIDTH,
                        height: EXPORT_HEIGHT,
                        view: None,
                        preedit: None,
                        highlight: None,
                        selection_box: None,
                        transparent: self.png_transparent,
                        scale: self.png_scale,
                        theme,
                    },
                    self.png_scale,
                )
                .and_then(|output| {
                    output.save_png(&path)?;
                    Ok(format!(
                        "{}x{}，{} 节点",
                        output.width,
                        output.height,
                        layout.nodes.len()
                    ))
                }),
            ImageExport::SharePng => {
                // 长图：宽度固定，高度按内容长宽比推，避免方图里一堆空白
                let aspect = if layout.bounds.width > 1.0 {
                    layout.bounds.height / layout.bounds.width
                } else {
                    0.6
                };
                let height = (EXPORT_WIDTH as f32 * aspect).round().clamp(320.0, 9000.0) as u32;
                state
                    .renderer
                    .render_scaled(
                        document,
                        &layout,
                        text,
                        RenderOptions {
                            layout: LayoutConfig::default(),
                            selected: None,
                            extra_selected: Vec::new(),
                            width: EXPORT_WIDTH,
                            height,
                            view: None,
                            preedit: None,
                            highlight: None,
                            selection_box: None,
                            transparent: true,
                            scale: 3.0,
                            theme,
                        },
                        3.0,
                    )
                    .and_then(|output| {
                        output.save_png(&path)?;
                        Ok(format!(
                            "{}x{}，透明底 3×，{} 节点",
                            output.width,
                            output.height,
                            layout.nodes.len()
                        ))
                    })
            }
            ImageExport::Pdf => om_export::export_pdf_file(
                &path,
                document,
                &layout,
                text,
                om_export::PdfOptions::default(),
            )
            .map(|export| {
                format!(
                    "页面 {:.0}x{:.0}，{} 字形，{} 字节",
                    export.page_width,
                    export.page_height,
                    export.glyph_count,
                    export.bytes.len()
                )
            }),
            ImageExport::PdfA4 => om_export::export_pdf_paged_file(
                &path,
                document,
                &layout,
                text,
                om_export::PdfOptions::default(),
                om_export::PdfSheet::A4,
            )
            .map(|export| {
                format!(
                    "{} 页 A4，{} 字形，{} 字节",
                    export.pages,
                    export.glyph_count,
                    export.bytes.len()
                )
            }),
            ImageExport::Svg => om_export::export_svg_file(&path, document, &layout)
                .map(|bytes| format!("{bytes} 字节")),
            ImageExport::Slides => om_export::export_slide_pdf_file(
                &path,
                document,
                text,
                om_export::SlideOptions {
                    english: self.language == Language::En,
                    ..Default::default()
                },
            )
            .map(|export| {
                format!(
                    "{} 页，{} 字形，{} 字节",
                    export.pages,
                    export.glyph_count,
                    export.bytes.len()
                )
            }),
        };
        match outcome {
            Ok(summary) => println!("已导出 {}（{summary}）", path.display()),
            Err(error) => eprintln!("导出 {} 失败: {error}", path.display()),
        }
    }

    /// 把选中分支渲染为 RGBA 图片写入系统剪贴板，供其他程序粘贴。
    pub(crate) fn copy_selection_image(&mut self) {
        let theme = self.theme();
        let Some(state) = self.state.as_mut() else {
            return;
        };
        let layout = match export_layout(&mut state.app, crate::ExportScope::Selection) {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("复制分支图片失败: {error}");
                return;
            }
        };
        let (document, text) = state.app.document_and_text();
        let output = match state.renderer.render_scaled(
            document,
            &layout,
            text,
            RenderOptions {
                layout: LayoutConfig::default(),
                selected: None,
                extra_selected: Vec::new(),
                width: EXPORT_WIDTH,
                height: EXPORT_HEIGHT,
                view: None,
                preedit: None,
                highlight: None,
                selection_box: None,
                transparent: false,
                scale: EXPORT_SCALE,
                theme,
            },
            EXPORT_SCALE,
        ) {
            Ok(output) => output,
            Err(error) => {
                eprintln!("复制分支图片失败: {error}");
                return;
            }
        };
        let mut clipboard = match arboard::Clipboard::new() {
            Ok(clipboard) => clipboard,
            Err(error) => {
                eprintln!("打开剪贴板失败: {error}");
                return;
            }
        };
        let image = arboard::ImageData {
            width: output.width as usize,
            height: output.height as usize,
            bytes: std::borrow::Cow::Owned(output.rgba),
        };
        if let Err(error) = clipboard.set_image(image) {
            eprintln!("写入剪贴板失败: {error}");
        }
    }
}
