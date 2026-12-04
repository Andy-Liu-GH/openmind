//! 屏幕取色：直接读鼠标所在像素，返回 `#RRGGBB`。
//!
//! 只依赖 user32/gdi32，不引入额外 crate；取色失败（远程桌面、独占全屏等）
//! 返回 `None`，调用方保持原颜色不变。

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[link(name = "user32")]
extern "system" {
    fn GetCursorPos(point: *mut Point) -> i32;
    fn GetDC(window: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
}

#[link(name = "gdi32")]
extern "system" {
    fn GetPixel(device: *mut std::ffi::c_void, x: i32, y: i32) -> u32;
    fn ReleaseDC(window: *mut std::ffi::c_void, device: *mut std::ffi::c_void) -> i32;
}

/// 鼠标当前位置的屏幕像素；`CLR_INVALID`（0xFFFFFFFF）视为失败。
pub(crate) fn cursor_color_hex() -> Option<String> {
    let mut point = Point { x: 0, y: 0 };
    // SAFETY: 两个 Win32 调用都只读屏幕状态，DC 用完立即释放。
    unsafe {
        if GetCursorPos(&mut point) == 0 {
            return None;
        }
        let device = GetDC(std::ptr::null_mut());
        if device.is_null() {
            return None;
        }
        let pixel = GetPixel(device, point.x, point.y);
        ReleaseDC(std::ptr::null_mut(), device);
        if pixel == u32::MAX {
            return None;
        }
        // COLORREF: 0x00BBGGRR
        Some(format!(
            "#{:02X}{:02X}{:02X}",
            (pixel >> 16) & 0xFF,
            (pixel >> 8) & 0xFF,
            pixel & 0xFF
        ))
    }
}
