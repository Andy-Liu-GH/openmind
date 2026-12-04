# OpenMind MCP 服务

`om-app.exe --mcp` 会以 **stdio 上的 MCP（Model Context Protocol）服务端**启动：不开窗口、不抢单实例、不碰 GUI 线程，只做一件事 —— 直接读写磁盘上的 `.omd` 文档，让 AI 客户端（Claude Desktop / Cursor / Cherry Studio / 任何支持 MCP 的工具）能把思维导图当成结构化数据来操作。

## 启动

```
om-app.exe --mcp
```

stdin 收一行一条 JSON-RPC 消息，stdout 回一行一条。进程在 stdin 关闭后退出，没有常驻后台。

## 客户端配置

把可执行文件路径换成本机实际的 `om-app.exe`：

```json
{
  "mcpServers": {
    "openmind": {
      "command": "D:\\AI Project\\OpenMind\\target\\release\\om-app.exe",
      "args": ["--mcp"]
    }
  }
}
```

Claude Desktop 用 `claude_desktop_config.json`，Cursor 用 `~/.cursor/mcp.json`，结构一致。配好后重启客户端，工具列表里会出现 12 个以 `openmind_` 开头的工具。

## 工具清单

| 工具 | 作用 | 关键参数 |
| --- | --- | --- |
| `openmind_outline` | 读大纲树，每个节点带 `#id` | `path`、`max_depth`、`include_notes` |
| `openmind_search` | 按关键词搜标题与备注 | `path`、`query`、`limit` |
| `openmind_read_node` | 读单个节点全部属性 | `path`、`node_id` |
| `openmind_info` | 文档概况（节点数、层级、字节数） | `path` |
| `openmind_create` | 新建只有根节点的文档，已存在则报错 | `path`、`title` |
| `openmind_build_tree` | 一次写入整棵子树，可多层嵌套 | `path`、`parent_id`、`children` |
| `openmind_add_node` | 追加一个子节点 | `path`、`parent_id`、`title`、`notes`、`index` |
| `openmind_update_node` | 改标题 / 备注 / 标签 / 链接 / 优先级 / 进度 / 折叠 | `path`、`node_id` |
| `openmind_move_node` | 连同子树挪到别的父节点 | `path`、`node_id`、`new_parent_id`、`index` |
| `openmind_delete_node` | 删节点及其整棵子树，根节点不能删 | `path`、`node_id` |
| `openmind_import` | Markdown / OPML / FreeMind / XMind → `.omd` | `input_path`、`output_path`、`format` |
| `openmind_export` | `.omd` → Markdown / OPML / FreeMind / XMind / HTML / Word / Excel / PPTX | `path`、`output_path`、`format` |

`node_id` 传整数即可（大纲里显示的 `#12` 就是 `12`），也接受字符串 `"12"`；`"root"` 表示根节点。

所有读写工具都额外接受一个可选 `password`（见下面「加密文档」），普通 `.omd` 不用传。

## 加密文档

`.omd` 可能是 AES-256-GCM 加密容器（`OMENC` 头）。MCP 这边：

- 读：带 `password` 参数即可正常 outline / search / read_node / info / export。
- 写：`add_node`、`update_node`、`move_node`、`delete_node` 等写工具**必须**同样带 `password`，否则报「加密文档，写回必须带 password 参数」。写回时按原容器重新加密，不会把加密文件悄悄变成明文。
- 新建加密文档：`openmind_create` / `openmind_build_tree` / `openmind_import` 传了 `password` 就直接建成加密文档。
- 缓存与口令绑定：换了口令（或先无口令再带口令）会重新解析，不会拿旧的树冒充。

## 并发写入

跨进程只允许一个写者：每次写操作会在文档旁边拿 `<文件名>.omd.lock`（`create_new` 原子创建，内容记 pid 与时间），写完自动删除；拿不到锁就返回明确错误，不会盲写覆盖。

进程崩溃留下的陈旧锁（超过 60 秒没被动过）会在下一次写入时被自动接管。锁文件可以手工删，但删之前请确认没有客户端正在写。

## 错误语义

| 情况 | 回包 |
| --- | --- |
| 缺参数、参数类型不对、未知工具名、不支持的 format | JSON-RPC `error`，`code: -32602` |
| 文件不存在、节点不存在、口令错、被写锁挡住、格式解析失败 | `result.content[0].text` + `isError: true` |
| 方法不存在 | `code: -32601` |
| 整行不是合法 JSON | `code: -32700` |

这样分是因为参数错要客户端改参数重发，业务失败要让模型读到原因自己纠正。

## resources 与 prompts

除了工具，服务还暴露两类 MCP 资源：

- **resources/list**：把本进程最近读写过的 8 份 `.omd` 列成 `file:///…` 资源（`mimeType: application/json`），`resources/read` 按 `uri` 返回整份文档 JSON（含全部节点、样式、书签），适合让客户端直接读结构而不是逐层调工具。
- **prompts/list**：内置一个 `outline_to_deck` 提示模板，参数 `path`（必填）与 `audience`（选填，如「给客户的方案汇报」），返回一段可直接交给模型的指令：先 outline 再按听众整理成 PPT 分页大纲、最后 export pptx。

## 典型调用顺序

1. `openmind_outline` 摸清结构，拿到节点 id
2. 要么 `openmind_build_tree` 一次落一整份大纲，要么 `openmind_add_node` 逐个补
3. `openmind_update_node` 填备注、优先级、进度
4. `openmind_export` 出 Markdown 或 PPTX 交付

## 行为边界

- **读写分离，同一份文档解析结果会复用**：服务进程内有一格「文档缓存」，按路径 + 修改时间 + 字节数 + 口令指纹判断是否过期。连续调用同一文件（先 outline 再 read_node 再 update_node）只在第一次解压/解析，之后直接拿内存里的树；文件被外部改写（含 OpenMind 窗口保存）后下一次调用会重新解析。写盘成功后缓存就地回填，不必再读一遍。
- **不跨进程加锁读**：OpenMind 窗口正开着同一个文件时，以磁盘文件为准；窗口里要看到 MCP 的改动，需要重新打开该文件。写操作有 `.omd.lock` 锁（见上）。
- **只改结构，不改排版**：节点坐标、布局由 OpenMind 打开时自动算，MCP 不写坐标。
- **路径建议用绝对路径**：相对路径按 MCP 服务进程的工作目录解析，容易踩坑。
- **写盘是原子的**：沿用主程序的「临时文件 + `rename`」策略，中途失败不会留下半截 `.omd`。

## 日志

客户端拉起的是无窗口子进程，看不到 stderr，所以每次会话都会写日志到：

```
%LOCALAPPDATA%\OpenMind\mcp.log
```

每行记「时间戳 + 事件 + 方法名 + 工具名 + 耗时 + 结果」（`ok` / `tool-error` / `error <code>` / `bad-json`）。**只记方法和结果，不记参数内容**——参数里有文件路径和口令。单文件超过 4 MB 轮转成 `mcp.log.1`，不会无限涨。`openmind_info` 的返回里也带 `log` 字段，直接告诉客户端日志在哪。

## 性能基线

5000 节点文档，release 构建，`cargo test -p om-mcp --release -- --ignored --nocapture` 实测：

| 动作 | 耗时 |
| --- | --- |
| 建 5000 节点（内存） | 4.39 ms |
| 写盘 | 2.01 ms |
| 首次读大纲（含解析、构建） | 18.76 ms |
| 二次读大纲（命中缓存） | 0.78 ms |
| 关键词搜索（全树，大小写不敏感） | 0.12 ms |

两个关键优化：一是上面那格文档缓存，连续调用不再重复解析（约 24 倍差距）；二是搜索走字节级 `windows` 比对 + `eq_ignore_ascii_case`，不逐节点 `to_lowercase()`，20k 节点的临时字符串分配从几十 MB 降到零。

读路径本身也做了两处收紧：zip 解包时按条目声明的大小预分配内容缓冲（1.6 MB 的文档不再经历十几次扩容复制），JSON 直接 `from_slice` 反序列化成文档、不先建 `Value` 树。20k 文档的冷读仍在 37 ms 上下——这已经接近「解压 + 反序列化 + 全图可达性校验」的下限，再往下要动格式（比如分片懒加载），不属于这一轮的改动范围。

## 自测

```
cargo test -p om-mcp        # 19 项：协议握手、错误码分级、工具清单、建树、增删改、互转、拒绝覆盖、缓存失效、字节级搜索、加密往返、写锁与陈旧锁接管、resources 往返、prompts
cargo test -p om-mcp --release -- --ignored --nocapture   # 性能基线，打印上面那张表
```

端到端（也是 CI 里跑的那条）：

```
pwsh -NoProfile -ExecutionPolicy Bypass -File .github/scripts/mcp-e2e.ps1 -Exe target/release/om-app.exe
```

命令行手测（PowerShell，必须显式重定向 stdin/stdout）：

```powershell
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = "D:\path\to\om-app.exe"
$psi.Arguments = "--mcp"
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$p = [System.Diagnostics.Process]::Start($psi)
$p.StandardInput.WriteLine('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}')
$p.StandardInput.WriteLine('{"jsonrpc":"2.0","id":2,"method":"tools/list"}')
$p.StandardInput.Close()
$p.StandardOutput.ReadToEnd()
```

注意：发布版是 GUI 子系统程序，PowerShell 的 `|` 管道不会给它接上标准输入输出（会报 `管道正在被关闭 (os error 232)`）。真实 MCP 客户端用 `CreateProcess` + `RedirectStandardInput/Output`，不受影响；命令行手测请照上面这样显式重定向，或直接用 debug 构建的 `om-app.exe`。
