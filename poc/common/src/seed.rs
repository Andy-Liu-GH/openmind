//! 确定性测试数据生成。
//!
//! 所有 demo 共用同一份种子结构，保证各门测的是同一组数据，
//! 跨 demo 的数字可以横向对比。

/// 一棵 4 叉树的节点。parent=(i-1)/4，深度约 log4(n)。
#[derive(Clone, Debug)]
pub struct SeedNode {
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub depth: u32,
    pub text: String,
}

const WORDS: &[&str] = &[
    "需求分析",
    "技术选型",
    "渲染管线",
    "布局引擎",
    "文本整形",
    "文件格式",
    "导出链路",
    "性能预算",
    "风险清单",
    "验收标准",
    "交互设计",
    "主题样式",
    "快捷键",
    "撤销栈",
    "增量计算",
    "视口剔除",
    "字形缓存",
    "跨平台抽象",
    "崩溃恢复",
    "自动保存",
];

/// 生成 n 个节点的 4 叉树。文本长度 4~12 个汉字，贴近真实导图。
pub fn gen_tree(n: usize) -> Vec<SeedNode> {
    let mut nodes = Vec::with_capacity(n);
    nodes.push(SeedNode {
        parent: None,
        children: Vec::new(),
        depth: 0,
        text: "OpenMind 中心主题".to_string(),
    });
    for i in 1..n {
        let p = ((i - 1) / 4) as u32;
        let depth = nodes[p as usize].depth + 1;
        let w = WORDS[i % WORDS.len()];
        let repeat = 1 + (i % 3);
        let mut text = String::with_capacity(w.len() * repeat + 4);
        for _ in 0..repeat {
            text.push_str(w);
        }
        if i % 7 == 0 {
            text.push(' ');
            text.push_str(&(i % 100).to_string());
        }
        nodes.push(SeedNode {
            parent: Some(p),
            children: Vec::new(),
            depth,
            text,
        });
        nodes[p as usize].children.push(i as u32);
    }
    nodes
}

/// 用于 G1：把节点摊成近似网格的屏幕坐标，所有节点都落在视口内，
/// 这是"全部可见"的最坏填充率场景。
pub fn grid_positions(n: usize, cell_w: f32, cell_h: f32, aspect: f32) -> Vec<(f32, f32)> {
    let cols = ((n as f32 * aspect).sqrt().ceil() as usize).max(1);
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let c = i % cols;
        let r = i / cols;
        out.push((c as f32 * cell_w, r as f32 * cell_h));
    }
    out
}
