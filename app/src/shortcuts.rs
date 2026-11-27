//! 快捷键自定义（M13-05）。
//!
//! 绑定以「归一化按键串」保存，例如 `Tab`、`Shift+Tab`、`Ctrl+Z`；
//! 配置文件放在 `%APPDATA%\OpenMind\shortcuts.json`，缺失或损坏时回到默认值。
//! 归一化与事件解析在窗口层完成，这里只负责存取与查询。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// 可自定义的编辑动作；与 `Key` 枚举一一对应，改名单独处理。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutAction {
    NewChild,
    NewSibling,
    Rename,
    Delete,
    Collapse,
    Outdent,
    Undo,
    Redo,
    Copy,
    Paste,
    SelectAll,
}

impl ShortcutAction {
    pub const ALL: [Self; 11] = [
        Self::NewChild,
        Self::NewSibling,
        Self::Rename,
        Self::Delete,
        Self::Collapse,
        Self::Outdent,
        Self::Undo,
        Self::Redo,
        Self::Copy,
        Self::Paste,
        Self::SelectAll,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::NewChild => "新建子节点",
            Self::NewSibling => "新建同级节点",
            Self::Rename => "重命名",
            Self::Delete => "删除节点",
            Self::Collapse => "折叠 / 展开",
            Self::Outdent => "提升一级",
            Self::Undo => "撤销",
            Self::Redo => "重做",
            Self::Copy => "复制",
            Self::Paste => "粘贴",
            Self::SelectAll => "全选",
        }
    }

    pub fn default_binding(self) -> &'static str {
        match self {
            Self::NewChild => "Tab",
            Self::NewSibling => "Enter",
            Self::Rename => "F2",
            Self::Delete => "Delete",
            Self::Collapse => "Space",
            Self::Outdent => "Shift+Tab",
            Self::Undo => "Ctrl+Z",
            Self::Redo => "Ctrl+Y",
            Self::Copy => "Ctrl+C",
            Self::Paste => "Ctrl+V",
            Self::SelectAll => "Ctrl+A",
        }
    }
}

/// 用户覆盖过的绑定；没覆盖的动作使用默认值。
///
/// 值为 `None` 表示该动作被显式解绑：某个按键被改派给别的动作时，
/// 原来占用它的动作会解绑而不是继续用默认值，避免两个动作抢同一个键。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Shortcuts {
    #[serde(default)]
    bindings: BTreeMap<ShortcutAction, Option<String>>,
}

impl Shortcuts {
    /// 读取配置；文件不存在、损坏或权限不足都退回默认值，不影响启动。
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("创建配置目录失败: {error}"))?;
        }
        let bytes =
            serde_json::to_vec_pretty(self).map_err(|error| format!("序列化失败: {error}"))?;
        std::fs::write(path, bytes).map_err(|error| format!("写入快捷键配置失败: {error}"))
    }

    /// 当前生效的绑定（覆盖优先，否则默认值）；返回 None 表示已解绑。
    pub fn binding(&self, action: ShortcutAction) -> Option<String> {
        match self.bindings.get(&action) {
            Some(value) => value.clone(),
            None => Some(action.default_binding().to_owned()),
        }
    }

    /// 是否未被用户改过（界面用来决定是否显示「恢复默认」）。
    pub fn is_default(&self, action: ShortcutAction) -> bool {
        !self.bindings.contains_key(&action)
    }

    /// 设置绑定；同一个按键串已被别的动作占用时把那个动作解绑，避免冲突。
    pub fn set(&mut self, action: ShortcutAction, binding: impl Into<String>) {
        let binding = binding.into();
        for other in ShortcutAction::ALL {
            if other != action
                && self
                    .binding(other)
                    .is_some_and(|value| value.eq_ignore_ascii_case(&binding))
            {
                self.bindings.insert(other, None);
            }
        }
        self.bindings.insert(action, Some(binding));
    }

    pub fn reset(&mut self, action: ShortcutAction) {
        self.bindings.remove(&action);
    }

    pub fn reset_all(&mut self) {
        self.bindings.clear();
    }

    /// 按归一化按键串查动作；大小写不敏感，解绑的动作不参与匹配。
    pub fn action_for(&self, binding: &str) -> Option<ShortcutAction> {
        let binding = binding.trim();
        ShortcutAction::ALL.into_iter().find(|action| {
            self.binding(*action)
                .is_some_and(|value| value.eq_ignore_ascii_case(binding))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_overrides_resolve() {
        let mut shortcuts = Shortcuts::default();
        assert_eq!(
            shortcuts.binding(ShortcutAction::NewChild).as_deref(),
            Some("Tab")
        );
        assert!(shortcuts.is_default(ShortcutAction::NewChild));

        shortcuts.set(ShortcutAction::NewChild, "Ctrl+Shift+N");
        assert_eq!(
            shortcuts.binding(ShortcutAction::NewChild).as_deref(),
            Some("Ctrl+Shift+N")
        );
        assert!(!shortcuts.is_default(ShortcutAction::NewChild));
        assert_eq!(
            shortcuts.action_for("ctrl+shift+n"),
            Some(ShortcutAction::NewChild)
        );

        shortcuts.reset(ShortcutAction::NewChild);
        assert_eq!(
            shortcuts.binding(ShortcutAction::NewChild).as_deref(),
            Some("Tab")
        );
    }

    #[test]
    fn assigning_conflicting_binding_unbinds_the_other_action() {
        let mut shortcuts = Shortcuts::default();
        // 把「删除」改成 Enter：原来的「新建同级」必须让位，不能两个动作抢同一个键
        shortcuts.set(ShortcutAction::Delete, "Enter");
        assert_eq!(
            shortcuts.binding(ShortcutAction::Delete).as_deref(),
            Some("Enter")
        );
        assert_eq!(
            shortcuts.action_for("Enter"),
            Some(ShortcutAction::Delete),
            "动作表里不能残留两个 Enter"
        );
        assert_eq!(
            shortcuts.binding(ShortcutAction::NewSibling),
            None,
            "被抢占的动作应显式解绑，而不是继续用默认值"
        );
    }

    #[test]
    fn config_round_trips_through_disk() {
        let path = std::env::temp_dir().join(format!(
            "om-shortcuts-{}.json",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|value| value.as_nanos())
                .unwrap_or(0)
        ));
        let mut shortcuts = Shortcuts::default();
        shortcuts.set(ShortcutAction::Undo, "Ctrl+Shift+Z");
        shortcuts.save(&path).unwrap();

        let loaded = Shortcuts::load(&path);
        assert_eq!(
            loaded.binding(ShortcutAction::Undo).as_deref(),
            Some("Ctrl+Shift+Z")
        );
        assert_eq!(
            loaded.binding(ShortcutAction::Redo).as_deref(),
            Some("Ctrl+Y")
        );
        let _ = std::fs::remove_file(&path);
    }
}
