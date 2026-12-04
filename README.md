# OpenMind

[![CI](https://github.com/Andy-Liu-GH/openmind/actions/workflows/ci.yml/badge.svg)](https://github.com/Andy-Liu-GH/openmind/actions/workflows/ci.yml)
![platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6?logo=windows&logoColor=white)
![rust](https://img.shields.io/badge/Rust-2021-000000?logo=rust&logoColor=white)
![tests](https://img.shields.io/badge/tests-391-2ea44f)
![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)

[落地页](https://andy-liu-gh.github.io/openmind/) · [Releases](https://github.com/Andy-Liu-GH/openmind/releases) · [Discussions](https://github.com/Andy-Liu-GH/openmind/discussions) · [English](README.en.md)

**离线优先的桌面思维导图。** 全原生 Rust 实现——winit 开窗、wgpu 自绘、egui 做外壳控件、cosmic-text 排版，字体与渲染器全部内置。文档是单文件 `.omd`（zip 容器），打开即用，不联网、不依赖浏览器内核、不偷偷上传。

## 下载安装

| 方式 | 链接 |
| --- | --- |
| Windows 安装包（双击安装，按用户装到 `%LOCALAPPDATA%\OpenMind`） | [**OpenMind-0.1.0-setup.exe**](https://github.com/Andy-Liu-GH/openmind/releases/latest/download/OpenMind-0.1.0-setup.exe) |
| 便携版 zip（解压即用，不写注册表） | [OpenMind-0.1.0-portable.zip](https://github.com/Andy-Liu-GH/openmind/releases/latest/download/OpenMind-0.1.0-portable.zip) |
| 校验和 | [SHA256](https://github.com/Andy-Liu-GH/openmind/releases/latest/download/OpenMind-0.1.0-checksums.txt) |

安装包未做代码签名，首次运行 Windows SmartScreen 会拦一次，选「更多信息 → 仍要运行」即可。全部历史版本见 [Releases](https://github.com/Andy-Liu-GH/openmind/releases)。

<p align="center">
  <img src="docs/images/preview.png" alt="OpenMind 功能地图" width="100%">
</p>

## 11 种布局，一键切换

<p align="center">
  <img src="docs/images/demo.gif" alt="布局切换演示" width="100%">
</p>

向右 / 向左 / 向下 / 向上 / 逻辑图 / 组织结构 / 鱼骨图 / 时间轴（横竖），同一份内容换骨架重排，也可只对某个分支单独覆盖。

## 能力地图

| 分组 | 内容 |
| --- | --- |
| 编辑 | 自由拖动重排、多选与对齐、折叠展开、格式刷、形状与配色、渐变 |
| 节点内容 | 备注、标签、表格（≤60×12）、清单、公式、图片与附件、超链接、图标、优先级/进度/日期 |
| 布局 | 11 种骨架，可按分支单独覆盖 |
| 视图 | 画布、大纲、表格 / 甘特、缩略图、并排对照、演示模式 |
| 导出 | PNG（含长图、2x/4x）、PDF、SVG、Word、Excel、HTML |
| 数据 | 单文件存盘、本地历史版本与回溯、自动保存恢复、AES-GCM 加密、第三方格式互操作 |
| 自动化 | 命令行自检与批量导出、MCP 服务端（12 个文档读写工具，AI 客户端可直连） |

## 试试样例

`samples/` 里有四份真实数据，直接双击打开就能看到大文档下的表现：

| 样例 | 规模 |
| --- | --- |
| `全国省市县乡行政区划.omd` | 42,823 节点 / 3.42 MB |
| `01-化学元素周期表.omd` | 497 节点（118 元素 × 分组属性） |
| `02-世界各国与首都.omd` | 398 节点（195 国家 + 首都 + 区号 + 币种） |
| `03-计算机网络知识体系.omd` | 145 节点（协议分层、端口表、排错清单） |

四份文件都由 `.github/scripts/` 下的生成脚本从数据源直接写出，可复现。

## 从源码构建

```powershell
cargo build --release            # 产物 target/release/om-app.exe（带图标资源）
cargo test --workspace           # 391 个单元与行为测试
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check

target/release/om-app.exe --smoke --output-dir target/b1-smoke   # 无窗口自检，出 PNG/PDF/JSON
target/release/om-app.exe --export-png a.omd a.png --width 1600 --scale 2
target/release/om-app.exe --mcp                                  # stdio MCP 服务端，见 docs/MCP服务.md
```

Windows 打包：`powershell -NoProfile -ExecutionPolicy Bypass -File installer/build-installer.ps1`（有 Inno Setup 时出标准安装包，缺 ISCC 时降级 IExpress 自解压）。

## 工程结构

```
app/              可执行程序：外壳（菜单/工具条/标签条）、大纲侧栏、样式面板、窗口事件、导出、命令行子命令
crates/om-core    文档模型、节点属性、编辑操作与撤销栈、格式版本迁移
crates/om-layout  11 种布局骨架、连线求解与避让、增量布局
crates/om-text    字体加载与文本排版（内嵌 Noto Sans SC）
crates/om-render  wgpu 设备与管线、场景准备、图集
crates/om-io      .omd 读写、历史快照、自动保存、加密、格式互操作
crates/om-export  PNG / PDF / SVG / Word / Excel / HTML 导出
crates/om-platform 单实例、对话框、文件关联、日志
crates/om-mcp     MCP（stdio JSON-RPC）服务端：12 个文档读写工具
samples/          四份真实数据样例
docs/             交付说明、迭代记录、设计基线、工程导览（从 docs/README.md 进）
installer/        安装包脚本
```

规模：169 个 Rust 文件 / 52,181 行 / 391 个测试函数。完整导览（依赖方向、渲染链路、门禁）见 [docs/工程结构.md](docs/工程结构.md)。

## 质量门禁

CI 在 Windows 上跑完整链路：`fmt --check` → `clippy -D warnings` → `test --workspace` → `build --release` → `--smoke` 无窗口渲染自检 → `--stress 20000 --stress-gate` 大文档性能门禁 → MCP 端到端脚本。徽章就是它的实时状态。

## 文档入口

- [docs/README.md](docs/README.md) —— 文档索引与目录约定
- [docs/工程结构.md](docs/工程结构.md) —— 仓库导览：规模、目录、依赖、链路、门禁
- [docs/交付说明.md](docs/交付说明.md) —— v0.1.0 交付：功能、验证数据、构建与限制
- [docs/MCP服务.md](docs/MCP服务.md) —— MCP 接入：启动、客户端配置、工具清单、性能基线
- [docs/迭代记录.md](docs/迭代记录.md) —— 每一轮改动的去向与实测结果
- [README.en.md](README.en.md) —— English

## 许可证

MIT OR Apache-2.0，任选其一。许可证正文见 [LICENSE-MIT](LICENSE-MIT) 与 [LICENSE-APACHE](LICENSE-APACHE)；内嵌字体的 OFL 许可见 `crates/om-text/assets/OFL.txt`。
