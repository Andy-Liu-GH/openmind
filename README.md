# OpenMind

离线优先的桌面思维导图：Rust + winit + wgpu + egui，单文件 `.omd` 存盘，内置字体与渲染器，不依赖网络与浏览器。

## 构建与运行

```
cargo build --release            # 产物 target/release/om-app.exe（带图标资源）
cargo test --workspace           # 全部单元与行为测试
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check

target/release/om-app.exe --smoke --output-dir target/b1-smoke   # 无窗口自检，出 PNG/PDF/JSON
target/release/om-app.exe --export-png a.omd a.png --width 1600 --scale 2
target/release/om-app.exe --mcp                                  # stdio MCP 服务端（AI 客户端接入，见 docs/MCP服务.md）
```

Windows 打包：`powershell -NoProfile -ExecutionPolicy Bypass -File installer/build-installer.ps1`（有 Inno Setup 时出标准安装包，缺 ISCC 时降级 IExpress 自解压）。

## 工程结构

```
app/              可执行程序：外壳（菜单/工具条/标签条）、大纲侧栏、样式面板、窗口事件、导出、命令行子命令
crates/om-core    文档模型、编辑操作与撤销栈
crates/om-layout  七种布局骨架与连线求解
crates/om-text    字体与文本排版（内嵌 Noto Sans SC）
crates/om-render  wgpu 渲染、场景准备、图集
crates/om-io      .omd 读写、导入导出解析、历史快照、加密
crates/om-export  PNG / PDF / SVG / Word / Excel / HTML 等导出
crates/om-platform 单实例、对话框、文件关联、日志
crates/om-mcp    MCP（stdio JSON-RPC）服务端：12 个文档读写工具
docs/             交付说明、迭代记录、设计基线（从 docs/README.md 进）
installer/        安装包脚本
```

## 文档入口

- [docs/README.md](docs/README.md) —— 文档索引与目录约定
- [docs/交付说明.md](docs/交付说明.md) —— v0.1.0 交付：功能、验证数据、构建与限制
- [docs/MCP服务.md](docs/MCP服务.md) —— MCP 服务接入：启动、客户端配置、工具清单、性能基线
- [docs/迭代记录.md](docs/迭代记录.md) —— 交付之后每一轮改动的去向与实测结果
