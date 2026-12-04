//! 单文件交互式 HTML 导出：零依赖，离线可折叠、搜索、查看备注与链接。

use super::*;

/// 导出单文件交互式 HTML：离线可折叠、搜索、查看备注与链接。
pub fn export_html_file(path: impl AsRef<Path>, document: &Document) -> Result<(), IoError> {
    let mut roots = vec![html_tree(document, document.root())];
    // 自由主题作为并列的顶层条目，避免导出时丢掉
    let floating: Vec<_> = document.floating_roots().map(|topic| topic.id).collect();
    for id in floating {
        roots.push(html_tree(document, id));
    }
    let json = serde_json::to_string(&roots)?;
    // 嵌进 <script> 前把 `<` 转成 unicode，避免 `</script>` 提前闭合
    let safe_json = json
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    let title = escape_html(
        document
            .topic(document.root())
            .map(|topic| topic.title.as_str())
            .unwrap_or("思维导图"),
    );
    let html = HTML_TEMPLATE
        .replace("@@TITLE@@", &title)
        .replace("@@DATA@@", &safe_json);
    fs::write(path, html)?;
    Ok(())
}

#[derive(serde::Serialize)]
pub(crate) struct HtmlNode {
    pub(crate) title: String,
    pub(crate) notes: String,
    pub(crate) speaker: String,
    pub(crate) task: String,
    pub(crate) labels: Vec<String>,
    pub(crate) icons: Vec<String>,
    pub(crate) link: Option<String>,
    /// 检查清单（批12）与表格（批13）：详情面板直接画出来
    pub(crate) checklist: Vec<String>,
    pub(crate) table: Vec<Vec<String>>,
    /// 节点图片（批38）：详情面板直接展示，data URI 单文件可离线看
    pub(crate) image: Option<HtmlImage>,
    /// 内嵌附件（批37）：详情面板给 data: URI 下载链接，单文件 HTML 也能带走附件
    pub(crate) attachments: Vec<HtmlAttachment>,
    pub(crate) children: Vec<HtmlNode>,
}

#[derive(serde::Serialize)]
pub(crate) struct HtmlImage {
    pub(crate) mime: String,
    pub(crate) data: String,
}

#[derive(serde::Serialize)]
pub(crate) struct HtmlAttachment {
    pub(crate) name: String,
    pub(crate) mime: String,
    pub(crate) data: String,
    pub(crate) size: String,
}

pub(crate) fn html_tree(document: &Document, id: TopicId) -> HtmlNode {
    let topic = document.topic(id).expect("topic exists in tree");
    HtmlNode {
        title: topic.title.clone(),
        notes: topic.notes.clone(),
        speaker: topic.speaker_notes.clone(),
        task: topic_task_text(topic),
        labels: topic.labels.clone(),
        icons: topic.icons.clone(),
        link: topic.hyperlink.clone(),
        checklist: topic
            .checklist
            .iter()
            .map(|item| format!("{} {}", if item.done { "☑" } else { "☐" }, item.text))
            .collect(),
        table: topic
            .table
            .as_ref()
            .filter(|table| !table.is_empty())
            .map(|table| table.rows.clone())
            .unwrap_or_default(),
        image: topic
            .image
            .as_ref()
            .filter(|image| image.is_image())
            .map(|image| HtmlImage {
                mime: if image.mime.trim().is_empty() {
                    "image/png".to_owned()
                } else {
                    image.mime.clone()
                },
                data: image.data.clone(),
            }),
        attachments: topic
            .attachments
            .iter()
            .map(|asset| HtmlAttachment {
                name: asset.name.clone(),
                mime: if asset.mime.trim().is_empty() {
                    "application/octet-stream".to_owned()
                } else {
                    asset.mime.clone()
                },
                data: asset.data.clone(),
                size: human_size(asset.byte_len()),
            })
            .collect(),
        children: topic
            .children
            .iter()
            .map(|child| html_tree(document, *child))
            .collect(),
    }
}

/// 任务摘要（优先级 / 截止 / 进度），空字段自动省略。
fn topic_task_text(topic: &Topic) -> String {
    let mut parts: Vec<String> = Vec::new();
    if topic.priority > 0 {
        let level = match topic.priority {
            1 => "低",
            2 => "中",
            _ => "高",
        };
        parts.push(format!("优先级 {level}"));
    }
    if let Some(due) = topic.due.as_deref().map(str::trim) {
        if !due.is_empty() {
            parts.push(format!("截止 {due}"));
        }
    }
    if topic.progress > 0 {
        parts.push(format!("进度 {}%", topic.progress.min(100)));
    }
    parts.join(" · ")
}

/// 人类可读的附件大小（B / KB / MB）。
fn human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

const HTML_TEMPLATE: &str = r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>@@TITLE@@</title>
<style>
:root { --bg:#f7f9f5; --panel:#ffffff; --line:#d3dfd6; --text:#22302a; --muted:#7c8b81; --accent:#3d7a57; --accent-soft:#e7f0ea; }
* { box-sizing:border-box; }
body { margin:0; font-family:"Microsoft YaHei","PingFang SC","Noto Sans CJK SC",sans-serif; background:var(--bg); color:var(--text); }
.layout { display:grid; grid-template-columns:340px 1fr; min-height:100vh; }
aside { background:var(--panel); border-right:1px solid var(--line); padding:16px; overflow:auto; max-height:100vh; }
main { padding:32px 40px; overflow:auto; }
h1 { margin:0 0 8px; font-size:26px; }
.badge { display:inline-block; background:var(--accent-soft); color:var(--accent); border-radius:999px; padding:2px 10px; font-size:12px; margin-right:6px; }
.notes { white-space:pre-wrap; background:#fbfdf9; border:1px solid var(--line); border-radius:10px; padding:14px 16px; margin:16px 0; color:var(--muted); line-height:1.7; }
a { color:var(--accent); }
input { width:100%; padding:9px 12px; border:1px solid var(--line); border-radius:8px; font-size:14px; margin-bottom:12px; }
ul { list-style:none; padding-left:0; margin:0; }
li { margin:2px 0; }
details { border-radius:8px; }
summary { cursor:pointer; padding:7px 9px; border-radius:8px; font-size:14px; }
summary:hover { background:var(--accent-soft); }
summary.selected { background:var(--accent-soft); color:var(--accent); font-weight:600; }
details > ul { padding-left:18px; }
.empty { color:var(--muted); padding:24px; text-align:center; }
.task { color:var(--muted); font-size:12px; margin:10px 0 0; }
.speaker { border-left:3px solid var(--accent); background:var(--accent-soft); border-radius:8px; padding:10px 14px; margin:14px 0 0; white-space:pre-wrap; color:#3a4652; }
.checklist { list-style:none; padding:0; margin:12px 0 0; }
.checklist li { padding:3px 0; }
.checklist .done { color:var(--muted); text-decoration:line-through; }
.attachments { margin:14px 0 0; font-size:13px; }
.attachments a { display:block; padding:4px 0; }
.node-image img { max-width:100%; border-radius:10px; border:1px solid var(--line); margin:14px 0 0; }
table.grid { border-collapse:collapse; margin:14px 0 0; font-size:13px; }
table.grid th, table.grid td { border:1px solid var(--line); padding:6px 10px; text-align:left; }
table.grid th { background:var(--accent-soft); color:var(--accent); }
</style>
</head>
<body>
<div class="layout">
<aside>
<input id="search" placeholder="搜索节点…">
<div id="tree"></div>
</aside>
<main id="detail"><div class="empty">从左侧选择一个节点</div></main>
</div>
<script>
const DATA = @@DATA@@;
function esc(s){ return (s||'').replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c])); }
function matches(node, q){ if(!q) return true; const hay=(node.title+' '+(node.notes||'')+' '+(node.speaker||'')+' '+(node.task||'')+' '+(node.labels||[]).join(' ')+' '+(node.checklist||[]).join(' ')+' '+(node.table||[]).map(r=>r.join(' ')).join(' ')+' '+(node.attachments||[]).map(a=>a.name).join(' ')).toLowerCase(); return hay.includes(q); }
function subtreeMatches(node, q){ if(matches(node,q)) return true; return (node.children||[]).some(c=>subtreeMatches(c,q)); }
function show(node){ const d=document.getElementById('detail'); let b='<h1>'+esc(node.title)+'</h1>'; if((node.labels||[]).length) b+=(node.labels||[]).map(x=>'<span class="badge">'+esc(x)+'</span>').join(''); if(node.link) b+='<p><a href="'+esc(node.link)+'" target="_blank" rel="noopener">'+esc(node.link)+'</a></p>'; if((node.notes||'').trim()) b+='<div class="notes">'+esc(node.notes)+'</div>'; if(node.image) b+='<div class="node-image"><img src="data:'+esc(node.image.mime)+';base64,'+node.image.data+'" alt="节点图片"></div>'; if((node.speaker||'').trim()) b+='<div class="speaker">🎤 '+esc(node.speaker)+'</div>'; if((node.checklist||[]).length) b+='<ul class="checklist">'+node.checklist.map(x=>'<li'+(x.startsWith('☑')?' class="done"':'')+'>'+esc(x)+'</li>').join('')+'</ul>'; if((node.table||[]).length){ let t='<table class="grid">'; node.table.forEach((row,ri)=>{ t+='<tr>'+row.map(c=>ri===0?'<th>'+esc(c)+'</th>':'<td>'+esc(c)+'</td>').join('')+'</tr>'; }); b+=t+'</table>'; } if((node.attachments||[]).length){ b+='<div class="attachments"><p>📎 附件</p>'+node.attachments.map(a=>'<a href="data:'+esc(a.mime)+';base64,'+a.data+'" download="'+esc(a.name)+'">'+esc(a.name)+'（'+esc(a.size)+'）</a>').join('')+'</div>'; } if((node.task||'').trim()) b+='<p class="task">'+esc(node.task)+'</p>'; d.innerHTML=b; }
function render(nodes, container, query, selected){
  for(const node of nodes){
    if(query && !subtreeMatches(node, query)) continue;
    const li=document.createElement('li');
    const hasChild=(node.children||[]).length>0;
    if(hasChild){
      const det=document.createElement('details'); det.open = !query;
      const sum=document.createElement('summary'); sum.textContent=node.title;
      sum.onclick=()=>{ show(node); document.querySelectorAll('summary.selected').forEach(s=>s.classList.remove('selected')); sum.classList.add('selected'); };
      det.appendChild(sum);
      const ul=document.createElement('ul');
      render(node.children||[], ul, query, selected);
      det.appendChild(ul); li.appendChild(det);
    } else {
      const sum=document.createElement('summary'); sum.textContent=node.title;
      sum.onclick=()=>{ show(node); document.querySelectorAll('summary.selected').forEach(s=>s.classList.remove('selected')); sum.classList.add('selected'); };
      li.appendChild(sum);
    }
    container.appendChild(li);
  }
}
const root=DATA; const tree=document.getElementById('tree');
function refresh(){ tree.innerHTML=''; const q=document.getElementById('search').value.trim().toLowerCase(); render(root, tree, q); }
refresh();
document.getElementById('search').addEventListener('input', refresh);
</script>
</body>
</html>
"#;
