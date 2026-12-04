//! 构建脚本：把应用图标与版本信息写进 exe 的 Windows 资源段。
//!
//! GNU 工具链下 `windres` 对含空格的路径会按空格拆参数（本项目路径 `AI Project` 正好踩中），
//! 所以这里自己在临时目录里编译资源、产出 `.o`，再让链接器把它拼进去。
//! 图标 `assets/OpenMind.ico` 由 `icon.rs` 生成器导出，测试守着两者一致。

use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/OpenMind.ico");
    println!("cargo:rerun-if-changed=assets/OpenMind.ico");
    #[cfg(windows)]
    embed_icon();
}

#[cfg(windows)]
fn embed_icon() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    // 临时目录不含空格，windres 的 -I/-o 都不会被拆开
    let work = std::env::temp_dir().join("openmind-exe-res");
    std::fs::create_dir_all(&work).expect("建临时目录");
    // 版本号从 CARGO_PKG_VERSION 填进模板：0.1.0 -> CSV 0,1,0,0 与字符串 0.1.0
    let version = env!("CARGO_PKG_VERSION");
    let version_csv = {
        let mut parts: Vec<String> = version.split('.').map(|part| part.to_string()).collect();
        while parts.len() < 4 {
            parts.push("0".to_owned());
        }
        parts.truncate(4);
        parts.join(",")
    };
    let template = std::fs::read_to_string(manifest.join("app.rc")).expect("读资源脚本");
    let rc_text = template
        .replace("__OM_VERSION_CSV__", &version_csv)
        .replace("__OM_VERSION_STR__", version);
    std::fs::write(work.join("app.rc"), rc_text).expect("写资源脚本");
    std::fs::create_dir_all(work.join("assets")).expect("建图标目录");
    std::fs::copy(
        manifest.join("assets/OpenMind.ico"),
        work.join("assets/OpenMind.ico"),
    )
    .expect("拷图标");

    let object: PathBuf =
        PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("app_res.o");
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| "windres".to_string());
    let status = Command::new(&windres)
        .current_dir(&work)
        .args(["--codepage", "65001", "--input", "app.rc", "--output"])
        .arg(&object)
        .args(["--include-dir", "."])
        .status();
    match status {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg={}", object.display());
        }
        Ok(status) => panic!("windres 编译资源失败（{status}），检查 mingw 的 windres 是否在 PATH"),
        // 没有 mingw（例如 MSVC 工具链的 CI）：退回 SDK 自带的 rc.exe
        Err(error) => {
            let rc = Command::new("rc")
                .current_dir(&work)
                .arg("/fo")
                .arg(&object)
                .args(["/c", "65001", "/i", ".", "app.rc"])
                .status();
            match rc {
                Ok(status) if status.success() => {
                    println!("cargo:rustc-link-arg={}", object.display());
                }
                _ => println!("cargo:warning=没找到 windres / rc（{error}），exe 将不带图标资源"),
            }
        }
    }
}
