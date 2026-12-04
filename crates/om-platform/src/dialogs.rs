//! 原生文件选择/保存对话框（M07-01/M07-03）。
//!
//! 非 Windows 平台暂不提供对话框，返回 `None`；调用方按「用户取消」处理。
//! Windows 走 `IFileDialog`（Vista 起的通用文件对话框），不再用 comdlg32 的
//! `GetOpenFileNameW`：后者在目录名超过 67 个字符时会把文件列表画成空白，
//! 微软已确认该缺陷且只建议改用 `IFileDialog`。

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
    use windows::core::{GUID, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        IFileDialog, IShellItem, SHCreateItemFromParsingName, FILEOPENDIALOGOPTIONS,
        FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
        SIGDN_FILESYSPATH,
    };

    /// `CLSID_FileOpenDialog`。
    const CLSID_FILE_OPEN: GUID = GUID::from_u128(0xDC1C_5A9C_E88A_4DDE_A5A1_60F8_2A20_AEF7);
    /// `CLSID_FileSaveDialog`。
    const CLSID_FILE_SAVE: GUID = GUID::from_u128(0xC0B4_E2F3_BA21_4773_8DBA_335E_C946_EB8B);
    const DEFAULT_EXTENSION: &str = "omd";

    pub fn open_file(title: &str, filters: &[FileFilter]) -> Option<PathBuf> {
        show(true, title, None, "", filters, "")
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
    /// 时被硬编码的 `.omd` 覆盖。
    fn default_extension(filters: &[FileFilter]) -> String {
        filters
            .first()
            .and_then(|filter| filter.pattern.split(';').next())
            .and_then(|pattern| pattern.trim().strip_prefix("*."))
            .map(str::to_owned)
            .unwrap_or_else(|| DEFAULT_EXTENSION.to_owned())
    }

    /// 过滤器二元组；没有过滤器时退回「所有文件」。
    fn filter_pairs(filters: &[FileFilter]) -> Vec<(String, String)> {
        if filters.is_empty() {
            return vec![("所有文件".to_owned(), "*.*".to_owned())];
        }
        filters
            .iter()
            .map(|filter| (filter.label.clone(), filter.pattern.clone()))
            .collect()
    }

    fn show(
        open: bool,
        title: &str,
        directory: Option<&Path>,
        suggested_name: &str,
        filters: &[FileFilter],
        default_extension: &str,
    ) -> Option<PathBuf> {
        unsafe {
            let dialog: IFileDialog = CoCreateInstance(
                if open {
                    &CLSID_FILE_OPEN
                } else {
                    &CLSID_FILE_SAVE
                },
                None::<&windows::core::IUnknown>,
                CLSCTX_INPROC_SERVER,
            )
            .ok()?;

            let base = dialog.GetOptions().ok()?;
            let mut flags = base.0 | FOS_FORCEFILESYSTEM.0 | FOS_PATHMUSTEXIST.0;
            flags |= if open {
                FOS_FILEMUSTEXIST.0
            } else {
                FOS_OVERWRITEPROMPT.0
            };
            dialog.SetOptions(FILEOPENDIALOGOPTIONS(flags)).ok()?;

            let pairs = filter_pairs(filters);
            let labels: Vec<HSTRING> = pairs.iter().map(|(label, _)| label.into()).collect();
            let patterns: Vec<HSTRING> = pairs.iter().map(|(_, pattern)| pattern.into()).collect();
            let specs: Vec<COMDLG_FILTERSPEC> = labels
                .iter()
                .zip(patterns.iter())
                .map(|(label, pattern)| COMDLG_FILTERSPEC {
                    pszName: PCWSTR(label.as_ptr()),
                    pszSpec: PCWSTR(pattern.as_ptr()),
                })
                .collect();
            dialog.SetFileTypes(&specs).ok()?;
            dialog.SetFileTypeIndex(1).ok()?;

            let title = HSTRING::from(title);
            dialog.SetTitle(&title).ok()?;

            if let Some(directory) = directory {
                let folder = HSTRING::from(directory.to_string_lossy().as_ref());
                if let Ok(item) = SHCreateItemFromParsingName::<PCWSTR, _, IShellItem>(
                    PCWSTR(folder.as_ptr()),
                    None::<&windows::Win32::System::Com::IBindCtx>,
                ) {
                    let _ = dialog.SetFolder(&item);
                }
            }

            if !suggested_name.is_empty() {
                let name = HSTRING::from(suggested_name);
                let _ = dialog.SetFileName(&name);
            }
            if !default_extension.is_empty() {
                let extension = HSTRING::from(default_extension);
                let _ = dialog.SetDefaultExtension(&extension);
            }

            // 用户取消会返回 `ERROR_CANCELLED`，与其它失败一样按 `None` 处理。
            dialog.Show(None).ok()?;

            let item = dialog.GetResult().ok()?;
            let display = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let text = display.to_string().ok();
            CoTaskMemFree(Some(display.0 as *const c_void));
            let text = text?;
            if text.is_empty() {
                return None;
            }
            Some(PathBuf::from(text))
        }
    }

    #[cfg(test)]
    mod tests;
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
