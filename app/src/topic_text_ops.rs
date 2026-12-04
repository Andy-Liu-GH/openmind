use super::*;

impl MindMapApp {
    /// 美化选中节点标题（批6）：规整空白、中英间距、句末标点。返回改动条数。
    pub fn beautify_selection(&mut self) -> Result<usize, AppError> {
        self.commit_edit()?;
        let ids = self.selection();
        let mut changed = 0;
        for id in ids {
            let Some(topic) = self.documents.document().topic(id) else {
                continue;
            };
            let report = om_core::proofread::beautify_title(&topic.title);
            if report.changed {
                self.set_title_with_runs(id, report.text, Vec::new())?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// 全文档常见误用校对（批6）：返回内置规则命中的建议，不改动文档。
    pub fn proofread_notes(&self) -> Vec<om_core::proofread::ProofreadNote> {
        let mut notes = Vec::new();
        for topic in self.documents.document().topics() {
            let (_, mut found) = om_core::proofread::correct_common_typos(&topic.title);
            notes.append(&mut found);
        }
        notes
    }

    /// 自动编号：给 `id` 的直接子节点按顺序加 `1. `、`2. ` 前缀；
    /// 已有前导编号会先去掉再重排，避免重复叠加（批2）。
    pub fn auto_number_children(&mut self, id: TopicId) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let children = self
            .documents
            .document()
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .children
            .clone();
        let mut changed = 0;
        for (index, child) in children.iter().enumerate() {
            let title = self
                .documents
                .document()
                .topic(*child)
                .map(|topic| topic.title.clone())
                .unwrap_or_default();
            let stripped = strip_leading_number(&title);
            let new_title = format!("{}. {}", index + 1, stripped);
            self.documents.set_title(*child, new_title)?;
            self.documents.set_runs(*child, Vec::new())?;
            changed += 1;
        }
        if changed > 0 {
            self.dirty = true;
        }
        Ok(changed)
    }

    /// 合并选中节点：同父兄弟节点合并为第一个节点，标题用换行连接，
    /// 其余节点的子节点并入保留节点（批2）。
    pub fn merge_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        if ids.len() < 2 {
            return Ok(0);
        }
        let (keep, _, merged_title, moved_children) = {
            let document = self.documents.document();
            let keep = ids[0];
            let Some(parent) = document.topic(keep).and_then(|topic| topic.parent) else {
                return Ok(0);
            };
            // 只合并同一父节点下的节点
            let mut valid = vec![keep];
            let mut title = String::new();
            let mut moved = Vec::new();
            for id in &ids {
                let Some(topic) = document.topic(*id) else {
                    continue;
                };
                if topic.parent != Some(parent) {
                    continue;
                }
                if !valid.contains(id) {
                    valid.push(*id);
                }
                if !title.is_empty() {
                    title.push('\n');
                }
                title.push_str(&topic.title);
                for child in &topic.children {
                    if *id != keep {
                        moved.push(*child);
                    }
                }
            }
            (keep, parent, title, moved)
        };
        if merged_title.is_empty() {
            return Ok(0);
        }
        for child in &moved_children {
            let index = self
                .documents
                .document()
                .topic(keep)
                .unwrap()
                .children
                .len();
            self.documents.move_topic(*child, keep, index)?;
        }
        let to_delete: Vec<TopicId> = ids.iter().copied().filter(|id| *id != keep).collect();
        self.documents.delete_topics(&to_delete)?;
        self.documents.set_title(keep, merged_title)?;
        self.documents.set_runs(keep, Vec::new())?;
        self.selected = keep;
        self.multi.clear();
        self.dirty = true;
        Ok(ids.len())
    }

    /// 拆分节点：把标题按换行拆成多个兄弟节点，原节点保留第一行（批2）。
    pub fn split_topic(&mut self, id: TopicId) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let (title, parent, base_index) = {
            let document = self.documents.document();
            let Some(topic) = document.topic(id) else {
                return Ok(0);
            };
            let Some(parent) = topic.parent else {
                return Ok(0);
            };
            let base_index = document
                .topic(parent)
                .and_then(|parent_topic| {
                    parent_topic.children.iter().position(|child| *child == id)
                })
                .unwrap_or(0);
            (topic.title.clone(), parent, base_index)
        };
        let lines: Vec<String> = title
            .split('\n')
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        if lines.len() <= 1 {
            return Ok(0);
        }
        self.documents.set_title(id, lines[0].clone())?;
        self.documents.set_runs(id, Vec::new())?;
        for (offset, line) in lines[1..].iter().enumerate() {
            let snapshot = empty_snapshot(line.clone());
            self.documents
                .insert_copy(parent, base_index + 1 + offset, &snapshot)?;
        }
        self.dirty = true;
        Ok(lines.len() - 1)
    }
}
