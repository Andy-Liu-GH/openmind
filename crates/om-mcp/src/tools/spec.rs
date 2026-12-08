//! 工具清单（`tools/list` 的返回体）。只在第一次请求时构建，之后复用同一份 [`serde_json::Value`]。

use serde_json::{json, Value};

pub(super) fn build() -> Value {
    let mut tools = json!([
        {
            "name": "openmind_outline",
            "description": "读取 OpenMind 思维导图（.omd / .omind）的大纲树。每个节点带 #id，后续增删改都用它引用。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文档绝对路径" },
                    "password": { "type": "string", "description": "加密文档的口令；普通 .omd 不用传" },
                    "max_depth": { "type": "integer", "minimum": 1, "maximum": 32, "description": "最多展开几层，默认 4" },
                    "include_notes": { "type": "boolean", "description": "是否附上节点备注，默认 false" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "openmind_search",
            "description": "在文档里按关键词搜标题与备注，返回命中的节点 id、层级路径与片段。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文档绝对路径" },
                    "password": { "type": "string", "description": "加密文档的口令；普通 .omd 不用传" },
                    "query": { "type": "string", "description": "关键词，大小写不敏感" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回多少条，默认 20" }
                },
                "required": ["path", "query"]
            }
        },
        {
            "name": "openmind_read_node",
            "description": "读取单个节点的完整属性：标题、备注、标签、链接、任务字段、子节点 id。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文档绝对路径" },
                    "password": { "type": "string", "description": "加密文档的口令；普通 .omd 不用传" },
                    "node_id": { "type": "integer", "description": "节点 id，来自大纲里的 #id" }
                },
                "required": ["path", "node_id"]
            }
        },
        {
            "name": "openmind_info",
            "description": "查看文档概况：根标题、节点数、最大层级、文件字节数与容器类型。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文档绝对路径" },
                    "password": { "type": "string", "description": "加密文档的口令；普通 .omd 不用传" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "openmind_create",
            "description": "新建一个只有根节点的 .omd 文档。目标文件已存在时报错，不会覆盖。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "要创建的文档路径（.omd）" },
                    "password": { "type": "string", "description": "传了就建成 AES-256 加密文档" },
                    "title": { "type": "string", "description": "中心主题标题，默认「新建思维导图」" }
                },
                "required": ["path"]
            }
        },
        {
            "name": "openmind_build_tree",
            "description": "一次性把整棵子树写进文档：children 里的每一项都可以再用 children 嵌套。文件不存在时按 title 新建。适合把一份大纲直接生成导图。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文档路径；不存在则新建" },
                    "password": { "type": "string", "description": "加密文档的口令（新建时会建成加密文档）" },
                    "title": { "type": "string", "description": "新建文档时的根标题" },
                    "parent_id": { "type": "integer", "description": "挂到哪个节点下，默认根节点" },
                    "children": {
                        "type": "array",
                        "description": "子节点数组，每项 { title, notes?, children? }",
                        "items": { "type": "object" }
                    }
                },
                "required": ["path", "children"]
            }
        },
        {
            "name": "openmind_add_node",
            "description": "在指定父节点下追加一个子节点，可带备注。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文档绝对路径" },
                    "password": { "type": "string", "description": "加密文档的口令；普通 .omd 不用传" },
                    "parent_id": { "type": "integer", "description": "父节点 id，默认根节点" },
                    "title": { "type": "string", "description": "节点标题" },
                    "notes": { "type": "string", "description": "可选备注" },
                    "index": { "type": "integer", "minimum": 0, "description": "插到父节点下的第几个位置，默认末尾" }
                },
                "required": ["path", "title"]
            }
        },
        {
            "name": "openmind_update_node",
            "description": "改单个节点的属性：标题、备注、标签、超链接、优先级、进度、折叠状态。只传要改的字段。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文档绝对路径" },
                    "password": { "type": "string", "description": "加密文档的口令；普通 .omd 不用传" },
                    "node_id": { "type": "integer", "description": "节点 id" },
                    "title": { "type": "string", "description": "新标题" },
                    "notes": { "type": "string", "description": "新备注，空串表示清空" },
                    "labels": { "type": "array", "items": { "type": "string" }, "description": "新标签集合，整组替换" },
                    "hyperlink": { "type": "string", "description": "超链接，空串表示清除" },
                    "priority": { "type": "integer", "minimum": 0, "maximum": 3, "description": "0 无 / 1 低 / 2 中 / 3 高" },
                    "progress": { "type": "integer", "minimum": 0, "maximum": 100, "description": "完成进度百分比" },
                    "collapsed": { "type": "boolean", "description": "是否折叠" }
                },
                "required": ["path", "node_id"]
            }
        },
        {
            "name": "openmind_move_node",
            "description": "把节点（连子树）挪到另一个父节点下，可指定落到第几个位置。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文档绝对路径" },
                    "password": { "type": "string", "description": "加密文档的口令；普通 .omd 不用传" },
                    "node_id": { "type": "integer", "description": "要移动的节点 id；根节点不能移动" },
                    "new_parent_id": { "type": "integer", "description": "新父节点 id" },
                    "index": { "type": "integer", "minimum": 0, "description": "落到新父节点下的第几个位置，默认末尾" }
                },
                "required": ["path", "node_id", "new_parent_id"]
            }
        },
        {
            "name": "openmind_delete_node",
            "description": "删除节点及其整棵子树；根节点不能删。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "文档绝对路径" },
                    "password": { "type": "string", "description": "加密文档的口令；普通 .omd 不用传" },
                    "node_id": { "type": "integer", "description": "要删除的节点 id" }
                },
                "required": ["path", "node_id"]
            }
        },
        {
            "name": "openmind_import",
            "description": "把 Markdown / OPML / FreeMind(.mm) / XMind 转成 .omd。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "input_path": { "type": "string", "description": "源文件路径" },
                    "output_path": { "type": "string", "description": "输出 .omd 路径" },
                    "password": { "type": "string", "description": "传了就写成加密文档" },
                    "format": { "type": "string", "description": "markdown / opml / freemind / xmind，缺省按源文件后缀推断" }
                },
                "required": ["input_path", "output_path"]
            }
        },
        {
            "name": "openmind_export",
            "description": "把 .omd 导出成 Markdown / OPML / FreeMind / XMind / HTML / Word / Excel / PPTX。",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "源 .omd 路径" },
                    "password": { "type": "string", "description": "加密文档的口令" },
                    "output_path": { "type": "string", "description": "输出文件路径" },
                    "format": { "type": "string", "description": "markdown / opml / freemind / xmind / html / word / excel / pptx，缺省按输出后缀推断" }
                },
                "required": ["path", "output_path"]
            }
        }
    ]);

    // MCP 规范的工具注解：告诉宿主这个工具会不会改状态、会不会删数据、
    // 重复调用是否同效、是否接触外部世界。缺了会被部分目录判为不合规。
    let read_only = json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false
    });
    let write_once = json!({
        "readOnlyHint": false,
        "destructiveHint": false,
        "idempotentHint": false,
        "openWorldHint": false
    });
    let write_idempotent = json!({
        "readOnlyHint": false,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false
    });
    let destructive = json!({
        "readOnlyHint": false,
        "destructiveHint": true,
        "idempotentHint": false,
        "openWorldHint": false
    });

    if let Some(entries) = tools.as_array_mut() {
        for entry in entries {
            let annotations = match entry["name"].as_str().unwrap_or_default() {
                "openmind_outline" | "openmind_search" | "openmind_read_node" | "openmind_info" => {
                    read_only.clone()
                }
                "openmind_create"
                | "openmind_build_tree"
                | "openmind_add_node"
                | "openmind_import" => write_once.clone(),
                "openmind_update_node" | "openmind_move_node" | "openmind_export" => {
                    write_idempotent.clone()
                }
                "openmind_delete_node" => destructive.clone(),
                other => unreachable!("未登记的工具: {other}"),
            };
            entry["annotations"] = annotations;
        }
    }
    tools
}
