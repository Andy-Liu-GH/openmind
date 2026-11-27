//! G5：字体库冷启动治理
//!
//! 方案：内置字体先出字 + 系统字体库后台初始化，完成后替换。
//!
//! 对比两种启动路径：
//!   旧路径：FontSystem::new() 同步扫描系统字体 → 才能排版第一行字
//!   新路径：只加载内置 Noto Sans SC → 立即排版；系统字体库在后台扫描
//!
//! 内置字体为 SIL Open Font License 的 Noto Sans SC，仅作 POC 与产品保底字体。

use cosmic_text::{Attrs, Buffer, FontSystem, Metrics, Shaping};
use poc_common::{mem, seed, stats};
use std::sync::mpsc;
use std::time::Instant;

const EMBEDDED_FONT: &[u8] = include_bytes!("../assets/NotoSansSC.otf");
const FAMILY: &str = "Noto Sans SC";
const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 20.0;
const MAX_TEXT_W: f32 = 220.0;

/// 只加载内置字体，不调用 load_system_fonts()
fn embedded_font_system() -> FontSystem {
    let mut db = fontdb::Database::new();
    db.load_font_data(EMBEDDED_FONT.to_vec());
    db.set_sans_serif_family(FAMILY);
    db.set_serif_family(FAMILY);
    db.set_monospace_family(FAMILY);
    FontSystem::new_with_locale_and_db("zh-CN".to_string(), db)
}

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

fn measure_many(fs: &mut FontSystem, texts: &[String]) {
    for text in texts {
        let _ = measure_text(fs, text);
    }
}

struct SystemReady {
    fs: FontSystem,
    scan_ms: f64,
    faces: usize,
}

fn main() {
    println!("== G5 字体库：后台初始化 + 内置字体保底 ==");
    println!("内置字体: {} ({:.2} MB)", FAMILY, EMBEDDED_FONT.len() as f64 / 1024.0 / 1024.0);

    let t0 = Instant::now();
    let (tx, rx) = mpsc::channel();

    // 系统字体库后台扫描。FontSystem 必须能跨线程移动，否则该方案不成立。
    let bg = std::thread::spawn(move || {
        let t = Instant::now();
        let fs = FontSystem::new();
        let scan_ms = t.elapsed().as_secs_f64() * 1000.0;
        let faces = fs.db().len();
        let _ = tx.send(SystemReady { fs, scan_ms, faces });
    });

    // 主线程不等待系统字体，直接建立内置字体库。
    let (embedded_init_ms, mut embedded_fs) = stats::time_ms(embedded_font_system);
    let embedded_faces = embedded_fs.db().len();

    let sample = "思维导图首屏文字";
    let (embedded_first_text_ms, first_size) = stats::time_ms(|| measure_text(&mut embedded_fs, sample));
    let embedded_ready_ms = t0.elapsed().as_secs_f64() * 1000.0;

    println!("\n-- 新路径：内置字体 --");
    println!("  内置字体库初始化: {:.3} ms（faces={}）", embedded_init_ms, embedded_faces);
    println!(
        "  首行文字排版: {:.3} ms（{:.1}x{:.1}）",
        embedded_first_text_ms, first_size.0, first_size.1
    );
    println!("  启动到首行文字可用: {:.3} ms", embedded_ready_ms);

    let texts: Vec<String> = seed::gen_tree(5000).into_iter().map(|n| n.text).collect();
    let (embedded_5000_ms, _) = stats::time_ms(|| measure_many(&mut embedded_fs, &texts));
    println!("  内置字体测量 5000 节点: {:.1} ms", embedded_5000_ms);

    // 模拟 UI 在系统字体未就绪期间持续工作；主线程没有被扫描卡住。
    let mut ui_ticks = 0usize;
    let mut ready = None;
    while ready.is_none() {
        match rx.try_recv() {
            Ok(v) => ready = Some(v),
            Err(mpsc::TryRecvError::Empty) => {
                std::thread::sleep(std::time::Duration::from_millis(1));
                ui_ticks += 1;
            }
            Err(mpsc::TryRecvError::Disconnected) => break,
        }
    }

    let Some(SystemReady { mut fs, scan_ms, faces }) = ready else {
        println!("\n[失败] 后台线程未返回 FontSystem");
        let _ = bg.join();
        return;
    };

    let system_ready_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let (system_first_text_ms, system_size) = stats::time_ms(|| measure_text(&mut fs, sample));

    println!("\n-- 后台系统字体库 --");
    println!("  后台扫描: {:.1} ms（faces={}）", scan_ms, faces);
    println!("  启动到系统字体库就绪: {:.1} ms", system_ready_ms);
    println!("  等待期间主线程可继续调度: {} 次（未被扫描阻塞）", ui_ticks);
    println!(
        "  切换后首行文字: {:.3} ms（{:.1}x{:.1}）",
        system_first_text_ms, system_size.0, system_size.1
    );

    let old_path_ms = scan_ms + system_first_text_ms;
    println!("\n-- 对比 --");
    println!("  旧路径首行文字可用（串行估算）: {:.1} ms", old_path_ms);
    println!("  新路径首行文字可用: {:.1} ms", embedded_ready_ms);
    println!("  首屏等待减少: {:.1} ms（{:.1}%）", old_path_ms - embedded_ready_ms, (1.0 - embedded_ready_ms / old_path_ms) * 100.0);
    println!("  进程工作集: {:.1} MB", mem::working_set_mb());

    let mut report = stats::Report::new();
    report.put("embedded_font", FAMILY);
    report.put("embedded_font_bytes", EMBEDDED_FONT.len() as u64);
    report.put("embedded_init_ms", embedded_init_ms);
    report.put("embedded_first_text_ms", embedded_first_text_ms);
    report.put("embedded_ready_ms", embedded_ready_ms);
    report.put("embedded_5000_measure_ms", embedded_5000_ms);
    report.put("background_system_scan_ms", scan_ms);
    report.put("system_faces", faces as u64);
    report.put("system_ready_ms", system_ready_ms);
    report.put("system_first_text_ms", system_first_text_ms);
    report.put("old_path_first_text_ms", old_path_ms);
    report.put("saved_ms", old_path_ms - embedded_ready_ms);
    report.put("ui_ticks_while_loading", ui_ticks as u64);
    report.put("mem_mb", mem::working_set_mb());
    report.finish("g5_font");

    let _ = bg.join();
}
