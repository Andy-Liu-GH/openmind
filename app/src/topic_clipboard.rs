use super::*;

impl MindMapApp {
    pub fn copy_selection(&mut self) -> Result<usize, CoreError> {
        self.commit_edit()?;
        let mut snapshots = Vec::new();
        for id in self.selection() {
            if self.documents.document().topic(id).is_none() {
                continue;
            }
            let nested = snapshots.iter().any(|snapshot: &om_core::TopicSnapshot| {
                self.documents.is_ancestor(snapshot.id, id).unwrap_or(false)
            });
            if !nested {
                snapshots.push(self.documents.snapshot_of(id)?);
            }
        }
        self.clipboard = snapshots;
        let _ = write_openmind_clipboard(&self.clipboard);
        Ok(self.clipboard.len())
    }

    /// 粘贴为当前选中节点的子节点，并选中新子树。
    pub fn paste_clipboard(&mut self) -> Result<usize, CoreError> {
        // 同进程内优先用内存快照；为空时再从系统剪贴板读入跨进程/跨文档数据。
        if self.clipboard.is_empty() {
            if let Some(external) = read_openmind_clipboard() {
                self.clipboard = external;
            } else if let Some(text) = read_system_text() {
                // 普通文本按缩进大纲智能粘贴成节点树（批2）
                if !text.trim().is_empty() {
                    return self.paste_text_as_topics(&text);
                }
            } else if let Some((bytes, width, height)) = read_system_image() {
                // 剪贴板里是图片：直接挂成选中节点的内嵌图片（批10）
                let asset = om_core::BinaryAsset::new("剪贴板图片.png", "image/png", &bytes)
                    .with_size(width, height);
                self.set_image_for_selection(Some(asset))?;
                return Ok(1);
            }
        }
        if self.clipboard.is_empty() {
            return Ok(0);
        }
        self.commit_edit()?;
        let target = self.selected;
        let snapshots = self.clipboard.clone();
        let mut created = Vec::with_capacity(snapshots.len());
        for snapshot in &snapshots {
            let index = self
                .documents
                .document()
                .topic(target)
                .ok_or(CoreError::UnknownTopic(target))?
                .children
                .len();
            created.push(self.documents.insert_copy(target, index, snapshot)?);
        }
        if let Some((first, rest)) = created.split_first() {
            self.selected = *first;
            self.multi = rest.to_vec();
        }
        self.dirty = true;
        Ok(created.len())
    }

    /// 把多行/缩进文本解析成大纲，作为当前选中节点的子树粘贴（批2）。
    pub fn paste_text_as_topics(&mut self, text: &str) -> Result<usize, CoreError> {
        let snapshots = parse_indented_outline(text);
        if snapshots.is_empty() {
            return Ok(0);
        }
        self.commit_edit()?;
        let target = self.selected;
        let mut created = Vec::with_capacity(snapshots.len());
        for snapshot in &snapshots {
            let index = self
                .documents
                .document()
                .topic(target)
                .ok_or(CoreError::UnknownTopic(target))?
                .children
                .len();
            created.push(self.documents.insert_copy(target, index, snapshot)?);
        }
        if let Some((first, rest)) = created.split_first() {
            self.selected = *first;
            self.multi = rest.to_vec();
        }
        self.dirty = true;
        Ok(created.len())
    }
}
