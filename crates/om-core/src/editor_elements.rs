//! 元素与文档样式的编辑入口：联系的线/外框/概要的增删与属性、文档级外观的提交与预览、主题预设与元素清理。

use super::*;

impl DocumentEditor {
    pub fn set_document_style(&mut self, new: DocumentStyle) -> Result<(), CoreError> {
        let old = self.document.style().clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetDocumentStyle { old, new })
    }

    /// 预览文档外观：直接写样式、不产生撤销记录（拖动滑块时每帧调用）。
    pub fn preview_document_style(&mut self, style: DocumentStyle) {
        self.document.preview_style(style);
        self.revision = crate::next_revision_for_style();
    }

    /// 拖动结束：把「拖动前 → 当前」补成一条撤销，避免一次拖动塞进几十帧。
    pub fn commit_document_style_since(&mut self, origin: DocumentStyle) {
        let new = self.document.style().clone();
        if origin == new {
            return;
        }
        self.undo
            .push(vec![EditOp::SetDocumentStyle { old: origin, new }]);
        self.redo.clear();
        self.revision = crate::next_revision_for_style();
    }

    /// 清空外观覆盖，全部退回「跟随主题」。
    pub fn reset_document_style(&mut self) -> Result<(), CoreError> {
        self.set_document_style(DocumentStyle::default())
    }

    /// 一次性把某套内置预设写进文档外观。
    pub fn apply_style_preset(&mut self, preset: DocumentStyle) -> Result<(), CoreError> {
        self.set_document_style(preset)
    }

    fn allocate_element_id(&mut self) -> ElementId {
        let id = ElementId(self.document.next_element_id);
        self.document.next_element_id += 1;
        id
    }

    /// 建立联系线（M11-01）；两端节点必须存在且不相同。
    pub fn add_relationship(
        &mut self,
        from: TopicId,
        to: TopicId,
        label: impl Into<String>,
    ) -> Result<ElementId, CoreError> {
        if from == to {
            return Err(CoreError::InvalidMove(from));
        }
        if self.document.topic(from).is_none() {
            return Err(CoreError::UnknownTopic(from));
        }
        if self.document.topic(to).is_none() {
            return Err(CoreError::UnknownTopic(to));
        }
        if let Some(existing) = self.document.relationships.iter().find(|element| {
            (element.from == from && element.to == to) || (element.from == to && element.to == from)
        }) {
            return Ok(existing.id);
        }
        let relationship = Relationship {
            id: self.allocate_element_id(),
            from,
            to,
            label: label.into(),
            style: RelationshipStyle::default(),
        };
        let id = relationship.id;
        self.execute(EditOp::AddRelationship { relationship })?;
        Ok(id)
    }

    /// 给节点加外框（M11-02）；同一节点只保留一个外框。
    pub fn add_boundary(
        &mut self,
        topic: TopicId,
        title: impl Into<String>,
    ) -> Result<ElementId, CoreError> {
        if self.document.topic(topic).is_none() {
            return Err(CoreError::UnknownTopic(topic));
        }
        if let Some(existing) = self
            .document
            .boundaries
            .iter()
            .find(|element| element.topic == topic)
        {
            return Ok(existing.id);
        }
        let boundary = Boundary {
            id: self.allocate_element_id(),
            topic,
            title: title.into(),
        };
        let id = boundary.id;
        self.execute(EditOp::AddBoundary { boundary })?;
        Ok(id)
    }

    /// 给同一父节点下的多个子节点生成概要（M11-03）。
    pub fn add_summary(
        &mut self,
        parent: TopicId,
        children: Vec<TopicId>,
        title: impl Into<String>,
    ) -> Result<ElementId, CoreError> {
        if self.document.topic(parent).is_none() {
            return Err(CoreError::UnknownTopic(parent));
        }
        let mut ordered = self
            .document
            .topic(parent)
            .ok_or(CoreError::UnknownTopic(parent))?
            .children
            .clone();
        ordered.retain(|child| children.contains(child));
        if ordered.len() < 2 {
            return Err(CoreError::InvalidMove(parent));
        }
        let summary = Summary {
            id: self.allocate_element_id(),
            parent,
            children: ordered,
            title: title.into(),
        };
        let id = summary.id;
        self.execute(EditOp::AddSummary { summary })?;
        Ok(id)
    }

    /// 按元素类型删除；撤销后元素连同文字原样恢复。
    pub fn remove_element(&mut self, id: ElementId) -> Result<(), CoreError> {
        let op = self
            .element_remove_op(id)
            .ok_or(CoreError::UnknownElement(id))?;
        self.execute(op)
    }

    fn element_remove_op(&self, id: ElementId) -> Option<EditOp> {
        if let Some(element) = self.document.relationship(id) {
            Some(EditOp::RemoveRelationship {
                relationship: element.clone(),
            })
        } else if let Some(element) = self.document.boundary(id) {
            Some(EditOp::RemoveBoundary {
                boundary: element.clone(),
            })
        } else {
            self.document
                .summary(id)
                .map(|element| EditOp::RemoveSummary {
                    summary: element.clone(),
                })
        }
    }

    /// 批量删除元素，合并为一次撤销（M11-05 引用清理）。
    pub fn remove_elements(&mut self, ids: &[ElementId]) -> Result<usize, CoreError> {
        let ops = ids
            .iter()
            .filter_map(|id| self.element_remove_op(*id))
            .collect::<Vec<_>>();
        if ops.is_empty() {
            return Ok(0);
        }
        let count = ops.len();
        self.execute_batch(ops)?;
        Ok(count)
    }

    /// 一次用户操作建立多条联系线（多选串联），合并为一次撤销。
    pub fn add_relationships(
        &mut self,
        pairs: &[(TopicId, TopicId)],
        label: &str,
    ) -> Result<Vec<ElementId>, CoreError> {
        let mut ops = Vec::new();
        let mut created = Vec::new();
        for (from, to) in pairs {
            if from == to {
                continue;
            }
            if self.document.topic(*from).is_none() {
                return Err(CoreError::UnknownTopic(*from));
            }
            if self.document.topic(*to).is_none() {
                return Err(CoreError::UnknownTopic(*to));
            }
            if let Some(existing) = self.document.relationships.iter().find(|element| {
                (element.from == *from && element.to == *to)
                    || (element.from == *to && element.to == *from)
            }) {
                created.push(existing.id);
                continue;
            }
            let relationship = Relationship {
                id: self.allocate_element_id(),
                from: *from,
                to: *to,
                label: label.to_owned(),
                style: RelationshipStyle::default(),
            };
            created.push(relationship.id);
            ops.push(EditOp::AddRelationship { relationship });
        }
        if !ops.is_empty() {
            self.execute_batch(ops)?;
        }
        Ok(created)
    }

    /// 一次用户操作给多个节点加外框，合并为一次撤销。
    pub fn add_boundaries(
        &mut self,
        topics: &[TopicId],
        title: &str,
    ) -> Result<Vec<ElementId>, CoreError> {
        let mut ops = Vec::new();
        let mut created = Vec::new();
        for topic in topics {
            if self.document.topic(*topic).is_none() {
                return Err(CoreError::UnknownTopic(*topic));
            }
            if let Some(existing) = self
                .document
                .boundaries
                .iter()
                .find(|element| element.topic == *topic)
            {
                created.push(existing.id);
                continue;
            }
            let boundary = Boundary {
                id: self.allocate_element_id(),
                topic: *topic,
                title: title.to_owned(),
            };
            created.push(boundary.id);
            ops.push(EditOp::AddBoundary { boundary });
        }
        if !ops.is_empty() {
            self.execute_batch(ops)?;
        }
        Ok(created)
    }

    /// 一次用户操作按父节点分组生成多个概要，合并为一次撤销。
    pub fn add_summaries(
        &mut self,
        groups: &[(TopicId, Vec<TopicId>)],
        title: &str,
    ) -> Result<Vec<ElementId>, CoreError> {
        let mut ops = Vec::new();
        let mut created = Vec::new();
        for (parent, children) in groups {
            let Some(topic) = self.document.topic(*parent) else {
                return Err(CoreError::UnknownTopic(*parent));
            };
            let mut ordered = topic.children.clone();
            ordered.retain(|child| children.contains(child));
            if ordered.len() < 2 {
                continue;
            }
            let summary = Summary {
                id: self.allocate_element_id(),
                parent: *parent,
                children: ordered,
                title: title.to_owned(),
            };
            created.push(summary.id);
            ops.push(EditOp::AddSummary { summary });
        }
        if !ops.is_empty() {
            self.execute_batch(ops)?;
        }
        Ok(created)
    }

    pub fn set_relationship_label(&mut self, id: ElementId, new: String) -> Result<(), CoreError> {
        let old = self.document.relationship_mut(id)?.label.clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetRelationshipLabel { id, old, new })
    }

    /// 联系线独立样式（批9）：颜色/线宽/线型。
    pub fn set_relationship_style(
        &mut self,
        id: ElementId,
        new: RelationshipStyle,
    ) -> Result<(), CoreError> {
        let old = self.document.relationship_mut(id)?.style.clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetRelationshipStyle { id, old, new })
    }

    pub fn set_boundary_title(&mut self, id: ElementId, new: String) -> Result<(), CoreError> {
        let old = self.document.boundary_mut(id)?.title.clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetBoundaryTitle { id, old, new })
    }

    pub fn set_summary_title(&mut self, id: ElementId, new: String) -> Result<(), CoreError> {
        let old = self.document.summary_mut(id)?.title.clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetSummaryTitle { id, old, new })
    }

    /// 删除节点时自动清理引用它的联系线/外框/概要，并与删除合并成一次撤销。
    pub(crate) fn element_cleanup_ops(&self, removed: &[TopicSnapshot]) -> Vec<EditOp> {
        let mut ids = Vec::new();
        let mut stack: Vec<&TopicSnapshot> = removed.iter().collect();
        while let Some(snapshot) = stack.pop() {
            ids.push(snapshot.id);
            stack.extend(snapshot.children.iter());
        }
        let touches = |topic: TopicId| ids.contains(&topic);
        let mut ops = Vec::new();
        for element in self.document.relationships.iter() {
            if touches(element.from) || touches(element.to) {
                ops.push(EditOp::RemoveRelationship {
                    relationship: element.clone(),
                });
            }
        }
        for element in self.document.boundaries.iter() {
            if touches(element.topic) {
                ops.push(EditOp::RemoveBoundary {
                    boundary: element.clone(),
                });
            }
        }
        for element in self.document.summaries.iter() {
            if touches(element.parent) || element.children.iter().any(|child| touches(*child)) {
                ops.push(EditOp::RemoveSummary {
                    summary: element.clone(),
                });
            }
        }
        ops
    }
}
