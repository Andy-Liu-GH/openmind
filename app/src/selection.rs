//! 搜索与选中：关键字检索、单选/多选切换、清空附加选中。

use super::*;

impl MindMapApp {
    /// 全文搜索：大小写不敏感匹配节点标题，以及备注、讲稿、标签、超链接、
    /// 清单条目与表格单元格（批18：后两类原来搜不到），按节点创建顺序返回。
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let needle = query.trim().to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        let document = self.documents.document();
        document
            .topics()
            .filter(|topic| topic_matches(topic, &needle))
            .map(|topic| SearchHit {
                id: topic.id,
                title: topic.title.clone(),
                depth: document.depth(topic.id).unwrap_or(1),
            })
            .collect()
    }

    /// 全文替换（批10；批18 扩到清单与表格）：关键字一次性替换，合成一次撤销。
    pub fn replace_text(
        &mut self,
        needle: &str,
        replacement: &str,
    ) -> Result<om_core::ReplaceReport, AppError> {
        self.commit_edit()?;
        let report = self.documents.replace_text(needle, replacement)?;
        if report.total() > 0 {
            self.dirty = true;
        }
        Ok(report)
    }

    /// 当前选中的全部节点，主选中排在最后。
    pub fn selection(&self) -> Vec<TopicId> {
        let mut ids = self.multi.clone();
        if !ids.contains(&self.selected) {
            ids.push(self.selected);
        }
        ids
    }

    /// Ctrl 点选：切换某个节点的选中状态，主选中保持不变。
    pub fn toggle_select(&mut self, id: TopicId) -> Result<(), CoreError> {
        if self.documents.document().topic(id).is_none() {
            return Err(CoreError::UnknownTopic(id));
        }
        self.commit_edit()?;
        if id == self.selected {
            self.multi.clear();
            return Ok(());
        }
        if let Some(position) = self.multi.iter().position(|other| *other == id) {
            self.multi.remove(position);
        } else {
            self.multi.push(id);
        }
        Ok(())
    }

    /// 框选：整体替换选中集合，第一个作为主选中。
    pub fn select_many(&mut self, ids: &[TopicId]) {
        self.multi.clear();
        if let Some((first, rest)) = ids.split_first() {
            self.selected = *first;
            self.multi = rest.to_vec();
        }
    }

    pub fn clear_multi_selection(&mut self) {
        self.multi.clear();
    }
}

/// 节点是否命中关键字：标题优先，再查备注/讲稿/标签/超链接/清单/表格。
/// `needle` 必须已经小写化。
fn topic_matches(topic: &om_core::Topic, needle: &str) -> bool {
    let hit = |text: &str| text.to_lowercase().contains(needle);
    hit(&topic.title)
        || hit(&topic.notes)
        || hit(&topic.speaker_notes)
        || topic.hyperlink.as_deref().is_some_and(hit)
        || topic.labels.iter().any(|label| hit(label))
        || topic.checklist.iter().any(|item| hit(&item.text))
        || topic.table.as_ref().is_some_and(|table| {
            table
                .rows
                .iter()
                .any(|row| row.iter().any(|cell| hit(cell)))
        })
        // 附件与图片名也参与搜索：找「那张报价单」时不必先记得挂在哪一层
        || topic
            .attachments
            .iter()
            .any(|asset| hit(&asset.name) || hit(&asset.mime))
        || topic
            .image
            .as_ref()
            .is_some_and(|image| hit(&image.name) || hit(&image.mime))
}
