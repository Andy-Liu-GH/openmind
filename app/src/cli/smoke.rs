//! 离屏自检（`--smoke`）与压测（`--stress`）场景：不弹窗，只写文件与 stdout。

use crate::*;

/// 只在 `--stress [节点数]` 时运行，默认 2 万节点；结果以 JSON 打到 stdout，
/// 便于和 CI/交付说明里的数据对齐。
pub(crate) fn stress(nodes: usize, gate: bool) -> Result<(), Box<dyn Error>> {
    let nodes = nodes.max(2);
    let branches = 200usize.min(nodes - 1);
    let per_branch = (nodes - 1) / branches;

    let build_start = Instant::now();
    let mut editor = DocumentEditor::new("压测根节点");
    let root = editor.document().root();
    let mut made = 1usize;
    for branch in 0..branches {
        if made >= nodes {
            break;
        }
        let branch_id = editor.insert_topic(root, format!("分支 {branch}"))?;
        made += 1;
        for leaf in 0..per_branch {
            if made >= nodes {
                break;
            }
            editor.insert_topic(branch_id, format!("子节点 {branch}-{leaf} 的中文标题"))?;
            made += 1;
        }
    }
    let build_ms = build_start.elapsed().as_secs_f64() * 1000.0;
    let document = editor.document().clone();
    let topic_count = document.topic_count();

    let mut app = MindMapApp::from_document(document.clone());
    let layout_start = Instant::now();
    let layout = app.layout()?;
    let layout_ms = layout_start.elapsed().as_secs_f64() * 1000.0;
    // 冷启动之后再排一次：增量缓存应把未改动分支的测量全部省掉
    let warm_layout_start = Instant::now();
    let warm_layout = app.layout()?;
    let layout_warm_ms = warm_layout_start.elapsed().as_secs_f64() * 1000.0;
    let warm_layout_same = warm_layout.nodes == layout.nodes && warm_layout.edges == layout.edges;

    let mut renderer = Renderer::new()?;
    let render_start = Instant::now();
    let output = renderer.render(
        &document,
        &layout,
        app.text_mut(),
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: None,
            extra_selected: Vec::new(),
            width: 1600,
            height: 1000,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: false,
            scale: 1.0,
            theme: om_render::Theme::default(),
        },
    )?;
    let render_ms = render_start.elapsed().as_secs_f64() * 1000.0;
    // 第二遍渲染复用字形缓存与图集，用来区分「首帧冷启动」和「稳定帧」的成本
    let warm_start = Instant::now();
    let warm = renderer.render(
        &document,
        &layout,
        app.text_mut(),
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: None,
            extra_selected: Vec::new(),
            width: 1600,
            height: 1000,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: false,
            scale: 1.0,
            theme: om_render::Theme::default(),
        },
    )?;
    let render_warm_ms = warm_start.elapsed().as_secs_f64() * 1000.0;

    let directory = std::env::temp_dir().join("openmind-stress");
    std::fs::create_dir_all(&directory)?;
    let path = directory.join(format!("stress-{nodes}.omd"));
    let save_start = Instant::now();
    let report = om_io::save_document(&path, &document)?;
    let save_ms = save_start.elapsed().as_secs_f64() * 1000.0;
    let load_start = Instant::now();
    let loaded = om_io::load_document(&path)?;
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
    let round_trip = loaded.document.topic_count() == topic_count;

    // 增量布局：只改一条分支里的一个叶子，其余 199 条分支应当整块命中缓存
    let leaf = document
        .topics()
        .find(|topic| topic.title.starts_with("子节点 0-"))
        .map(|topic| topic.id)
        .expect("压测文档里有一级分支的子节点");
    app.select(leaf)?;
    app.input_text(" 改")?;
    app.commit_edit()?;
    let incremental_start = Instant::now();
    let incremental = app.layout()?;
    let layout_incremental_ms = incremental_start.elapsed().as_secs_f64() * 1000.0;
    let incremental_has_leaf = incremental.node(leaf).is_some();
    let _ = std::fs::remove_file(&path);

    // 性能门槛：同一台机器、release + thin LTO 口径，留出约 50% 余量；
    // 超过阈值直接让进程非零退出，交付前跑一次就能挡住明显回退。
    let thresholds = json!({
        "layout_ms": 240.0,
        "layout_warm_ms": 80.0,
        "layout_incremental_ms": 120.0,
        "render_ms": 160.0,
        "render_warm_ms": 60.0,
        "save_ms": 120.0,
        "load_ms": 160.0,
    });
    let measured = json!({
        "layout_ms": layout_ms,
        "layout_warm_ms": layout_warm_ms,
        "layout_incremental_ms": layout_incremental_ms,
        "render_ms": render_ms,
        "render_warm_ms": render_warm_ms,
        "save_ms": save_ms,
        "load_ms": load_ms,
    });
    let mut failures = Vec::new();
    if gate {
        for (name, limit) in thresholds
            .as_object()
            .into_iter()
            .flat_map(|map| map.iter())
        {
            let Some(value) = measured.get(name).and_then(|value| value.as_f64()) else {
                continue;
            };
            let limit = limit.as_f64().unwrap_or(f64::MAX);
            if value > limit {
                failures.push(format!("{name} {value:.1} ms 超过 {limit:.1} ms"));
            }
        }
    }

    let report = json!({
        "schema": "openmind.stress.v1",
        "requested_nodes": nodes,
        "topic_count": topic_count,
        "build_ms": build_ms,
        "layout_ms": layout_ms,
        "layout_warm_ms": layout_warm_ms,
        "layout_warm_same": warm_layout_same,
        "layout_incremental_ms": layout_incremental_ms,
        "layout_incremental_has_leaf": incremental_has_leaf,
        "render_ms": render_ms,
        "render_internal_ms": output.stats.total_ms,
        "render_warm_ms": render_warm_ms,
        "render_warm_internal_ms": warm.stats.total_ms,
        "glyph_count": output.stats.glyph_instance_count,
        "atlas_glyphs": output.stats.atlas_glyph_count,
        "atlas_resets": output.stats.atlas_resets,
        "image_instance_count": output.stats.image_instance_count,
        "node_instance_count": output.stats.visible_node_count,
        "edge_vertex_count": output.stats.edge_vertex_count,
        "bounds": [layout.bounds.x, layout.bounds.y, layout.bounds.width, layout.bounds.height],
        "file_bytes": report.bytes,
        "save_ms": save_ms,
        "load_ms": load_ms,
        "round_trip": round_trip,
        "gate": {
            "enabled": gate,
            "predicted": gate,
            "thresholds": thresholds,
            "failures": failures,
            "passed": failures.is_empty(),
        },
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    println!(
        "压测: {} 节点，布局 {layout_ms:.1} ms（暖缓存 {layout_warm_ms:.1} ms / 改一叶 {layout_incremental_ms:.1} ms），渲染 {render_ms:.1} ms，二次渲染 {render_warm_ms:.1} ms，保存 {save_ms:.1} ms，读取 {load_ms:.1} ms",
        topic_count
    );
    if !round_trip {
        return Err("存盘往返节点数不一致".into());
    }
    if !failures.is_empty() {
        return Err(format!("性能门槛未通过：{}", failures.join("；")).into());
    }
    Ok(())
}

pub(crate) fn run() -> Result<(), Box<dyn Error>> {
    let output_dir = std::env::args()
        .skip_while(|argument| argument != "--output-dir")
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/b1-smoke"));
    std::fs::create_dir_all(&output_dir)?;

    let started = Instant::now();
    let system_fonts = spawn_system_font_loader();
    let app_start = Instant::now();
    let mut app = MindMapApp::new("中心主题");
    let embedded_init_ms = app_start.elapsed().as_secs_f64() * 1000.0;
    let first_text_start = Instant::now();
    let first_text = app.text_mut().layout("首屏中文可用", 240.0);
    let first_text_ms = first_text_start.elapsed().as_secs_f64() * 1000.0;
    let first_text_ready_ms = started.elapsed().as_secs_f64() * 1000.0;
    if first_text.glyphs.is_empty() {
        return Err("embedded font produced no glyphs".into());
    }

    let mut key_samples = Vec::new();
    input(&mut app, "OpenMind 产品规划", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    press(&mut app, Key::Tab, &mut key_samples)?;
    input(&mut app, "目标", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    press(&mut app, Key::Tab, &mut key_samples)?;
    input(&mut app, "5000 节点流畅编辑", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    input(&mut app, "内置字体快速启动", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;
    press(&mut app, Key::FocusParent, &mut key_samples)?;
    press(&mut app, Key::Tab, &mut key_samples)?;
    input(&mut app, "离线与数据自主", &mut key_samples)?;
    press(&mut app, Key::Enter, &mut key_samples)?;

    // 自检图也要覆盖节点图标：给几个节点挂上不同形状的矢量图标，
    // 顺手锁住「图标不再依赖字体字形」这条（早年内置字体缺字形时会整排变成方框叉）。
    for (title, icons) in [
        ("目标", vec!["star", "flag"]),
        ("5000 节点流畅编辑", vec!["check"]),
        ("内置字体快速启动", vec!["clock", "one"]),
        ("离线与数据自主", vec!["mail", "arrow"]),
    ] {
        let ids: Vec<_> = app
            .document()
            .topics()
            .filter(|topic| topic.title == title)
            .map(|topic| topic.id)
            .collect();
        for id in ids {
            app.select(id)?;
            app.set_icons_for_selection(icons.iter().map(|key| key.to_string()).collect())?;
        }
    }
    let icon_topic_count = app
        .document()
        .topics()
        .filter(|topic| !topic.icons.is_empty())
        .count();

    // 检查清单（批12）：自检图里留一个带勾选状态的节点，落盘与导出都要带上
    for id in app
        .document()
        .topics()
        .filter(|topic| topic.title == "目标")
        .map(|topic| topic.id)
        .collect::<Vec<_>>()
    {
        let meta = app.node_meta(id);
        app.set_node_meta(
            id,
            om_app::NodeMeta {
                checklist: om_core::CheckItem::parse_lines("需求拆解\n[x] 技术方案\n[x] 排期"),
                ..meta
            },
        )?;
    }
    let checklist_topic_count = app
        .document()
        .topics()
        .filter(|topic| !topic.checklist.is_empty())
        .count();

    // 表格（批13）：给一个分支节点挂两列表，落盘与 PDF 都要带上
    for id in app
        .document()
        .topics()
        .filter(|topic| topic.title == "5000 节点流畅编辑")
        .map(|topic| topic.id)
        .collect::<Vec<_>>()
    {
        let meta = app.node_meta(id);
        app.set_node_meta(
            id,
            om_app::NodeMeta {
                table: Some(om_core::Table::parse_tsv(
                    "阶段\t里程碑\n布局\t11.90\n渲染\t11.95",
                )),
                ..meta
            },
        )?;
    }
    let table_topic_count = app
        .document()
        .topics()
        .filter(|topic| topic.table.is_some())
        .count();
    // 模板要能自带示例属性，新建文档就能看到清单/表格怎么用
    let template_extras_ok = {
        let template = om_app::templates::TemplateKind::Project.build();
        template
            .topics()
            .any(|topic| topic.title == "里程碑" && topic.table.is_some())
            && om_app::templates::TemplateKind::Meeting
                .build()
                .topics()
                .any(|topic| topic.title == "待办" && topic.checklist.len() == 3)
    };

    // 全文搜索与替换（批18）：清单条目、表格单元格都要能搜到并替换，撤销后还原
    let extras_search_replace_ok = {
        let mut probe_editor = DocumentEditor::new("检索根");
        let probe_root = probe_editor.document().root();
        let probe_child = probe_editor.insert_topic(probe_root, "交付")?;
        probe_editor.set_checklist(
            probe_child,
            om_core::CheckItem::parse_lines("验收标准\n[x] 联调记录"),
        )?;
        probe_editor.set_table(
            probe_child,
            Some(om_core::Table::parse_tsv("阶段\t周次\n联调\t第 3 周")),
        )?;
        probe_editor.set_speaker_notes(probe_child, "讲稿：联调当天要复盘")?;
        probe_editor.set_hyperlink(probe_child, Some("https://联调.example/doc".to_owned()))?;
        probe_editor.set_labels(probe_child, vec!["联调".to_owned(), "稳定".to_owned()])?;
        let mut probe = MindMapApp::from_document(probe_editor.document().clone());
        let check_hit = probe.search("验收标准").len() == 1;
        let cell_hit = probe.search("第 3 周").len() == 1;
        let report = probe.replace_text("联调", "联调B")?;
        let replaced = report.checklists == 1
            && report.tables == 1
            && report.speaker == 1
            && report.hyperlinks == 1
            && report.labels == 1
            && probe
                .document()
                .topic(probe_child)
                .expect("probe")
                .table
                .as_ref()
                .expect("table")
                .rows[1][0]
                == "联调B";
        probe.handle_key(Key::Undo)?;
        let undone = probe
            .document()
            .topic(probe_child)
            .expect("probe")
            .table
            .as_ref()
            .expect("table")
            .rows[1][0]
            == "联调";
        check_hit && cell_hit && replaced && undone
    };

    let restored_topic = app.selected();
    let restored_title = app
        .document()
        .topic(restored_topic)
        .expect("selected exists")
        .title
        .clone();
    let count_before_delete = app.document().topic_count();
    press(&mut app, Key::Delete, &mut key_samples)?;
    let delete_removed_topic = app.document().topic(restored_topic).is_none();
    press(&mut app, Key::Undo, &mut key_samples)?;
    let undo_restored_topic = app
        .document()
        .topic(restored_topic)
        .is_some_and(|topic| topic.title == restored_title);

    let layout_start = Instant::now();
    let layout = app.layout()?;
    let layout_ms = layout_start.elapsed().as_secs_f64() * 1000.0;
    let document = app.document().clone();
    let renderer_start = Instant::now();
    let mut renderer = Renderer::new()?;
    let renderer_init_ms = renderer_start.elapsed().as_secs_f64() * 1000.0;
    let selected = app.selected();
    let output = renderer.render(
        &document,
        &layout,
        app.text_mut(),
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: Some(selected),
            extra_selected: Vec::new(),
            width: 1400,
            height: 900,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: false,
            scale: 1.0,
            theme: om_render::Theme::default(),
        },
    )?;
    let png_path = output_dir.join("b1_smoke.png");
    output.save_png(&png_path)?;
    let non_background_ratio = output.non_background_pixel_ratio();

    // 并排对照的画布快照（批19）：另起一份文档排版 + 离屏渲染，不碰当前画布
    let compare_preview_ok = {
        let mut preview_app =
            MindMapApp::from_document(om_app::templates::TemplateKind::Project.build());
        let preview_document = preview_app.document().clone();
        let preview_layout = preview_app.layout()?;
        let preview = renderer.render(
            &preview_document,
            &preview_layout,
            preview_app.text_mut(),
            RenderOptions {
                layout: om_layout::LayoutConfig::default(),
                selected: None,
                extra_selected: Vec::new(),
                width: 900,
                height: 620,
                view: None,
                preedit: None,
                highlight: None,
                selection_box: None,
                transparent: false,
                scale: 1.0,
                theme: om_render::Theme::default(),
            },
        )?;
        preview.width == 900
            && preview.height == 620
            && preview.non_background_pixel_ratio() > 0.001
    };

    // 透明背景导出（M08-01）：角落 alpha 归零，内容仍清晰可见
    let transparent = renderer.render(
        &document,
        &layout,
        app.text_mut(),
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: Some(selected),
            extra_selected: Vec::new(),
            width: 1200,
            height: 800,
            view: None,
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: true,
            scale: 1.0,
            theme: om_render::Theme::default(),
        },
    )?;
    let transparent_path = output_dir.join("b1_export_transparent.png");
    transparent.save_png(&transparent_path)?;
    let corner_clear = transparent.rgba[3] == 0;
    let transparent_opaque_pixels = transparent
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 200)
        .count();

    // 高倍率导出（M08-01）：3x 下 900x700 → 2700x2100，超过单瓦片 2048，必须分块拼接
    // 视图放大到 2 倍，让内容跨过瓦片边界，才能真正验证第二块也画了东西
    let export_view = om_layout::ViewState::new(
        2.0,
        [
            layout.bounds.x * 3.0 + layout.bounds.width * 1.5,
            layout.bounds.y * 3.0 + layout.bounds.height * 1.5,
        ],
    );
    let export_3x = renderer.render_scaled(
        &document,
        &layout,
        app.text_mut(),
        RenderOptions {
            layout: om_layout::LayoutConfig::default(),
            selected: None,
            extra_selected: Vec::new(),
            width: 900,
            height: 700,
            view: Some(export_view),
            preedit: None,
            highlight: None,
            selection_box: None,
            transparent: false,
            scale: 3.0,
            theme: om_render::Theme::default(),
        },
        3.0,
    )?;
    let export_3x_path = output_dir.join("b1_export_3x.png");
    export_3x.save_png(&export_3x_path)?;
    let export_3x_size_ok = export_3x.width == 2700 && export_3x.height == 2100;
    let export_3x_content_ok = export_3x.non_background_pixel_ratio() > 0.001;
    // 右侧瓦片（x >= 2048）必须真的有非纸色像素，证明拼接不是只画了第一块
    let right_tile_content = export_3x
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            *index % export_3x.width as usize >= 2048
                && (pixel[0] as i32 - 243).abs()
                    + (pixel[1] as i32 - 246).abs()
                    + (pixel[2] as i32 - 241).abs()
                    > 12
        })
        .count();

    // PDF 导出（M08-02）：同一份布局 → 矢量图形 + 中文字形轮廓
    let pdf_export = om_export::export_pdf(
        &document,
        &layout,
        app.text_mut(),
        om_export::PdfOptions::default(),
    )?;
    let pdf_path = output_dir.join("b1_export.pdf");
    std::fs::write(&pdf_path, &pdf_export.bytes)?;
    let pdf_text = String::from_utf8_lossy(&pdf_export.bytes);
    let pdf_header_ok = pdf_text.starts_with("%PDF-1.4") && pdf_text.contains("%%EOF");
    let pdf_curves_ok = pdf_export.glyph_count > 0 && pdf_export.curve_count > 100;
    let pdf_page_ok = pdf_export.page_width > 0.0 && pdf_export.page_height > 0.0;

    // 分页 PDF（批六）：同一份图按 A4 切瓦片，一页一块，页数与裁剪块对齐
    let paged_export = om_export::export_pdf_paged(
        &document,
        &layout,
        app.text_mut(),
        om_export::PdfOptions::default(),
        om_export::PdfSheet::A4,
    )?;
    let paged_path = output_dir.join("b1_export_paged.pdf");
    std::fs::write(&paged_path, &paged_export.bytes)?;
    let paged_text = String::from_utf8_lossy(&paged_export.bytes);
    let paged_sheet_ok = ((paged_export.page_width - 595.276).abs() < 0.5
        && (paged_export.page_height - 841.89).abs() < 0.5)
        || ((paged_export.page_width - 841.89).abs() < 0.5
            && (paged_export.page_height - 595.276).abs() < 0.5);
    let paged_ok = paged_export.pages >= 1
        && paged_text.matches(" re W n").count() == paged_export.pages
        && paged_text.contains(&format!("/Count {} >>", paged_export.pages))
        && paged_sheet_ok;

    // 鼠标交互闭环：落点判定 → 改父提交 → 撤销、框选、折叠徽标、拖拽反馈
    // 用独立的三兄弟文档，避免依赖上面脚本产生的形状
    let mut mouse = MindMapApp::new("根");
    let mut mouse_keys = Vec::new();
    press(&mut mouse, Key::Tab, &mut mouse_keys)?;
    input(&mut mouse, "甲", &mut mouse_keys)?;
    mouse.commit_edit()?;
    let drag_source = mouse.selected();
    press(&mut mouse, Key::Enter, &mut mouse_keys)?;
    input(&mut mouse, "乙", &mut mouse_keys)?;
    mouse.commit_edit()?;
    let marquee_peer = mouse.selected();
    press(&mut mouse, Key::Enter, &mut mouse_keys)?;
    input(&mut mouse, "丙", &mut mouse_keys)?;
    mouse.commit_edit()?;
    let drag_target = mouse.selected();

    let mouse_layout = mouse.layout()?;
    // 落在目标右 40% → 成为目标的子节点
    let target_rect = mouse_layout
        .node(drag_target)
        .expect("target laid out")
        .rect;
    let point = [
        target_rect.x + target_rect.width * 0.8,
        target_rect.center_y(),
    ];
    let drop = mouse_layout.resolve_drop(mouse.document(), drag_source, point);
    let mut drag_drop_ok = false;
    let mut drag_undo_ok = false;
    if let Some(drop) = drop {
        mouse.select(drag_source)?;
        mouse.move_selected_to(drop.parent, drop.index)?;
        drag_drop_ok = mouse
            .document()
            .topic(drag_source)
            .and_then(|topic| topic.parent)
            == Some(drag_target);
        press(&mut mouse, Key::Undo, &mut mouse_keys)?;
        drag_undo_ok = mouse
            .document()
            .topic(drag_source)
            .and_then(|topic| topic.parent)
            == Some(mouse.document().root());
    }

    // 框选：覆盖甲、乙两个节点的矩形
    let region = mouse_layout
        .node(drag_source)
        .expect("source laid out")
        .rect
        .union(mouse_layout.node(marquee_peer).expect("peer laid out").rect);
    let marquee_ids = mouse_layout.topics_in(region);
    mouse.select_many(&marquee_ids);
    let marquee_count = mouse.selection().len();

    // 拖拽视觉反馈：目标节点绿色高亮 + 半透明框选矩形
    let feedback_layout = mouse.layout()?;
    let view = om_layout::ViewState::fit(feedback_layout.bounds, [1400.0, 900.0]);
    let feedback_selected = mouse.selected();
    let feedback_box = feedback_layout
        .node(drag_source)
        .map(|node| om_layout::Rect {
            x: node.rect.x - 8.0,
            y: node.rect.y - 8.0,
            width: node.rect.width + 16.0,
            height: node.rect.height + 16.0,
        });
    let feedback = {
        let (feedback_document, feedback_text) = mouse.document_and_text();
        renderer.render(
            feedback_document,
            &feedback_layout,
            feedback_text,
            RenderOptions {
                layout: om_layout::LayoutConfig::default(),
                selected: Some(feedback_selected),
                extra_selected: Vec::new(),
                width: 1400,
                height: 900,
                view: Some(view),
                preedit: None,
                highlight: Some(drag_source),
                selection_box: feedback_box,
                transparent: false,
                scale: 1.0,
                theme: om_render::Theme::default(),
            },
        )?
    };
    let feedback_path = output_dir.join("b1_drag_feedback.png");
    feedback.save_png(&feedback_path)?;
    let feedback_diff = output
        .rgba
        .iter()
        .zip(feedback.rgba.iter())
        .filter(|(before, after)| before != after)
        .count();
    let drop_highlight_visible = feedback_layout
        .screen_rect(drag_source, &view, [1400.0, 900.0])
        .is_some_and(|rect| {
            let mut greenish = 0usize;
            let left = rect.x.max(0.0) as u32;
            let right = rect.right().min(1400.0) as u32;
            let top = rect.y.max(0.0) as u32;
            let bottom = rect.bottom().min(900.0) as u32;
            for y in top..bottom {
                for x in left..right {
                    let index = ((y * 1400 + x) * 4) as usize;
                    let pixel = &feedback.rgba[index..index + 4];
                    if pixel[1] > pixel[0] + 6 && pixel[1] > pixel[2] + 6 {
                        greenish += 1;
                    }
                }
            }
            greenish > 100
        });

    // 折叠徽标：根节点一定有子节点，点击徽标应把它收起
    let badge_node = mouse.document().root();
    let badge_hit = feedback_layout
        .collapse_badge(mouse.document(), badge_node)
        .and_then(|rect| {
            feedback_layout.collapse_badge_hit(
                mouse.document(),
                [rect.x + rect.width * 0.5, rect.center_y()],
                0.0,
            )
        });
    let mut badge_click_ok = false;
    if badge_hit == Some(badge_node) {
        mouse.select(badge_node)?;
        mouse.toggle_collapsed_selection()?;
        badge_click_ok = mouse
            .document()
            .topic(badge_node)
            .is_some_and(|topic| topic.collapsed);
    }

    // .omd 存取闭环：保存 → 重新打开 → 与内存文档逐字段一致
    let omind_path = output_dir.join("b1_smoke.omd");
    let plain_path = output_dir.join("b1_smoke.plain.json");
    let save_start = Instant::now();
    let omind_save = om_io::save_document(&omind_path, &document)?;
    let save_ms = save_start.elapsed().as_secs_f64() * 1000.0;
    let load_start = Instant::now();
    let loaded = om_io::load_document(&omind_path)?;
    let load_ms = load_start.elapsed().as_secs_f64() * 1000.0;
    let omind_round_trip = loaded.document == document;
    let manifest_ok = loaded
        .manifest
        .as_ref()
        .is_some_and(|manifest| manifest.format_version == om_io::FORMAT_VERSION);
    let plain_save = om_io::save_json_document(&plain_path, &document)?;
    let plain_round_trip = om_io::load_document(&plain_path)?.document == document;

    // 重新打开后还能正常布局与选中根节点
    let mut reopened = MindMapApp::from_document(loaded.document.clone());
    let reopened_layout = reopened.layout()?;
    let reopen_ok = reopened.document().topic_count() == document.topic_count()
        && reopened_layout.nodes.len() == layout.nodes.len()
        && reopened_layout.edges.len() == layout.edges.len()
        && reopened.selected() == document.root();

    // 自动保存与崩溃恢复（M07-02）：改动 → 到点写盘 → 模拟重启后读回
    let autosave_dir = output_dir.join("autosave");
    let autosave_interval = Duration::from_secs(30);
    let mut crashing = MindMapApp::from_document(document.clone());
    crashing.enable_autosave(&autosave_dir, "smoke", autosave_interval);
    crashing.handle_key(Key::Tab)?;
    crashing.input_text("崩溃前未保存的分支")?;
    crashing.commit_edit()?;
    let autosaved = crashing
        .tick_autosave(Instant::now() + autosave_interval)
        .map_err(|error| error.to_string())?;
    let autosave_written = autosaved.as_ref().is_some_and(|path| path.exists());
    let crashing_document = crashing.document().clone();

    let mut restarted = MindMapApp::new("空文档");
    restarted.enable_autosave(&autosave_dir, "smoke", autosave_interval);
    let recovered = restarted
        .recover_autosave()
        .map_err(|error| error.to_string())?;
    let autosave_recovered = recovered
        .as_ref()
        .is_some_and(|loaded| loaded.document == crashing_document);
    let recovered_topics = recovered
        .as_ref()
        .map(|loaded| loaded.document.topic_count())
        .unwrap_or(0);
    restarted
        .clear_autosave()
        .map_err(|error| error.to_string())?;
    let autosave_cleared = restarted
        .recover_autosave()
        .map_err(|error| error.to_string())?
        .is_none();
    let autosave_path = autosaved
        .map(|path| path.display().to_string())
        .unwrap_or_default();

    // 外部格式互转（M07-07/08）：Markdown / OPML 导出后再导入，节点数应一致
    let interop_markdown_path = output_dir.join("b1_smoke.md");
    let interop_opml_path = output_dir.join("b1_smoke.opml");
    let mut interop = MindMapApp::from_document(document.clone());
    interop.export_markdown(&interop_markdown_path)?;
    interop.export_opml(&interop_opml_path)?;
    let markdown_imported = om_io::interop::import_document(&interop_markdown_path)?;
    let opml_imported = om_io::interop::import_document(&interop_opml_path)?;
    let markdown_round_trip_ok = markdown_imported.topic_count() == document.topic_count();
    let opml_round_trip_ok = opml_imported.topic_count() == document.topic_count();

    // 余下四种互通格式：XMind / FreeMind 走往返，Word / Excel / HTML 至少校验产物结构，
    // 免得哪次导出静默坏掉而冒烟还全绿
    let interop_xmind_path = output_dir.join("b1_smoke.xmind");
    let interop_freemind_path = output_dir.join("b1_smoke.mm");
    let interop_word_path = output_dir.join("b1_smoke.docx");
    let interop_excel_path = output_dir.join("b1_smoke.xlsx");
    let interop_html_path = output_dir.join("b1_smoke.html");
    let interop_pptx_path = output_dir.join("b1_smoke.pptx");
    interop.export_xmind(&interop_xmind_path)?;
    interop.export_pptx(&interop_pptx_path)?;
    interop.export_freemind(&interop_freemind_path)?;
    interop.export_word(&interop_word_path)?;
    interop.export_excel(&interop_excel_path)?;
    interop.export_html(&interop_html_path)?;
    let xmind_imported = om_io::interop::import_document(&interop_xmind_path)?;
    let freemind_imported = om_io::interop::import_document(&interop_freemind_path)?;
    let xmind_round_trip_ok = xmind_imported.topic_count() == document.topic_count();
    let freemind_round_trip_ok = freemind_imported.topic_count() == document.topic_count();
    // docx/xlsx 都是 zip 容器（PK 头），html 是纯文本
    let office_zip_ok = |path: &std::path::Path| -> bool {
        std::fs::read(path)
            .map(|bytes| bytes.len() > 1024 && bytes.starts_with(b"PK"))
            .unwrap_or(false)
    };
    let word_export_ok = office_zip_ok(&interop_word_path);
    let excel_export_ok = office_zip_ok(&interop_excel_path);
    // PPTX 是 stored 压缩，本地文件头里直接能搜到部件名：要有一页一分支的 slides
    let pptx_export_ok = std::fs::read(&interop_pptx_path)
        .map(|bytes| {
            let text = String::from_utf8_lossy(&bytes);
            bytes.starts_with(b"PK")
                && text.contains("ppt/presentation.xml")
                && text.matches("ppt/slides/slide").count() >= 2
        })
        .unwrap_or(false);
    let html_export_ok = std::fs::read_to_string(&interop_html_path)
        .map(|text| text.contains("<html") && text.contains("OpenMind 产品规划"))
        .unwrap_or(false);
    // 清单与表格不能只活在画布和 PDF 里：Word/Excel/HTML 也要带上
    let content_export_ok = std::fs::read(&interop_word_path)
        .map(|bytes| {
            let text = String::from_utf8_lossy(&bytes);
            text.contains("☐ 需求拆解") && text.contains("布局 | 11.90")
        })
        .unwrap_or(false)
        && std::fs::read_to_string(&interop_html_path)
            .map(|text| text.contains("\"checklist\"") && text.contains("\"table\""))
            .unwrap_or(false);

    let system_font = match system_fonts.try_recv() {
        Ok(font_system) => {
            let faces = font_system.db().len();
            let old_generation = app.text().generation();
            app.text_mut().install_font_system(font_system);
            let caches_cleared = app.text().cached_layout_count() == 0
                && app.text().cached_glyph_count() == 0
                && app.text().generation() == old_generation + 1;
            let switch_start = Instant::now();
            let switched_layout = app.layout()?;
            json!({
                "status": "ready_and_installed",
                "faces": faces,
                "caches_cleared": caches_cleared,
                "generation": app.text().generation(),
                "relayout_ms": switch_start.elapsed().as_secs_f64() * 1000.0,
                "relaid_out_nodes": switched_layout.nodes.len(),
            })
        }
        Err(TryRecvError::Empty) => json!({"status": "background_scan_pending_nonblocking"}),
        Err(TryRecvError::Disconnected) => json!({"status": "loader_disconnected"}),
    };

    let average_key_ms = if key_samples.is_empty() {
        0.0
    } else {
        key_samples.iter().sum::<f64>() / key_samples.len() as f64
    };
    let checks = json!({
        "keyboard_created_three_levels": document.depth(restored_topic) == Some(3),
        "delete_removed_topic": delete_removed_topic,
        "undo_restored_topic": undo_restored_topic,
        "all_nodes_laid_out": layout.nodes.len() == count_before_delete,
        "all_edges_present": layout.edges.len() + 1 == count_before_delete,
        "real_glyphs_rendered": output.stats.glyph_instance_count > 0,
        "icon_topics_carry_icons": icon_topic_count == 4,
        "checklist_stored": checklist_topic_count == 1,
        "checklist_pdf_rows": pdf_text.contains("0.18 0.56 0.36 rg"),
        "table_stored": table_topic_count == 1,
        "template_extras_ok": template_extras_ok,
        "extras_search_replace_ok": extras_search_replace_ok,
        "compare_preview_ok": compare_preview_ok,
        "table_pdf_grid": pdf_text.contains("0.94 0.96 0.99 rg"),
        "vector_icons_drawn": output.stats.icon_vertex_count > 0,
        "png_has_visible_content": non_background_ratio > 0.001,
        "document_round_trip": omind_round_trip,
        "manifest_ok": manifest_ok,
        "plain_json_round_trip": plain_round_trip,
        "reopen_lays_out_again": reopen_ok,
        "autosave_written": autosave_written,
        "autosave_recovered": autosave_recovered,
        "autosave_cleared": autosave_cleared,
        "markdown_round_trip": markdown_round_trip_ok,
        "opml_round_trip": opml_round_trip_ok,
        "xmind_round_trip": xmind_round_trip_ok,
        "freemind_round_trip": freemind_round_trip_ok,
        "word_export_ok": word_export_ok,
        "excel_export_ok": excel_export_ok,
        "pptx_export_ok": pptx_export_ok,
        "html_export_ok": html_export_ok,
        "content_export_ok": content_export_ok,
        "drag_drop_reparents": drag_drop_ok,
        "drag_undo_restores_parent": drag_undo_ok,
        "marquee_selects_multiple": marquee_count >= 2,
        "badge_click_collapses": badge_click_ok,
        "drag_feedback_rendered": feedback_diff > 1000,
        "drop_highlight_visible": drop_highlight_visible,
        "transparent_png_corner_clear": corner_clear,
        "transparent_png_has_content": transparent_opaque_pixels > 1000,
        "png_3x_dimensions": export_3x_size_ok,
        "png_3x_has_content": export_3x_content_ok,
        "png_3x_right_tile_rendered": right_tile_content > 1000,
        "atlas_fits_without_rebuild": output.stats.atlas_resets == 0,
        "pdf_header_ok": pdf_header_ok,
        "pdf_chinese_curves": pdf_curves_ok,
        "pdf_page_size_ok": pdf_page_ok,
        "pdf_paged_ok": paged_ok,
    });
    let passed = checks
        .as_object()
        .expect("checks object")
        .values()
        .all(|value| value.as_bool() == Some(true));
    let report = json!({
        "schema": "openmind.b1-smoke.v1",
        "status": if passed { "PASS" } else { "FAIL" },
        "document": document,
        "layout": layout,
        "keyboard": {
            "key_events": key_samples.len(),
            "average_key_ms": average_key_ms,
            "max_key_ms": key_samples.into_iter().fold(0.0_f64, f64::max),
            "script": [
                "type root title", "Enter", "Tab", "type branch", "Enter",
                "Tab", "type leaf", "Enter", "Enter", "type sibling", "Enter",
                "Shift+Tab", "Tab", "type sibling", "Enter", "Delete", "Ctrl+Z"
            ]
        },
        "font": {
            "embedded_faces": 1,
            "embedded_init_ms": embedded_init_ms,
            "first_text_shape_ms": first_text_ms,
            "startup_to_first_text_ms": first_text_ready_ms,
            "system_fallback": system_font,
        },
        "layout_ms": layout_ms,
        "renderer_init_ms": renderer_init_ms,
        "render": output.stats,
        "storage": {
            "document_path": omind_path.display().to_string(),
            "document_bytes": omind_save.bytes,
            "document_topic_count": omind_save.topic_count,
            "save_ms": save_ms,
            "load_ms": load_ms,
            "loaded_bytes": loaded.bytes,
            "container": format!("{:?}", loaded.container),
            "plain_bytes": plain_save.bytes,
            "format_version": om_io::FORMAT_VERSION,
        },
        "autosave": {
            "path": autosave_path,
            "interval_seconds": autosave_interval.as_secs(),
            "recovered_topic_count": recovered_topics,
        },
        "interop": {
            "markdown_path": interop_markdown_path.display().to_string(),
            "markdown_topics": markdown_imported.topic_count(),
            "opml_path": interop_opml_path.display().to_string(),
            "opml_topics": opml_imported.topic_count(),
        },
        "mouse": {
            "drag_source": drag_source.0,
            "drag_target": drag_target.0,
            "marquee_peer": marquee_peer.0,
            "marquee_selected": marquee_count,
            "badge_node": badge_node.0,
            "feedback_png": feedback_path.display().to_string(),
            "feedback_changed_pixels": feedback_diff,
        },
        "png_non_background_pixel_ratio": non_background_ratio,
        "transparent_png": {
            "path": transparent_path.display().to_string(),
            "corner_alpha_zero": corner_clear,
            "opaque_pixels": transparent_opaque_pixels,
        },
        "export": {
            "png_3x_path": export_3x_path.display().to_string(),
            "png_3x_width": export_3x.width,
            "png_3x_height": export_3x.height,
            "png_3x_right_tile_pixels": right_tile_content,
            "pdf_path": pdf_path.display().to_string(),
            "pdf_bytes": pdf_export.bytes.len(),
            "pdf_page": [pdf_export.page_width, pdf_export.page_height],
            "pdf_glyphs": pdf_export.glyph_count,
            "pdf_curves": pdf_export.curve_count,
        },
        "checks": checks,
        "unverified": [
            "mouse drag hand-feel in the real window",
            "native Chinese IME preedit and candidate window",
            "idle CPU and high-DPI behavior"
        ]
    });
    let json_path = output_dir.join("b1_smoke.json");
    std::fs::write(&json_path, serde_json::to_vec_pretty(&report)?)?;

    println!("B1 smoke: {}", if passed { "PASS" } else { "FAIL" });
    println!(
        "节点 {}，连线 {}，三级深度校验通过",
        document.topic_count(),
        layout.edges.len()
    );
    println!("内置字体首屏文字: {first_text_ready_ms:.3} ms");
    println!("平均语义按键处理: {average_key_ms:.3} ms");
    println!(
        "布局: {layout_ms:.3} ms；GPU 渲染+回读: {:.3} ms",
        output.stats.total_ms
    );
    println!("PNG: {}", png_path.display());
    println!(
        "透明导出: {}（角点全透明={corner_clear}，不透明像素 {transparent_opaque_pixels}）",
        transparent_path.display()
    );
    println!("拖拽反馈 PNG: {}", feedback_path.display());
    println!(
        "3x 导出: {}（{}x{}，右侧瓦片像素 {}）",
        export_3x_path.display(),
        export_3x.width,
        export_3x.height,
        right_tile_content
    );
    println!(
        "PDF 导出: {}（页面 {:.0}x{:.0}，{} 字形 / {} 曲线）",
        pdf_path.display(),
        pdf_export.page_width,
        pdf_export.page_height,
        pdf_export.glyph_count,
        pdf_export.curve_count
    );
    println!(
        "存盘: {} 字节 / 保存 {save_ms:.3} ms / 读取 {load_ms:.3} ms（往返一致={omind_round_trip}）",
        omind_save.bytes
    );
    println!("JSON: {}", json_path.display());
    if !passed {
        return Err(format!(
            "one or more smoke checks failed; see {}",
            json_path.display()
        )
        .into());
    }
    Ok(())
}

fn press(app: &mut MindMapApp, key: Key, samples: &mut Vec<f64>) -> Result<(), CoreError> {
    let started = Instant::now();
    app.handle_key(key)?;
    samples.push(started.elapsed().as_secs_f64() * 1000.0);
    Ok(())
}

fn input(app: &mut MindMapApp, text: &str, samples: &mut Vec<f64>) -> Result<(), CoreError> {
    for character in text.chars() {
        press(app, Key::Character(character), samples)?;
    }
    Ok(())
}
