//! 样式与版式：整图布局、分支版式、形状、文档样式、单选样式与节点元信息。

use super::*;

impl MindMapApp {
    pub fn layout_kind(&self) -> LayoutKind {
        self.layout_kind
    }

    /// 当前排版参数；窗口层把整份文档的排版挪到后台线程时要用同一份配置。
    pub fn layout_config(&self) -> om_layout::LayoutConfig {
        self.layout_config
    }

    /// 切换布局骨架；只影响下一次排版，不改动文档内容。
    pub fn set_layout_kind(&mut self, kind: LayoutKind) {
        if self.layout_kind != kind {
            self.layout_kind = kind;
            self.bump_view_epoch();
        }
    }

    /// 视图侧换号：筛选、聚焦、骨架这类"不改文档但改几何"的操作都走它。
    pub fn bump_view_epoch(&mut self) {
        self.view_epoch = self.view_epoch.wrapping_add(1);
    }

    /// 当前视图编号，配合文档版本号判断排版是否还能沿用。
    pub fn view_epoch(&self) -> u64 {
        self.view_epoch
    }

    /// 给某个分支设置独立的布局骨架；`None` 表示重新继承父级（M03-16）。
    pub fn set_branch_layout(
        &mut self,
        id: TopicId,
        layout: Option<LayoutKind>,
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        self.documents.set_layout(id, layout)?;
        self.dirty = true;
        self.bump_view_epoch();
        Ok(())
    }

    /// 读取某个分支的布局覆盖，菜单勾选状态用。
    pub fn branch_layout(&self, id: TopicId) -> Option<LayoutKind> {
        self.document().topic(id).and_then(|topic| topic.layout)
    }

    /// 读取节点形状，菜单勾选状态用。
    pub fn shape(&self, id: TopicId) -> NodeShape {
        self.document()
            .topic(id)
            .map(|topic| topic.shape)
            .unwrap_or_default()
    }

    /// 把选中节点（含多选）改成同一种形状，多条修改合并成一次撤销。
    pub fn set_shape_of_selection(&mut self, shape: NodeShape) -> Result<(), CoreError> {
        self.commit_edit()?;
        let mut ops = Vec::new();
        for id in self.selection() {
            let old = self.shape(id);
            if old != shape {
                ops.push(EditOp::SetShape {
                    id,
                    old,
                    new: shape,
                });
            }
        }
        if ops.is_empty() {
            return Ok(());
        }
        self.documents.execute_batch(ops)?;
        self.dirty = true;
        Ok(())
    }

    /// 读取文档外观（外观面板初始化 / 撤销后回读用）。
    pub fn document_style(&self) -> &DocumentStyle {
        self.document().style()
    }

    /// 整体替换文档外观（节点 / 连线 / 背景），一次进撤销栈。
    pub fn set_document_style(&mut self, style: DocumentStyle) -> Result<(), CoreError> {
        self.commit_edit()?;
        self.documents.set_document_style(style)?;
        self.dirty = true;
        Ok(())
    }

    /// 外观预览：即时生效但不进撤销栈（滑块拖动过程用）。
    pub fn preview_document_style(&mut self, style: DocumentStyle) {
        self.documents.preview_document_style(style);
        self.dirty = true;
    }

    /// 拖动结束：把这一整段预览合并成一条撤销。
    pub fn commit_document_style_since(&mut self, origin: DocumentStyle) {
        self.documents.commit_document_style_since(origin);
        self.dirty = true;
    }

    /// 读取节点元信息（M06）；节点不存在时返回空值。
    pub fn node_meta(&self, id: TopicId) -> NodeMeta {
        self.document()
            .topic(id)
            .map(|topic| NodeMeta {
                notes: topic.notes.clone(),
                markers: topic.markers.clone(),
                labels: topic.labels.clone(),
                hyperlink: topic.hyperlink.clone(),
                speaker_notes: topic.speaker_notes.clone(),
                checklist: topic.checklist.clone(),
                table: topic.table.clone(),
            })
            .unwrap_or_default()
    }

    /// 写入节点元信息；多项修改合并成一次撤销，脏标记只置一次（M06）。
    pub fn set_node_meta(&mut self, id: TopicId, meta: NodeMeta) -> Result<(), CoreError> {
        self.commit_edit()?;
        self.document()
            .topic(id)
            .ok_or(CoreError::UnknownTopic(id))?;
        let old = self.node_meta(id);
        let hyperlink = meta
            .hyperlink
            .filter(|value| !value.trim().is_empty())
            .map(|value| value.trim().to_owned());
        let mut ops = Vec::new();
        if old.notes != meta.notes {
            ops.push(EditOp::SetNotes {
                id,
                old: old.notes,
                new: meta.notes,
            });
        }
        if old.markers != meta.markers {
            ops.push(EditOp::SetMarkers {
                id,
                old: old.markers,
                new: meta.markers,
            });
        }
        if old.labels != meta.labels {
            ops.push(EditOp::SetLabels {
                id,
                old: old.labels,
                new: meta.labels,
            });
        }
        if old.hyperlink != hyperlink {
            ops.push(EditOp::SetHyperlink {
                id,
                old: old.hyperlink,
                new: hyperlink,
            });
        }
        if old.speaker_notes != meta.speaker_notes {
            ops.push(EditOp::SetSpeakerNotes {
                id,
                old: old.speaker_notes,
                new: meta.speaker_notes,
            });
        }
        // 清单也合进同一批撤销：一次"应用"只留一个撤销帧
        let checklist: Vec<om_core::CheckItem> = meta
            .checklist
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
        if old.checklist != checklist {
            ops.push(EditOp::SetChecklist {
                id,
                old: old.checklist,
                new: checklist,
            });
        }
        if old.table != meta.table {
            ops.push(EditOp::SetTable {
                id,
                old: old.table,
                new: meta.table,
            });
        }
        if ops.is_empty() {
            return Ok(());
        }
        self.documents.execute_batch(ops)?;
        self.dirty = true;
        Ok(())
    }

    /// 写入节点样式：多个选中节点合并成一次撤销（M04-01/03）。
    fn update_style_for_selection(
        &mut self,
        update: impl Fn(&mut om_core::TopicStyle),
    ) -> Result<(), CoreError> {
        self.commit_edit()?;
        let ids = self.selection();
        let mut ops = Vec::new();
        for id in ids {
            let old = self
                .document()
                .topic(id)
                .ok_or(CoreError::UnknownTopic(id))?
                .style
                .clone();
            let mut new = old.clone();
            update(&mut new);
            if new != old {
                ops.push(EditOp::SetStyle { id, old, new });
            }
        }
        if ops.is_empty() {
            return Ok(());
        }
        self.documents.execute_batch(ops)?;
        self.dirty = true;
        Ok(())
    }

    /// 设置选中节点填充色（M04-01）；None 恢复主题默认。
    pub fn set_fill_for_selection(&mut self, fill: Option<String>) -> Result<(), CoreError> {
        self.update_style_for_selection(move |style| style.fill = fill.clone())
    }

    /// 设置选中节点渐变终点色（批9）；None 恢复纯色。
    pub fn set_gradient_for_selection(
        &mut self,
        gradient: Option<String>,
    ) -> Result<(), CoreError> {
        self.update_style_for_selection(move |style| style.gradient = gradient.clone())
    }

    /// 设置选中节点文字色（M04-03）。
    pub fn set_text_color_for_selection(&mut self, text: Option<String>) -> Result<(), CoreError> {
        self.update_style_for_selection(move |style| style.text = text.clone())
    }

    /// 设置选中节点字号倍率（M04-03）；None 恢复主题默认。
    pub fn set_font_scale_for_selection(&mut self, scale: Option<f32>) -> Result<(), CoreError> {
        self.update_style_for_selection(move |style| style.font_scale = scale)
    }

    /// 读取选中节点的样式（取第一个，多选时用于菜单勾选状态）。
    pub fn selected_style(&self) -> om_core::TopicStyle {
        self.document()
            .topic(self.selected())
            .map(|topic| topic.style.clone())
            .unwrap_or_default()
    }
}

impl MindMapApp {
    /// 取某个节点的格式刷快照（形状 + 样式覆盖 + 图标）。
    pub fn format_brush_of(&self, id: TopicId) -> Option<FormatBrush> {
        self.document().topic(id).map(|topic| FormatBrush {
            shape: topic.shape,
            style: topic.style.clone(),
            icons: topic.icons.clone(),
        })
    }

    /// 把一份格式刷快照套到目标节点上；返回真正发生改动的节点数。
    ///
    /// 形状、样式、图标三类改动合并成一次撤销，撤销一次全部回退。
    pub fn paint_format(
        &mut self,
        targets: &[TopicId],
        brush: &FormatBrush,
        scope: FormatScope,
    ) -> Result<usize, CoreError> {
        if targets.is_empty() {
            return Ok(0);
        }
        self.commit_edit()?;
        let mut ops = Vec::new();
        let mut changed = 0;
        for id in targets {
            let Some(topic) = self.document().topic(*id) else {
                continue;
            };
            let (old_shape, old_style, old_icons) =
                (topic.shape, topic.style.clone(), topic.icons.clone());
            let mut touched = false;
            if scope == FormatScope::All && old_shape != brush.shape {
                ops.push(EditOp::SetShape {
                    id: *id,
                    old: old_shape,
                    new: brush.shape,
                });
                touched = true;
            }
            // 只刷文字时，形状/填充/图标原样保留，只取源节点的文字色与字号倍率
            let wanted_style = match scope {
                FormatScope::All => brush.style.clone(),
                FormatScope::Text => om_core::TopicStyle {
                    text: brush.style.text.clone(),
                    font_scale: brush.style.font_scale,
                    ..old_style.clone()
                },
            };
            if old_style != wanted_style {
                ops.push(EditOp::SetStyle {
                    id: *id,
                    old: old_style,
                    new: wanted_style,
                });
                touched = true;
            }
            if scope == FormatScope::All && old_icons != brush.icons {
                ops.push(EditOp::SetIcons {
                    id: *id,
                    old: old_icons,
                    new: brush.icons.clone(),
                });
                touched = true;
            }
            if touched {
                changed += 1;
            }
        }
        if ops.is_empty() {
            return Ok(0);
        }
        self.documents.execute_batch(ops)?;
        self.dirty = true;
        Ok(changed)
    }
}
