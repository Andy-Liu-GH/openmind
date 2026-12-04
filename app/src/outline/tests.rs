use super::*;
use om_core::DocumentEditor;

#[test]
fn collapsed_branch_hides_descendants() {
    let mut editor = DocumentEditor::from_document(Document::new("根"));
    let root = editor.document().root();
    let branch = editor.insert_topic(root, "分支").unwrap();
    editor.insert_topic(branch, "子项").unwrap();
    editor.insert_topic(root, "另一个").unwrap();

    let rows = flatten(editor.document());
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].depth, 0);
    assert_eq!(rows[1].id, branch);
    assert_eq!(rows[2].depth, 2);

    editor.set_collapsed(branch, true).unwrap();
    let rows = flatten(editor.document());
    assert_eq!(rows.len(), 3);
    assert!(rows[1].collapsed);
}

#[test]
fn floating_topics_appear_after_tree_in_canvas_order() {
    let mut editor = DocumentEditor::from_document(Document::new("根"));
    let root = editor.document().root();
    editor.insert_topic(root, "子项").unwrap();
    // 画布上靠下的先插，靠上的后插：大纲要按位置排，不按插入顺序
    let lower = editor.insert_floating("下方", [420.0, 300.0]).unwrap();
    let upper = editor.insert_floating("上方", [120.0, 40.0]).unwrap();
    editor.insert_topic(upper, "自由子项").unwrap();

    let rows = flatten(editor.document());
    // 根 + 子项 + 两个自由主题 + 一个自由子项 = 5，与侧栏计数同源
    assert_eq!(rows.len(), editor.document().topic_count());
    assert_eq!(rows[2].id, upper);
    assert_eq!(rows[3].title, "自由子项");
    assert_eq!(rows[3].depth, 1, "自由主题的子树按一级缩进");
    assert_eq!(rows[4].id, lower);
    assert!(rows[2].floating && rows[4].floating);
    assert!(
        !rows[0].floating && !rows[3].floating,
        "只有自由主题根带方形标记"
    );

    // 折叠自由主题：它自己的子树藏起来，本体仍在列表里
    editor.set_collapsed(upper, true).unwrap();
    let rows = flatten(editor.document());
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().any(|row| row.id == upper));
    assert!(!rows.iter().any(|row| row.title == "自由子项"));
}
