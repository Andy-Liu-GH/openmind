//! 整图布局：冷启动多线程测量必须与串行测量逐字段一致。

use super::*;
use om_core::DocumentEditor;

/// 造一棵够大的树：一级分支 × 每条分支的子树，标题互不相同（真实排版，不吃缓存）。
fn big_document(branches: usize, leaves: usize) -> Document {
    let mut editor = DocumentEditor::new("中心主题");
    let root = editor.document().root();
    for branch in 0..branches {
        let id = editor
            .insert_topic(root, format!("分支{branch}的性能与工程稳健性"))
            .unwrap();
        for leaf in 0..leaves {
            editor
                .insert_topic(
                    id,
                    format!("第{branch}分支第{leaf}项：把测量切成多线程再并回缓存"),
                )
                .unwrap();
        }
    }
    editor.document().clone()
}

#[test]
fn parallel_priming_matches_serial_layout() {
    let document = big_document(40, 40);
    assert!(document.topic_count() >= 1_500, "测试数据要越过并行阈值");

    // 串行基准：整树排版，不碰缓存
    let probe = MindMapApp::from_document(document.clone());
    let snapshot = probe.text().font_snapshot();
    let mut text = om_text::TextEngine::from_snapshot(snapshot);
    let expected = om_layout::layout(
        &document,
        &mut text,
        probe.layout_config(),
        probe.layout_kind(),
    );

    // 并行预热：app 打开大文档时走的那条路
    let mut app = MindMapApp::from_document(document);
    let actual = app.layout().expect("布局失败");

    assert_eq!(actual.nodes.len(), expected.nodes.len());
    assert_eq!(actual.edges.len(), expected.edges.len());
    assert_eq!(actual.bounds, expected.bounds);
    for (id, node) in &expected.nodes {
        let got = actual.nodes.get(id).expect("节点缺失");
        assert_eq!(got.rect, node.rect, "{id:?} 的矩形不一致");
        assert_eq!(got.subtree_bounds, node.subtree_bounds);
        assert_eq!(got.children_layout, node.children_layout);
    }
    for (index, edge) in expected.edges.iter().enumerate() {
        let got = &actual.edges[index];
        assert_eq!(got.from, edge.from);
        assert_eq!(got.to, edge.to);
        assert_eq!(got.start, edge.start);
        assert_eq!(got.end, edge.end);
        assert_eq!(got.points, edge.points);
        assert_eq!(got.routing, edge.routing);
    }
}

#[test]
fn editing_one_leaf_keeps_other_branches_identical() {
    let mut app = MindMapApp::from_document(big_document(40, 40));
    let first = app.layout().expect("首次布局失败");

    // 挑最后一条分支的一个叶子改标题，前面几条分支的几何应当原样不动
    let root = app.document().root();
    let last_branch = app.document().topic(root).unwrap().children[39];
    let leaf = app.document().topic(last_branch).unwrap().children[0];
    app.rename_topic(leaf, "改过的标题".to_string())
        .expect("改标题失败");
    let second = app.layout().expect("再次布局失败");

    assert_eq!(first.nodes.len(), second.nodes.len());
    let first_branch = app.document().topic(root).unwrap().children[0];
    let untouched = app.document().topic(first_branch).unwrap().children[0];
    assert_eq!(
        first.nodes[&untouched].rect, second.nodes[&untouched].rect,
        "没改过的分支几何不应变化"
    );
}

#[test]
fn small_documents_fall_back_to_serial_measurement() {
    let mut app = MindMapApp::from_document(big_document(2, 3));
    let layout = app.layout().expect("布局失败");
    assert_eq!(layout.nodes.len(), 9);
    assert_eq!(layout.edges.len(), 8);
}
