//! 文件类型关联（M12-05）。
//!
//! 只写 `HKCU\Software\Classes`，不需要管理员权限，也不碰系统级关联；
//! 卸载时只删除自己写的那两个键，避免误删其它程序注册的类型。
//!
//! 非 Windows 平台返回「不支持」，调用方按失败提示。

/// 关联结果：成功或失败原因。
pub type Result<T> = std::result::Result<T, String>;

pub struct Association<'a> {
    /// 扩展名，形如 `.omind`
    pub extension: &'a str,
    /// 程序标识，形如 `OpenMind.Document`
    pub prog_id: &'a str,
    /// 资源管理器里显示的类型名
    pub description: &'a str,
    /// 双击打开的命令行，`%1` 由系统替换成文件路径
    pub command: &'a str,
    /// 图标文件路径
    pub icon: &'a str,
}

pub fn register(association: &Association<'_>) -> Result<()> {
    platform::register(association)
}

pub fn unregister(extension: &str, prog_id: &str) -> Result<()> {
    platform::unregister(extension, prog_id)
}

#[cfg(windows)]
mod platform {
    use super::{Association, Result};
    use std::ffi::c_void;
    use std::ptr;

    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as isize;
    const KEY_SET_VALUE: u32 = 0x0002;
    const REG_SZ: u32 = 1;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            key: isize,
            sub_key: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            desired: u32,
            security: *mut c_void,
            result: *mut isize,
            disposition: *mut u32,
        ) -> i32;
        fn RegSetValueExW(
            key: isize,
            value_name: *const u16,
            reserved: u32,
            kind: u32,
            data: *const u8,
            bytes: u32,
        ) -> i32;
        fn RegDeleteTreeW(key: isize, sub_key: *const u16) -> i32;
        fn RegCloseKey(key: isize) -> i32;
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// 在 HKCU\Software\Classes 下写一个默认字符串值（`name` 为空表示默认值）。
    fn set_string(path: &str, name: &str, value: &str) -> Result<()> {
        let path = wide(path);
        let mut key: isize = 0;
        let mut disposition = 0u32;
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                ptr::null(),
                0,
                KEY_SET_VALUE,
                ptr::null_mut(),
                &mut key,
                &mut disposition,
            )
        };
        if status != 0 {
            return Err(format!("创建注册表键失败（代码 {status}）"));
        }
        let name = wide(name);
        let value = wide(value);
        let bytes = (value.len() * 2) as u32;
        let status = unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_SZ,
                value.as_ptr().cast::<u8>(),
                bytes,
            )
        };
        unsafe {
            RegCloseKey(key);
        }
        if status != 0 {
            return Err(format!("写入注册表值失败（代码 {status}）"));
        }
        Ok(())
    }

    fn delete_tree(path: &str) -> Result<()> {
        let path = wide(path);
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, path.as_ptr()) };
        // 2 = 键不存在，视为已删除
        if status != 0 && status != 2 {
            return Err(format!("删除注册表键失败（代码 {status}）"));
        }
        Ok(())
    }

    pub fn register(association: &Association<'_>) -> Result<()> {
        let prog = format!("Software\\Classes\\{}", association.prog_id);
        let extension = format!("Software\\Classes\\{}", association.extension);
        let result = (|| {
            set_string(&prog, "", association.description)?;
            set_string(&format!("{prog}\\DefaultIcon"), "", association.icon)?;
            set_string(
                &format!("{prog}\\shell\\open\\command"),
                "",
                association.command,
            )?;
            set_string(&extension, "", association.prog_id)?;
            set_string(
                &format!("{extension}\\OpenWithProgids"),
                association.prog_id,
                "",
            )?;
            Ok(())
        })();
        if result.is_err() {
            // 半写成功的注册表最难排查，失败就回滚
            let _ = unregister(association.extension, association.prog_id);
        }
        result
    }

    pub fn unregister(extension: &str, prog_id: &str) -> Result<()> {
        delete_tree(&format!("Software\\Classes\\{extension}"))?;
        delete_tree(&format!("Software\\Classes\\{prog_id}"))?;
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{Association, Result};

    pub fn register(_association: &Association<'_>) -> Result<()> {
        Err("当前平台暂不支持文件关联".to_owned())
    }

    pub fn unregister(_extension: &str, _prog_id: &str) -> Result<()> {
        Err("当前平台暂不支持文件关联".to_owned())
    }
}
