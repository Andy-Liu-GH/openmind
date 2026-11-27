//! 进程工作集内存读取（仅测量用，不属于产品代码）。
//!
//! 直接声明 kernel32 的 K32GetProcessMemoryInfo，避免为了一次测量引入
//! windows-sys 依赖树。

#[cfg(windows)]
mod imp {
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCounters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(
            process: isize,
            counters: *mut ProcessMemoryCounters,
            cb: u32,
        ) -> i32;
    }

    pub fn working_set_bytes() -> usize {
        let mut c = ProcessMemoryCounters::default();
        c.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
        unsafe {
            let ok = K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut c,
                std::mem::size_of::<ProcessMemoryCounters>() as u32,
            );
            if ok != 0 {
                c.working_set_size
            } else {
                0
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn working_set_bytes() -> usize {
        0
    }
}

pub fn working_set_bytes() -> usize {
    imp::working_set_bytes()
}

pub fn working_set_mb() -> f64 {
    working_set_bytes() as f64 / (1024.0 * 1024.0)
}
