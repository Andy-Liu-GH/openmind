//! 生成一页示例幻灯片 PDF，供人工核对版式（节点卡片、面包屑、备注）。
//! 运行：`cargo run -p om-export --example slides_preview`，输出到 `target/slides-preview.pdf`。

use om_core::DocumentEditor;
use om_export::{export_slide_pdf, SlideOptions};
use om_text::TextEngine;

fn main() {
    let mut editor = DocumentEditor::new("Q4 经营复盘");
    let root = editor.document().root();
    let a = editor.insert_topic(root, "一、目标回顾").unwrap();
    editor.insert_topic(root, "二、数据洞察").unwrap();
    editor.insert_topic(root, "三、下一步动作").unwrap();
    editor.insert_topic(root, "四、风险与依赖").unwrap();
    let a1 = editor.insert_topic(a, "收入达成").unwrap();
    editor.insert_topic(a, "成本控制").unwrap();
    editor.insert_topic(a1, "华东渠道").unwrap();
    editor
        .set_speaker_notes(
            root,
            "开场先给结论：全年收入 12.8 亿，同比增长 23%，超额完成目标 3 个百分点。\n\
             接下来按目标、数据、动作、风险四个部分展开，每部分控制在三分钟。\n\
             重点请大家关注华东渠道的复购率和 Q4 大客户的续约情况。\n\
             如果时间不够，风险部分可以留到会后单独讨论。",
        )
        .unwrap();
    editor
        .set_speaker_notes(a, "目标回顾分收入、成本两条线看，收入超额、成本略超预算。")
        .unwrap();
    editor.set_priority(root, 3).unwrap();
    editor.set_progress(root, 60).unwrap();
    editor.set_due(root, Some("2026-12-31".to_owned())).unwrap();

    let mut text = TextEngine::new_embedded();
    let export = export_slide_pdf(editor.document(), &mut text, SlideOptions::default())
        .expect("导出幻灯片");
    let path = std::path::Path::new("target/slides-preview.pdf");
    std::fs::write(path, &export.bytes).expect("写 PDF");
    println!(
        "{} 页，{} 字形 -> {}",
        export.pages,
        export.glyph_count,
        path.display()
    );
}
