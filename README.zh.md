<p align="center"><img src="assets/logo.svg" alt="WinRust" width="120"></p>

<h1 align="center">WinRust Bar 1.0</h1>

<p align="center"><b>基于 Rust + 原生 Win32 构建的轻量级 Windows 10 / 11 任务栏替代工具。</b></p>

<p align="center"><a href="README.md">English</a> · <b>简体中文</b></p>

<p align="center"><img src="docs/screenshots/taskbar.webp" alt="WinRust 任务栏" width="100%"></p>

## 包含内容

本仓库由 5 个 Rust crate 组成（~7 MB 原生 Win32，零 Electron、零 .NET、零 WebView2）：

- **`topbar`**（`plugins/topbar`）：纯原生 Win32 任务栏。
  - **自由布局**：支持底/顶/左/右四边停靠、悬浮 Dock 模式、智能自动隐藏（仅窗口遮挡时隐藏）以及多显示器独立任务栏。
  - **4 套核心风格、12 套主题配色与三态 AutoDark**：内置 `Normal`、`Dock`、`Win11Light`、`Win11Dark` 与 12 套精选色板，支持固定主题、跟随系统（含防回声保护）与定时切换（按所选城市离线推算日出日落或自定义时刻），并支持任务栏、开始菜单、日历通知三路独立半透明调节。
  - **内置原生态弹层**：开始菜单（固定应用、分组、Bento 信息卡片——天气、案头一诗、番茄专注、今日待办、正在播放、灵感便签——即时搜索、所有应用、电源栏）、快捷设置（Wi-Fi、蓝牙、音量与混音器、亮度、媒体控制、三态 AutoDark 分体磁贴）、日历与通知中心（含离线农历/24 节气与勿扰模式）。
  - **开始菜单操作**。打开开始菜单后直接键入应用名称，或选择“所有应用”。用 ↑/↓ 选择，Enter 打开，Esc 返回。短屏可用滚轮或 Page Up / Page Down 滚动正文。便签会在停止输入约 250 毫秒后保存，遇到失败时点击输入框重试。天气卡片标出城市当地的观测时间，离线缓存最多保留 24 小时用于显示。
  - **保存与更新**。Studio 会合并保存期间的连续编辑。遇到保存错误时可重试或放弃草稿。更新程序会等待写入完成，超时后请先检查 Studio 和便签的保存状态，再重试更新。已安装但暂停时，可在安装器主页恢复任务栏。
  - **窗口管理与托盘**：DWM 实时窗口预览（含媒体/缩略图工具栏）、Jump List、任务栏拖拽放置（OLE）、托盘三态动态路由（`Bar` / `Overflow` / `Hidden`）、Win+X 菜单。
  - **WinRust Studio**：基于 `winrust-ui` 构建的紧凑 6 标签设置窗口（外观与半透、位置与布局、开始与时钟、系统托盘、快捷键、习惯与系统），配备折叠进阶面板、日出日落与天气共用的统一城市位置设置、撤销栈（`Ctrl+Z`）、行内快捷键录制与冲突一键替换/互换、中英双语切换，以及去黑话的自动保护底栏。
- **`winrust-ui`**（`crates/winrust-ui`）：共享的原生 Direct2D/DirectWrite 设计系统，提供三层 WCAG AA/AAA 令牌、布局原语、解析弹簧动画、键盘/无障碍焦点树、通用控件与无头离屏对比度/重叠审计工具。
- **`reshell`**（`ReShell`）：极简守护进程，持有 `Local\winrust-reshell-heartbeat` 心跳互斥体，在 `topbar` 异常退出时自动拉起并在需要时恢复系统原生任务栏。
- **`winrust-common`**（`common`）：共享的 Win32 封装、15 国多语言、样式、三态 `autodark`、`.wrprofile` 配置快照与托盘规则（`profile`）、`ipc`、快捷键、音频、蓝牙与 DirectWrite 文本渲染。
- **`plugin-launcher`**（`src`）：离线单文件安装与 15 分钟零注册表沙盒试用中心（基于 `winrust-ui` 的 GUI + CLI），内嵌 `topbar.exe` 与 `reshell.exe`，附带可展开的系统变更透明审计面板。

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

# 检查 ADR-0002 深模块阈值（800 行软警告 / 1200 行硬上限）与 crate 分层约束
python -X utf8 scripts/check-adr-lines.py
```

## 试用、安装与卸载

### 当前用户安装（推荐）

解压 `WinRust-user.zip` 后运行 `Install.cmd`，以后用同一入口更新。`Preview.cmd` 预览目标位置和机器版冲突，`Uninstall.cmd` 卸载用户版并保留设置。源码用户可用 `scripts\package-user.ps1` 生成安装包，也可在仓库根目录依次按需执行预览、安装或更新、卸载命令。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 topbar -DryRun
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 topbar
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 topbar -Uninstall
```

脚本将主栏和守护程序安装到 `%LOCALAPPDATA%\Programs\WinRust\topbar`，通过当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 登录启动。它不请求管理员权限。若已有机器版或遗留的同名登录任务，脚本会停止。迁移时请先用原安装器卸载机器版并保留设置，这一步可能需要一次管理员授权。更新中断后保留目录及备份，再次运行脚本恢复。

### 旧机器版与沙盒

`target\release\plugin-launcher.exe` 仍为需要管理员权限的机器版安装器，使用 Program Files。

```powershell
# 15 分钟零注册表沙盒试用（不写入注册表、Program Files 或计划任务）
plugin-launcher try
plugin-launcher try 20
plugin-launcher try --resume
plugin-launcher try --stop

# 正式安装、预览与卸载
plugin-launcher install topbar --yes
plugin-launcher update topbar
plugin-launcher install topbar --dry-run --json
plugin-launcher uninstall topbar
plugin-launcher recover
```

试用到期后安装器会保留试用配置。使用 `try --resume` 可以用原配置重新打开 Studio，继续试用 15 分钟。正在运行的试用会保留原截止时间。保存中断时，`try --stop` 会保留配置。请核对后在安装器中确认使用已保存的设置，再继续安装，也可以明确选择丢弃试用。

如果安装器提示操作中断，请用同一个桌面用户登录，在安装器中选择恢复，或执行 `plugin-launcher recover`。恢复会回滚未验证的替换、清理已验证的备份，或继续完成中断的卸载。恢复不会重复执行可选的设置删除。恢复完成前请保留 Program Files 下的 `WinRust-topbar.staging` 临时目录、`WinRust-*.previous` 备份和 `WinRust-topbar` 的 `.preparing`、`.recovery`、`.committed` 记录。

> [!WARNING]
> 运行期间 `topbar` 会隐藏 Windows 原生任务栏；停止沙盒试用或卸载后会自动恢复系统原生任务栏。

## Studio 设置与试用

- 在同一次 Studio 会话中，按 `Ctrl+Z` 可逐次撤销最近 12 次已保存的配置更改。
- 时钟默认跟随 Windows；切换显示秒数只影响 Topbar。
- 试用中的设置、待办和专注次数保存在独立目录。Windows 任务栏固定项在试用期间只读，缺少快捷方式文件的项目可能不会显示。休眠唤醒后，过期提醒会显示原定时间，番茄钟会计入已过去的时间。

## Topbar 运行权限

Topbar 默认以普通用户权限启动。从旧版自动提权的版本升级时，也会切换为普通权限。仅机器版安装器需要管理员授权。

如果点击管理员程序的托盘图标没有反应，可以在 **WinRust Studio → 习惯与系统 → 高级选项与出厂重置 → 以管理员身份运行** 中开启此选项。Windows 可能会请求授权。更改在下次登录时生效，后续更新会保留你的选择。建议平时保持关闭，方便普通权限的截图工具和文件拖放正常工作。

此开关依赖已安装的 Topbar 登录任务。沙盒试用或仅通过注册表 Run 项启动时不可用。导入配置和恢复出厂设置均不会改变此选项。

## 许可证

采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可。
