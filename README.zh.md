<p align="center"><img src="assets/logo.svg" alt="WinRust" width="120"></p>

<h1 align="center">WinRust Taskbar</h1>

<p align="center"><b>基于 Rust + 原生 Win32 构建的轻量级 Windows 10 / 11 任务栏替代工具。</b></p>

<p align="center"><a href="README.md">English</a> · <b>简体中文</b></p>

<p align="center"><img src="docs/screenshots/taskbar.webp" alt="WinRust 任务栏" width="100%"></p>

## 包含内容

本仓库已精简为聚焦任务栏核心体验的 4 个 Rust crate：

- **`topbar`**（`plugins/topbar`）：纯原生 Win32 任务栏，无 Electron、无 .NET、无 WebView2。
  - **自由布局**：支持底/顶/左/右四边停靠、悬浮 Dock 模式、智能自动隐藏（仅窗口遮挡时隐藏）以及多显示器独立任务栏。
  - **4 套核心风格**：`Normal`、`Dock`、`Win11Light`、`Win11Dark`。
  - **内置原生态弹层**：开始菜单（固定应用、分组、搜索、所有应用、电源菜单）、快捷设置（Wi-Fi、蓝牙、音量与混音器、亮度、媒体控制）、日历与通知中心（含勿扰模式）。
  - **窗口管理与托盘**：DWM 实时窗口预览（含媒体/缩略图工具栏）、Jump List、任务栏拖拽放置（OLE）、按显示器筛选的 Alt+Tab 切换器、系统托盘与折叠区、Win+X 菜单。
  - **内置硬件监控组件**：任务栏直接展示轻量级 CPU、内存、GPU、网速读数。
  - **内置任务栏设置窗口**：右键任务栏即可打开设置，无需额外外部设置程序。
- **`reshell`**（`ReShell`）：极简守护进程，在 `topbar` 异常退出时自动拉起并在需要时恢复系统原生任务栏。
- **`winrust-common`**（`common`）：共享的 Win32 封装、多语言、样式、快捷键、音频、蓝牙与 DirectWrite 文本渲染。
- **`plugin-launcher`**（`src`）：离线单文件安装/卸载器（GUI + CLI），内嵌 `topbar.exe` 与 `reshell.exe`。

## 内置风格

| Normal | Dock | Win11 浅色 | Win11 深色 |
|---|---|---|---|
| ![Normal](docs/screenshots/styles/normal.webp) | ![Dock](docs/screenshots/styles/dock.webp) | ![Win11 Light](docs/screenshots/styles/win11-light.webp) | ![Win11 Dark](docs/screenshots/styles/win11-dark.webp) |

## 从源码构建

需要 Windows x64/ARM64 及 Rust 1.95+（edition 2024）。

```powershell
# 构建 topbar.exe 与 reshell.exe 到 payload\，并打包进 target\release\plugin-launcher.exe
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1

# 运行 clippy（警告视为错误）与全部单元/集成测试
powershell -ExecutionPolicy Bypass -File scripts\check.ps1

# 检查 ADR-0001 300 行文件上限
python -X utf8 scripts/check-adr-lines.py
```

## 安装与卸载

运行 `target\release\plugin-launcher.exe`（需要管理员权限）：

```powershell
plugin-launcher install topbar
plugin-launcher uninstall topbar
plugin-launcher install topbar --dry-run --json
```

> [!WARNING]
> 运行期间 `topbar` 会隐藏 Windows 原生任务栏；卸载后会自动恢复系统原生任务栏。

## 许可证

采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可。
