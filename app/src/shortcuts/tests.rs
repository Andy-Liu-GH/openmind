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
