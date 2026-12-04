use super::*;

/// 本模块测试都会真的开监听端口，并发跑时端口可能互串，统一串行。
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn unique_name(label: &str) -> String {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    format!("OpenMindTest.{label}.{stamp}")
}

#[test]
fn port_is_stable_for_same_name_and_differs_for_other_names() {
    let _serial = serial();
    assert_eq!(address_for("OpenMind"), address_for("OpenMind"));
    assert_ne!(address_for("OpenMind"), address_for("OpenMind.2"));
    let address = address_for("OpenMind");
    assert_eq!(address.ip(), std::net::IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert!((PORT_BASE..PORT_BASE + PORT_SPAN).contains(&address.port()));
}

#[test]
fn second_acquire_reports_existing_and_forward_reaches_primary() {
    let _serial = serial();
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
    // 回执里带对端 PID，转发方能据此确认窗口是否真的还在
    let (outcome, peer) = forward_open_request_detailed(&name, Some(&target)).unwrap();
    assert_eq!(outcome, ForwardOutcome::Delivered);
    assert_eq!(peer, Some(std::process::id()));
    // 这次也会投递一条请求，消费掉以免干扰后面的「激活」断言
    assert_eq!(
        requests.recv_timeout(Duration::from_secs(2)).unwrap(),
        target
    );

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
    let _serial = serial();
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
fn occupied_hash_port_falls_back_to_next_candidate() {
    let _serial = serial();
    let name = unique_name("conflict");
    // 用无关 listener 占住首选端口，模拟端口被别的程序占用
    let blocker = TcpListener::bind(address_for(&name)).expect("占住首选端口");
    let instance = Instance::acquire(&name)
        .unwrap()
        .expect("首选端口被占时应换备用端口，而不是误判为已有实例");
    let (requests, _guard, ready) = instance.split();
    ready.mark_ready();
    // 转发要跳过不应答的首选端口，落到真正的 OpenMind 监听上
    assert_eq!(
        forward_open_request(&name, None).unwrap(),
        ForwardOutcome::Delivered
    );
    assert!(requests.recv_timeout(Duration::from_secs(3)).is_ok());
    drop(blocker);
}

#[test]
fn quit_request_reports_absent_when_nothing_listens() {
    let _serial = serial();
    let name = unique_name("noquit");
    assert!(!request_quit(&name), "没有实例时不应声称已退出");
}

#[test]
fn forward_without_primary_reports_absent() {
    let _serial = serial();
    let name = unique_name("nobody");
    assert_eq!(
        forward_open_request(&name, None).unwrap(),
        ForwardOutcome::Absent
    );
}

/// 守卫 drop 之后监听线程必须退出、端口与实例名一起交还。
///
/// 早年的测试全靠「每个用例用不同实例名」躲端口互串，一旦哈希撞到同一段候选端口，
/// 前一个用例残留的监听线程会替后一个用例应答，表现为偶发失败。这里直接把释放行为钉住。
#[test]
fn dropping_guard_releases_port_and_instance_name() {
    let _serial = serial();
    let name = unique_name("release");
    let instance = Instance::acquire(&name).unwrap().expect("首个实例获得锁");
    let address = instance.listening_address();
    let (_requests, guard, _ready) = instance.split();
    drop(guard);
    let mut released = false;
    for _ in 0..50 {
        match TcpListener::bind(address) {
            Ok(listener) => {
                drop(listener);
                released = true;
                break;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    assert!(released, "守卫 drop 后监听端口应释放");
    assert!(
        Instance::acquire(&name).unwrap().is_some(),
        "互斥量随守卫释放，同名应当能重新拿到实例"
    );
}
