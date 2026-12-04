//! 画布元素：联系线、边界、概要的样式与增删。

use super::*;

impl MindMapApp {
    /// 把选中节点串联成联系线（M11-01），返回最后一条线的 ID。
    /// 联系线独立样式（批9）。
    pub fn relationship_style(&self, id: ElementId) -> om_core::RelationshipStyle {
        self.document()
            .relationship(id)
            .map(|relationship| relationship.style.clone())
            .unwrap_or_default()
    }

    /// 写入联系线独立样式，空样式恢复默认橙线。
    pub fn set_relationship_style(
        &mut self,
        id: ElementId,
        style: om_core::RelationshipStyle,
    ) -> Result<(), CoreError> {
        self.documents.set_relationship_style(id, style)?;
        self.dirty = true;
        Ok(())
    }

    /// 给选中的节点两两连成联系线（M11-01），返回最后一条的 ID。
    pub fn add_relationship_for_selection(&mut self) -> Result<Option<ElementId>, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        if ids.len() < 2 {
            return Ok(None);
        }
        let pairs = ids
            .windows(2)
            .map(|pair| (pair[0], pair[1]))
            .collect::<Vec<_>>();
        let created = self.documents.add_relationships(&pairs, "关联")?;
        if created.is_empty() {
            return Ok(None);
        }
        self.dirty = true;
        Ok(created.last().copied())
    }

    /// 给选中节点逐个加外框（M11-02），返回最后一个外框的 ID。
    pub fn add_boundary_for_selection(&mut self) -> Result<Option<ElementId>, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let created = self.documents.add_boundaries(&ids, "分组")?;
        if created.is_empty() {
            return Ok(None);
        }
        self.dirty = true;
        Ok(created.last().copied())
    }

    /// 选中多个兄弟节点时按父节点分组生成概要（M11-03）。
    pub fn add_summary_for_selection(&mut self) -> Result<Option<ElementId>, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let mut groups: std::collections::BTreeMap<TopicId, Vec<TopicId>> =
            std::collections::BTreeMap::new();
        for id in &ids {
            if let Some(parent) = self.document().topic(*id).and_then(|topic| topic.parent) {
                groups.entry(parent).or_default().push(*id);
            }
        }
        let groups = groups.into_iter().collect::<Vec<_>>();
        let created = self.documents.add_summaries(&groups, "概要")?;
        if created.is_empty() {
            return Ok(None);
        }
        self.dirty = true;
        Ok(created.last().copied())
    }

    pub fn elements(&self) -> Vec<ElementEntry> {
        let document = self.document();
        let title_of = |id: TopicId| {
            document
                .topic(id)
                .map(|topic| topic.title.clone())
                .unwrap_or_default()
        };
        let mut entries = Vec::new();
        for relationship in document.relationships() {
            let mut label = format!(
                "联系线：{} → {}",
                title_of(relationship.from),
                title_of(relationship.to)
            );
            if !relationship.label.trim().is_empty() {
                label.push_str(&format!("（{}）", relationship.label));
            }
            entries.push(ElementEntry {
                target: ElementTarget::Relationship(relationship.id),
                label,
            });
        }
        for boundary in document.boundaries() {
            entries.push(ElementEntry {
                target: ElementTarget::Boundary(boundary.id),
                label: format!("外框：{}", title_of(boundary.topic)),
            });
        }
        for summary in document.summaries() {
            entries.push(ElementEntry {
                target: ElementTarget::Summary(summary.id),
                label: format!(
                    "概要：{}（{} 项）",
                    title_of(summary.parent),
                    summary.children.len()
                ),
            });
        }
        entries
    }

    pub fn element_label(&self, target: ElementTarget) -> Option<String> {
        match target {
            ElementTarget::Relationship(id) => self
                .document()
                .relationship(id)
                .map(|element| element.label.clone()),
            ElementTarget::Boundary(id) => self
                .document()
                .boundary(id)
                .map(|element| element.title.clone()),
            ElementTarget::Summary(id) => self
                .document()
                .summary(id)
                .map(|element| element.title.clone()),
        }
    }

    pub fn set_element_label(
        &mut self,
        target: ElementTarget,
        label: String,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        match target {
            ElementTarget::Relationship(id) => self.documents.set_relationship_label(id, label)?,
            ElementTarget::Boundary(id) => self.documents.set_boundary_title(id, label)?,
            ElementTarget::Summary(id) => self.documents.set_summary_title(id, label)?,
        }
        self.dirty = true;
        Ok(())
    }

    pub fn delete_element(&mut self, target: ElementTarget) -> Result<(), CoreError> {
        self.commit_edit()?;
        let id = match target {
            ElementTarget::Relationship(id)
            | ElementTarget::Boundary(id)
            | ElementTarget::Summary(id) => id,
        };
        self.documents.remove_element(id)?;
        self.dirty = true;
        Ok(())
    }

    /// 删除选中节点上/之间的所有元素（M11-05 手动清理入口）。
    pub fn remove_elements_for_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let document = self.document();
        let touches = |topic: TopicId| ids.contains(&topic);
        let mut elements = Vec::new();
        for relationship in document.relationships() {
            if touches(relationship.from) || touches(relationship.to) {
                elements.push(relationship.id);
            }
        }
        for boundary in document.boundaries() {
            if touches(boundary.topic) {
                elements.push(boundary.id);
            }
        }
        for summary in document.summaries() {
            if touches(summary.parent) || summary.children.iter().any(|child| touches(*child)) {
                elements.push(summary.id);
            }
        }
        let removed = self.documents.remove_elements(&elements)?;
        if removed > 0 {
            self.dirty = true;
        }
        Ok(removed)
    }
}
