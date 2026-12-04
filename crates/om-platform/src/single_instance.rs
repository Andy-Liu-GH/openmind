//! 单实例（M12-02）：本机回环 socket 判定 + 传参，Windows 上再加命名互斥量兜底。
//!
//! 主实例监听由实例名哈希得到的端口；后续进程连上去把命令行里的文件路径发一行，
//! 主实例用一行确认回应「窗口是否已就绪」。只有窗口真的建好之后才确认送达，
//! 因此崩溃/卡在初始化阶段的无窗口进程不会把新实例的启动请求吞掉。
//! 端口被无关程序占用时返回「已有实例」并让调用方走转发；转发也失败则调用方
//! 按独立实例启动，不阻塞用户。

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PORT_BASE: u16 = 47_000;
const PORT_SPAN: u16 = 1_000;
/// 命名实例哈希到的端口被无关程序占用时，向后探测的候选数量。
const PORT_CANDIDATES: u16 = 8;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(400);
const READ_TIMEOUT: Duration = Duration::from_millis(800);
/// 探测陌生端口时只等这么点回执，避免被无关监听程序拖慢启动。
const PROBE_TIMEOUT: Duration = Duration::from_millis(500);
/// 新协议前缀：老版本会把整行当路径，因此仍能读走并回执（只是不认命令）。
const OPEN_PREFIX: &str = "OM-OPEN\t";
/// 要求「没有窗口的僵尸实例」让出实例名。
const QUIT_COMMAND: &str = "OM-QUIT";

/// 主实例句柄：持有互斥量与请求接收端。进程存活期间必须不 drop。
pub struct Instance {
    requests: Receiver<PathBuf>,
    guard: InstanceGuard,
    ready: ReadyHandle,
}

/// 拆分后的互斥量守卫，留在主线程保证进程退出前一直被持有。
///
/// drop 时会顺带让监听线程退出，端口随之释放。进程正常退出时本来就会回收，
/// 但测试与「切换实例」场景需要能干净地交还名字与端口。
pub struct InstanceGuard {
    _mutex: mutex::MutexGuard,
    /// 监听线程的退出标记
    stop: Arc<AtomicBool>,
    /// 监听地址，用来唤醒阻塞在 accept 上的线程
    address: SocketAddr,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // 自连一次把 accept 叫醒；连不上也无所谓，线程下一次收到连接时会看到标记
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_millis(50));
    }
}

/// 主实例的窗口就绪标记；由 UI 线程在建好窗口后置位，关闭时清位。
///
/// 转发方只认「已就绪」的主实例，避免窗口已销毁或初始化卡死的进程继续吞请求。
#[derive(Clone)]
pub struct ReadyHandle {
    ready: Arc<AtomicBool>,
}

impl ReadyHandle {
    pub fn mark_ready(&self) {
        self.ready.store(true, Ordering::SeqCst);
    }

    pub fn mark_stopping(&self) {
        self.ready.store(false, Ordering::SeqCst);
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }
}

impl Instance {
    /// 成为主实例；已有实例在运行时返回 `Ok(None)`。
    pub fn acquire(name: &str) -> std::io::Result<Option<Self>> {
        Self::acquire_inner(name, None)
    }

    /// 同 `acquire`，但若已有实例长时间没有窗口（初始化卡死/窗口已销毁），
    /// 允许它收到转发后自行退出，把实例名让给新进程。
    pub fn acquire_with_takeover(
        name: &str,
        stale_after: Duration,
    ) -> std::io::Result<Option<Self>> {
        Self::acquire_inner(name, Some(stale_after))
    }

    fn acquire_inner(name: &str, takeover: Option<Duration>) -> std::io::Result<Option<Self>> {
        // 互斥量先判：Windows 上进程崩溃会自动释放，不会留下假占用
        let Some(guard) = mutex::MutexGuard::acquire(&format!("Local\\{name}")) else {
            return Ok(None);
        };
        // 哈希端口可能被无关程序占用：向后探测几个邻端口。本机只有一个
        // OpenMind 实例时一定绑得上；转发方按同一顺序探测，能找到实际端口。
        let mut listener = None;
        for port in candidate_ports(name) {
            match TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
                Ok(bound) => {
                    listener = Some(bound);
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => continue,
                Err(error) => return Err(error),
            }
        }
        let Some(listener) = listener else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                "候选端口全部被占用",
            ));
        };
        let ready = ReadyHandle {
            ready: Arc::new(AtomicBool::new(false)),
        };
        let flag = Arc::clone(&ready.ready);
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let address = listener.local_addr().unwrap_or(SocketAddr::from((
            Ipv4Addr::LOCALHOST,
            candidate_ports(name).next().unwrap_or(PORT_BASE),
        )));
        let (sender, requests) = channel();
        std::thread::spawn(move || {
            let started = Instant::now();
            for stream in listener.incoming() {
                // 守卫已 drop：不再接新请求，退出并释放端口
                if stop_flag.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else {
                    continue;
                };
                let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
                let mut line = String::new();
                {
                    let mut reader = BufReader::new(&stream);
                    if reader.read_line(&mut line).is_err() {
                        continue;
                    }
                }
                let text = line.trim_end_matches(['\r', '\n']);
                if text == QUIT_COMMAND {
                    // 调用方已确认窗口不在了：应答后退出交还实例名，清掉僵尸进程
                    let _ = stream.write_all(b"q\n");
                    let _ = stream.flush();
                    std::process::exit(0);
                }
                let payload = text.strip_prefix(OPEN_PREFIX).unwrap_or(text);
                if flag.load(Ordering::SeqCst) {
                    let path = payload.to_owned();
                    if sender.send(PathBuf::from(path)).is_err() {
                        break;
                    }
                    // 回「就绪」时带上自己的 PID：转发方可以据此确认窗口真的还在，
                    // 而不是一个窗口已销毁、只剩监听线程的僵尸进程
                    let _ = stream.write_all(format!("1 {}\n", std::process::id()).as_bytes());
                } else if takeover.is_some_and(|stale_after| started.elapsed() >= stale_after) {
                    // 长时间没有窗口：告知对方「旧实例已失效」后自行退出，
                    // 让新进程重新拿到实例名并正常开窗。
                    let _ = stream.write_all(b"s\n");
                    let _ = stream.flush();
                    std::process::exit(0);
                } else {
                    // 窗口仍在初始化：先回「未就绪」，让新进程稍后重试
                    let _ = stream.write_all(b"0\n");
                }
            }
        });
        Ok(Some(Self {
            requests,
            guard: InstanceGuard {
                _mutex: guard,
                stop,
                address,
            },
            ready,
        }))
    }

    /// 拆出请求接收端与窗口就绪句柄，守卫留在主线程。
    pub fn split(self) -> (Receiver<PathBuf>, InstanceGuard, ReadyHandle) {
        (self.requests, self.guard, self.ready)
    }
}

/// 转发结果。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ForwardOutcome {
    /// 主实例窗口已就绪，请求已交过去
    Delivered,
    /// 主实例正在启动（窗口还没建好），稍后重试
    Pending,
    /// 没有可用的主实例（不存在、已失效或旧版不回应）
    Absent,
}

/// 把打开请求发给主实例。`path` 为空表示只把已有窗口提到前台。
pub fn forward_open_request(
    name: &str,
    path: Option<&std::path::Path>,
) -> std::io::Result<ForwardOutcome> {
    Ok(forward_open_request_detailed(name, path)?.0)
}

/// 同 `forward_open_request`，另外返回对端 PID。
///
/// 调用方可以用它确认「已就绪」的主实例是否真有可见窗口：
/// 窗口销毁后监听线程可能还在（僵尸实例），这时应把结果降级为 `Absent`
/// 并自己开窗，而不是把用户的启动请求吞掉。
pub fn forward_open_request_detailed(
    name: &str,
    path: Option<&std::path::Path>,
) -> std::io::Result<(ForwardOutcome, Option<u32>)> {
    let mut line = String::from(OPEN_PREFIX);
    line.push_str(
        &path
            .map(|path| path.display().to_string())
            .unwrap_or_default(),
    );
    line.push('\n');
    for address in candidate_addresses(name) {
        let Ok(mut stream) = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) else {
            continue;
        };
        let _ = stream.set_write_timeout(Some(CONNECT_TIMEOUT));
        let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
        if stream.write_all(line.as_bytes()).is_err() || stream.flush().is_err() {
            continue;
        }
        let mut ack = String::new();
        match BufReader::new(&stream).read_line(&mut ack) {
            // 连上却没人应：多半是占用端口的无关程序，换下一个候选端口
            Ok(0) | Err(_) => continue,
            Ok(_) => {
                let mut parts = ack.split_whitespace();
                let tag = parts.next().unwrap_or_default();
                let pid = parts.next().and_then(|value| value.parse::<u32>().ok());
                match tag {
                    "1" => return Ok((ForwardOutcome::Delivered, pid)),
                    // 旧实例长时间没有窗口，已自行让位
                    "s" => return Ok((ForwardOutcome::Absent, None)),
                    // 窗口仍在初始化：先回「未就绪」，让新进程稍后重试
                    "0" => return Ok((ForwardOutcome::Pending, None)),
                    // 不认识的回应：不是 OpenMind，继续探测
                    _ => continue,
                }
            }
        }
    }
    Ok((ForwardOutcome::Absent, None))
}

/// 让「窗口已销毁、只剩监听线程」的旧实例退出，交还实例名。
///
/// 返回 `true` 表示对端确认并已退出（调用方可以重新 `acquire`）。
pub fn request_quit(name: &str) -> bool {
    for address in candidate_addresses(name) {
        let Ok(mut stream) = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) else {
            continue;
        };
        let _ = stream.set_write_timeout(Some(CONNECT_TIMEOUT));
        let _ = stream.set_read_timeout(Some(PROBE_TIMEOUT));
        if stream
            .write_all(format!("{QUIT_COMMAND}\n").as_bytes())
            .is_err()
            || stream.flush().is_err()
        {
            continue;
        }
        let mut ack = String::new();
        if BufReader::new(&stream).read_line(&mut ack).is_ok() && ack.trim() == "q" {
            return true;
        }
    }
    false
}

fn candidate_addresses(name: &str) -> impl Iterator<Item = SocketAddr> {
    candidate_ports(name).map(|port| SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
}

/// 指定进程是否存在带标题的可见顶层窗口。
///
/// 用于识别「监听线程还在、窗口已经不在了」的僵尸实例；非 Windows 平台没有
/// 等价的廉价检查，按存活处理。
#[cfg(windows)]
pub fn process_has_visible_window(pid: u32) -> bool {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            callback: extern "system" fn(*mut c_void, isize) -> i32,
            param: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: *mut c_void, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn GetWindowTextLengthW(hwnd: *mut c_void) -> i32;
    }

    struct Probe {
        pid: u32,
        found: bool,
    }

    extern "system" fn visit(hwnd: *mut c_void, param: isize) -> i32 {
        // SAFETY: param 来自下面 `&mut probe` 的指针，枚举期间保持有效
        let probe = unsafe { &mut *(param as *mut Probe) };
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut owner) };
        if owner == probe.pid
            && unsafe { IsWindowVisible(hwnd) } != 0
            && unsafe { GetWindowTextLengthW(hwnd) } > 0
        {
            probe.found = true;
            return 0;
        }
        1
    }

    let mut probe = Probe { pid, found: false };
    unsafe { EnumWindows(visit, &mut probe as *mut Probe as isize) };
    probe.found
}

#[cfg(not(windows))]
pub fn process_has_visible_window(_pid: u32) -> bool {
    true
}

/// 是否存在标题包含 `needle` 的可见顶层窗口。
///
/// 旧版主实例回执里没有 PID，无法直接确认它是谁；用它兜底判断
/// 「本机到底有没有一个 OpenMind 窗口」，避免把请求交给无窗口的僵尸进程。
#[cfg(windows)]
pub fn has_visible_window_with_title_containing(needle: &str) -> bool {
    use std::ffi::c_void;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            callback: extern "system" fn(*mut c_void, isize) -> i32,
            param: isize,
        ) -> i32;
        fn IsWindowVisible(hwnd: *mut c_void) -> i32;
        fn GetWindowTextW(hwnd: *mut c_void, text: *mut u16, max: i32) -> i32;
    }

    struct Probe {
        needle: Vec<u16>,
        found: bool,
    }

    extern "system" fn visit(hwnd: *mut c_void, param: isize) -> i32 {
        // SAFETY: param 来自下面 `&mut probe` 的指针，枚举期间保持有效
        let probe = unsafe { &mut *(param as *mut Probe) };
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        let mut buffer = [0u16; 512];
        let length = unsafe { GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
        if length <= 0 {
            return 1;
        }
        let title = String::from_utf16_lossy(&buffer[..length as usize]);
        if title.contains(&String::from_utf16_lossy(&probe.needle)) {
            probe.found = true;
            return 0;
        }
        1
    }

    let mut probe = Probe {
        needle: needle.encode_utf16().collect(),
        found: false,
    };
    unsafe { EnumWindows(visit, &mut probe as *mut Probe as isize) };
    probe.found
}

#[cfg(not(windows))]
pub fn has_visible_window_with_title_containing(_needle: &str) -> bool {
    true
}

/// 监听地址；测试用来确认 drop 之后端口确实被释放。
#[cfg(test)]
impl Instance {
    fn listening_address(&self) -> SocketAddr {
        self.guard.address
    }
}

/// 实例名对应的首选端口（第一个候选）。仅供测试断言使用。
#[cfg(test)]
fn address_for(name: &str) -> SocketAddr {
    let port = candidate_ports(name).next().unwrap_or(PORT_BASE);
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
}

fn candidate_ports(name: &str) -> impl Iterator<Item = u16> {
    // FNV-1a：跨平台稳定，避免 std 哈希每次启动随机
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let base = (hash % u64::from(PORT_SPAN)) as u16;
    (0..PORT_CANDIDATES).map(move |offset| PORT_BASE + (base + offset) % PORT_SPAN)
}

#[cfg(windows)]
mod mutex {
    use std::ffi::c_void;
    use std::ptr;

    const ERROR_ALREADY_EXISTS: u32 = 183;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            attributes: *mut c_void,
            initial_owner: i32,
            name: *const u16,
        ) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn GetLastError() -> u32;
    }

    pub struct MutexGuard {
        handle: *mut c_void,
    }

    impl MutexGuard {
        /// 返回 `None` 表示同名互斥量已存在（已有实例）。
        pub fn acquire(name: &str) -> Option<Self> {
            let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let handle = unsafe { CreateMutexW(ptr::null_mut(), 0, wide.as_ptr()) };
            if handle.is_null() {
                return None;
            }
            if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
                unsafe { CloseHandle(handle) };
                return None;
            }
            Some(Self { handle })
        }
    }

    impl Drop for MutexGuard {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.handle) };
        }
    }
}

#[cfg(not(windows))]
mod mutex {
    /// 非 Windows 由 socket 绑定本身充当单实例锁。
    pub struct MutexGuard;

    impl MutexGuard {
        pub fn acquire(_name: &str) -> Option<Self> {
            Some(Self)
        }
    }
}

#[cfg(test)]
mod tests;
