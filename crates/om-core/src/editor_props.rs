//! 节点与文档的属性写入：标记、标签、超链接、优先级、进度、日期、备注、富文本、图标、公式、图片、附件，以及整篇文档外观。

use crate::*;

impl DocumentEditor {
    pub fn set_title(&mut self, id: TopicId, new: String) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .title
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetTitle { id, old, new })
    }

    /// 当前书签（按加入顺序）。
    pub fn bookmarks(&self) -> &[TopicId] {
        &self.document.bookmarks
    }

    /// 是否已收藏该节点。
    pub fn is_bookmarked(&self, id: TopicId) -> bool {
        self.document.bookmarks.contains(&id)
    }

    /// 切换书签（批10）：未收藏则追加到末尾，已收藏则移除；一次撤销。
    pub fn toggle_bookmark(&mut self, id: TopicId) -> Result<bool, CoreError> {
        if self.document.topic(id).is_none() {
            return Err(CoreError::UnknownTopic(id));
        }
        let old = self.document.bookmarks.clone();
        let mut new = old.clone();
        let added = if let Some(index) = new.iter().position(|slot| *slot == id) {
            new.remove(index);
            false
        } else {
            new.push(id);
            true
        };
        if old != new {
            self.execute(EditOp::SetBookmarks { old, new })?;
        }
        Ok(added)
    }

    /// 清空书签（删除节点后由调用方按需整理）。
    pub fn clear_bookmarks(&mut self) -> Result<(), CoreError> {
        let old = self.document.bookmarks.clone();
        if old.is_empty() {
            return Ok(());
        }
        self.execute(EditOp::SetBookmarks {
            old,
            new: Vec::new(),
        })
    }

    /// 丢弃指向已不存在节点的书签（打开老文件时用，不产生撤销帧）。
    pub fn prune_bookmarks(&mut self) {
        let alive: Vec<TopicId> = self
            .document
            .bookmarks
            .iter()
            .copied()
            .filter(|id| self.document.topic(*id).is_some())
            .collect();
        self.document.bookmarks = alive;
    }

    /// 全文替换（批10）：标题与备注中的关键字整体替换，合并成一次撤销。
    /// 标题有局部富文本档位时一并清空，避免偏移错位。
    pub fn replace_text(
        &mut self,
        needle: &str,
        replacement: &str,
    ) -> Result<ReplaceReport, CoreError> {
        if needle.is_empty() {
            return Ok(ReplaceReport::default());
        }
        let mut ops: Vec<EditOp> = Vec::new();
        let mut report = ReplaceReport::default();
        for topic in self.document.topics() {
            if topic.title.contains(needle) {
                report.titles += 1;
                ops.push(EditOp::SetTitle {
                    id: topic.id,
                    old: topic.title.clone(),
                    new: topic.title.replace(needle, replacement),
                });
                if !topic.runs.is_empty() {
                    ops.push(EditOp::SetRuns {
                        id: topic.id,
                        old: topic.runs.clone(),
                        new: Vec::new(),
                    });
                }
            }
            if topic.notes.contains(needle) {
                report.notes += 1;
                ops.push(EditOp::SetNotes {
                    id: topic.id,
                    old: topic.notes.clone(),
                    new: topic.notes.replace(needle, replacement),
                });
            }
            if topic.speaker_notes.contains(needle) {
                report.speaker += 1;
                ops.push(EditOp::SetSpeakerNotes {
                    id: topic.id,
                    old: topic.speaker_notes.clone(),
                    new: topic.speaker_notes.replace(needle, replacement),
                });
            }
            // 链接与标签（批32）：搜索一直命中这两块，替换补齐，避免「能搜到却改不掉」
            if let Some(link) = topic.hyperlink.as_deref() {
                if link.contains(needle) {
                    report.hyperlinks += 1;
                    ops.push(EditOp::SetHyperlink {
                        id: topic.id,
                        old: topic.hyperlink.clone(),
                        new: Some(link.replace(needle, replacement)),
                    });
                }
            }
            if topic.labels.iter().any(|label| label.contains(needle)) {
                report.labels += 1;
                ops.push(EditOp::SetLabels {
                    id: topic.id,
                    old: topic.labels.clone(),
                    new: topic
                        .labels
                        .iter()
                        .map(|label| label.replace(needle, replacement))
                        .collect(),
                });
            }
            if let Some(formula) = topic.formula.as_deref() {
                if formula.contains(needle) {
                    report.formulas += 1;
                    ops.push(EditOp::SetFormula {
                        id: topic.id,
                        old: topic.formula.clone(),
                        new: Some(formula.replace(needle, replacement)),
                    });
                }
            }
            // 清单与表格（批12/13）：文字里同样能搜到，替换时一起走同一次撤销
            if topic
                .checklist
                .iter()
                .any(|item| item.text.contains(needle))
            {
                report.checklists += 1;
                let new: Vec<CheckItem> = topic
                    .checklist
                    .iter()
                    .map(|item| CheckItem {
                        text: item.text.replace(needle, replacement),
                        done: item.done,
                    })
                    .collect();
                ops.push(EditOp::SetChecklist {
                    id: topic.id,
                    old: topic.checklist.clone(),
                    new,
                });
            }
            if let Some(table) = topic.table.as_ref() {
                if table
                    .rows
                    .iter()
                    .any(|row| row.iter().any(|cell| cell.contains(needle)))
                {
                    report.tables += 1;
                    let rows = table
                        .rows
                        .iter()
                        .map(|row| {
                            row.iter()
                                .map(|cell| cell.replace(needle, replacement))
                                .collect()
                        })
                        .collect();
                    ops.push(EditOp::SetTable {
                        id: topic.id,
                        old: topic.table.clone(),
                        new: Some(Table::new(rows)),
                    });
                }
            }
        }
        self.execute_batch(ops)?;
        Ok(report)
    }
    pub fn set_collapsed(&mut self, id: TopicId, new: bool) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .collapsed;
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetCollapsed { id, old, new })
    }

    /// 设置某个分支的布局覆盖；`None` 表示重新继承父级（M03-16）。
    pub fn set_layout(&mut self, id: TopicId, new: Option<LayoutKind>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .layout;
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetLayout { id, old, new })
    }

    /// 设置节点形状（M04-05）。
    pub fn set_shape(&mut self, id: TopicId, new: NodeShape) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .shape;
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetShape { id, old, new })
    }

    /// 节点样式覆盖（M04-01/03）；全默认值表示恢复主题默认。
    pub fn set_style(&mut self, id: TopicId, new: TopicStyle) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .style
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetStyle { id, old, new })
    }

    /// 备注（M06-03）；空串表示清除备注。
    pub fn set_notes(&mut self, id: TopicId, new: String) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .notes
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetNotes { id, old, new })
    }

    /// 标记集合（M06-04）。
    pub fn set_markers(&mut self, id: TopicId, new: Vec<String>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .markers
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetMarkers { id, old, new })
    }

    /// 标签集合（M06-05）。
    pub fn set_labels(&mut self, id: TopicId, new: Vec<String>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .labels
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetLabels { id, old, new })
    }

    /// 超链接（M06-06）；空字符串按「没有链接」处理，避免文件里留下空字段。
    pub fn set_hyperlink(&mut self, id: TopicId, new: Option<String>) -> Result<(), CoreError> {
        let new = new.filter(|value| !value.trim().is_empty());
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .hyperlink
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetHyperlink { id, old, new })
    }

    /// 任务优先级（批8）：钳制到 0..=3。
    pub fn set_priority(&mut self, id: TopicId, new: u8) -> Result<(), CoreError> {
        let new = new.min(3);
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .priority;
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetPriority { id, old, new })
    }

    /// 任务完成进度（批8）：钳制到 0..=100。
    pub fn set_progress(&mut self, id: TopicId, new: u8) -> Result<(), CoreError> {
        let new = new.min(100);
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .progress;
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetProgress { id, old, new })
    }

    /// 截止日期（批8）；空字符串按「无截止」处理。
    pub fn set_due(&mut self, id: TopicId, new: Option<String>) -> Result<(), CoreError> {
        let new = new.filter(|value| !value.trim().is_empty());
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .due
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetDue { id, old, new })
    }

    /// 开始日期（批8 甘特）；空字符串按「无开始」处理。
    pub fn set_start(&mut self, id: TopicId, new: Option<String>) -> Result<(), CoreError> {
        let new = new.filter(|value| !value.trim().is_empty());
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .start
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetStart { id, old, new })
    }

    /// 检查清单（批12）：整表替换；空文本的项目被丢掉，超长文本截断到 200 字。
    pub fn set_checklist(&mut self, id: TopicId, items: Vec<CheckItem>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .checklist
            .clone();
        let new: Vec<CheckItem> = items
            .into_iter()
            .filter_map(|mut item| {
                let text = item.text.trim().to_owned();
                if text.is_empty() {
                    return None;
                }
                item.text = text.chars().take(200).collect();
                Some(item)
            })
            .collect();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetChecklist { id, old, new })
    }

    /// 勾选/取消第 `index` 项；越界直接返回错误，不产生撤销帧。
    pub fn toggle_check_item(&mut self, id: TopicId, index: usize) -> Result<bool, CoreError> {
        let mut items = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .checklist
            .clone();
        let Some(item) = items.get_mut(index) else {
            return Err(CoreError::UnknownTopic(id));
        };
        item.done = !item.done;
        let done = item.done;
        self.set_checklist(id, items)?;
        Ok(done)
    }

    /// 读清单（渲染层与属性面板共用）。
    pub fn checklist(&self, id: TopicId) -> Vec<CheckItem> {
        self.document
            .topic(id)
            .map(|topic| topic.checklist.clone())
            .unwrap_or_default()
    }

    /// 里程碑开关（批11）：打开后甘特上只画一个菱形，不占工期。
    pub fn set_milestone(&mut self, id: TopicId, new: bool) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .milestone;
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetMilestone { id, old, new })
    }

    /// 前置依赖（批11）：整表替换。
    ///
    /// 会挡掉三类脏值：未知节点、指向自己、会形成环的依赖；重复项也一并去掉。
    /// 校验是"尽力而为"的——被挡下的条目静默丢弃，剩下的照常生效。
    pub fn set_dependencies(&mut self, id: TopicId, deps: Vec<TopicId>) -> Result<(), CoreError> {
        if self.document.topic(id).is_none() {
            return Err(CoreError::UnknownTopic(id));
        }
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .deps
            .clone();
        let kept = self.sanitized_dependencies(id, &deps);
        if old == kept {
            return Ok(());
        }
        self.execute(EditOp::SetDeps { id, old, new: kept })
    }

    /// 依赖清洗：去掉未知节点、自我指涉、重复项与会成环的条目。
    ///
    /// 单独暴露是因为应用层要把依赖和优先级/进度合并进同一批撤销，
    /// 得先拿到"清洗后的结果"再自己拼 `EditOp`。
    pub fn sanitized_dependencies(&self, id: TopicId, deps: &[TopicId]) -> Vec<TopicId> {
        let mut kept: Vec<TopicId> = Vec::new();
        for dep in deps {
            if *dep == id || kept.contains(dep) || self.document.topic(*dep).is_none() {
                continue;
            }
            // dep 自己或它的前驱里若已经能走到 id，就说明加了会成环
            if self.reaches(*dep, id) {
                continue;
            }
            kept.push(*dep);
        }
        kept
    }

    /// 加一条前驱；已在列表里或会成环时返回 false。
    pub fn add_dependency(&mut self, id: TopicId, dep: TopicId) -> Result<bool, CoreError> {
        let mut deps = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .deps
            .clone();
        if deps.contains(&dep) {
            return Ok(false);
        }
        deps.push(dep);
        let before = deps.len();
        self.set_dependencies(id, deps)?;
        Ok(self
            .document
            .topic(id)
            .map(|topic| topic.deps.len() > before - 1)
            .unwrap_or(false))
    }

    /// 去掉一条前驱。
    pub fn remove_dependency(&mut self, id: TopicId, dep: TopicId) -> Result<bool, CoreError> {
        let mut deps = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .deps
            .clone();
        let before = deps.len();
        deps.retain(|value| *value != dep);
        if deps.len() == before {
            return Ok(false);
        }
        self.set_dependencies(id, deps)?;
        Ok(true)
    }

    /// 已有前驱列表（只读快照，直接复制给 UI）。
    pub fn dependencies(&self, id: TopicId) -> Vec<TopicId> {
        self.document
            .topic(id)
            .map(|topic| topic.deps.clone())
            .unwrap_or_default()
    }

    /// 从 `from` 沿前驱往上走，能否走到 `target`——用于环检测。
    fn reaches(&self, from: TopicId, target: TopicId) -> bool {
        let mut stack = vec![from];
        let mut visited = Vec::new();
        while let Some(id) = stack.pop() {
            if id == target {
                return true;
            }
            if visited.contains(&id) {
                continue;
            }
            visited.push(id);
            if let Some(topic) = self.document.topic(id) {
                for dep in &topic.deps {
                    stack.push(*dep);
                }
            }
        }
        false
    }

    /// 演说备注（批8）：演示模式下逐页展示的讲稿，空白按清除处理。
    pub fn set_speaker_notes(
        &mut self,
        id: TopicId,
        new: impl Into<String>,
    ) -> Result<(), CoreError> {
        let new = new.into();
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .speaker_notes
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetSpeakerNotes { id, old, new })
    }

    /// 标题的富文本区间（M13-02）；越界或空样式的区间会被丢弃。
    pub fn set_runs(&mut self, id: TopicId, new: Vec<TextRun>) -> Result<(), CoreError> {
        let topic = self.document.topic(id).ok_or(CoreError::UnknownTopic(id))?;
        let old = topic.runs.clone();
        let new = normalize_runs(&new, topic.title.len());
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetRuns { id, old, new })
    }

    /// 节点图标（M13-01）：未知键保留在文件里，只是渲染成兜底圆点。
    pub fn set_icons(&mut self, id: TopicId, new: Vec<String>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .icons
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetIcons { id, old, new })
    }

    /// 公式（M13-03）；空白字符串按「没有公式」处理。
    pub fn set_formula(&mut self, id: TopicId, new: Option<String>) -> Result<(), CoreError> {
        let new = new.filter(|value| !value.trim().is_empty());
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .formula
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetFormula { id, old, new })
    }

    /// 内嵌图片（M13-04）；None 表示移除。
    pub fn set_image(&mut self, id: TopicId, new: Option<BinaryAsset>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .image
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetImage { id, old, new })
    }

    /// 内嵌附件集合（M13-04）。
    pub fn set_attachments(&mut self, id: TopicId, new: Vec<BinaryAsset>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .attachments
            .clone();
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetAttachments { id, old, new })
    }

    /// 表格（批13）：整表替换。空表（没有行或没有列）等价于把表格摘掉，
    /// 单元格同样修剪两侧空白并截断；与现值相同时不产生撤销帧。
    pub fn set_table(&mut self, id: TopicId, table: Option<Table>) -> Result<(), CoreError> {
        let old = self
            .document
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?
            .table
            .clone();
        let new = table.and_then(|table| {
            let rows: Vec<Vec<String>> = table
                .rows
                .into_iter()
                .take(Table::MAX_ROWS)
                .map(|row| {
                    row.into_iter()
                        .take(Table::MAX_COLS)
                        .map(|cell| cell.trim().chars().take(Table::MAX_CELL).collect())
                        .collect()
                })
                .filter(|row: &Vec<String>| !row.iter().all(|cell| cell.is_empty()))
                .collect();
            let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
            if cols == 0 {
                return None;
            }
            let mut rows = rows;
            for row in &mut rows {
                while row.len() < cols {
                    row.push(String::new());
                }
            }
            Some(Table::new(rows))
        });
        if old == new {
            return Ok(());
        }
        self.execute(EditOp::SetTable { id, old, new })
    }

    /// 读表格（渲染层与属性面板共用）。
    pub fn table(&self, id: TopicId) -> Option<Table> {
        self.document
            .topic(id)
            .and_then(|topic| topic.table.clone())
    }
}
