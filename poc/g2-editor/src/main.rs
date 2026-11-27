//! G2：节点内文本编辑器 + 中文 IME
//!
//! 两段验证：
//!   A. 无窗口：用 cosmic-text 的 Editor（Edit trait）跑真实编辑序列，测单键延迟、验证不丢字
//!   B. 开窗口（--window）：接入 winit 的 IME 事件，实测中文输入的 preedit/commit 与候选框定位
//!
//! 要回答：按键处理能不能进 16ms；IME 组字过程会不会丢字/乱序；候选框位置能不能跟住光标。

use cosmic_text::{Action, Attrs, Buffer, Edit, Editor, FontSystem, Metrics, Motion, Shaping};
use poc_common::stats;
use std::time::Instant;

const FONT_SIZE: f32 = 14.0;
const LINE_HEIGHT: f32 = 20.0;
const MAX_W: f32 = 220.0;

fn read_text(ed: &Editor) -> String {
    ed.with_buffer(|b| {
        b.lines
            .iter()
            .map(|l| l.text())
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// 光标在节点内的像素位置（用于 set_ime_cursor_area）
fn cursor_px(ed: &Editor, line_height: f32) -> (f32, f32) {
    let cur = ed.cursor();
    ed.with_buffer(|b| {
        let mut y = 0.0;
        for run in b.layout_runs() {
            if run.line_i == cur.line {
                let mut x = 0.0;
                for g in run.glyphs.iter() {
                    if g.start >= cur.index {
                        break;
                    }
                    x += g.w;
                }
                y = run.line_top;
                return (x, y);
            }
        }
        (0.0, 0.0)
    })
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let interactive = args.iter().any(|a| a == "--window");

    println!("== G2 节点内编辑器 + IME ==");

    let mut fs = FontSystem::new();
    let mut buf = Buffer::new(&mut fs, Metrics::new(FONT_SIZE, LINE_HEIGHT));
    buf.set_size(Some(MAX_W), None);
    buf.set_text("起始文字", &Attrs::new(), Shaping::Advanced, None);
    buf.shape_until_scroll(&mut fs, false);
    let mut ed = Editor::new(buf);

    // 预热：第一次 shaping 会加载字体回退链，必须排除掉
    for c in "预热字形回退链".chars() {
        ed.action(&mut fs, Action::Insert(c));
    }
    let _ = ed.with_buffer_mut(|b| b.shape_until_scroll(&mut fs, false));

    let mut report = stats::Report::new();

    // ---------- A1. 中文单字插入（模拟 IME 已提交） ----------
    let sample = "思维导图渲染引擎布局算法文本整形字形缓存性能预算跨平台抽象";
    let mut per_key = stats::Stats::new();
    let mut lost = 0usize;
    let before = read_text(&ed).chars().count();

    for ch in sample.chars() {
        let t = Instant::now();
        ed.action(&mut fs, Action::Insert(ch));
        // 按键后立刻重新整形，这是"按键到可见"的真实代价
        ed.with_buffer_mut(|b| b.shape_until_scroll(&mut fs, false));
        per_key.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let after = read_text(&ed).chars().count();
    let expect = before + sample.chars().count();
    if after != expect {
        lost = expect - after;
    }

    println!("\n-- 中文插入（每字都重新整形） --");
    per_key.print("单键处理");
    println!(
        "  字数校验: 期望 {} 实得 {} 丢失 {}",
        expect, after, lost
    );
    report.put_stats("ime_commit_key", &per_key);
    report.put("chars_expected", expect as u64);
    report.put("chars_actual", after as u64);
    report.put("chars_lost", lost as u64);

    // ---------- A2. 光标移动 ----------
    let mut motion = stats::Stats::new();
    for i in 0..200 {
        let m = if i % 2 == 0 { Motion::Left } else { Motion::Right };
        let t = Instant::now();
        ed.action(&mut fs, Action::Motion(m));
        motion.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!("\n-- 光标移动 --");
    motion.print("光标左右移动");
    report.put_stats("motion", &motion);

    // ---------- A3. 长文本 + 自动换行（多行节点） ----------
    let long: String = "这是一段用于测试自动换行的长文本内容，节点宽度固定后应当折行显示，"
        .repeat(3);
    let mut wrap_stats = stats::Stats::new();
    ed.action(&mut fs, Action::Motion(Motion::End));
    for ch in long.chars() {
        let t = Instant::now();
        ed.action(&mut fs, Action::Insert(ch));
        ed.with_buffer_mut(|b| b.shape_until_scroll(&mut fs, false));
        wrap_stats.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    println!("\n-- 长文本自动换行（{} 字） --", long.chars().count());
    wrap_stats.print("多行下的单键处理");
    report.put_stats("wrap_key", &wrap_stats);

    // ---------- B. 窗口 + IME ----------
    if interactive {
        println!("\n-- 进入窗口模式：请在窗口里用中文输入法打字 --");
        println!("   观察点: 候选框是否贴着光标、组字过程是否丢字、Esc/退格是否正常");
        run_window();
    } else {
        println!("\n提示: 加 --window 参数可开窗口做真实 IME 人工验证");
    }

    report.finish("g2_editor");
}

// ------------------------------------------------------------------
// 窗口模式：只验证 IME 接入与延迟，不做绘制
// ------------------------------------------------------------------

fn run_window() {
    use winit::application::ApplicationHandler;
    use winit::event::{ElementState, Ime, KeyEvent, WindowEvent};
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::keyboard::{Key, NamedKey};
    use winit::window::{Window, WindowId};

    struct App {
        window: Option<Window>,
        fs: Option<FontSystem>,
        ed: Option<Editor<'static>>,
        preedit: String,
        stats: stats::Stats,
        preedit_len_max: usize,
        commits: usize,
        ime_enabled_events: usize,
        started: Option<Instant>,
    }

    impl ApplicationHandler for App {
        fn resumed(&mut self, el: &ActiveEventLoop) {
            let w = el
                .create_window(
                    Window::default_attributes()
                        .with_title("G2 IME 验证：用中文输入法打字，Esc 退出")
                        .with_inner_size(winit::dpi::LogicalSize::new(640.0, 200.0)),
                )
                .expect("建窗失败");
            w.set_ime_allowed(true);
            let mut fs = FontSystem::new();
            let mut buf = Buffer::new(&mut fs, Metrics::new(FONT_SIZE, LINE_HEIGHT));
            buf.set_size(Some(400.0), None);
            buf.set_text("", &Attrs::new(), Shaping::Advanced, None);
            buf.shape_until_scroll(&mut fs, false);
            // Editor<'static> 需要 owned buffer
            self.ed = Some(Editor::new(buf));
            self.fs = Some(fs);
            self.window = Some(w);
            self.started = Some(Instant::now());
        }

        fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
            let (Some(fs), Some(ed), Some(win)) =
                (self.fs.as_mut(), self.ed.as_mut(), self.window.as_ref())
            else {
                return;
            };

            match event {
                WindowEvent::CloseRequested => el.exit(),
                WindowEvent::Ime(ime) => {
                    let t = Instant::now();
                    match ime {
                        Ime::Enabled => {
                            self.ime_enabled_events += 1;
                            println!("[IME] Enabled");
                        }
                        Ime::Preedit(text, cursor) => {
                            self.preedit = text.clone();
                            self.preedit_len_max = self.preedit_len_max.max(text.chars().count());
                            println!("[IME] Preedit({text:?}, {cursor:?})");
                            // 候选框跟随：把 IME 区域设在光标处
                            let (cx, cy) = cursor_px(ed, LINE_HEIGHT);
                            win.set_ime_cursor_area(
                                winit::dpi::PhysicalPosition::new(cx as i32, cy as i32 + 20),
                                winit::dpi::PhysicalSize::new(2u32, LINE_HEIGHT as u32),
                            );
                        }
                        Ime::Commit(text) => {
                            self.commits += 1;
                            for ch in text.chars() {
                                ed.action(fs, Action::Insert(ch));
                            }
                            ed.with_buffer_mut(|b| b.shape_until_scroll(fs, false));
                            self.preedit.clear();
                            println!("[IME] Commit({text:?}) → 当前文本: {:?}", read_text(ed));
                        }
                        Ime::Disabled => println!("[IME] Disabled"),
                    }
                    self.stats.push(t.elapsed().as_secs_f64() * 1000.0);
                }
                WindowEvent::KeyboardInput {
                    event:
                        KeyEvent {
                            logical_key,
                            state: ElementState::Pressed,
                            ..
                        },
                    ..
                } => match logical_key {
                    Key::Named(NamedKey::Escape) => {
                        println!("\n-- 窗口模式统计 --");
                        self.stats.print("IME 事件处理");
                        println!(
                            "  IME Enabled 次数={}  Commit 次数={}  preedit 最长={} 字",
                            self.ime_enabled_events, self.commits, self.preedit_len_max
                        );
                        println!("  当前文本: {:?}", read_text(ed));
                        el.exit();
                    }
                    Key::Named(NamedKey::Backspace) => {
                        ed.action(fs, Action::Backspace);
                    }
                    Key::Named(NamedKey::Enter) => {
                        ed.action(fs, Action::Enter);
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        ed.action(fs, Action::Motion(Motion::Left));
                    }
                    Key::Named(NamedKey::ArrowRight) => {
                        ed.action(fs, Action::Motion(Motion::Right));
                    }
                    Key::Character(s) => {
                        for ch in s.chars() {
                            ed.action(fs, Action::Insert(ch));
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    let el = EventLoop::new().expect("event loop 创建失败");
    let mut app = App {
        window: None,
        fs: None,
        ed: None,
        preedit: String::new(),
        stats: stats::Stats::new(),
        preedit_len_max: 0,
        commits: 0,
        ime_enabled_events: 0,
        started: None,
    };
    // 60 秒没人操作就自动退出，避免卡住
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(60));
        println!("\n[窗口模式] 60 秒无退出，自动结束");
        std::process::exit(0);
    });
    let _ = el.run_app(&mut app);
}
