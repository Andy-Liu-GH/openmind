//! 校对与美化规则的测试样件。

use super::*;

#[test]
fn beautify_trims_folds_and_spaces() {
    let report = beautify_title("   中心  主题  ABC  ");
    assert_eq!(report.text, "中心主题 ABC");
    assert!(report.changed);
}

#[test]
fn beautify_adds_space_between_cjk_and_ascii() {
    let report = beautify_title("导出PDF报告");
    assert_eq!(report.text, "导出 PDF 报告");
}

#[test]
fn beautify_collapses_repeated_trailing_punctuation() {
    let report = beautify_title("注意！！！");
    assert_eq!(report.text, "注意！");
}

#[test]
fn common_typos_are_corrected_with_notes() {
    let (text, notes) = correct_common_typos("请填写帐号做为凭证");
    assert_eq!(text, "请填写账号作为凭证");
    assert_eq!(notes.len(), 2);
}

#[test]
fn term_check_flags_nonpreferred_variant() {
    let rules = vec![TermRule {
        preferred: "思维导图".to_owned(),
        variants: vec!["脑图".to_owned()],
    }];
    let notes = check_terms("这是一张脑图", &rules);
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].suggestion, "思维导图");
}
