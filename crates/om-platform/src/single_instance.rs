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
const CONNECT_TIMEOUT: Duration = Duration::from_millis(400);
const READ_TIMEOUT: Duration = Duration::from_millis(800);

/// 主实例句柄：持有互斥量与请求接收端。进程存活期间必须不 drop。
pub struct Instance {
    requests: Receiver<PathBuf>,
    guard: InstanceGuard,
    ready: ReadyHandle,
}

/// 拆分后的互斥量守卫，留在主线程保证进程退出前一直被持有。
pub struct InstanceGuard {
    _mutex: mutex::MutexGuard,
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
        let address = address_for(name);
        let listener = match TcpListener::bind(address) {
            Ok(listener) => listener,
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => return Ok(None),
            Err(error) => return Err(error),
        };
        let ready = ReadyHandle {
            ready: Arc::new(AtomicBool::new(false)),
        };
        let flag = Arc::clone(&ready.ready);
        let (sender, requests) = channel();
        std::thread::spawn(move || {
            let started = Instant::now();
            for stream in listener.incoming() {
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
                if flag.load(Ordering::SeqCst) {
                    let path = line.trim_end_matches(['\r', '\n']).to_owned();
                    if sender.send(PathBuf::from(path)).is_err() {
                        break;
                    }
                    let _ = stream.write_all(b"1\n");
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
            guard: InstanceGuard { _mutex: guard },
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
    let address = address_for(name);
    let Ok(mut stream) = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) else {
        return Ok(ForwardOutcome::Absent);
    };
    stream.set_write_timeout(Some(CONNECT_TIMEOUT))?;
    stream.set_read_timeout(Some(READ_TIMEOUT))?;
    let mut line = path
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    stream.flush()?;
    let mut ack = String::new();
    match BufReader::new(&stream).read_line(&mut ack) {
        Ok(0) => Ok(ForwardOutcome::Absent),
        Ok(_) => Ok(match ack.trim() {
            "1" => ForwardOutcome::Delivered,
            "s" => ForwardOutcome::Absent,
            _ => ForwardOutcome::Pending,
        }),
        // 旧版主实例只收请求不回应：按不可用处理，让新进程自己开窗
        Err(_) => Ok(ForwardOutcome::Absent),
    }
}

fn address_for(name: &str) -> SocketAddr {
    // FNV-1a：跨平台稳定，避免 std 哈希每次启动随机
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let port = PORT_BASE + (hash % u64::from(PORT_SPAN)) as u16;
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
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
mod tests {
    use super::*;

    fn unique_name(label: &str) -> String {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        format!("OpenMindTest.{label}.{stamp}")
    }

    #[test]
    fn port_is_stable_for_same_name_and_differs_for_other_names() {
        assert_eq!(address_for("OpenMind"), address_for("OpenMind"));
        assert_ne!(address_for("OpenMind"), address_for("OpenMind.2"));
        let address = address_for("OpenMind");
        assert_eq!(address.ip(), std::net::IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert!((PORT_BASE..PORT_BASE + PORT_SPAN).contains(&address.port()));
    }

    #[test]
    fn second_acquire_reports_existing_and_forward_reaches_primary() {
        let name = unique_name("single");
        let instance = Instance::acquire(&name).unwrap().expect("首个实例获得锁");
        assert!(
            Instance::acquire(&name).unwrap().is_none(),
            "同名第二个实例应被拒绝"
        );

        let (requests, _guard, ready) = instance.split();
        ready.mark_ready();
        let target = std::env::temp_dir().join("forwarded.omind");
        assert_eq!(
            forward_open_request(&name, Some(&target)).unwrap(),
            ForwardOutcome::Delivered
        );
        let received = requests
            .recv_timeout(Duration::from_secs(2))
            .expect("主实例应收到转发路径");
        assert_eq!(received, target);

        // 只激活窗口（空路径）也能送达
        assert_eq!(
            forward_open_request(&name, None).unwrap(),
            ForwardOutcome::Delivered
        );
        let activate = requests
            .recv_timeout(Duration::from_secs(2))
            .expect("应收到激活请求");
        assert!(activate.as_os_str().is_empty());
    }

    #[test]
    fn forward_reports_pending_until_window_is_ready() {
        let name = unique_name("pending");
        let instance = Instance::acquire(&name).unwrap().expect("首个实例获得锁");
        let (requests, _guard, ready) = instance.split();
        // 窗口还没建好：请求不能被吞掉，也不能声称送达
        assert_eq!(
            forward_open_request(&name, None).unwrap(),
            ForwardOutcome::Pending
        );
        assert!(requests.recv_timeout(Duration::from_millis(200)).is_err());

        ready.mark_ready();
        assert_eq!(
            forward_open_request(&name, None).unwrap(),
            ForwardOutcome::Delivered
        );
        assert!(requests.recv_timeout(Duration::from_secs(2)).is_ok());

        // 关闭窗口后重新变为「未就绪」，新实例可以接管
        ready.mark_stopping();
        assert_eq!(
            forward_open_request(&name, None).unwrap(),
            ForwardOutcome::Pending
        );
    }

    #[test]
    fn forward_without_primary_reports_absent() {
        let name = unique_name("nobody");
        assert_eq!(
            forward_open_request(&name, None).unwrap(),
            ForwardOutcome::Absent
        );
    }
}
