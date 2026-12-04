use super::*;
use std::sync::{Mutex, MutexGuard};

/// 语言是进程级全局状态，两个测试并行跑会互相改，必须串行化。
static LANGUAGE_LOCK: Mutex<()> = Mutex::new(());

fn language_guard() -> MutexGuard<'static, ()> {
    LANGUAGE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn dictionary_has_no_duplicate_keys_and_all_values_are_english() {
    let mut keys = std::collections::HashSet::new();
    for (zh, en) in TABLE {
        assert!(keys.insert(*zh), "重复的中文键: {zh}");
        assert!(!zh.is_empty() && !en.is_empty());
        assert!(
            !en.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
            "英文条目仍含中文: {zh} => {en}"
        );
    }
}

#[test]
fn lookup_follows_language_and_falls_back() {
    let _guard = language_guard();
    set_language(Language::Zh);
    assert_eq!(t("文件"), "文件");
    set_language(Language::En);
    assert_eq!(t("文件"), "File");
    // 未收录的条目回退中文，绝不返回空白
    assert_eq!(t("一条还没翻译的新文案"), "一条还没翻译的新文案");
    set_language(Language::Zh);
}

#[test]
fn preference_round_trip_does_not_panic() {
    let _guard = language_guard();
    // 真实 %LOCALAPPDATA% 可能不可写（沙箱、权限），测试把偏好落到临时目录
    let dir = std::env::temp_dir().join(format!("om-i18n-pref-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("建临时目录");
    redirect_preference_dir(Some(dir.clone()));

    save_preference(Language::En);
    load_preference();
    assert_eq!(language(), Language::En);
    assert_eq!(
        std::fs::read_to_string(dir.join("language.txt"))
            .expect("偏好文件应已写出")
            .trim(),
        "en"
    );

    save_preference(Language::Zh);
    load_preference();
    assert_eq!(language(), Language::Zh);

    redirect_preference_dir(None);
    let _ = std::fs::remove_dir_all(&dir);
}
