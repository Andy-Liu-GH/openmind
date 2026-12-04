//! 选中节点属性：标题/富文本、图标、公式、图片、附件、任务属性。

use super::*;

impl MindMapApp {
    /// 选中节点的标题（富文本/公式弹窗的初始文本）。
    pub fn selected_title(&self) -> String {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.title.clone())
            .unwrap_or_default()
    }

    /// 选中节点的富文本区间（M13-02）。
    pub fn selected_runs(&self) -> Vec<om_core::TextRun> {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.runs.clone())
            .unwrap_or_default()
    }

    /// 选中节点的图标键（M13-01）。
    pub fn selected_icons(&self) -> Vec<String> {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.icons.clone())
            .unwrap_or_default()
    }

    /// 选中节点的公式源码（M13-03）。
    pub fn selected_formula(&self) -> Option<String> {
        self.document()
            .topic(self.selected())
            .and_then(|topic| topic.formula.clone())
    }

    /// 选中节点的内嵌图片（M13-04）。
    pub fn selected_image(&self) -> Option<om_core::BinaryAsset> {
        self.document()
            .topic(self.selected())
            .and_then(|topic| topic.image.clone())
    }

    /// 选中节点的附件列表（M13-04）。
    pub fn selected_attachments(&self) -> Vec<om_core::BinaryAsset> {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.attachments.clone())
            .unwrap_or_default()
    }

    /// 写入富文本区间；多选时应用到全部选中节点，一次撤销。
    pub fn set_runs_for_selection(&mut self, runs: Vec<om_core::TextRun>) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_runs(*id, runs.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 写入图标键；未知键保留，渲染层兜底成圆点（M13-01）。
    pub fn set_icons_for_selection(&mut self, icons: Vec<String>) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_icons(*id, icons.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 写入公式源码；None 或空白表示移除（M13-03）。
    pub fn set_formula_for_selection(&mut self, formula: Option<String>) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_formula(*id, formula.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 写入/移除内嵌图片（M13-04）。
    pub fn set_image_for_selection(
        &mut self,
        image: Option<om_core::BinaryAsset>,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_image(*id, image.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 批量写入任务优先级（批8）：0 无、1 低、2 中、3 高。
    pub fn set_priority_for_selection(&mut self, priority: u8) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_priority(*id, priority)?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 批量写入任务完成进度（批8）：0..=100。
    pub fn set_progress_for_selection(&mut self, progress: u8) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_progress(*id, progress)?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 批量写入截止日期（批8）；None 清除。
    pub fn set_due_for_selection(&mut self, due: Option<String>) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_due(*id, due.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 批量写入开始日期（批8 甘特）；None 清除。
    pub fn set_start_for_selection(&mut self, start: Option<String>) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        for id in &ids {
            self.documents.set_start(*id, start.clone())?;
        }
        if !ids.is_empty() {
            self.dirty = true;
        }
        Ok(())
    }

    /// 读取节点任务属性（批8）。
    pub fn task_attrs(&self, id: TopicId) -> TaskAttrs {
        self.document()
            .topic(id)
            .map(|topic| TaskAttrs {
                priority: topic.priority,
                progress: topic.progress,
                start: topic.start.clone(),
                due: topic.due.clone(),
                milestone: topic.milestone,
                deps: topic.deps.clone(),
            })
            .unwrap_or_default()
    }

    /// 一次写入任务四项属性；合并成一次撤销，避免撤销要按四次。
    pub fn set_task_attrs(&mut self, id: TopicId, attrs: TaskAttrs) -> Result<(), CoreError> {
        self.commit_edit()?;
        let old = self.task_attrs(id);
        let start = attrs
            .start
            .filter(|value| !value.trim().is_empty())
            .map(|value| value.trim().to_owned());
        let due = attrs
            .due
            .filter(|value| !value.trim().is_empty())
            .map(|value| value.trim().to_owned());
        let mut ops = Vec::new();
        let priority = attrs.priority.min(3);
        let progress = attrs.progress.min(100);
        if old.priority != priority {
            ops.push(EditOp::SetPriority {
                id,
                old: old.priority,
                new: priority,
            });
        }
        if old.progress != progress {
            ops.push(EditOp::SetProgress {
                id,
                old: old.progress,
                new: progress,
            });
        }
        if old.start != start {
            ops.push(EditOp::SetStart {
                id,
                old: old.start,
                new: start,
            });
        }
        if old.due != due {
            ops.push(EditOp::SetDue {
                id,
                old: old.due,
                new: due,
            });
        }
        if old.milestone != attrs.milestone {
            ops.push(EditOp::SetMilestone {
                id,
                old: old.milestone,
                new: attrs.milestone,
            });
        }
        let deps = self.documents.sanitized_dependencies(id, &attrs.deps);
        if old.deps != deps {
            ops.push(EditOp::SetDeps {
                id,
                old: old.deps,
                new: deps,
            });
        }
        if ops.is_empty() {
            return Ok(());
        }
        self.documents.execute_batch(ops)?;
        self.dirty = true;
        Ok(())
    }

    /// 追加一个附件；只在主选中节点上追加，避免多选时重复塞同一份数据。
    pub fn add_attachment(&mut self, asset: om_core::BinaryAsset) -> Result<(), CoreError> {
        self.commit_edit()?;
        let id = self.selected();
        let mut attachments = self
            .document()
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .attachments
            .clone();
        attachments.push(asset);
        self.documents.set_attachments(id, attachments)?;
        self.dirty = true;
        Ok(())
    }

    /// 移除指定下标的附件。
    pub fn remove_attachment(&mut self, index: usize) -> Result<(), CoreError> {
        self.commit_edit()?;
        let id = self.selected();
        let mut attachments = self
            .document()
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .attachments
            .clone();
        if index >= attachments.len() {
            return Ok(());
        }
        attachments.remove(index);
        self.documents.set_attachments(id, attachments)?;
        self.dirty = true;
        Ok(())
    }

    /// 清空主选中节点的附件。
    pub fn clear_attachments(&mut self) -> Result<(), CoreError> {
        self.commit_edit()?;
        let id = self.selected();
        self.documents.set_attachments(id, Vec::new())?;
        self.dirty = true;
        Ok(())
    }

    /// 改写标题并写入富文本区间（局部样式弹窗一次应用）。
    pub fn set_title_with_runs(
        &mut self,
        id: TopicId,
        title: String,
        runs: Vec<om_core::TextRun>,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        let changed = self
            .document()
            .topic(id)
            .is_some_and(|topic| topic.title != title);
        self.documents.set_title(id, title)?;
        self.documents.set_runs(id, runs)?;
        if changed {
            self.dirty = true;
        }
        Ok(())
    }
}
