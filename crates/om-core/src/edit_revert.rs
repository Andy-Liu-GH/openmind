//! 编辑操作的反向实现：按同一条 `EditOp` 精确回滚，撤销栈靠它与 `apply` 配对。

use super::*;

impl Document {
    pub fn revert(&mut self, op: &EditOp) -> Result<(), CoreError> {
        match op {
            EditOp::InsertTopic { subtree, .. } => {
                self.unlink_from_parent(subtree.id)?;
                self.detach_subtree(subtree.id)?;
                Ok(())
            }
            EditOp::InsertFloating { subtree } => {
                self.detach_floating(subtree.id)?;
                Ok(())
            }
            EditOp::DeleteFloating { subtree } => self.attach_snapshot(None, 0, subtree),
            EditOp::SetPosition { id, old, .. } => {
                let topic = self
                    .topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?;
                topic.position = Some(*old);
                Ok(())
            }
            EditOp::SetLayout { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .layout = *old;
                Ok(())
            }
            EditOp::SetShape { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .shape = *old;
                Ok(())
            }
            EditOp::SetStyle { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .style = old.clone();
                Ok(())
            }
            EditOp::SetBookmarks { old, .. } => {
                self.bookmarks = old.clone();
                Ok(())
            }
            EditOp::SetNotes { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .notes = old.clone();
                Ok(())
            }
            EditOp::SetMarkers { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .markers = old.clone();
                Ok(())
            }
            EditOp::SetLabels { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .labels = old.clone();
                Ok(())
            }
            EditOp::SetHyperlink { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .hyperlink = old.clone();
                Ok(())
            }
            EditOp::SetPriority { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .priority = *old;
                Ok(())
            }
            EditOp::SetProgress { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .progress = *old;
                Ok(())
            }
            EditOp::SetDue { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .due = old.clone();
                Ok(())
            }
            EditOp::SetStart { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .start = old.clone();
                Ok(())
            }
            EditOp::SetMilestone { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .milestone = *old;
                Ok(())
            }
            EditOp::SetDeps { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .deps = old.clone();
                Ok(())
            }
            EditOp::SetChecklist { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .checklist = old.clone();
                Ok(())
            }
            EditOp::SetTable { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .table = old.clone();
                Ok(())
            }
            EditOp::SetSpeakerNotes { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .speaker_notes = old.clone();
                Ok(())
            }
            EditOp::SetRuns { id, old, .. } => {
                let topic = self
                    .topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?;
                topic.runs = normalize_runs(old, topic.title.len());
                Ok(())
            }
            EditOp::SetIcons { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .icons = old.clone();
                Ok(())
            }
            EditOp::SetFormula { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .formula = old.clone();
                Ok(())
            }
            EditOp::SetImage { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .image = old.clone();
                Ok(())
            }
            EditOp::SetAttachments { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .attachments = old.clone();
                Ok(())
            }
            EditOp::AddRelationship { relationship } => {
                self.relationships
                    .retain(|element| element.id != relationship.id);
                Ok(())
            }
            EditOp::RemoveRelationship { relationship } => {
                if self
                    .relationships
                    .iter()
                    .all(|element| element.id != relationship.id)
                {
                    self.relationships.push(relationship.clone());
                }
                Ok(())
            }
            EditOp::AddBoundary { boundary } => {
                self.boundaries.retain(|element| element.id != boundary.id);
                Ok(())
            }
            EditOp::RemoveBoundary { boundary } => {
                if self
                    .boundaries
                    .iter()
                    .all(|element| element.id != boundary.id)
                {
                    self.boundaries.push(boundary.clone());
                }
                Ok(())
            }
            EditOp::AddSummary { summary } => {
                self.summaries.retain(|element| element.id != summary.id);
                Ok(())
            }
            EditOp::RemoveSummary { summary } => {
                if self
                    .summaries
                    .iter()
                    .all(|element| element.id != summary.id)
                {
                    self.summaries.push(summary.clone());
                }
                Ok(())
            }
            EditOp::SetRelationshipLabel { id, old, .. } => {
                self.relationship_mut(*id)?.label = old.clone();
                Ok(())
            }
            EditOp::SetRelationshipStyle { id, old, .. } => {
                self.relationship_mut(*id)?.style = old.clone();
                Ok(())
            }
            EditOp::SetBoundaryTitle { id, old, .. } => {
                self.boundary_mut(*id)?.title = old.clone();
                Ok(())
            }
            EditOp::SetSummaryTitle { id, old, .. } => {
                self.summary_mut(*id)?.title = old.clone();
                Ok(())
            }
            EditOp::SetDocumentStyle { old, .. } => {
                self.style = old.clone();
                Ok(())
            }
            EditOp::DeleteTopic {
                parent,
                index,
                subtree,
            } => {
                // 批量撤销时兄弟节点可能还没回来，位置按当前长度收敛
                let capacity = self
                    .topics
                    .get(parent)
                    .map(|topic| topic.children.len())
                    .unwrap_or(0);
                self.attach_snapshot(Some(*parent), (*index).min(capacity), subtree)
            }
            EditOp::SetTitle { id, old, .. } => {
                let topic = self
                    .topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?;
                topic.title = old.clone();
                topic.runs = normalize_runs(&topic.runs, topic.title.len());
                Ok(())
            }
            EditOp::SetCollapsed { id, old, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .collapsed = *old;
                Ok(())
            }
            EditOp::MoveTopic {
                id,
                from_parent,
                from_index,
                ..
            } => {
                self.unlink_from_parent(*id)?;
                let parent_topic = self
                    .topics
                    .get_mut(from_parent)
                    .ok_or(CoreError::UnknownTopic(*from_parent))?;
                let index = (*from_index).min(parent_topic.children.len());
                parent_topic.children.insert(index, *id);
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .parent = Some(*from_parent);
                Ok(())
            }
        }
    }
}
