# OpenMind

[![CI](https://github.com/Andy-Liu-GH/openmind/actions/workflows/ci.yml/badge.svg)](https://github.com/Andy-Liu-GH/openmind/actions/workflows/ci.yml)
![platform](https://img.shields.io/badge/platform-Windows%2010%2F11-0078D6?logo=windows&logoColor=white)
![rust](https://img.shields.io/badge/Rust-2021-000000?logo=rust&logoColor=white)
![tests](https://img.shields.io/badge/tests-391-2ea44f)
![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)

**An offline-first desktop mind map that is written entirely in Rust.** winit for the window, wgpu for the canvas, egui for the chrome, cosmic-text for typography — the fonts and the renderer ship inside the binary. A document is a single `.omd` file (a zip container). No network, no embedded browser engine, no telemetry.

[中文说明](README.md)

## Install

| Package | Link |
| --- | --- |
| Windows installer (per-user, goes to `%LOCALAPPDATA%\OpenMind`) | [**OpenMind-0.1.0-setup.exe**](https://github.com/Andy-Liu-GH/openmind/releases/latest/download/OpenMind-0.1.0-setup.exe) |
| Portable zip (unpack and run, no registry) | [OpenMind-0.1.0-portable.zip](https://github.com/Andy-Liu-GH/openmind/releases/latest/download/OpenMind-0.1.0-portable.zip) |
| Checksums | [SHA256](https://github.com/Andy-Liu-GH/openmind/releases/latest/download/OpenMind-0.1.0-checksums.txt) |

The binaries are not code-signed yet, so SmartScreen will warn once on first launch — choose *More info → Run anyway*. Older builds live under [Releases](https://github.com/Andy-Liu-GH/openmind/releases).

<p align="center">
  <img src="docs/images/preview.png" alt="OpenMind feature map" width="100%">
</p>

## 11 layouts, one click apart

<p align="center">
  <img src="docs/images/demo.gif" alt="layout switching demo" width="100%">
</p>

Right / left / down / up trees, logic charts, org charts, fishbone, horizontal and vertical timelines. The same content can be re-solved into another skeleton, and any single branch can override the global layout.

## What it does

| Area | Highlights |
| --- | --- |
| Editing | Drag to reorder, multi-select and align, collapse, format painter, shapes, fills and gradients |
| Node content | Notes, labels, tables (up to 60×12), checklists, formulas, images and attachments, hyperlinks, icons, priority/progress/dates |
| Layout | 11 skeletons, overridable per branch |
| Views | Canvas, outline, table / Gantt, minimap, side-by-side compare, presentation mode |
| Export | PNG (incl. long images, 2x/4x), PDF, SVG, Word, Excel, HTML |
| Data | Single-file save, local version history and restore, autosave recovery, AES-GCM encryption, third-party format interop |
| Automation | Headless CLI (self-check, batch export, stress) and an MCP server with 12 document tools |

## Sample documents

`samples/` ships four real datasets that open straight from the file manager:

| File | Size |
| --- | --- |
| `全国省市县乡行政区划.omd` | 42,823 nodes / 3.42 MB |
| `01-化学元素周期表.omd` | 497 nodes |
| `02-世界各国与首都.omd` | 398 nodes |
| `03-计算机网络知识体系.omd` | 145 nodes |

All four are produced by the generator scripts in `.github/scripts/`, written without touching the UI, so they are reproducible.

## Build from source

```powershell
cargo build --release            # target/release/om-app.exe
cargo test --workspace           # 391 unit and behaviour tests
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check

target/release/om-app.exe --smoke --output-dir target/b1-smoke
target/release/om-app.exe --export-png a.omd a.png --width 1600 --scale 2
target/release/om-app.exe --mcp
```

Packaging on Windows: `powershell -NoProfile -ExecutionPolicy Bypass -File installer/build-installer.ps1` (Inno Setup when `ISCC.exe` is present, otherwise an IExpress self-extractor).

## Architecture

```
app/              executable: shell (menu/toolbar/tab strip), outline pane, style panel, events, export, CLI
crates/om-core    document model, node properties, edits and undo stack, format migrations
crates/om-layout  11 layout skeletons, edge routing with avoidance, incremental layout
crates/om-text    font loading and text layout (Noto Sans SC embedded)
crates/om-render  wgpu device and pipelines, scene preparation, atlas
crates/om-io      .omd read/write, history snapshots, autosave, encryption, format interop
crates/om-export  PNG / PDF / SVG / Word / Excel / HTML writers
crates/om-platform single instance, dialogs, file association, logging
crates/om-mcp     MCP (stdio JSON-RPC) server with 12 document tools
```

169 Rust files, 52,181 lines, 391 test functions. The full tour (dependency direction, render pipeline, CI gates) is in [docs/工程结构.md](docs/工程结构.md).

## CI

`fmt --check` → `clippy -D warnings` → `test --workspace` → `build --release` → headless `--smoke` render check → `--stress 20000 --stress-gate` large-document gate → MCP end-to-end script.

## License

MIT OR Apache-2.0, at your option. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE); the bundled font ships under the OFL in `crates/om-text/assets/OFL.txt`.
