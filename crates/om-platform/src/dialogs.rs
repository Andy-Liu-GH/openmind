//! 原生文件选择/保存对话框（M07-01/M07-03）。
//!
//! 非 Windows 平台暂不提供对话框，返回 `None`；调用方按「用户取消」处理。
//! Windows 直接调用 comdlg32，不引入额外依赖，避免为两个对话框拖进整棵 UI 库。

use std::path::{Path, PathBuf};

/// 文件类型过滤器，对应原生对话框里的下拉选项。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileFilter {
    pub label: String,
    /// 形如 `*.omind`；多个后缀用 `;` 分隔
    pub pattern: String,
}

impl FileFilter {
    pub fn new(label: impl Into<String>, pattern: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            pattern: pattern.into(),
        }
    }
}

/// 选择已有文件；取消或平台不支持时返回 `None`。
pub fn open_file(title: &str, filters: &[FileFilter]) -> Option<PathBuf> {
    platform::open_file(title, filters)
}

/// 选择保存位置；`suggested` 用于预填文件名与初始目录。
pub fn save_file(title: &str, suggested: &Path, filters: &[FileFilter]) -> Option<PathBuf> {
    platform::save_file(title, suggested, filters)
}

#[cfg(windows)]
mod platform {
    use super::{FileFilter, Path, PathBuf};
    use std::ffi::c_void;
    use std::ptr;

    const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_EXPLORER: u32 = 0x0008_0000;
    const DEFAULT_EXTENSION: &str = "omind";
    const FILE_BUFFER_UNITS: usize = 32 * 1024;

    /// 与 `OPENFILENAMEW` 逐字段对齐；`lpstrFile` 等内容由调用方保证存活。
    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: *mut c_void,
        h_instance: *mut c_void,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *mut c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
        fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// 过滤器要求「标签\0模式\0…\0\0」，末尾双 NUL 结束。
    fn filter_buffer(filters: &[FileFilter]) -> Vec<u16> {
        let mut buffer = Vec::new();
        for filter in filters {
            buffer.extend(wide(&filter.label));
            buffer.extend(wide(&filter.pattern));
        }
        if filters.is_empty() {
            buffer.extend(wide("所有文件"));
            buffer.extend(wide("*.*"));
        }
        buffer.push(0);
        buffer
    }

    pub fn open_file(title: &str, filters: &[FileFilter]) -> Option<PathBuf> {
        show(true, title, None, "", filters, DEFAULT_EXTENSION)
    }

    pub fn save_file(title: &str, suggested: &Path, filters: &[FileFilter]) -> Option<PathBuf> {
        let directory = suggested
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        let name = suggested
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let extension = default_extension(filters);
        show(false, title, directory, &name, filters, &extension)
    }

    /// 保存对话框的默认扩展名取自第一个过滤器，避免「导出 Markdown」
    /// 时被硬编码的 `.omind` 覆盖。
    fn default_extension(filters: &[FileFilter]) -> String {
        filters
            .first()
            .and_then(|filter| filter.pattern.split(';').next())
            .and_then(|pattern| pattern.trim().strip_prefix("*."))
            .map(str::to_owned)
            .unwrap_or_else(|| DEFAULT_EXTENSION.to_owned())
    }

    fn show(
        open: bool,
        title: &str,
        directory: Option<&Path>,
        suggested_name: &str,
        filters: &[FileFilter],
        default_extension: &str,
    ) -> Option<PathBuf> {
        let mut file_buffer = vec![0u16; FILE_BUFFER_UNITS];
        for (slot, unit) in file_buffer.iter_mut().zip(suggested_name.encode_utf16()) {
            *slot = unit;
        }
        let title_wide = wide(title);
        let filters_wide = filter_buffer(filters);
        let directory_wide = directory.map(|path| wide(&path.to_string_lossy()));
        let extension_wide = wide(default_extension);

        let mut ofn: OpenFileNameW = unsafe { std::mem::zeroed() };
        ofn.l_struct_size = std::mem::size_of::<OpenFileNameW>() as u32;
        ofn.lpstr_filter = filters_wide.as_ptr();
        ofn.n_filter_index = 1;
        ofn.lpstr_file = file_buffer.as_mut_ptr();
        ofn.n_max_file = file_buffer.len() as u32;
        ofn.lpstr_initial_dir = directory_wide
            .as_ref()
            .map_or(ptr::null(), |value| value.as_ptr());
        ofn.lpstr_title = title_wide.as_ptr();
        ofn.lpstr_def_ext = extension_wide.as_ptr();
        ofn.flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
        if open {
            ofn.flags |= OFN_FILEMUSTEXIST;
        } else {
            ofn.flags |= OFN_OVERWRITEPROMPT;
        }

        let accepted = unsafe {
            if open {
                GetOpenFileNameW(&mut ofn)
            } else {
                GetSaveFileNameW(&mut ofn)
            }
        };
        if accepted == 0 {
            return None;
        }
        let end = file_buffer
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(file_buffer.len());
        if end == 0 {
            return None;
        }
        Some(PathBuf::from(String::from_utf16_lossy(&file_buffer[..end])))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn filter_buffer_is_double_nul_terminated() {
            let buffer = filter_buffer(&[
                FileFilter::new("OpenMind 文档", "*.omind"),
                FileFilter::new("所有文件", "*.*"),
            ]);
            assert_eq!(buffer.last(), Some(&0));
            assert_eq!(buffer.get(buffer.len() - 2), Some(&0), "结尾必须是双 NUL");
            let text = String::from_utf16_lossy(&buffer[..buffer.len() - 2]);
            assert_eq!(text, "OpenMind 文档\u{0}*.omind\u{0}所有文件\u{0}*.*");
        }

        #[test]
        fn empty_filters_fall_back_to_all_files() {
            let buffer = filter_buffer(&[]);
            let text = String::from_utf16_lossy(&buffer[..buffer.len() - 2]);
            assert_eq!(text, "所有文件\u{0}*.*");
        }

        #[test]
        fn save_extension_follows_first_filter() {
            assert_eq!(
                default_extension(&[FileFilter::new("Markdown", "*.md")]),
                "md"
            );
            assert_eq!(
                default_extension(&[FileFilter::new("组合", "*.md;*.markdown")]),
                "md"
            );
            assert_eq!(default_extension(&[]), DEFAULT_EXTENSION);
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{FileFilter, Path, PathBuf};

    pub fn open_file(_title: &str, _filters: &[FileFilter]) -> Option<PathBuf> {
        None
    }

    pub fn save_file(_title: &str, _suggested: &Path, _filters: &[FileFilter]) -> Option<PathBuf> {
        None
    }
}
