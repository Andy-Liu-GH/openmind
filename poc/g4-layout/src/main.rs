//! G4：文本测量 + 布局引擎（纯 CPU，无 GPU、无窗口）
//!
//! 要回答的三个问题：
//!   1. 5000 节点"测量 + 布局"能不能压进 PRD 6.1 的预算（打开 ≤1.5s，整图布局 ≤150ms）
//!   2. 文本测量能不能并行；并行的加速比够不够抵消每线程 FontSystem 的初始化成本
//!   3. 全量重排是不是已经够快 —— 够快就不必做增量布局（D-05 的验证）

use cosmic_text::{Attrs, Buffer, FontSystem, Metrics, Shaping};
use poc_common::{mem, seed, stats};
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 20.0;
const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 8.0;
/// 节点文字的换行宽度上限，和真实产品一致
const MAX_TEXT_W: f32 = 220.0;
const H_GAP: f32 = 48.0;
const V_GAP: f32 = 12.0;

#[derive(Clone, Copy, Default, Debug)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// 单节点文本测量：建 Buffer → set_text → shape → 读 layout_runs。
fn measure_text(fs: &mut FontSystem, text: &str) -> (f32, f32) {
    let mut buf = Buffer::new(fs, Metrics::new(FONT_SIZE, LINE_HEIGHT));
    buf.set_size(Some(MAX_TEXT_W), None);
    buf.set_text(text, &Attrs::new(), Shaping::Advanced, None);
    buf.shape_until_scroll(fs, false);

    let mut max_w: f32 = 0.0;
    let mut last_top = 0.0;
    let mut last_h = LINE_HEIGHT;
    for run in buf.layout_runs() {
        max_w = max_w.max(run.line_w);
        last_top = run.line_top;
        last_h = run.line_height;
    }
    (max_w, last_top + last_h)
}

fn node_size(text_w: f32, text_h: f32) -> (f32, f32) {
    (text_w + PAD_X * 2.0, text_h + PAD_Y * 2.0)
}

/// 向右树：先算子树 extent（竖向占位），再自顶向下分配绝对坐标。
struct TreeLayout<'a> {
    children: &'a [Vec<u32>],
    sizes: &'a [(f32, f32)],
    extent: Vec<f32>,
    rects: Vec<Rect>,
    v_gap: f32,
}

impl<'a> TreeLayout<'a> {
    fn new(children: &'a [Vec<u32>], sizes: &'a [(f32, f32)], v_gap: f32) -> Self {
        Self {
            children,
            sizes,
            extent: vec![0.0; children.len()],
            rects: vec![Rect::default(); children.len()],
            v_gap,
        }
    }

    fn calc_extent(&mut self, i: u32) -> f32 {
        let idx = i as usize;
        let kids = &self.children[idx];
        let h = self.sizes[idx].1;
        let mut sum = 0.0;
        if !kids.is_empty() {
            for (k, &c) in kids.iter().enumerate() {
                if k > 0 {
                    sum += self.v_gap;
                }
                sum += self.calc_extent(c);
            }
        }
        let e = h.max(sum);
        self.extent[idx] = e;
        e
    }

    /// y_center 是本节点 extent 的竖向中心
    fn place(&mut self, i: u32, x: f32, y_center: f32) {
        let idx = i as usize;
        let (w, h) = self.sizes[idx];
        self.rects[idx] = Rect { x, y: y_center - h / 2.0, w, h };

        let kids = &self.children[idx];
        if kids.is_empty() {
            return;
        }
        let mut total = 0.0;
        for (k, &c) in kids.iter().enumerate() {
            if k > 0 {
                total += self.v_gap;
            }
            total += self.extent[c as usize];
        }
        let mut cursor = y_center - total / 2.0;
        let child_x = x + w + H_GAP;
        for &c in kids.iter() {
            let ce = self.extent[c as usize];
            self.place(c, child_x, cursor + ce / 2.0);
            cursor += ce + self.v_gap;
        }
    }
}

fn layout_full(children: &[Vec<u32>], sizes: &[(f32, f32)]) -> (Vec<Rect>, [f32; 4]) {
    let mut tl = TreeLayout::new(children, sizes, V_GAP);
    let root_extent = tl.calc_extent(0);
    tl.place(0, 0.0, root_extent / 2.0);

    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for r in &tl.rects {
        b[0] = b[0].min(r.x);
        b[1] = b[1].min(r.y);
        b[2] = b[2].max(r.x + r.w);
        b[3] = b[3].max(r.y + r.h);
    }
    (tl.rects, b)
}

fn build_children(nodes: &[seed::SeedNode]) -> Vec<Vec<u32>> {
    nodes.iter().map(|n| n.children.clone()).collect()
}

fn main() {
    println!("== G4 文本测量 + 布局引擎 ==");
    println!("CPU 线程数: {}", std::thread::available_parallelism().map(|v| v.get()).unwrap_or(0));

    let base_mem = mem::working_set_mb();

    let (fs_ms, mut fs) = stats::time_ms(FontSystem::new);
    println!("FontSystem::new()（扫描系统字体）: {:.1} ms", fs_ms);

    let mut report = stats::Report::new();
    report.put("font_system_init_ms", fs_ms);
    report.put("baseline_mem_mb", base_mem);

    // ---------- 1. 串行：测量 + 布局 ----------
    println!("\n-- 串行测量 + 全量布局 --");
    for &n in &[100usize, 1000, 5000, 20000] {
        let nodes = seed::gen_tree(n);
        let children = build_children(&nodes);

        let (measure_ms, sizes) = stats::time_ms(|| {
            let mut v = Vec::with_capacity(n);
            for nd in &nodes {
                let (tw, th) = measure_text(&mut fs, &nd.text);
                v.push(node_size(tw, th));
            }
            v
        });

        let (layout_ms, res) = stats::time_ms(|| layout_full(&children, &sizes));
        let (rects, b) = res;

        println!(
            "  n={:<6} measure={:>8.1} ms  layout={:>7.2} ms  合计={:>8.1} ms  \
             单节点测量={:>6.1} µs  画布={:.0}x{:.0}",
            n,
            measure_ms,
            layout_ms,
            measure_ms + layout_ms,
            measure_ms * 1000.0 / n as f64,
            b[2] - b[0],
            b[3] - b[1]
        );

        report.put(
            &format!("n{n}"),
            serde_json::json!({
                "measure_ms": measure_ms,
                "layout_ms": layout_ms,
                "total_ms": measure_ms + layout_ms,
                "us_per_node": measure_ms * 1000.0 / n as f64,
                "canvas_w": b[2] - b[0],
                "canvas_h": b[3] - b[1],
                "nodes": rects.len()
            }),
        );

        if n == 5000 {
            report.put("mem_after_5000_mb", mem::working_set_mb());
        }
    }

    // ---------- 2. 缓存命中后的重排 ----------
    println!("\n-- 缓存命中场景（改 1 个节点后重排） --");
    let nodes = seed::gen_tree(5000);
    let children = build_children(&nodes);
    let mut cache: HashMap<u64, (f32, f32)> = HashMap::new();
    let mut sizes = Vec::with_capacity(nodes.len());

    let (cold_ms, _) = stats::time_ms(|| {
        for nd in &nodes {
            let (tw, th) = measure_text(&mut fs, &nd.text);
            sizes.push(node_size(tw, th));
        }
    });

    let (warm_ms, _) = stats::time_ms(|| {
        // 已测量过的节点只做缓存查找
        let mut hit = 0usize;
        for nd in &nodes {
            let key = fxhash(&nd.text);
            if let Some(&s) = cache.get(&key) {
                let _ = s;
                hit += 1;
            } else {
                let (tw, th) = measure_text(&mut fs, &nd.text);
                let s = node_size(tw, th);
                cache.insert(key, s);
            }
        }
        hit
    });

    let mut stats_layout = stats::Stats::new();
    for _ in 0..50 {
        let (ms, _) = stats::time_ms(|| layout_full(&children, &sizes));
        stats_layout.push(ms);
    }

    // 改 1 个叶子：只重测 1 个节点
    let (one_ms, _) = stats::time_ms(|| measure_text(&mut fs, &nodes[nodes.len() - 1].text));

    println!("  冷启动测量 5000 节点（无缓存）: {:.1} ms", cold_ms);
    println!("  二次测量 5000 节点（缓存填充）: {:.1} ms", warm_ms);
    println!("  单节点重测（编辑后）: {:.3} ms", one_ms);
    stats_layout.print("全量重排 5000 节点（纯计算）");
    report.put_stats("relayout_5000", &stats_layout);
    report.put("cold_measure_5000_ms", cold_ms);
    report.put("one_node_remeasure_ms", one_ms);

    // ---------- 3. 并行测量 ----------
    println!("\n-- 并行测量（range 优先级：测量能否并行） --");
    let nodes_p = seed::gen_tree(5000);
    let n_threads = 8usize;

    thread_local! {
        static TL_FS: RefCell<Option<FontSystem>> = const { RefCell::new(None) };
    }

    let (ser_ms, _) = stats::time_ms(|| {
        let mut f = FontSystem::new();
        for nd in &nodes_p {
            measure_text(&mut f, &nd.text);
        }
    });

    let (init_ms, _) = stats::time_ms(|| {
        let mut pool = rayon::ThreadPoolBuilder::new()
            .num_threads(n_threads)
            .build()
            .unwrap();
        pool.install(|| {
            use rayon::prelude::*;
            let _: Vec<(f32, f32)> = nodes_p
                .par_iter()
                .map(|nd| {
                    TL_FS.with(|c| {
                        let mut b = c.borrow_mut();
                        let f = b.get_or_insert_with(FontSystem::new);
                        measure_text(f, &nd.text)
                    })
                })
                .collect();
        });
    });

    let mut pool = rayon::ThreadPoolBuilder::new()
        .num_threads(n_threads)
        .build()
        .unwrap();
    // 预热线程内的 FontSystem，让下面的数字只反映测量本身
    pool.install(|| {
        use rayon::prelude::*;
        let _: Vec<(f32, f32)> = nodes_p
            .par_iter()
            .map(|nd| {
                TL_FS.with(|c| {
                    let mut b = c.borrow_mut();
                    let f = b.get_or_insert_with(FontSystem::new);
                    measure_text(f, &nd.text)
                })
            })
            .collect();
    });

    let mut par_stats = stats::Stats::new();
    for _ in 0..5 {
        let (ms, _) = stats::time_ms(|| {
            pool.install(|| {
                use rayon::prelude::*;
                let _: Vec<(f32, f32)> = nodes_p
                    .par_iter()
                    .map(|nd| {
                        TL_FS.with(|c| {
                            let mut b = c.borrow_mut();
                            let f = b.get_or_insert_with(FontSystem::new);
                            measure_text(f, &nd.text)
                        })
                    })
                    .collect();
            })
        });
        par_stats.push(ms);
    }

    let par_avg = par_stats.avg_ms();
    println!("  串行（含一次 FontSystem 初始化）: {:.1} ms", ser_ms);
    println!(
        "  {} 线程并行（含每线程 FontSystem 首次初始化）: {:.1} ms",
        n_threads, init_ms
    );
    par_stats.print(&format!("{} 线程并行（预热后）", n_threads));
    println!(
        "  加速比: {:.1}x（预热后）",
        ser_ms / par_avg.max(0.001)
    );
    report.put("serial_measure_5000_ms", ser_ms);
    report.put("parallel_measure_5000_ms", par_avg);
    report.put("parallel_speedup", ser_ms / par_avg.max(0.001));
    report.put("parallel_threads", n_threads as u64);

    // ---------- 4. 内存 ----------
    let after_mem = mem::working_set_mb();
    println!("\n-- 内存 --");
    println!("  基线: {:.1} MB   跑完 20000 节点后: {:.1} MB", base_mem, after_mem);
    report.put("mem_end_mb", after_mem);

    report.finish("g4_layout");
}

fn fxhash(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}
