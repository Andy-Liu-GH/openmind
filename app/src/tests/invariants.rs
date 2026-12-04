//! 随机文档不变量：布局结果必须自洽，存盘往返必须还原出同一张图。

use super::*;
use om_core::DocumentEditor;

/// 确定性伪随机（xorshift64*）：不引第三方依赖，失败可复现。
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }
}

const TITLES: [&str; 12] = [
    "需求梳理",
    "接口契约",
    "性能预算 root",
    "第 3 季度目标",
    "Lang::En",
    "a very long english title for wrapping",
    "空",
    "混合中英 mixed 标题",
    "回归用例",
    "边界条件",
    "发布清单",
    "风险登记",
];

/// 随机造一棵树：节点数固定，父节点从已有节点里挑，标题从池里随机取。
fn random_document(rng: &mut Rng, nodes: usize) -> Document {
    let mut editor = DocumentEditor::new("中心主题");
    let root = editor.document().root();
    let mut ids = vec![root];
    for index in 0..nodes {
        let parent = ids[rng.below(ids.len())];
        let title = format!("{} #{}", TITLES[rng.below(TITLES.len())], index);
        let id = editor.insert_topic(parent, title).unwrap();
        ids.push(id);
    }
    editor.document().clone()
}

fn assert_layout_self_consistent(layout: &Layout, label: &str) {
    for (id, node) in &layout.nodes {
        let rect = node.rect;
        assert!(
            rect.x.is_finite() && rect.y.is_finite() && rect.width > 0.0 && rect.height > 0.0,
            "{label}: {id:?} 的矩形非法 {rect:?}"
        );
        assert!(
            node.subtree_bounds.width >= rect.width && node.subtree_bounds.height >= rect.height,
            "{label}: {id:?} 的子包围盒比节点本身还小"
        );
        assert!(
            node.subtree_bounds.x <= rect.x + 0.01
                && node.subtree_bounds.y <= rect.y + 0.01
                && node.subtree_bounds.right() >= rect.right() - 0.01
                && node.subtree_bounds.bottom() >= rect.bottom() - 0.01,
            "{label}: {id:?} 的子包围盒没包住节点矩形"
        );
    }
    for edge in &layout.edges {
        assert!(
            layout.nodes.contains_key(&edge.from) && layout.nodes.contains_key(&edge.to),
            "{label}: 连线端点不在布局里"
        );
        assert!(
            edge.start[0].is_finite()
                && edge.start[1].is_finite()
                && edge.end[0].is_finite()
                && edge.end[1].is_finite(),
            "{label}: 连线端点出现 NaN"
        );
        if let Some(points) = &edge.points {
            assert!(points.len() >= 2, "{label}: 绕行折线不足两个拐点");
            assert!(
                points
                    .iter()
                    .all(|point| point[0].is_finite() && point[1].is_finite()),
                "{label}: 绕行折线出现 NaN"
            );
        }
    }
    assert!(
        layout.bounds.width > 0.0 && layout.bounds.height > 0.0,
        "{label}: 画布包围盒为空"
    );
}

fn layouts_equal(left: &Layout, right: &Layout) -> bool {
    if left.nodes.len() != right.nodes.len()
        || left.edges.len() != right.edges.len()
        || left.bounds != right.bounds
    {
        return false;
    }
    for (id, node) in &left.nodes {
        let Some(other) = right.nodes.get(id) else {
            return false;
        };
        if node.rect != other.rect
            || node.subtree_bounds != other.subtree_bounds
            || node.children_layout != other.children_layout
        {
            return false;
        }
    }
    left.edges
        .iter()
        .zip(right.edges.iter())
        .all(|(a, b)| a.from == b.from && a.to == b.to && a.points == b.points)
}

const KINDS: [LayoutKind; 9] = [
    LayoutKind::Right,
    LayoutKind::Left,
    LayoutKind::Down,
    LayoutKind::Up,
    LayoutKind::LogicRight,
    LayoutKind::LogicLeft,
    LayoutKind::OrgDown,
    LayoutKind::OrgUp,
    LayoutKind::Fishbone,
];

#[test]
fn random_documents_keep_layout_invariants() {
    for seed in 1..=12u64 {
        let mut rng = Rng::new(seed);
        let document = random_document(&mut rng, 120);
        let kind = KINDS[rng.below(KINDS.len())];
        let mut app = MindMapApp::from_document(document.clone());
        app.set_layout_kind(kind);
        let layout = app.layout().expect("布局失败");
        assert_layout_self_consistent(&layout, &format!("seed {seed} / {kind:?}"));

        // 同一份文档另建一个应用（冷启动路径）必须得到同一张图
        let mut other = MindMapApp::from_document(document);
        other.set_layout_kind(kind);
        let again = other.layout().expect("布局失败");
        assert!(
            layouts_equal(&layout, &again),
            "seed {seed} / {kind:?}: 冷启动两次结果不一致"
        );

        // 同一个应用再排一次（暖缓存路径）也要一模一样
        let warm = app.layout().expect("布局失败");
        assert!(
            layouts_equal(&layout, &warm),
            "seed {seed} / {kind:?}: 暖缓存结果与首次不一致"
        );
    }
}

#[test]
fn random_documents_survive_save_and_reload() {
    let dir = TempDir::new("invariants-roundtrip");
    for seed in 101..=104u64 {
        let mut rng = Rng::new(seed);
        let document = random_document(&mut rng, 200);
        let mut app = MindMapApp::from_document(document);
        let layout = app.layout().expect("布局失败");

        let path = dir.join(format!("case-{seed}.omd"));
        app.save_to(&path).expect("存盘失败");
        let loaded = om_io::load_document(&path).expect("读取失败");
        let mut reopened = MindMapApp::from_document(loaded.document);
        let reloaded = reopened.layout().expect("重开布局失败");
        assert!(
            layouts_equal(&layout, &reloaded),
            "seed {seed}: 存盘往返后几何变了"
        );

        // 重开后再存一次，字节应当稳定（不含时间戳之类）
        let second = dir.join(format!("case-{seed}-again.omd"));
        reopened.save_to(&second).expect("二次存盘失败");
        // 文件是带 manifest 的容器，manifest 里有保存时刻，字节不可能稳定；
        // 稳定的是内容本身：重开再存的这份，装回去仍然是同一张图。
        let again = om_io::load_document(&second).expect("二次读取失败");
        let mut third = MindMapApp::from_document(again.document);
        let third_layout = third.layout().expect("二次重开布局失败");
        assert!(
            layouts_equal(&layout, &third_layout),
            "seed {seed}: 二次存盘往返后几何变了"
        );
        assert_eq!(third.document().topic_count(), 201);
    }
}

#[test]
fn deep_chain_does_not_overflow_or_lose_nodes() {
    let mut editor = DocumentEditor::new("根");
    let root = editor.document().root();
    let mut parent = root;
    for depth in 0..80 {
        parent = editor.insert_topic(parent, format!("第{depth}层")).unwrap();
    }
    let document = editor.document().clone();
    let mut app = MindMapApp::from_document(document);
    let layout = app.layout().expect("深链布局失败");
    assert_eq!(layout.nodes.len(), 81);
    assert_eq!(layout.edges.len(), 80);
    assert_layout_self_consistent(&layout, "深链");

    // 往外推 80 层后横向包围盒必须单调增长
    let widest = layout
        .nodes
        .values()
        .map(|node| node.rect.right())
        .fold(0.0_f32, f32::max);
    assert!(widest > 80.0 * 10.0, "深链没有逐层向右展开");
}
