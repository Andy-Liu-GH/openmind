//! 并排对照（批19）：把另一份 `.omd` 的大纲列在窗口右侧，只读比对。
//!
//! 定位：真正的"双文档并排对比"需要两套画布与相机，改渲染器太大；这里先给
//! 一个结构级对照——同一窗口里左右两棵大纲并排，主文档照常编辑，对照文档只读。
//! 打开/关闭只走文件菜单，画布的鼠标与键盘手势一概不变。

use super::*;

/// 对照文档的一行：层级、标题、是否有子节点。
pub(super) struct CompareRow {
    pub(super) depth: usize,
    pub(super) title: String,
    pub(super) has_children: bool,
    /// 附件 / 图片角标（批41）：只读大纲也能看出内容形态
    pub(super) has_attachment: bool,
    pub(super) has_image: bool,
}

/// 只读对照文档：原文档留着算差异，行缓存供每帧直接画。
pub(super) struct CompareDoc {
    pub(super) name: String,
    pub(super) path: PathBuf,
    pub(super) document: om_core::Document,
    pub(super) rows: Vec<CompareRow>,
    /// 差异缓存的基准：当前文档内容号，变了就重算
    pub(super) diff_revision: u64,
    pub(super) diff: CompareDiff,
    /// 对照文档的画布快照（只读）：打开时离屏渲染一张，直接贴在面板上
    pub(super) preview: Option<egui::TextureHandle>,
    /// 文档太大就不渲染快照，面板退回纯大纲对照
    pub(super) preview_skipped: bool,
    /// 右侧快照画布的平移缩放矩形：拖拽/滚轮直接在面板里浏览，不再是一张缩略图
    pub(super) scene_rect: egui::Rect,
}

/// 两份文档的标题路径差：同一路径算共有，其余各归一边。
#[derive(Default)]
pub(super) struct CompareDiff {
    pub(super) only_current: Vec<String>,
    pub(super) only_compare: Vec<String>,
}

/// 展开上限：对照只是为了扫一眼结构，超大文档不必整棵铺开。
const COMPARE_ROW_LIMIT: usize = 5000;

/// 超过这个节点数就不拍画布快照：离屏排版要整棵测量，大文档会拖住菜单响应。
const PREVIEW_NODE_LIMIT: usize = 800;

/// 对照大纲的行高：固定值才能用 `show_rows` 只建视口内的行。
const COMPARE_ROW_HEIGHT: f32 = 22.0;

impl CompareDoc {
    pub(super) fn load(path: PathBuf) -> Result<Self, String> {
        let loaded = om_io::load_document(&path).map_err(|error| error.to_string())?;
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let mut rows = Vec::new();
        collect_rows(&loaded.document, loaded.document.root(), 0, &mut rows);
        Ok(Self {
            name,
            path,
            document: loaded.document,
            rows,
            diff_revision: u64::MAX,
            diff: CompareDiff::default(),
            preview: None,
            preview_skipped: false,
            scene_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 620.0)),
        })
    }

    /// 与当前文档的节点数差：正值表示对照文档更大。
    pub(super) fn count_delta(&self, current: &om_core::Document) -> i64 {
        self.document.topic_count() as i64 - current.topic_count() as i64
    }

    /// 当前文档变了才重算路径差异，避免每帧重走两棵树。
    pub(super) fn refresh_diff(&mut self, current: &om_core::Document, revision: u64) {
        if self.diff_revision == revision {
            return;
        }
        self.diff = diff_paths(current, &self.document);
        self.diff_revision = revision;
    }
}

/// 两份文档摊平成「父 › 子」标题路径再比对；同名不同位置会算成两条，符合结构对比的语义。
fn diff_paths(current: &om_core::Document, compare: &om_core::Document) -> CompareDiff {
    let mut current_paths = Vec::new();
    let mut compare_paths = Vec::new();
    collect_paths(current, current.root(), "", &mut current_paths);
    collect_paths(compare, compare.root(), "", &mut compare_paths);
    let compare_set: std::collections::HashSet<String> = compare_paths.iter().cloned().collect();
    let current_set: std::collections::HashSet<String> = current_paths.iter().cloned().collect();
    CompareDiff {
        only_current: current_paths
            .into_iter()
            .filter(|path| !compare_set.contains(path))
            .take(300)
            .collect(),
        only_compare: compare_paths
            .into_iter()
            .filter(|path| !current_set.contains(path))
            .take(300)
            .collect(),
    }
}

fn collect_paths(
    document: &om_core::Document,
    id: om_core::TopicId,
    prefix: &str,
    paths: &mut Vec<String>,
) {
    if paths.len() >= COMPARE_ROW_LIMIT {
        return;
    }
    let Some(topic) = document.topic(id) else {
        return;
    };
    let path = if prefix.is_empty() {
        topic.title.clone()
    } else {
        format!("{prefix} › {}", topic.title)
    };
    paths.push(path.clone());
    for child in &topic.children {
        collect_paths(document, *child, &path, paths);
    }
}

fn collect_rows(
    document: &om_core::Document,
    id: om_core::TopicId,
    depth: usize,
    rows: &mut Vec<CompareRow>,
) {
    if rows.len() >= COMPARE_ROW_LIMIT {
        return;
    }
    let Some(topic) = document.topic(id) else {
        return;
    };
    rows.push(CompareRow {
        depth,
        title: topic.title.clone(),
        has_children: !topic.children.is_empty(),
        has_attachment: !topic.attachments.is_empty(),
        has_image: topic.image.as_ref().is_some_and(|image| image.is_image()),
    });
    for child in &topic.children {
        collect_rows(document, *child, depth + 1, rows);
    }
}

/// 右侧对照栏：返回是否点了关闭。
pub(super) fn panel(
    ui: &mut egui::Ui,
    compare: &mut CompareDoc,
    current: &om_core::Document,
    revision: u64,
) -> bool {
    compare.refresh_diff(current, revision);
    let mut close = false;
    ui.horizontal(|ui| {
        ui.strong(t("并排对照"));
        ui.weak(truncate_name(&compare.name, 24))
            .on_hover_text(compare.path.display().to_string());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(t("关闭")).clicked() {
                close = true;
            }
        });
    });
    let delta = compare.count_delta(current);
    let delta_text = match delta {
        0 => t("节点数与当前文档相同").to_owned(),
        value if value > 0 => format!("{} {}", t("比当前多"), value),
        value => format!("{} {}", t("比当前少"), -value),
    };
    ui.weak(format!(
        "{} · {}：{}",
        t("只读"),
        t("节点"),
        value_text(compare.document.topic_count(), &delta_text)
    ));
    let only_current = compare.diff.only_current.len();
    let only_compare = compare.diff.only_compare.len();
    ui.weak(format!(
        "{} {} / {} {}",
        t("仅当前有"),
        only_current,
        t("仅对照有"),
        only_compare
    ));
    // 差异最多的几行直接摆出来，扫一眼就知道结构差在哪；完整清单交给四个导出格式
    for path in compare.diff.only_current.iter().take(3) {
        ui.weak(format!("· {}", truncate_name(path, 40)));
    }
    for path in compare.diff.only_compare.iter().take(3) {
        ui.weak(format!("+ {}", truncate_name(path, 40)));
    }
    if let Some(preview) = &compare.preview {
        ui.horizontal(|ui| {
            ui.weak(t("画布快照（可拖拽/滚轮缩放）"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(t("复位")).clicked() {
                    compare.scene_rect =
                        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 620.0));
                }
            });
        });
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, 260.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                let mut scene_rect = compare.scene_rect;
                let size = scene_rect.size();
                egui::Scene::new()
                    .zoom_range(0.25..=6.0)
                    .show(ui, &mut scene_rect, |ui| {
                        ui.add(
                            egui::Image::new(preview)
                                .fit_to_exact_size(size)
                                .sense(egui::Sense::click_and_drag()),
                        );
                    });
                compare.scene_rect = scene_rect;
            },
        );
        ui.weak(t("第二块画布只读：可平移缩放，不改对照文档"));
    } else if compare.preview_skipped {
        ui.weak(t("文档较大，已跳过画布快照，仅列大纲"));
    }
    ui.separator();
    // 大纲最多 5000 行，逐行建控件会拖慢大文档；按固定行高只建视口内的行
    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show_rows(ui, COMPARE_ROW_HEIGHT, compare.rows.len(), |ui, range| {
            for row in &compare.rows[range] {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), COMPARE_ROW_HEIGHT),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add_space(4.0 + row.depth as f32 * 14.0);
                        if row.has_children {
                            ui.weak("▾");
                        } else {
                            ui.weak("·");
                        }
                        ui.label(egui::RichText::new(&row.title).size(12.5));
                        if row.has_image {
                            ui.weak("🖼");
                        }
                        if row.has_attachment {
                            ui.weak("📎");
                        }
                    },
                );
            }
        });
    close
}

fn value_text(count: usize, delta: &str) -> String {
    format!("{count}（{delta}）")
}

fn truncate_name(name: &str, max_chars: usize) -> String {
    if name.chars().count() <= max_chars {
        return name.to_owned();
    }
    let mut short: String = name.chars().take(max_chars.saturating_sub(1)).collect();
    short.push('…');
    short
}

impl Shell {
    /// 文件菜单「并排对照…」：选一份 .omd，挂到右侧只读大纲，并渲染一张画布快照。
    pub(super) fn menu_open_compare(&mut self) {
        let Some(path) = dialogs::open_file("并排对照", &document_filters()) else {
            return;
        };
        match CompareDoc::load(path) {
            Ok(mut document) => {
                document.preview_skipped = document.document.topic_count() > PREVIEW_NODE_LIMIT;
                if !document.preview_skipped {
                    let shot = self.render_compare_preview(&document.document);
                    document.preview = shot;
                }
                self.compare = Some(document);
                self.request_redraw();
            }
            Err(error) => eprintln!("打开对照文档失败: {error}"),
        }
    }

    /// 用离屏渲染给对照文档拍一张快照：自己建一份临时文档排版，不碰当前画布。
    fn render_compare_preview(
        &mut self,
        target: &om_core::Document,
    ) -> Option<egui::TextureHandle> {
        const PREVIEW_WIDTH: u32 = 900;
        const PREVIEW_HEIGHT: u32 = 620;
        let mut preview = MindMapApp::from_document(target.clone());
        let layout = match preview.layout() {
            Ok(layout) => layout,
            Err(error) => {
                eprintln!("对照文档排版失败: {error}");
                return None;
            }
        };
        let theme = self.theme();
        let options = RenderOptions {
            layout: LayoutConfig::default(),
            selected: None,
            extra_selected: Vec::new(),
            width: PREVIEW_WIDTH,
            height: PREVIEW_HEIGHT,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: false,
            scale: 1.0,
            theme,
        };
        let state = self.state.as_mut()?;
        let output = match state
            .renderer
            .render(target, &layout, preview.text_mut(), options)
        {
            Ok(output) => output,
            Err(error) => {
                eprintln!("对照文档渲染失败: {error}");
                return None;
            }
        };
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [output.width as usize, output.height as usize],
            &output.rgba,
        );
        Some(
            state
                .egui_ctx
                .load_texture("compare-preview", image, egui::TextureOptions::LINEAR),
        )
    }

    /// 导出当前对照差异为 Markdown；没有对照文档时给一句提示，不弹文件框。
    pub(super) fn export_compare_diff(&mut self) {
        let Some(compare) = self.compare.as_mut() else {
            eprintln!("导出对照差异：请先打开并排对照");
            return;
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        compare.refresh_diff(state.app.document(), state.app.documents().revision());
        let current_root = state
            .app
            .document()
            .topic(state.app.document().root())
            .map(|topic| topic.title.clone())
            .unwrap_or_default();
        let body = diff_markdown(&current_root, state.app.document().topic_count(), compare);
        let suggested = documents_directory().join("结构对照.md");
        let filters = [FileFilter::new(t("Markdown (*.md)"), "*.md")];
        let Some(path) = dialogs::save_file("导出对照差异", &suggested, &filters) else {
            return;
        };
        match std::fs::write(&path, body) {
            Ok(()) => eprintln!("对照差异已导出: {}", path.display()),
            Err(error) => eprintln!("导出对照差异失败: {error}"),
        }
    }

    /// 把同一份对照差异导成 Word：直接借用 Word 导出器，把两节差异铺成一棵两级树。
    pub(super) fn export_compare_diff_word(&mut self) {
        let Some(compare) = self.compare.as_mut() else {
            eprintln!("导出对照差异：请先打开并排对照");
            return;
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        compare.refresh_diff(state.app.document(), state.app.documents().revision());
        let current_root = state
            .app
            .document()
            .topic(state.app.document().root())
            .map(|topic| topic.title.clone())
            .unwrap_or_default();
        let document =
            diff_report_document(&current_root, state.app.document().topic_count(), compare);
        let suggested = documents_directory().join("结构对照.docx");
        let filters = [FileFilter::new(t("Word (*.docx)"), "*.docx")];
        let Some(path) = dialogs::save_file("导出对照差异（Word）", &suggested, &filters)
        else {
            return;
        };
        match om_io::office::export_word_file(&path, &document) {
            Ok(()) => eprintln!("对照差异（Word）已导出: {}", path.display()),
            Err(error) => eprintln!("导出对照差异（Word）失败: {error}"),
        }
    }

    /// 把同一份差异导成 Excel：每行一个条目，列口径与常规 Excel 导出一致，便于再筛选/排序。
    pub(super) fn export_compare_diff_excel(&mut self) {
        let Some(compare) = self.compare.as_mut() else {
            eprintln!("导出对照差异：请先打开并排对照");
            return;
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        compare.refresh_diff(state.app.document(), state.app.documents().revision());
        let current_root = state
            .app
            .document()
            .topic(state.app.document().root())
            .map(|topic| topic.title.clone())
            .unwrap_or_default();
        let document =
            diff_report_document(&current_root, state.app.document().topic_count(), compare);
        let suggested = documents_directory().join("结构对照.xlsx");
        let filters = [FileFilter::new(t("Excel (*.xlsx)"), "*.xlsx")];
        let Some(path) = dialogs::save_file("导出对照差异（Excel）", &suggested, &filters)
        else {
            return;
        };
        match om_io::office::export_excel_file(&path, &document) {
            Ok(()) => eprintln!("对照差异（Excel）已导出: {}", path.display()),
            Err(error) => eprintln!("导出对照差异（Excel）失败: {error}"),
        }
    }

    /// 把同一份差异导成单文件 HTML：借 HTML 导出器拿到可折叠树 + 搜索，适合直接发给别人看。
    pub(super) fn export_compare_diff_html(&mut self) {
        let Some(compare) = self.compare.as_mut() else {
            eprintln!("导出对照差异：请先打开并排对照");
            return;
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        compare.refresh_diff(state.app.document(), state.app.documents().revision());
        let current_root = state
            .app
            .document()
            .topic(state.app.document().root())
            .map(|topic| topic.title.clone())
            .unwrap_or_default();
        let document =
            diff_report_document(&current_root, state.app.document().topic_count(), compare);
        let suggested = documents_directory().join("结构对照.html");
        let filters = [FileFilter::new(t("HTML (*.html)"), "*.html")];
        let Some(path) = dialogs::save_file("导出对照差异（HTML）", &suggested, &filters)
        else {
            return;
        };
        match om_io::office::export_html_file(&path, &document) {
            Ok(()) => eprintln!("对照差异（HTML）已导出: {}", path.display()),
            Err(error) => eprintln!("导出对照差异（HTML）失败: {error}"),
        }
    }
}

/// 差异报告的 Word 版本：根节点是报告标题，两个小节各挂一份路径清单。
fn diff_report_document(
    current_root: &str,
    current_count: usize,
    compare: &CompareDoc,
) -> om_core::Document {
    let mut editor = om_core::DocumentEditor::new("文档结构对照");
    let root = editor.document().root();
    let _ = editor.insert_topic(
        root,
        format!("当前文档：{current_root}（{current_count} 节点）"),
    );
    let _ = editor.insert_topic(
        root,
        format!(
            "对照文档：{}（{} 节点）",
            compare.name,
            compare.document.topic_count()
        ),
    );
    let append_section = |editor: &mut om_core::DocumentEditor, title: String, paths: &[String]| {
        let Some(section) = editor.insert_topic(root, title).ok() else {
            return;
        };
        if paths.is_empty() {
            let _ = editor.insert_topic(section, "（无）");
            return;
        }
        for path in paths {
            let _ = editor.insert_topic(section, path.clone());
        }
    };
    append_section(
        &mut editor,
        format!("仅当前有（{}）", compare.diff.only_current.len()),
        &compare.diff.only_current,
    );
    append_section(
        &mut editor,
        format!("仅对照有（{}）", compare.diff.only_compare.len()),
        &compare.diff.only_compare,
    );
    editor.document().clone()
}

/// 差异报告的 Markdown 正文：只列路径，不掺解释，便于贴进评审或再加工。
fn diff_markdown(current_root: &str, current_count: usize, compare: &CompareDoc) -> String {
    let mut text = String::from("# 文档结构对照\n\n");
    text.push_str(&format!(
        "- 当前文档：{}（{} 节点）\n",
        current_root, current_count
    ));
    text.push_str(&format!(
        "- 对照文档：{}（{} 节点）\n\n",
        compare.name,
        compare.document.topic_count()
    ));
    push_diff_section(&mut text, "仅当前有", &compare.diff.only_current);
    push_diff_section(&mut text, "仅对照有", &compare.diff.only_compare);
    text
}

fn push_diff_section(text: &mut String, title: &str, paths: &[String]) {
    text.push_str(&format!("## {title}（{}）\n\n", paths.len()));
    if paths.is_empty() {
        text.push_str("（无）\n\n");
        return;
    }
    for path in paths {
        text.push_str(&format!("- {path}\n"));
    }
    text.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_markdown_lists_both_sides_and_empty_sections() {
        let doc = om_core::Document::new("当前根");
        let compare = CompareDoc {
            name: "对照.omd".to_owned(),
            path: PathBuf::from("对照.omd"),
            document: om_core::Document::new("对照根"),
            rows: Vec::new(),
            diff_revision: u64::MAX,
            diff: CompareDiff {
                only_current: vec!["当前根 › 仅当前".to_owned()],
                only_compare: Vec::new(),
            },
            preview: None,
            preview_skipped: true,
            scene_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 620.0)),
        };
        let text = diff_markdown("当前根", doc.topic_count(), &compare);
        assert!(text.starts_with("# 文档结构对照"));
        assert!(text.contains("当前文档：当前根（1 节点）"));
        assert!(text.contains("对照文档：对照.omd（1 节点）"));
        assert!(text.contains("## 仅当前有（1）"));
        assert!(text.contains("- 当前根 › 仅当前"));
        assert!(text.contains("## 仅对照有（0）"));
        assert!(text.contains("（无）"));
    }

    #[test]
    fn diff_report_exports_standalone_html() {
        let compare = CompareDoc {
            name: "对照.omd".to_owned(),
            path: PathBuf::from("对照.omd"),
            document: om_core::Document::new("对照根"),
            rows: Vec::new(),
            diff_revision: u64::MAX,
            diff: CompareDiff {
                only_current: vec!["当前根 › 仅当前".to_owned()],
                only_compare: vec!["对照根 › 仅对照".to_owned()],
            },
            preview: None,
            preview_skipped: true,
            scene_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 620.0)),
        };
        let report = diff_report_document("当前根", 1, &compare);
        let path = std::env::temp_dir().join(format!(
            "om-diff-{}-{}.html",
            std::process::id(),
            report.topic_count()
        ));
        om_io::office::export_html_file(&path, &report).unwrap();
        let html = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(html.contains("文档结构对照"));
        assert!(html.contains("仅当前有（1）"));
        assert!(html.contains("仅对照有（1）"));
        assert!(html.contains("当前根 › 仅当前"));
        assert!(html.contains("对照根 › 仅对照"));
        assert!(html.contains("<input id=\"search\""));
    }

    #[test]
    fn diff_report_exports_xlsx_rows() {
        let compare = CompareDoc {
            name: "对照.omd".to_owned(),
            path: PathBuf::from("对照.omd"),
            document: om_core::Document::new("对照根"),
            rows: Vec::new(),
            diff_revision: u64::MAX,
            diff: CompareDiff {
                only_current: vec!["当前根 › 仅当前".to_owned()],
                only_compare: Vec::new(),
            },
            preview: None,
            preview_skipped: true,
            scene_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 620.0)),
        };
        let report = diff_report_document("当前根", 1, &compare);
        let path = std::env::temp_dir().join(format!("om-diff-{}.xlsx", std::process::id()));
        om_io::office::export_excel_file(&path, &report).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(meta.len() > 1024, "xlsx 至少包含表头与报告节点");
    }

    #[test]
    fn diff_report_document_nests_sections_under_report_root() {
        let doc = om_core::Document::new("当前根");
        let compare = CompareDoc {
            name: "对照.omd".to_owned(),
            path: PathBuf::from("对照.omd"),
            document: om_core::Document::new("对照根"),
            rows: Vec::new(),
            diff_revision: u64::MAX,
            diff: CompareDiff {
                only_current: vec!["当前根 › 仅当前".to_owned()],
                only_compare: Vec::new(),
            },
            preview: None,
            preview_skipped: true,
            scene_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 620.0)),
        };
        let report = diff_report_document("当前根", doc.topic_count(), &compare);
        let root = report.root();
        let titles: Vec<String> = report
            .topic(root)
            .map(|topic| {
                topic
                    .children
                    .iter()
                    .filter_map(|id| report.topic(*id))
                    .map(|topic| topic.title.clone())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(titles.len(), 4);
        assert_eq!(titles[0], "当前文档：当前根（1 节点）");
        assert_eq!(titles[2], "仅当前有（1）");
        let section = report
            .topic(root)
            .and_then(|topic| topic.children.get(2))
            .and_then(|id| report.topic(*id))
            .map(|topic| topic.children.clone())
            .unwrap_or_default();
        assert_eq!(section.len(), 1);
        let empty_section = report
            .topic(root)
            .and_then(|topic| topic.children.get(3))
            .and_then(|id| report.topic(*id))
            .map(|topic| topic.children.len())
            .unwrap_or_default();
        assert_eq!(empty_section, 1, "空差异小节要有一条「（无）」");
    }

    #[test]
    fn rows_follow_tree_depth_and_flag_children() {
        let mut editor = om_core::DocumentEditor::new("对照根");
        let root = editor.document().root();
        let child = editor.insert_topic(root, "阶段一").unwrap();
        editor.insert_topic(child, "任务 A").unwrap();
        let doc = editor.document().clone();
        let mut rows = Vec::new();
        collect_rows(&doc, doc.root(), 0, &mut rows);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].title, "对照根");
        assert_eq!(rows[0].depth, 0);
        assert!(rows[0].has_children);
        assert_eq!(rows[2].depth, 2);
        assert!(!rows[2].has_children);
    }

    #[test]
    fn count_delta_reports_direction() {
        let small = om_core::Document::new("小");
        let mut editor = om_core::DocumentEditor::new("大");
        let root = editor.document().root();
        editor.insert_topic(root, "一").unwrap();
        editor.insert_topic(root, "二").unwrap();
        let big = editor.document().clone();
        let compare = CompareDoc {
            name: "大.omd".to_owned(),
            path: PathBuf::from("大.omd"),
            document: big,
            rows: Vec::new(),
            diff_revision: u64::MAX,
            diff: CompareDiff::default(),
            preview: None,
            preview_skipped: false,
            scene_rect: egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 620.0)),
        };
        assert_eq!(compare.count_delta(&small), 2);
        assert_eq!(compare.count_delta(&compare.document), 0);
    }

    #[test]
    fn diff_paths_split_by_title_chain() {
        let mut left_editor = om_core::DocumentEditor::new("同名根");
        let left_root = left_editor.document().root();
        left_editor.insert_topic(left_root, "共同").unwrap();
        left_editor.insert_topic(left_root, "只在当前").unwrap();
        let left = left_editor.document().clone();

        let mut right_editor = om_core::DocumentEditor::new("同名根");
        let right_root = right_editor.document().root();
        right_editor.insert_topic(right_root, "共同").unwrap();
        right_editor.insert_topic(right_root, "只在对照").unwrap();
        let right = right_editor.document().clone();

        let diff = diff_paths(&left, &right);
        assert!(diff
            .only_current
            .iter()
            .any(|path| path.contains("只在当前")));
        assert!(diff
            .only_compare
            .iter()
            .any(|path| path.contains("只在对照")));
        assert!(!diff.only_current.iter().any(|path| path.contains("共同")));
    }
}
