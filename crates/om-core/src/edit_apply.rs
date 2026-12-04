//! 编辑操作的正向实现：把一条 `EditOp` 落到文档上。

use super::*;

impl Document {
    pub fn apply(&mut self, op: &EditOp) -> Result<(), CoreError> {
        match op {
            EditOp::InsertTopic {
                parent,
                index,
                subtree,
            } => self.attach_snapshot(Some(*parent), *index, subtree),
            EditOp::InsertFloating { subtree } => self.attach_snapshot(None, 0, subtree),
            EditOp::DeleteFloating { subtree } => {
                self.detach_floating(subtree.id)?;
                Ok(())
            }
            EditOp::SetPosition { id, new, .. } => {
                if !self.is_floating(*id) {
                    return Err(CoreError::InvalidMove(*id));
                }
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .position = Some(*new);
                Ok(())
            }
            EditOp::SetLayout { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .layout = *new;
                Ok(())
            }
            EditOp::SetShape { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .shape = *new;
                Ok(())
            }
            EditOp::SetStyle { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .style = new.clone();
                Ok(())
            }
            EditOp::SetBookmarks { new, .. } => {
                self.bookmarks = new.clone();
                Ok(())
            }
            EditOp::SetNotes { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .notes = new.clone();
                Ok(())
            }
            EditOp::SetMarkers { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .markers = new.clone();
                Ok(())
            }
            EditOp::SetLabels { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .labels = new.clone();
                Ok(())
            }
            EditOp::SetHyperlink { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .hyperlink = new.clone();
                Ok(())
            }
            EditOp::SetPriority { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .priority = *new;
                Ok(())
            }
            EditOp::SetProgress { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .progress = *new;
                Ok(())
            }
            EditOp::SetDue { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .due = new.clone();
                Ok(())
            }
            EditOp::SetStart { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .start = new.clone();
                Ok(())
            }
            EditOp::SetMilestone { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .milestone = *new;
                Ok(())
            }
            EditOp::SetDeps { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .deps = new.clone();
                Ok(())
            }
            EditOp::SetChecklist { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .checklist = new.clone();
                Ok(())
            }
            EditOp::SetTable { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .table = new.clone();
                Ok(())
            }
            EditOp::SetSpeakerNotes { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .speaker_notes = new.clone();
                Ok(())
            }
            EditOp::SetRuns { id, new, .. } => {
                let topic = self
                    .topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?;
                topic.runs = normalize_runs(new, topic.title.len());
                Ok(())
            }
            EditOp::SetIcons { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .icons = new.clone();
                Ok(())
            }
            EditOp::SetFormula { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .formula = new.clone();
                Ok(())
            }
            EditOp::SetImage { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .image = new.clone();
                Ok(())
            }
            EditOp::SetAttachments { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .attachments = new.clone();
                Ok(())
            }
            EditOp::AddRelationship { relationship } => {
                if self
                    .relationships
                    .iter()
                    .all(|element| element.id != relationship.id)
                {
                    self.next_element_id = self.next_element_id.max(relationship.id.0 + 1);
                    self.relationships.push(relationship.clone());
                }
                Ok(())
            }
            EditOp::RemoveRelationship { relationship } => {
                self.relationships
                    .retain(|element| element.id != relationship.id);
                Ok(())
            }
            EditOp::AddBoundary { boundary } => {
                if self
                    .boundaries
                    .iter()
                    .all(|element| element.id != boundary.id)
                {
                    self.next_element_id = self.next_element_id.max(boundary.id.0 + 1);
                    self.boundaries.push(boundary.clone());
                }
                Ok(())
            }
            EditOp::RemoveBoundary { boundary } => {
                self.boundaries.retain(|element| element.id != boundary.id);
                Ok(())
            }
            EditOp::AddSummary { summary } => {
                if self
                    .summaries
                    .iter()
                    .all(|element| element.id != summary.id)
                {
                    self.next_element_id = self.next_element_id.max(summary.id.0 + 1);
                    self.summaries.push(summary.clone());
                }
                Ok(())
            }
            EditOp::RemoveSummary { summary } => {
                self.summaries.retain(|element| element.id != summary.id);
                Ok(())
            }
            EditOp::SetRelationshipLabel { id, new, .. } => {
                self.relationship_mut(*id)?.label = new.clone();
                Ok(())
            }
            EditOp::SetRelationshipStyle { id, new, .. } => {
                self.relationship_mut(*id)?.style = new.clone();
                Ok(())
            }
            EditOp::SetBoundaryTitle { id, new, .. } => {
                self.boundary_mut(*id)?.title = new.clone();
                Ok(())
            }
            EditOp::SetSummaryTitle { id, new, .. } => {
                self.summary_mut(*id)?.title = new.clone();
                Ok(())
            }
            EditOp::SetDocumentStyle { new, .. } => {
                self.style = new.clone();
                Ok(())
            }
            EditOp::DeleteTopic { subtree, .. } => {
                self.unlink_from_parent(subtree.id)?;
                self.detach_subtree(subtree.id)?;
                Ok(())
            }
            EditOp::SetTitle { id, new, .. } => {
                let topic = self
                    .topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?;
                topic.title = new.clone();
                // 标题变短后旧的富文本区间可能越界，按新长度裁掉
                topic.runs = normalize_runs(&topic.runs, topic.title.len());
                Ok(())
            }
            EditOp::SetCollapsed { id, new, .. } => {
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .collapsed = *new;
                Ok(())
            }
            EditOp::MoveTopic {
                id,
                to_parent,
                to_index,
                ..
            } => {
                if self.is_self_or_descendant(*to_parent, *id)? {
                    return Err(CoreError::InvalidMove(*id));
                }
                self.unlink_from_parent(*id)?;
                let parent_topic = self
                    .topics
                    .get_mut(to_parent)
                    .ok_or(CoreError::UnknownTopic(*to_parent))?;
                let index = (*to_index).min(parent_topic.children.len());
                parent_topic.children.insert(index, *id);
                self.topics
                    .get_mut(id)
                    .ok_or(CoreError::UnknownTopic(*id))?
                    .parent = Some(*to_parent);
                Ok(())
            }
        }
    }
}
