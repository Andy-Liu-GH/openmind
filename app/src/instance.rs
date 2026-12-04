//! 单实例启动：已有实例则在运行时转发文件并退出，否则接管窗口。

use super::*;

/// 启动窗口。已有实例在运行时把文件转发过去并退出（M12-02）。
pub(crate) fn launch_window(initial: Option<PathBuf>) {
    match om_platform::single_instance::Instance::acquire_with_takeover(
        INSTANCE_NAME,
        STALE_INSTANCE,
    ) {
        Ok(Some(instance)) => {
            om_platform::logging::log("获得实例名，作为主实例开窗");
            run_window(initial, Some(instance));
        }
        Ok(None) => wait_for_existing_instance(initial),
        Err(error) => {
            om_platform::logging::log(format!("单实例检查失败，按独立实例启动: {error}"));
            eprintln!("单实例检查失败，按独立实例启动: {error}");
            run_window(initial, None);
        }
    }
}

/// 实例名已被占用：窗口就绪就转发请求，正在启动就稍等，
/// 无窗口或长时间无响应则接管并自己开窗，避免「双击没反应」。
pub(crate) fn wait_for_existing_instance(initial: Option<PathBuf>) {
    use om_platform::single_instance::{
        forward_open_request_detailed, has_visible_window_with_title_containing,
        process_has_visible_window, ForwardOutcome, Instance,
    };
    om_platform::logging::log("实例名已被占用，尝试把打开请求转交给已有窗口");
    let deadline = Instant::now() + FORWARD_TIMEOUT;
    loop {
        match forward_open_request_detailed(INSTANCE_NAME, initial.as_deref()) {
            Ok((ForwardOutcome::Delivered, peer)) => {
                // 对端回了「就绪」但实际没有可见窗口（窗口已销毁、只剩监听线程）：
                // 不能再把启动请求交给它，直接开一个独立窗口。
                // 旧版回执没有 PID 时，用「本机是否存在 OpenMind 窗口」兜底判断。
                let windowless = match peer {
                    Some(pid) => !process_has_visible_window(pid),
                    None => !has_visible_window_with_title_containing("— OpenMind"),
                };
                if windowless {
                    // 先请这个只剩监听线程的旧实例退场，再接管实例名；
                    // 让位失败仍开独立窗口，不阻塞用户。
                    if om_platform::single_instance::request_quit(INSTANCE_NAME) {
                        for _ in 0..15 {
                            std::thread::sleep(Duration::from_millis(100));
                            if let Ok(Some(instance)) =
                                Instance::acquire_with_takeover(INSTANCE_NAME, STALE_INSTANCE)
                            {
                                om_platform::logging::log("僵尸实例已退出，接管实例名并开窗");
                                run_window(initial, Some(instance));
                                return;
                            }
                        }
                    }
                    om_platform::logging::log("对端无可见窗口且未让位，按独立窗口启动");
                    run_window(initial, None);
                    return;
                }
                om_platform::logging::log("请求已转交给正在运行的窗口，本进程退出");
                println!("已转交给正在运行的 OpenMind 窗口");
                return;
            }
            Ok((ForwardOutcome::Pending, _)) => {}
            Ok((ForwardOutcome::Absent, _)) | Err(_) => {
                // 旧实例已失效或根本没在监听：尝试重新拿到实例名
                if let Ok(Some(instance)) =
                    Instance::acquire_with_takeover(INSTANCE_NAME, STALE_INSTANCE)
                {
                    om_platform::logging::log("旧实例已让位，接管实例名并开窗");
                    run_window(initial, Some(instance));
                    return;
                }
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    // 实例名仍被占用：不阻塞用户，直接开一个独立窗口
    om_platform::logging::log("已有实例无响应，按独立窗口启动");
    run_window(initial, None);
}

pub(crate) fn run_window(
    initial: Option<PathBuf>,
    instance: Option<om_platform::single_instance::Instance>,
) {
    om_platform::logging::log(format!(
        "进入窗口模式（主实例={}，初始文件={:?}）",
        instance.is_some(),
        initial
    ));
    if let Err(error) = om_app::window::run(initial, instance) {
        om_platform::logging::log(format!("窗口模式失败: {error}"));
        eprintln!("窗口模式失败: {error}");
        std::process::exit(1);
    }
}
