//! OpenMind 的 MCP（Model Context Protocol）服务端。
//!
//! 走 stdio 的独立子进程：不发窗口、不接单实例通道，直接读写磁盘上的 `.omd` 文档。
//! 上层只负责 JSON-RPC 收发与协议字段，具体工具在 [`tools`] 里实现；
//! 运行日志写到 `%LOCALAPPDATA%\OpenMind\mcp.log`（见 [`log`]），客户端侧不方便
//! 看 stderr 时靠它排障。

use serde_json::{json, Value};
use std::error::Error;
use std::io::{self, BufRead, Write};
use std::time::Instant;

pub mod tools;

mod log;

/// 服务器对外声明的协议版本；客户端报的版本在已知列表内就回显它，避免握手失败。
const SUPPORTED_VERSIONS: [&str; 3] = ["2024-11-05", "2025-03-26", "2025-06-18"];
const SERVER_NAME: &str = "openmind";

/// stdio 主循环：一行一条 JSON-RPC 消息，直到 stdin 关闭。
///
/// 读缓冲整段复用（`read_until` 进同一个 `Vec`，直接喂 `from_slice`），
/// 不在每条消息上分配新字符串；行尾的 `\r\n` 只在被截到时剥掉。
pub fn run_stdio() -> Result<(), Box<dyn Error>> {
    log::record("session", &format!("start pid={}", std::process::id()));
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let mut reader = io::BufReader::with_capacity(16 * 1024, stdin.lock());
    let mut buffer: Vec<u8> = Vec::with_capacity(16 * 1024);
    loop {
        buffer.clear();
        if reader.read_until(b'\n', &mut buffer)? == 0 {
            break;
        }
        // 只算首尾位置，不搬动字节
        let mut start = 0;
        let mut end = buffer.len();
        while start < end && matches!(buffer[start], b' ' | b'\t') {
            start += 1;
        }
        while end > start && matches!(buffer[end - 1], b'\n' | b'\r' | b' ' | b'\t') {
            end -= 1;
        }
        if start == end {
            continue;
        }
        let started = Instant::now();
        let message: Value = match serde_json::from_slice(&buffer[start..end]) {
            Ok(value) => value,
            Err(error) => {
                log::record("bad-json", &error.to_string());
                write_message(
                    &mut out,
                    &error_response(&Value::Null, -32700, &format!("JSON 解析失败: {error}")),
                )?;
                continue;
            }
        };
        let method = message
            .get("method")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned();
        let tool = message
            .get("params")
            .and_then(|params| params.get("name"))
            .and_then(Value::as_str)
            .map(|name| format!(" {name}"))
            .unwrap_or_default();
        match handle_message(&message) {
            Some(reply) => {
                let outcome = if reply.get("error").is_some() {
                    format!(
                        "error {}",
                        reply
                            .get("error")
                            .and_then(|error| error.get("code"))
                            .map(|code| code.to_string())
                            .unwrap_or_default()
                    )
                } else if reply
                    .get("result")
                    .and_then(|result| result.get("isError"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    "tool-error".to_owned()
                } else {
                    "ok".to_owned()
                };
                log::record(
                    "call",
                    &format!(
                        "{method}{tool} {outcome} {}ms",
                        started.elapsed().as_millis()
                    ),
                );
                write_message(&mut out, &reply)?;
            }
            None => {
                log::record(
                    "notify",
                    &format!("{method} {}ms", started.elapsed().as_millis()),
                );
            }
        }
    }
    log::record("session", "stdin closed");
    Ok(())
}

fn write_message(out: &mut impl Write, message: &Value) -> Result<(), Box<dyn Error>> {
    let bytes = serde_json::to_vec(message)?;
    out.write_all(&bytes)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

fn ok_response(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_response(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

/// 处理一条消息；返回 `None` 表示不需要回包（通知、或没有 id 的请求）。
fn handle_message(message: &Value) -> Option<Value> {
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let method = message.get("method").and_then(Value::as_str)?;
    // 按 JSON-RPC 约定，没有 id 的是通知，一律不回包
    message.get("id")?;
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("");
            let version = if SUPPORTED_VERSIONS.contains(&requested) {
                requested
            } else {
                SUPPORTED_VERSIONS[0]
            };
            Some(ok_response(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false },
                        "prompts": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": SERVER_NAME,
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": "OpenMind 思维导图文件读写。先用 openmind_outline 看结构，再按节点 id 增删改；所有操作直接改磁盘上的 .omd 文件，OpenMind 窗口里需重新打开才能看到变化。加密文档要给 password 参数；同一文件同时只有一个写入者（文件旁 .omd.lock 锁）。"
                }),
            ))
        }
        "ping" => Some(ok_response(&id, json!({}))),
        "tools/list" => Some(ok_response(&id, json!({ "tools": tools::specs() }))),
        "tools/call" => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let arguments = params
                .get("arguments")
                .cloned()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}));
            match tools::call(&name, &arguments) {
                Ok(text) => Some(ok_response(
                    &id,
                    json!({
                        "content": [{ "type": "text", "text": text }],
                        "isError": false
                    }),
                )),
                // 参数本身不合法：按 JSON-RPC 报 -32602，让客户端/模型明确「换个参数」，
                // 而不是当成工具执行失败。
                Err(tools::ToolError::Invalid(message)) => {
                    Some(error_response(&id, -32602, &message))
                }
                Err(tools::ToolError::Failed(message)) => Some(ok_response(
                    &id,
                    json!({
                        "content": [{ "type": "text", "text": message }],
                        "isError": true
                    }),
                )),
            }
        }
        "resources/list" => Some(ok_response(&id, json!({ "resources": resources_list() }))),
        "resources/templates/list" => Some(ok_response(&id, json!({ "resourceTemplates": [] }))),
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            match read_resource(uri) {
                Ok(content) => Some(ok_response(&id, json!({ "contents": [content] }))),
                Err(message) => Some(error_response(&id, -32602, &message)),
            }
        }
        "prompts/list" => Some(ok_response(&id, json!({ "prompts": prompts_list() }))),
        "prompts/get" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            match prompt_message(name, params.get("arguments")) {
                Ok(messages) => Some(ok_response(&id, json!({ "messages": messages }))),
                Err(message) => Some(error_response(&id, -32602, &message)),
            }
        }
        other => Some(error_response(
            &id,
            -32601,
            &format!("不支持的方法: {other}"),
        )),
    }
}

// ---------- resources ----------

fn to_file_uri(path: &std::path::Path) -> String {
    let raw = path.display().to_string().replace('\\', "/");
    let encoded = raw.replace(' ', "%20");
    if encoded.starts_with('/') {
        format!("file://{encoded}")
    } else {
        format!("file:///{encoded}")
    }
}

fn from_file_uri(uri: &str) -> Option<std::path::PathBuf> {
    let rest = uri
        .strip_prefix("file:///")
        .or_else(|| uri.strip_prefix("file://"))?;
    let decoded = percent_decode(rest);
    Some(std::path::PathBuf::from(decoded))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut output = String::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(&text[index + 1..index + 3], 16) {
                output.push(value as char);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index] as char);
        index += 1;
    }
    output
}

fn resources_list() -> Vec<Value> {
    tools::recent_paths()
        .into_iter()
        .filter(|path| path.exists())
        .map(|path| {
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string());
            json!({
                "uri": to_file_uri(&path),
                "name": name,
                "title": format!("OpenMind 思维导图：{name}"),
                "mimeType": "application/json",
                "description": path.display().to_string()
            })
        })
        .collect()
}

fn read_resource(uri: &str) -> Result<Value, String> {
    let path = from_file_uri(uri).ok_or_else(|| format!("不支持的 uri: {uri}"))?;
    let cached = tools::load_for_resource(&path)?;
    let text = serde_json::to_string(cached.as_ref())
        .map_err(|error| format!("序列化文档失败: {error}"))?;
    Ok(json!({
        "uri": uri,
        "mimeType": "application/json",
        "text": text
    }))
}

// ---------- prompts ----------

fn prompts_list() -> Vec<Value> {
    vec![json!({
        "name": "outline_to_deck",
        "title": "把导图整理成汇报大纲",
        "description": "读取一份 OpenMind 导图，按听众与场合整理成可直接做 PPT 的分页大纲（每页标题 + 3~5 条要点）。",
        "arguments": [
            { "name": "path", "description": "导图文件绝对路径", "required": true },
            { "name": "audience", "description": "听众与场合，例如「部门周会」「给客户的方案汇报」", "required": false }
        ]
    })]
}

fn prompt_message(name: &str, arguments: Option<&Value>) -> Result<Vec<Value>, String> {
    if name != "outline_to_deck" {
        return Err(format!("未知 prompt: {name}"));
    }
    let path = arguments
        .and_then(|args| args.get("path"))
        .and_then(Value::as_str)
        .filter(|path| !path.trim().is_empty())
        .ok_or_else(|| "prompt outline_to_deck 需要 path 参数".to_owned())?;
    let audience = arguments
        .and_then(|args| args.get("audience"))
        .and_then(Value::as_str)
        .unwrap_or("内部汇报");
    let text = format!(
        "请先用 openmind_outline 读取 {path}（max_depth 3、include_notes true），\
         再按「{audience}」的听众整理成一份 PPT 分页大纲：\
         每页给出页面标题与 3~5 条要点，层级对齐导图的二级/三级节点，\
         备注里的细节并入对应要点；最后用 openmind_export 导出 pptx。"
    );
    Ok(vec![json!({
        "role": "user",
        "content": { "type": "text", "text": text }
    })])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_echoes_known_version() {
        let message = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-03-26" }
        });
        let reply = handle_message(&message).expect("要有回包");
        assert_eq!(reply["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(reply["result"]["serverInfo"]["name"], "openmind");
        assert_eq!(
            reply["result"]["capabilities"]["resources"]["subscribe"],
            false
        );
    }

    #[test]
    fn unknown_version_falls_back() {
        let message = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "9999-01-01" }
        });
        let reply = handle_message(&message).expect("要有回包");
        assert_eq!(reply["result"]["protocolVersion"], "2024-11-05");
    }

    #[test]
    fn notifications_are_silent() {
        let message = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
        assert!(handle_message(&message).is_none());
    }

    #[test]
    fn tool_list_is_non_empty() {
        let message = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" });
        let reply = handle_message(&message).expect("要有回包");
        assert!(reply["result"]["tools"].as_array().expect("数组").len() >= 10);
    }

    #[test]
    fn unknown_method_is_an_error() {
        let message = json!({ "jsonrpc": "2.0", "id": 3, "method": "foo/bar" });
        let reply = handle_message(&message).expect("要有回包");
        assert_eq!(reply["error"]["code"], -32601);
    }

    #[test]
    fn missing_argument_is_invalid_params() {
        let message = json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "openmind_outline", "arguments": {} }
        });
        let reply = handle_message(&message).expect("要有回包");
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }

    #[test]
    fn business_failure_is_a_tool_error_not_a_protocol_error() {
        let message = json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "openmind_outline",
                "arguments": { "path": "Z:\\definitely\\missing\\file.omd" }
            }
        });
        let reply = handle_message(&message).expect("要有回包");
        assert!(reply.get("error").is_none(), "{reply}");
        assert_eq!(reply["result"]["isError"], true);
    }

    #[test]
    fn prompts_are_exposed_and_require_path() {
        let message = json!({ "jsonrpc": "2.0", "id": 6, "method": "prompts/list" });
        let reply = handle_message(&message).expect("要有回包");
        assert_eq!(reply["result"]["prompts"][0]["name"], "outline_to_deck");

        let missing = json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "prompts/get",
            "params": { "name": "outline_to_deck", "arguments": {} }
        });
        let reply = handle_message(&missing).expect("要有回包");
        assert_eq!(reply["error"]["code"], -32602);
    }

    #[test]
    fn resources_round_trip_a_real_file() {
        let dir = std::env::temp_dir().join(format!("om-mcp-res-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建目录");
        let path = dir.join("res.omd");
        tools::call(
            "openmind_create",
            &json!({ "path": path.display().to_string(), "title": "资源" }),
        )
        .expect("建文档");

        let list =
            handle_message(&json!({ "jsonrpc": "2.0", "id": 8, "method": "resources/list" }))
                .expect("要有回包");
        let uris: Vec<String> = list["result"]["resources"]
            .as_array()
            .expect("数组")
            .iter()
            .filter_map(|entry| entry["uri"].as_str())
            .map(str::to_owned)
            .collect();
        let uri = to_file_uri(&path);
        assert!(uris.contains(&uri), "{uris:?}");

        let read = handle_message(&json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "resources/read",
            "params": { "uri": uri }
        }))
        .expect("要有回包");
        let text = read["result"]["contents"][0]["text"]
            .as_str()
            .expect("文本");
        assert!(text.contains("资源"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
