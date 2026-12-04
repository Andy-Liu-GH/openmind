//! 文档生命周期与文件 IO：脏标记、自动保存、历史快照、加密存取、导入导出。

use super::*;

impl MindMapApp {
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// 从自动保存恢复出来的文档没有保存路径，标记为脏以便继续受自动保存保护。
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// 首次保存时建议的文件名：根节点标题 + `.omd`。
    pub fn suggested_file_name(&self) -> String {
        self.suggested_file_name_with(om_io::EXTENSION)
    }

    /// 导出时建议的文件名：根节点标题 + 指定扩展名。
    pub fn suggested_file_name_with(&self, extension: &str) -> String {
        let title = self
            .document()
            .topic(self.document().root())
            .map(|topic| topic.title.as_str())
            .unwrap_or_default();
        format!("{}.{}", om_io::sanitize_file_stem(title), extension)
    }

    pub fn current_path(&self) -> Option<&Path> {
        self.current_path.as_deref()
    }

    pub fn enable_autosave(
        &mut self,
        directory: impl Into<PathBuf>,
        key: &str,
        interval: Duration,
    ) {
        self.autosave = Some(Autosave::new(AutosaveStore::new(directory, key), interval));
    }

    /// 启用版本历史：目录按文档 key 分子目录（批5）。
    pub fn enable_history(&mut self, directory: impl Into<PathBuf>, key: &str) {
        self.history = Some(HistoryStore::new(directory.into().join(key)));
        self.history_revision = None;
    }

    /// 手动保存成功后落一份历史快照；失败不打断保存流程。
    ///
    /// 文档内容号没变（连着按 Ctrl+S、保存后立刻又保存）就跳过：
    /// 同样的内容重复存 N 份只会把真正有用的旧版本挤出保留上限，20k 文档还每份多写一个 1.6 MB。
    fn push_history(&mut self) {
        let revision = self.documents.revision();
        if self.history_revision == Some(revision) {
            return;
        }
        let pushed = match self.history.as_ref() {
            Some(history) => history.push(self.document(), env!("CARGO_PKG_VERSION")),
            None => return,
        };
        match pushed {
            Ok(_) => self.history_revision = Some(revision),
            Err(error) => eprintln!("写入历史快照失败: {error}"),
        }
    }

    /// 列出历史快照（最新在前）。
    pub fn history_list(&self) -> Result<Vec<SnapshotInfo>, AppError> {
        match self.history.as_ref() {
            Some(history) => history.list().map_err(AppError::Io),
            None => Ok(Vec::new()),
        }
    }

    /// 回滚到指定历史快照：替换当前文档，保留保存路径，置为未保存。
    pub fn rollback_history(&mut self, path: &Path) -> Result<(), AppError> {
        let history = self
            .history
            .as_ref()
            .ok_or_else(|| IoError::InvalidDocument("history is not enabled".to_owned()))?;
        self.history_revision = None;
        let document = history.restore(path)?;
        self.documents = DocumentEditor::from_document(document);
        self.selected = self.documents.document().root();
        self.active_edit = None;
        self.multi.clear();
        self.clipboard.clear();
        self.filter = None;
        self.focus = None;
        self.dirty = true;
        Ok(())
    }

    /// 由主循环按帧调用；没有未保存改动或未到间隔时不做任何 I/O。
    pub fn tick_autosave(&mut self, now: Instant) -> Result<Option<PathBuf>, AppError> {
        let Some(autosave) = self.autosave.as_mut() else {
            return Ok(None);
        };
        autosave
            .tick(self.documents.document(), self.dirty, now)
            .map_err(AppError::Io)
    }

    /// 启动时读取上一次自动保存，交给界面决定是否提示恢复。
    pub fn recover_autosave(&self) -> Result<Option<LoadedDocument>, AppError> {
        match self.autosave.as_ref() {
            Some(autosave) => autosave.recover().map_err(AppError::Io),
            None => Ok(None),
        }
    }

    pub fn clear_autosave(&self) -> Result<(), AppError> {
        match self.autosave.as_ref() {
            Some(autosave) => autosave.clear().map_err(AppError::Io),
            None => Ok(()),
        }
    }

    /// 保存到当前路径。
    pub fn save(&mut self) -> Result<SaveReport, AppError> {
        let path = self.current_path.clone().ok_or(AppError::NoSavePath)?;
        self.save_to(path)
    }

    /// 另存为；成功后当前路径随之更新。
    pub fn save_to(&mut self, path: impl AsRef<Path>) -> Result<SaveReport, AppError> {
        self.commit_edit()?;
        let path = path.as_ref();
        let report = om_io::save_document(path, self.document())?;
        self.current_path = Some(path.to_path_buf());
        self.dirty = false;
        if let Some(autosave) = self.autosave.as_mut() {
            autosave.note_manual_save(Instant::now());
        }
        self.autosave
            .as_ref()
            .map_or(Ok(()), |autosave| autosave.clear())?;
        self.push_history();
        Ok(report)
    }

    /// 用崩溃前自动保存的内容替换当前文档，路径保持不变。
    ///
    /// 保留 `current_path` 是有意的：恢复出来的内容仍属于原文件，用户按 Ctrl+S
    /// 应当写回原位，而不是被迫另存为。内容与磁盘上的不一致，所以置脏。
    pub fn adopt_recovered(&mut self, loaded: LoadedDocument) {
        self.documents = DocumentEditor::from_document(loaded.document);
        self.selected = self.documents.document().root();
        self.active_edit = None;
        self.dirty = true;
    }

    /// 打开文件并接管其文档；撤销栈清空，避免撤销到上一个文件。
    pub fn open(&mut self, path: impl AsRef<Path>) -> Result<LoadedDocument, AppError> {
        let path = path.as_ref();
        let loaded = om_io::load_document(path)?;
        self.documents = DocumentEditor::from_document(loaded.document.clone());
        self.selected = self.documents.document().root();
        self.active_edit = None;
        self.current_path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(loaded)
    }

    /// 加密另存为（AES-256-GCM）；成功后当前路径随之更新。
    pub fn save_to_encrypted(
        &mut self,
        path: impl AsRef<Path>,
        password: &str,
    ) -> Result<SaveReport, AppError> {
        self.commit_edit()?;
        let path = path.as_ref();
        let report = om_io::save_document_encrypted(path, self.document(), password)?;
        self.current_path = Some(path.to_path_buf());
        self.dirty = false;
        if let Some(autosave) = self.autosave.as_mut() {
            autosave.note_manual_save(Instant::now());
        }
        self.autosave
            .as_ref()
            .map_or(Ok(()), |autosave| autosave.clear())?;
        self.push_history();
        Ok(report)
    }

    /// 用口令打开加密文档；接管文档并清空撤销栈。
    pub fn open_encrypted(
        &mut self,
        path: impl AsRef<Path>,
        password: &str,
    ) -> Result<LoadedDocument, AppError> {
        let path = path.as_ref();
        let loaded = om_io::load_document_encrypted(path, password)?;
        self.documents = DocumentEditor::from_document(loaded.document.clone());
        self.selected = self.documents.document().root();
        self.active_edit = None;
        self.current_path = Some(path.to_path_buf());
        self.dirty = false;
        Ok(loaded)
    }

    /// 导入外部格式（Markdown / OPML / XMind）并替换当前文档。
    ///
    /// 导入结果没有保存路径，转为脏文档并交由自动保存保护；用户需另存为 `.omd`。
    pub fn import(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        let document = om_io::interop::import_document(path)?;
        let count = document.topic_count();
        self.documents = DocumentEditor::from_document(document);
        self.selected = self.documents.document().root();
        self.active_edit = None;
        self.current_path = None;
        self.multi.clear();
        self.clipboard.clear();
        self.dirty = true;
        Ok(count)
    }

    /// 导出 Markdown；不改变当前保存路径与脏标记。
    pub fn export_markdown(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::interop::export_markdown_file(path, self.document())?;
        Ok(self.document().topic_count())
    }

    /// 导出 OPML；不改变当前保存路径与脏标记。
    pub fn export_opml(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::interop::export_opml_file(path, self.document())?;
        Ok(self.document().topic_count())
    }

    /// 导出 FreeMind（.mm）；不改变当前保存路径与脏标记。
    pub fn export_freemind(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::interop::export_freemind_file(path, self.document())?;
        Ok(self.document().topic_count())
    }

    /// 导出 XMind（2020+ 包）；不改变当前保存路径与脏标记。
    pub fn export_xmind(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::interop::export_xmind(path, self.document())?;
        Ok(self.document().topic_count())
    }

    /// 导出 Word（.docx）：标题层级 + 备注。
    pub fn export_word(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::office::export_word_file(path, self.document())?;
        Ok(self.document().topic_count())
    }

    /// 导出 Excel（.xlsx）：每行一个节点，含父子列、层级、备注、标签、图标、链接。
    pub fn export_excel(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::office::export_excel_file(path, self.document())?;
        Ok(self.document().topic_count())
    }

    /// 导出 PPTX 演示文稿（批14）：一页一个一级分支，正文挂两层后代。
    pub fn export_pptx(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::office::export_pptx_file(path.as_ref(), self.document())?;
        Ok(self.document().topic_count())
    }

    /// 导出单文件交互式 HTML：离线折叠、搜索、查看备注与链接。
    pub fn export_html(&mut self, path: impl AsRef<Path>) -> Result<usize, AppError> {
        self.commit_edit()?;
        om_io::office::export_html_file(path, self.document())?;
        Ok(self.document().topic_count())
    }

    /// 把当前文档外观导出为 `.omtheme` JSON（批4）。
    pub fn export_theme(&self, path: impl AsRef<Path>) -> Result<(), AppError> {
        let file = std::fs::File::create(path).map_err(IoError::from)?;
        serde_json::to_writer_pretty(file, self.document_style())?;
        Ok(())
    }

    /// 从 `.omtheme` JSON 导入文档外观（批4）。
    pub fn import_theme(&mut self, path: impl AsRef<Path>) -> Result<(), AppError> {
        let file = std::fs::File::open(path).map_err(IoError::from)?;
        let style: DocumentStyle = serde_json::from_reader(file)?;
        self.set_document_style(style)?;
        Ok(())
    }
}
