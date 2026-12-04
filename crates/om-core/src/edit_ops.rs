//! 编辑操作的共用辅助：子树判定与 id 分配。正向落在 `edit_apply`，反向落在 `edit_revert`。

use super::*;

impl Document {
    /// 判断 `candidate` 是否是 `id` 自身或其后代，用于阻止把节点拖进自己的子树。
    pub(crate) fn is_self_or_descendant(
        &self,
        candidate: TopicId,
        id: TopicId,
    ) -> Result<bool, CoreError> {
        let mut current = Some(candidate);
        let mut guard = 0usize;
        while let Some(topic_id) = current {
            if topic_id == id {
                return Ok(true);
            }
            guard += 1;
            if guard > self.topics.len() {
                break;
            }
            current = self
                .topics
                .get(&topic_id)
                .ok_or(CoreError::UnknownTopic(topic_id))?
                .parent;
        }
        Ok(false)
    }

    pub(crate) fn allocate_id(&mut self) -> TopicId {
        let id = TopicId(self.next_id);
        self.next_id += 1;
        id
    }
}
