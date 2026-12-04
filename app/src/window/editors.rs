//! 浮动编辑器：富文本、公式、节点元信息、联系线/边界/概要编辑面板与图片附件。

use super::*;

impl Shell {
    /// 打开元素文字编辑弹窗，当前文字作为初值。
    pub(crate) fn open_element_editor(&mut self, target: ElementTarget) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let text = state.app.element_label(target).unwrap_or_default();
        let heading = match target {
            ElementTarget::Relationship(_) => t("联系线"),
            ElementTarget::Boundary(_) => t("外框"),
            ElementTarget::Summary(_) => t("概要"),
        };
        let (style_color, style_dash, style_width) = match target {
            ElementTarget::Relationship(id) => {
                let style = state.app.relationship_style(id);
                (style.color, style.dash, style.width.unwrap_or(2.0))
            }
            _ => (None, None, 2.0),
        };
        self.element_editor = Some(ElementEditor {
            target,
            heading: heading.to_owned(),
            text,
            style_color,
            style_dash,
            style_width,
        });
        self.request_redraw();
    }

    /// 打开节点元信息编辑弹窗（M06），当前值作为初值。
    pub(crate) fn open_node_meta_editor(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let id = state.app.selected();
        let meta = state.app.node_meta(id);
        self.node_meta_editor = Some(NodeMetaEditor {
            id,
            notes: meta.notes,
            labels: meta.labels.join(", "),
            hyperlink: meta.hyperlink.unwrap_or_default(),
            markers: meta.markers,
            checklist: om_core::CheckItem::to_lines(&meta.checklist),
            table: meta
                .table
                .as_ref()
                .map(om_core::Table::to_tsv)
                .unwrap_or_default(),
            speaker_notes: meta.speaker_notes,
            preview_notes: false,
        });
        self.request_redraw();
    }

    /// 打开局部文字样式弹窗（M13-02），当前标题与已有区间作为初值。
    pub(crate) fn open_rich_text_editor(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let topic = state.app.selected();
        let title = state.app.selected_title();
        let base_runs = state.app.selected_runs();
        self.rich_text_editor = Some(RichTextEditor {
            topic,
            title,
            base_runs,
            start: 0,
            end: 0,
            bold: false,
            color: None,
        });
        self.request_redraw();
    }

    /// 打开公式弹窗（M13-03），当前源码作为初值。
    pub(crate) fn open_formula_editor(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let source = state.app.selected_formula().unwrap_or_default();
        self.formula_editor = Some(FormulaEditor { source });
        self.request_redraw();
    }

    /// 选择图片文件并作为内嵌图片挂到选中节点（M13-04）。
    pub(crate) fn insert_image(&mut self) {
        let Some(path) = dialogs::open_file(t("插入图片"), &image_filters()) else {
            return;
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("读取图片失败: {error}");
                return;
            }
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| t("图片").to_owned());
        let mut asset = BinaryAsset::new(name, image_mime(&path), &bytes);
        // 记录像素尺寸，布局才能按比例预留空间；解码失败时给一个保守尺寸兜底
        match image::image_dimensions(&path) {
            Ok((width, height)) => asset = asset.with_size(width, height),
            Err(_) => asset = asset.with_size(320, 200),
        }
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.set_image_for_selection(Some(asset)) {
                eprintln!("插入图片失败: {error}");
                return;
            }
        }
        self.rebuild_layout();
        self.request_redraw();
    }

    /// 选择任意文件作为附件内嵌进文档（M13-04）。
    pub(crate) fn add_attachment(&mut self) {
        let filters = [FileFilter::new(t("所有文件 (*.*)"), "*.*")];
        let Some(path) = dialogs::open_file(t("添加附件"), &filters) else {
            return;
        };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) => {
                eprintln!("读取附件失败: {error}");
                return;
            }
        };
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| t("附件").to_owned());
        let asset = BinaryAsset::new(name, "application/octet-stream", &bytes);
        if let Some(state) = self.state.as_mut() {
            if let Err(error) = state.app.add_attachment(asset) {
                eprintln!("添加附件失败: {error}");
                return;
            }
        }
        self.request_redraw();
    }

    /// 把选中节点的附件逐个导出到用户选择的位置。
    pub(crate) fn save_attachments(&mut self) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let attachments = state.app.selected_attachments();
        if attachments.is_empty() {
            return;
        }
        let base = documents_directory();
        let filters = [FileFilter::new(t("所有文件 (*.*)"), "*.*")];
        for asset in attachments {
            let suggested = base.join(&asset.name);
            let Some(path) = dialogs::save_file(t("导出附件"), &suggested, &filters) else {
                break;
            };
            match asset.decode() {
                Ok(bytes) => match std::fs::write(&path, bytes) {
                    Ok(()) => println!("已导出附件 {}", path.display()),
                    Err(error) => eprintln!("写入附件失败: {error}"),
                },
                Err(error) => eprintln!("附件解码失败: {error}"),
            }
        }
    }
}
