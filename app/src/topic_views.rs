//! 派生视图：筛选、聚焦、可见集合、演示顺序、大纲行、统计与整图布局。

use super::*;

impl MindMapApp {
    /// 当前筛选条件；None 表示不筛选（M10-03）。
    pub fn filter(&self) -> Option<&NodeFilter> {
        self.filter.as_ref()
    }

    /// 设置筛选条件；标记与标签都为空即取消筛选。
    pub fn set_filter(&mut self, marker: Option<String>, label: Option<String>) {
        let marker = marker.filter(|value| !value.trim().is_empty());
        let label = label.filter(|value| !value.trim().is_empty());
        self.filter = if marker.is_none() && label.is_none() {
            None
        } else {
            Some(NodeFilter { marker, label })
        };
        self.bump_view_epoch();
    }

    /// 当前聚焦的节点（M10-04）。
    pub fn focus(&self) -> Option<TopicId> {
        self.focus
    }

    /// 聚焦某个分支；`None` 退出聚焦模式。
    pub fn set_focus(&mut self, id: Option<TopicId>) -> Result<(), CoreError> {
        if let Some(id) = id {
            self.document()
                .topic(id)
                .ok_or(CoreError::UnknownTopic(id))?;
        }
        self.focus = id;
        self.bump_view_epoch();
        Ok(())
    }

    /// 文档里出现过的标记键，供筛选面板列出。
    pub fn available_markers(&self) -> Vec<String> {
        let mut out = Vec::new();
        for topic in self.document().topics() {
            for marker in &topic.markers {
                if !out.contains(marker) {
                    out.push(marker.clone());
                }
            }
        }
        out.sort();
        out
    }

    /// 文档里出现过的标签。
    pub fn available_labels(&self) -> Vec<String> {
        let mut out = Vec::new();
        for topic in self.document().topics() {
            for label in &topic.labels {
                if !out.contains(label) {
                    out.push(label.clone());
                }
            }
        }
        out.sort();
        out
    }

    /// 节点是否命中筛选；标记与标签同时设置时需要都满足。
    fn matches_filter(&self, topic: &om_core::Topic, filter: &NodeFilter) -> bool {
        let marker_hit = match &filter.marker {
            Some(marker) => topic.markers.iter().any(|item| item == marker),
            None => true,
        };
        let label_hit = match &filter.label {
            Some(label) => topic.labels.iter().any(|item| item == label),
            None => true,
        };
        marker_hit && label_hit
    }

    fn collect_subtree(&self, id: TopicId, out: &mut BTreeSet<TopicId>) {
        let Some(topic) = self.document().topic(id) else {
            return;
        };
        out.insert(id);
        for child in &topic.children {
            self.collect_subtree(*child, out);
        }
    }

    /// 当前可见节点集合；None 表示整图都显示。
    pub fn visible_topics(&self) -> Option<BTreeSet<TopicId>> {
        if self.filter.is_none() && self.focus.is_none() {
            return None;
        }
        let document = self.document();
        let mut keep = BTreeSet::new();
        if let Some(focus) = self.focus {
            self.collect_subtree(focus, &mut keep);
            // 祖先链一起保留，聚焦分支仍挂在树上
            let mut current = document.topic(focus).and_then(|topic| topic.parent);
            while let Some(id) = current {
                keep.insert(id);
                current = document.topic(id).and_then(|topic| topic.parent);
            }
        }
        if let Some(filter) = &self.filter {
            let mut filtered = BTreeSet::new();
            for topic in document.topics() {
                if !self.matches_filter(topic, filter) {
                    continue;
                }
                let mut current = Some(topic.id);
                while let Some(id) = current {
                    filtered.insert(id);
                    current = document.topic(id).and_then(|node| node.parent);
                }
            }
            keep = if self.focus.is_some() {
                keep.intersection(&filtered).copied().collect()
            } else {
                filtered
            };
        }
        Some(keep)
    }

    /// 演示顺序（M09-01）：广度优先展开，折叠节点的子节点不参与；
    /// 自由主题排在最后。
    pub fn presentation_order(&self) -> Vec<TopicId> {
        let document = self.document();
        let mut order = Vec::new();
        let mut queue = std::collections::VecDeque::from([document.root()]);
        while let Some(id) = queue.pop_front() {
            let Some(topic) = document.topic(id) else {
                continue;
            };
            order.push(id);
            if topic.collapsed {
                continue;
            }
            for child in &topic.children {
                queue.push_back(*child);
            }
        }
        for topic in document.floating_roots() {
            order.push(topic.id);
        }
        order
    }

    /// 表格/甘特视图取行：文档内容号没变就复用上一份（20k 文档每帧重建要重分配两万个标题）
    pub fn tree_rows_cached(&mut self) -> std::rc::Rc<Vec<TreeRow>> {
        let revision = self.documents.revision();
        if let Some((cached, rows)) = &self.tree_rows_cache {
            if *cached == revision {
                return std::rc::Rc::clone(rows);
            }
        }
        let rows = std::rc::Rc::new(self.tree_rows());
        self.tree_rows_cache = Some((revision, std::rc::Rc::clone(&rows)));
        rows
    }

    /// 树形表格视图的数据（批8）：深度优先、折叠节点的子节点不展开，自由主题排在最后。
    pub fn tree_rows(&self) -> Vec<TreeRow> {
        let document = self.document();
        let mut rows = Vec::new();
        let mut stack = vec![(document.root(), 0usize)];
        while let Some((id, depth)) = stack.pop() {
            let Some(topic) = document.topic(id) else {
                continue;
            };
            rows.push(TreeRow {
                id,
                depth,
                title: topic.title.clone(),
                priority: topic.priority,
                progress: topic.progress,
                due: topic.due.clone(),
                start: topic.start.clone(),
                milestone: topic.milestone,
                deps: topic.deps.clone(),
                labels: topic.labels.clone(),
                has_children: !topic.children.is_empty(),
                collapsed: topic.collapsed,
                floating: false,
            });
            if topic.collapsed {
                continue;
            }
            for child in topic.children.iter().rev() {
                stack.push((*child, depth + 1));
            }
        }
        for topic in document.floating_roots() {
            rows.push(TreeRow {
                id: topic.id,
                depth: 0,
                title: topic.title.clone(),
                priority: topic.priority,
                progress: topic.progress,
                due: topic.due.clone(),
                start: topic.start.clone(),
                milestone: topic.milestone,
                deps: topic.deps.clone(),
                labels: topic.labels.clone(),
                has_children: !topic.children.is_empty(),
                collapsed: topic.collapsed,
                floating: true,
            });
        }
        rows
    }

    /// 导出范围对应的节点集合；None 表示整图（M08-07）。
    pub fn export_topics(&self, scope: ExportScope) -> Option<BTreeSet<TopicId>> {
        match scope {
            ExportScope::Whole => None,
            ExportScope::Branch => {
                let mut keep = BTreeSet::new();
                self.collect_subtree(self.selected(), &mut keep);
                Some(keep)
            }
            ExportScope::Selection => Some(self.selection().into_iter().collect()),
        }
    }

    /// 统计信息（M10-05）：节点数、最大层级、标题与备注字数。
    /// 结果按内容号缓存：视图面板每帧都会取，20k 文档不必每帧重扫一遍。
    pub fn stats(&self) -> DocStats {
        let revision = self.documents.revision();
        if let Some((cached, stats)) = *self.stats_cache.borrow() {
            if cached == revision {
                return stats;
            }
        }
        let document = self.document();
        let mut stats = DocStats {
            nodes: document.topic_count(),
            ..DocStats::default()
        };
        for topic in document.topics() {
            stats.chars += topic.title.chars().count() + topic.notes.chars().count();
            stats.depth = stats.depth.max(document.depth(topic.id).unwrap_or(1));
            if !topic.checklist.is_empty() {
                stats.checklists += 1;
                stats.checklist_items += topic.checklist.len();
                stats.checklist_done += topic.checklist.iter().filter(|item| item.done).count();
            }
            if topic.table.as_ref().is_some_and(|table| !table.is_empty()) {
                stats.tables += 1;
            }
            stats.attachments += topic.attachments.len();
            stats.attachment_bytes += topic
                .attachments
                .iter()
                .map(|asset| asset.byte_len())
                .sum::<usize>();
            if topic.image.as_ref().is_some_and(|image| image.is_image()) {
                stats.images += 1;
            }
        }
        *self.stats_cache.borrow_mut() = Some((revision, stats));
        stats
    }

    pub fn layout(&mut self) -> Result<Layout, CoreError> {
        self.commit_edit()?;
        self.prime_layout_cache();
        let document = self.documents.document();
        let text = &mut self.text;
        // 走带缓存的入口：只有内容变过的分支才重新测量文字
        Ok(om_layout::layout_cached(
            document,
            text,
            self.layout_config,
            self.layout_kind,
            &mut self.layout_cache,
        ))
    }

    /// 冷启动的大文档：把一级分支的测量按核数切到多线程，再并回主缓存。
    ///
    /// 主引擎按字体快照给每个线程各建一份，量出来的尺寸与主线程一致（同一份字体库、
    /// 同一套 metrics），所以并回缓存后主线程只会重测根节点。缓存已有分支时说明
    /// 这不是冷启动，直接跳过——增量编辑本来就不需要重测全图。
    fn prime_layout_cache(&mut self) {
        if self.layout_cache.block_count() > 0 {
            return;
        }
        if matches!(
            self.layout_kind,
            LayoutKind::Fishbone | LayoutKind::TimelineHorizontal | LayoutKind::TimelineVertical
        ) {
            return;
        }
        let document = self.documents.document();
        if document.topic_count() < PARALLEL_MEASURE_MIN_TOPICS {
            return;
        }
        let branches = document
            .topic(document.root())
            .map(|root| root.children.clone())
            .unwrap_or_default();
        let workers = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1)
            .min(PARALLEL_MEASURE_WORKERS)
            .min(branches.len());
        if workers < 2 {
            return;
        }
        let kind = self.layout_kind;
        let config = self.layout_config;
        let snapshot = self.text.font_snapshot();
        let chunk = branches.len().div_ceil(workers);
        let caches: Vec<om_layout::LayoutCache> = std::thread::scope(|scope| {
            let mut handles = Vec::new();
            for slice in branches.chunks(chunk) {
                let snapshot = snapshot.clone();
                let document = &*document;
                handles.push(scope.spawn(move || {
                    let mut text = TextEngine::from_snapshot(snapshot);
                    let mut cache = om_layout::LayoutCache::new();
                    for branch in slice {
                        om_layout::prime_branch_block(
                            document, &mut text, config, kind, *branch, &mut cache,
                        );
                    }
                    cache
                }));
            }
            handles
                .into_iter()
                .filter_map(|handle| handle.join().ok())
                .collect()
        });
        for cache in caches {
            self.layout_cache.absorb(cache);
        }
    }
}

impl MindMapApp {
    /// 到期提醒（批10）：返回 `(节点, 标题, 截止日期, 是否已过期)`；
    /// 只看未来 `horizon_days` 天内和已过期的、且进度未到 100 的任务。
    pub fn due_items(
        &self,
        today: &str,
        horizon_days: i64,
    ) -> Vec<(TopicId, String, String, bool)> {
        let horizon = shift_date(today, horizon_days);
        let mut rows = Vec::new();
        for topic in self.documents.document().topics() {
            let Some(due) = topic.due.as_deref().filter(|value| !value.is_empty()) else {
                continue;
            };
            if topic.progress >= 100 {
                continue;
            }
            let normalized = due.trim();
            if normalized.len() < 10 {
                continue;
            }
            let overdue = &normalized[..10] < today;
            let due_soon = &normalized[..10] <= horizon.as_str();
            if overdue || due_soon {
                rows.push((
                    topic.id,
                    topic.title.clone(),
                    normalized.to_owned(),
                    overdue,
                ));
            }
        }
        rows.sort_by(|left, right| left.2.cmp(&right.2));
        rows
    }
}

/// 在 `YYYY-MM-DD` 上加减天数；解析失败时原样返回。
fn shift_date(date: &str, days: i64) -> String {
    if date.len() < 10 {
        return date.to_owned();
    }
    let year: i32 = date[0..4].parse().ok().unwrap_or(1970);
    let month: u32 = date[5..7].parse().ok().unwrap_or(1);
    let day: u32 = date[8..10].parse().ok().unwrap_or(1);
    let total = crate::paths::days_from_civil(year, month, day) + days;
    let (cy, cm, cd) = crate::paths::civil_from_days(total);
    format!("{cy:04}-{cm:02}-{cd:02}")
}

#[cfg(test)]
mod stats_tests {
    use crate::MindMapApp;
    use om_core::{CheckItem, DocumentEditor, Table};

    #[test]
    fn stats_count_checklists_tables_and_done_items() {
        let mut editor = DocumentEditor::new("根");
        let root = editor.document().root();
        let task = editor.insert_topic(root, "任务").unwrap();
        editor
            .set_checklist(
                task,
                vec![
                    CheckItem {
                        text: "一".to_owned(),
                        done: true,
                    },
                    CheckItem {
                        text: "二".to_owned(),
                        done: false,
                    },
                    CheckItem {
                        text: "三".to_owned(),
                        done: true,
                    },
                ],
            )
            .unwrap();
        let grid = editor.insert_topic(root, "表格").unwrap();
        editor
            .set_table(grid, Some(Table::parse_tsv("a|b\nc|d")))
            .unwrap();
        // 空表格不计入
        editor
            .set_table(root, Some(Table::parse_tsv("   \n")))
            .unwrap();
        let app = MindMapApp::from_document(editor.document().clone());
        let stats = app.stats();
        assert_eq!(stats.nodes, 3);
        assert_eq!(stats.checklists, 1);
        assert_eq!(stats.checklist_items, 3);
        assert_eq!(stats.checklist_done, 2);
        assert_eq!(stats.tables, 1);
        // 内容号没变时直接命中缓存；改一次文档后缓存失效并重算
        assert_eq!(app.stats(), stats);
        let mut app = app;
        let root = app.document().root();
        app.insert_child(root).unwrap();
        assert_eq!(app.stats().nodes, 4);
    }
}
