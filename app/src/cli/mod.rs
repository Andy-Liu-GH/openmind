//! 命令行子命令：panic 兜底、文件关联注册、PNG/PDF 无窗口导出，以及 `--smoke` / `--stress` 的离屏自检。

use super::*;

/// 离屏自检（`--smoke`）与压测（`--stress`）：不弹窗，只写文件与 stdout。
pub(crate) mod smoke;

pub(crate) use smoke::{run, stress};

/// 发布版没有控制台，panic 默认只会消失；先把 panic 记进启动日志，再走默认处理。
pub(crate) fn install_panic_log() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        om_platform::logging::log(format!("panic: {info}"));
        default_hook(info);
    }));
}

/// `om-app --register-association` / `--unregister-association`：
/// 在当前用户下把 `.omd` 挂到本程序，无需管理员权限。
pub(crate) fn register_association(remove: bool) {
    let extension = ".omd";
    let prog_id = "OpenMind.Document";
    if remove {
        match om_platform::associations::unregister(extension, prog_id) {
            Ok(()) => println!("已移除 {extension} 文件关联"),
            Err(error) => eprintln!("移除文件关联失败: {error}"),
        }
        return;
    }
    let exe = match std::env::current_exe() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("取不到程序路径: {error}");
            return;
        }
    };
    let directory = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(|base| PathBuf::from(base).join("OpenMind"))
        .unwrap_or_else(|| PathBuf::from("."));
    if let Err(error) = std::fs::create_dir_all(&directory) {
        eprintln!("创建配置目录失败: {error}");
        return;
    }
    let icon = directory.join("openmind.ico");
    if let Err(error) = std::fs::write(&icon, om_app::icon::ico()) {
        eprintln!("写入图标失败: {error}");
        return;
    }
    let command = format!("\"{}\" --window \"%1\"", exe.display());
    let association = om_platform::associations::Association {
        extension,
        prog_id,
        description: "OpenMind 思维导图",
        command: &command,
        icon: &icon.to_string_lossy(),
    };
    match om_platform::associations::register(&association) {
        Ok(()) => println!("已注册 {extension} 文件关联（双击打开）"),
        Err(error) => eprintln!("注册文件关联失败: {error}"),
    }
}

/// `om-app --export-png <输入> [输出] [--width 1600] [--height 1000] [--scale 2] [--transparent]`
pub(crate) fn export_png(arguments: &[String]) -> Result<(), Box<dyn Error>> {
    let mut transparent = false;
    let mut width = 1600u32;
    let mut height = 1000u32;
    let mut scale = 1.0f32;
    let mut positional = Vec::new();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--transparent" => transparent = true,
            "--width" => {
                width = arguments
                    .next()
                    .ok_or("--width 缺少数值")?
                    .parse()
                    .map_err(|_| "--width 需要正整数")?;
            }
            "--height" => {
                height = arguments
                    .next()
                    .ok_or("--height 缺少数值")?
                    .parse()
                    .map_err(|_| "--height 需要正整数")?;
            }
            "--scale" => {
                scale = arguments
                    .next()
                    .ok_or("--scale 缺少数值")?
                    .parse()
                    .map_err(|_| "--scale 需要正数")?;
            }
            other if other.starts_with("--") => return Err(format!("未知参数 {other}").into()),
            _ => positional.push(argument.as_str()),
        }
    }
    if scale <= 0.0 {
        return Err("--scale 需要正数".into());
    }
    let input = positional
        .first()
        .ok_or("用法: om-app --export-png <输入.omd> [输出.png]")?;
    let output = positional
        .get(1)
        .map(|value| value.to_string())
        .unwrap_or_else(|| {
            format!(
                "{}.png",
                input.trim_end_matches(".omd").trim_end_matches(".omind")
            )
        });

    let loaded = om_io::load_document(input)?;
    let mut text = om_text::TextEngine::new_embedded();
    let layout = om_layout::layout_right_tree(
        &loaded.document,
        &mut text,
        om_layout::LayoutConfig::default(),
    );
    let mut renderer = Renderer::new()?;
    let rendered = renderer.render_scaled(
        &loaded.document,
        &layout,
        &mut text,
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: None,
            extra_selected: Vec::new(),
            width,
            height,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent,
            scale,
            theme: om_render::Theme::default(),
        },
        scale,
    )?;
    rendered.save_png(&output)?;
    let opaque = rendered
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 200)
        .count();
    println!(
        "已导出 {output}（{}x{}，{} 节点，不透明像素 {opaque}，透明背景={transparent}，倍率 {scale}x）",
        rendered.width,
        rendered.height,
        loaded.document.topic_count()
    );
    Ok(())
}

/// `om-app --export-pdf <输入> [输出.pdf]`
pub(crate) fn export_pdf(arguments: &[String]) -> Result<(), Box<dyn Error>> {
    let positional: Vec<&str> = arguments
        .iter()
        .map(String::as_str)
        .filter(|argument| !argument.starts_with("--"))
        .collect();
    let input = positional
        .first()
        .ok_or("用法: om-app --export-pdf <输入.omd> [输出.pdf]")?;
    let output = positional
        .get(1)
        .map(|value| value.to_string())
        .unwrap_or_else(|| {
            format!(
                "{}.pdf",
                input.trim_end_matches(".omd").trim_end_matches(".omind")
            )
        });

    let loaded = om_io::load_document(input)?;
    let mut text = om_text::TextEngine::new_embedded();
    let layout = om_layout::layout_right_tree(
        &loaded.document,
        &mut text,
        om_layout::LayoutConfig::default(),
    );
    let export = om_export::export_pdf_file(
        &output,
        &loaded.document,
        &layout,
        &mut text,
        om_export::PdfOptions::default(),
    )?;
    println!(
        "已导出 {output}（页面 {:.0}x{:.0}，{} 节点，{} 字形 / {} 曲线，{} 字节）",
        export.page_width,
        export.page_height,
        loaded.document.topic_count(),
        export.glyph_count,
        export.curve_count,
        export.bytes.len()
    );
    Ok(())
}
