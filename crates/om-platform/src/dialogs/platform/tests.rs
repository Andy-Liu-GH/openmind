use super::*;

#[test]
fn filters_keep_label_and_pattern_pairs() {
    let pairs = filter_pairs(&[
        FileFilter::new("OpenMind 文档", "*.omd"),
        FileFilter::new("所有文件", "*.*"),
    ]);
    assert_eq!(
        pairs,
        vec![
            ("OpenMind 文档".to_owned(), "*.omd".to_owned()),
            ("所有文件".to_owned(), "*.*".to_owned()),
        ]
    );
}

#[test]
fn empty_filters_fall_back_to_all_files() {
    let pairs = filter_pairs(&[]);
    assert_eq!(pairs, vec![("所有文件".to_owned(), "*.*".to_owned())]);
}

#[test]
fn multiple_extensions_are_kept_as_one_pattern() {
    let pairs = filter_pairs(&[FileFilter::new(
        "图片 (*.png;*.jpg;*.jpeg)",
        "*.png;*.jpg;*.jpeg",
    )]);
    assert_eq!(pairs[0].1, "*.png;*.jpg;*.jpeg");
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

/// 真正创建一次 `IFileDialog` 并灌入过滤器，但不调用 `Show`：
/// 桌面不弹窗，只验证 COM 对象、选项与多后缀过滤器都能被接受。
#[test]
fn native_dialog_accepts_filter_configuration() {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};

    unsafe {
        let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| -> windows::core::Result<()> {
            let dialog: IFileDialog = CoCreateInstance(
                &CLSID_FILE_OPEN,
                None::<&windows::core::IUnknown>,
                CLSCTX_INPROC_SERVER,
            )?;
            let base = dialog.GetOptions()?;
            dialog.SetOptions(FILEOPENDIALOGOPTIONS(
                base.0 | FOS_FORCEFILESYSTEM.0 | FOS_PATHMUSTEXIST.0 | FOS_FILEMUSTEXIST.0,
            ))?;
            let pairs = filter_pairs(&[FileFilter::new(
                "图片 (*.png;*.jpg;*.jpeg)",
                "*.png;*.jpg;*.jpeg",
            )]);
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
            dialog.SetFileTypes(&specs)?;
            dialog.SetFileTypeIndex(1)?;
            let title = HSTRING::from("插入图片");
            dialog.SetTitle(&title)?;
            Ok(())
        })();
        if initialized {
            CoUninitialize();
        }
        result.expect("IFileDialog 应接受过滤器配置");
    }
}
