<p align="center"><img src="assets/logo.svg" alt="NativeBar" width="120"></p>

<h1 align="center">NativeBar 1.0</h1>

<p align="center"><b>基于 Rust + 原生 Win32 构建的轻量级 Windows 10 / 11 任务栏替代工具。</b></p>

<p align="center"><a href="README.md">English</a> · <b>简体中文</b></p>

<p align="center"><img src="docs/screenshots/taskbar.webp" alt="NativeBar 任务栏" width="100%"></p>

## 包含内容

本仓库由 5 个 Rust crate 组成（~7 MB 原生 Win32，零 Electron、零 .NET、零 WebView2）：

- **`NativeBar`**（`apps/bar`）：纯原生 Win32 任务栏。
  - **自由布局**：支持底/顶/左/右四边停靠、悬浮 Dock 模式、智能自动隐藏（仅窗口遮挡时隐藏）以及多显示器独立任务栏。
  - **4 套核心风格、12 套主题配色与三态 AutoDark**：内置 `Normal`、`Dock`、`Win11Light`、`Win11Dark` 与 12 套精选色板，支持固定主题、跟随系统（含防回声保护）与定时切换（按所选城市离线推算日出日落或自定义时刻），并支持任务栏、开始菜单、日历通知三路独立半透明调节。
  - **内置原生态弹层与任务栏工具**：开始菜单（固定应用、分组、Bento 信息卡片——天气、案头一诗、番茄专注、今日待办、正在播放——即时搜索、所有应用、电源栏）、任务栏常驻**便笺**（默认在左侧，可在 Studio 中配置位置/隐藏，支持 `Win+Alt+N` 快捷键、与任务栏 12 套主题一致的纸色、可贴到桌面的悬浮便利贴——拖拽/缩放/折叠/置顶、鼠标点选拖选、轻量富文本与实时 Markdown 渲染，升级自动迁移旧 `nativebar-note.txt`）、任务栏**番茄钟倒计时**（番茄图标 + 实时 `MM:SS` 剩余时间，左键开始/暂停，可在 Studio 中开关）、快捷设置（Wi-Fi、蓝牙、音量与混音器、亮度、媒体控制、三态 AutoDark 分体磁贴）、日历与通知中心（含离线农历/24 节气与勿扰模式）。
  - **任务栏右键菜单**。右键单击应用图标或任务栏空白处，鼠标悬停或键盘选中的整行会使用任务栏主题的强调色。移到窗口行的「×」上时，整行保持高亮，关闭按钮单独反色。即使菜单单独设置了深浅外观，高亮和勾选标记也会跟随任务栏配色，并自动调整明暗以保持清晰。
  - **通知预览**。同一应用的多条通知如果因相同的长开头而难以区分，日历面板会用省略号缩短共同部分，优先显示不同的内容。每条通知仍可单独查看和关闭。
  - **中国大陆节假日**。简体中文日历用浅红底和「休」标出放假日，用灰色「班」标出调休上班日。点击日期查看安排。内置 2024–2027 年数据，每天在后台检查[中国政府网](https://www.gov.cn/zhengce/zuixin/)的年度通知，离线时保留已验证的安排。[更新和缓存说明](docs/calendar-days.md)
  - **开始菜单操作**。开始菜单底部电源栏和右键菜单（Win+X）中，“注销”紧跟在“锁定”之后，点击后需确认。打开开始菜单后直接键入应用名称，或选择“所有应用”。用 ↑/↓ 选择，Enter 打开，Esc 返回。对于能识别的 MSIX 应用，开始菜单使用 Windows 注册的应用 ID 固定，应用更新后仍可打开。这类固定项的右键菜单不显示“打开文件所在位置”。固定应用和分组中对比度不足的单色图标会随背景深浅自动调整，彩色图标保留原色。短屏可用滚轮或 Page Up / Page Down 滚动正文。天气卡片标出城市当地的观测时间，离线缓存最多保留 24 小时用于显示。
  - **天气与空气质量**。NativeBar 使用所选城市的坐标向 [Open-Meteo](https://open-meteo.com/en/docs) 查询天气。预报获取失败时，自动向 [wttr.in](https://github.com/chubin/wttr.in) 查询每三小时的预报，无需密钥。
  - **内地空气质量**。NativeBar 按城市查询[中国环境监测总站](https://www.cnemc.cn/sssj/)发布的数据，显示距所选坐标 25 公里内最近有效站点的“实测AQI”。卡片单独标出站名和观测时间（北京时间），单站读数可能与全市汇总值不同。无法取得两小时内的有效实测数据时，卡片显示“国标AQI ≈”，用 [Open-Meteo 提供的 CAMS 模型数据](https://open-meteo.com/en/docs/air-quality-api)按相邻整点浓度均值和 [HJ 633—2026](https://www.mee.gov.cn/ywgz/fgbz/bz/bzwb/jcffbz/202602/t20260225_1144441.shtml) 估算。其他地区显示美标 AQI，空气数据缺失时显示“—”。
  - **案头一诗**在每次打开开始菜单时随机选取一首离线诗词，避开上次显示的那一首。菜单打开后，点击换一首按钮可继续切换。
  - **便笺**支持鼠标点选定位光标、拖选、双击选词、三击选段、`Shift`/`Ctrl` 方向键选区、选区感知 `Ctrl+C`/`Ctrl+X`/`Ctrl+V`、窗口内右键菜单、按便笺独立的文本撤销/重做（`Ctrl+Z`/`Ctrl+Y`）、精简行内格式工具栏（`B`/`I`/`U`/`S`/高亮/`Tx` 及拖选悬浮格式条、`MD` 速查）与实时 Markdown 渲染（`# ` 标题、`[] ` / `[x] ` 可勾选待办、`- ` 无序列表、`1. ` 有序列表、`> ` 引用与 `` `行内代码` ``）。便笺会在停止输入约 250 毫秒后保存。读取或保存失败时，点击便笺列表上方的提示即可重试。如果编辑、粘贴或转换会使标题超过 80 个字符，或正文超过 4,000 个字符（含 Markdown 标记），便笺会保留原文。任务栏空间不足时会先临时隐藏番茄钟，再隐藏便笺。此时仍可用 `Win+Alt+N` 打开便笺，个人设置保持不变。
  - **导出便笺**。在便笺列表中点击搜索右侧的**导出**，选择目标文件夹。每条便笺会保存为一个 UTF-8 编码的 Markdown 文件（`.md`），包括被搜索或颜色筛选隐藏的便笺。文件名取自标题，无标题时使用便笺编号。遇到重名会自动加序号，保留已有文件。
  - **便笺透明度**。在 Studio → 外观与半透 → 半透明设置中，分别调节**便笺弹窗**和**桌面便利贴**的不透明度。两项范围均为 55%–100%，默认 100%。桌面设置对所有悬浮便利贴生效。快捷预设会保留这两项设置。Windows 高对比度模式下两者均保持不透明。
  - **保存与更新**。Studio 会合并保存期间的连续编辑。遇到保存错误时可重试或放弃草稿。更新程序会等待写入完成，超时后请先检查 Studio 和便签的保存状态，再重试更新。已安装但暂停时，可在安装器主页恢复任务栏。
  - **窗口管理与托盘**：DWM 实时窗口预览（含媒体/缩略图工具栏）、Jump List、任务栏拖拽放置（OLE）、托盘三态动态路由（`Bar` / `Overflow` / `Hidden`）、Win+X 菜单。
  - **NativeBar Studio**：基于 `nativebar-ui` 构建的紧凑 6 标签设置窗口（外观与半透、位置与布局、开始与时钟、系统托盘、快捷键、习惯与系统），配备折叠进阶面板、日出日落与天气共用的统一城市位置设置、撤销栈（`Ctrl+Z`）、行内快捷键录制与冲突一键替换/互换、中英双语切换，以及去黑话的自动保护底栏。
- **`nativebar-ui`**（`crates/nativebar-ui`）：共享的原生 Direct2D/DirectWrite 设计系统，提供三层 WCAG AA/AAA 令牌、布局原语、解析弹簧动画、键盘/无障碍焦点树、通用控件与无头离屏对比度/重叠审计工具。
- **`NativeBarHost`**（`apps/host`）：极简守护进程，持有 `Local\NativeBar-host-heartbeat` 心跳互斥体，在 `NativeBar` 异常退出时自动拉起并在需要时恢复系统原生任务栏。
- **`nativebar-common`**（`common`）：共享的 Win32 封装、中英双语、样式、三态 `autodark`、`.nbprofile` 配置快照与托盘规则（`profile`）、`ipc`、快捷键、音频、蓝牙与 DirectWrite 文本渲染。
- **`NativeBar-Admin`**（`src`）：离线单文件安装与 15 分钟零注册表沙盒试用中心（基于 `nativebar-ui` 的 GUI + CLI），内嵌 `NativeBar.exe` 与 `NativeBarHost.exe`，附带可展开的系统变更透明审计面板。

## 内置风格

| Normal | Dock | Win11 浅色 | Win11 深色 |
|---|---|---|---|
| ![Normal](docs/screenshots/styles/normal.webp) | ![Dock](docs/screenshots/styles/dock.webp) | ![Win11 Light](docs/screenshots/styles/win11-light.webp) | ![Win11 Dark](docs/screenshots/styles/win11-dark.webp) |

## 从源码构建

需要 Windows x64/ARM64 及 Rust 1.95+（edition 2024）。

```powershell
# 构建 NativeBar.exe 与 NativeBarHost.exe，并在 target\release 生成两个独立单文件安装器
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1

# 运行 clippy（警告视为错误）与全部单元/集成测试
powershell -ExecutionPolicy Bypass -File scripts\check.ps1

# 检查 ADR-0002 深模块阈值（800 行软警告 / 1200 行硬上限）与 crate 分层约束
python -X utf8 scripts/check-adr-lines.py
```

## 试用、安装与卸载

### 当前用户安装（推荐）

在文件资源管理器中双击 **`NativeBar-Setup.exe`**，无需管理员权限，也无需联网或解压。尚未安装时，可直接安装或选择 15 分钟沙盒试用。试用到期会恢复 Windows 任务栏，点击**保留体验并正式安装**可沿用试用设置。

再次运行同一个 EXE，即可更新、修复、暂停、恢复或卸载。安装器会识别已有 ZIP 版，沿用 `%LOCALAPPDATA%\Programs\NativeBar` 目录。若 `NativeBar.exe` 和 `NativeBarHost.exe` 中有一个丢失，选择**立即热更新**即可补齐文件并保留设置。卸载保留个人设置和便笺。若操作中断，请用同一账户重新运行 EXE 并选择恢复。源码构建产物位于 `target\release\NativeBar-Setup.exe`。

**登录启动**　EXE 和 ZIP 版都会为当前用户注册两个普通权限的计划任务 `NativeBar.<SID>` 和 `NativeBarHost.<SID>`，登录时立即触发，不设置延迟。更新或修复旧版时，两项都验证成功后才移除原有 Run 启动项。若注册失败，安装器会清理已创建的任务，改用当前用户的 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` 启动两项。手动禁用的任务会保持禁用。如果无法核实已有任务，安装器会停止并提示检查。任务栏仍需等待 Explorer 就绪后才显示。

### 可选的 ZIP 包与脚本

解压 `NativeBar-user.zip` 后运行 `Install.cmd`，以后用同一入口更新。`Preview.cmd` 预览目标位置和机器版冲突，`Uninstall.cmd` 卸载用户版并保留设置。源码用户可用 `scripts\package-user.ps1` 生成安装包，也可在仓库根目录依次按需执行预览、安装或更新、卸载命令。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 nativebar -DryRun
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 nativebar
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 nativebar -Uninstall
```

脚本使用与 EXE 相同的安装目录和登录启动方式，不请求管理员权限。若已有机器版或冲突的登录任务，脚本会停止。迁移时请先用原安装器卸载机器版并保留设置，这一步可能需要一次管理员授权。更新中断后保留目录及备份，再次运行脚本恢复。

### 旧机器版与沙盒

`target\release\NativeBar-Admin.exe` 仍为需要管理员权限的机器版安装器，使用 Program Files。

```powershell
# 15 分钟零注册表沙盒试用（不写入注册表、Program Files 或计划任务）
NativeBar-Admin try
NativeBar-Admin try 20
NativeBar-Admin try --resume
NativeBar-Admin try --stop

# 正式安装、预览与卸载
NativeBar-Admin install nativebar --yes
NativeBar-Admin update nativebar
NativeBar-Admin install nativebar --dry-run --json
NativeBar-Admin uninstall nativebar
NativeBar-Admin recover
```

试用到期后安装器会保留试用配置。使用 `try --resume` 可以用原配置重新打开 Studio，继续试用 15 分钟。正在运行的试用会保留原截止时间。保存中断时，`try --stop` 会保留配置。请核对后在安装器中确认使用已保存的设置，再继续安装，也可以明确选择丢弃试用。

如果安装器提示操作中断，请用同一个桌面用户登录，在安装器中选择恢复，或执行 `NativeBar-Admin recover`。恢复会回滚未验证的替换、清理已验证的备份，或继续完成中断的卸载。恢复不会重复执行可选的设置删除。恢复完成前请保留 Program Files 下的 `NativeBar.staging` 临时目录、`NativeBar*.previous` 备份和 `NativeBar` 的 `.preparing`、`.recovery`、`.committed` 记录。

> [!WARNING]
> 运行期间 `NativeBar` 会隐藏 Windows 原生任务栏；停止沙盒试用或卸载后会自动恢复系统原生任务栏。

## Studio 设置与试用

- 在同一次 Studio 会话中，按 `Ctrl+Z` 可逐次撤销最近 12 次已保存的配置更改。
- 时钟默认跟随 Windows；切换显示秒数只影响 NativeBar。
- 试用中的设置、待办和专注次数保存在独立目录。Windows 任务栏固定项在试用期间只读，缺少快捷方式文件的项目可能不会显示。休眠唤醒后，过期提醒会显示原定时间，番茄钟会计入已过去的时间。

### Windows 模式

打开 **NativeBar Studio → 习惯与系统 → Windows 模式**。精简模式和独立 Shell 默认关闭，可分别启用和还原。操作结果会在设置窗口底部显示 3 秒。更改成功后请注销并重新登录。试用和预览不可操作，导入配置、出厂重置和 Ctrl+Z 不改变系统模式。

**精简模式**需要管理员批准，影响本机所有用户。用户版需使用安装账户确认 UAC。它禁用 [Windows 搜索界面](https://learn.microsoft.com/zh-cn/windows/client-management/mdm/policy-csp-search#disablesearch)、[文件资源管理器窗口预加载](https://learn.microsoft.com/zh-cn/windows/client-management/mdm/policy-csp-fileexplorer#disablefileexplorerprelaunch)和[小组件](https://learn.microsoft.com/zh-cn/windows/client-management/mdm/policy-csp-newsandinterests#allownewsandinterests)。各项支持情况取决于系统版本，搜索策略需要 Windows 11 22H2 或更高版本，窗口预加载策略需要 24H2 26100.8099 或更高版本。不会卸载 WebView2、停用输入法或强制结束系统进程，也不保证相关进程消失。

启用和还原都会向 Windows 请求管理员权限，是否显示 UAC 弹窗由系统决定。如果提示“Windows 拒绝启动提权程序（5）”，请联系管理员检查提权策略。如果显示“策略读取受限”，说明当前账户能读取原值备份，但无法核验全部策略，仍可点击**还原**。

首次启用时，三项策略和原值备份（`HKLM\SOFTWARE\NativeBar\LiteMode`）一起提交。点击精简模式右侧的**还原**可恢复原值，包括原先未设置的情况。若其他工具改过其中某项，保留该项当前值。卸载前请先还原。

**原生开始菜单减负**是精简模式下的 Windows 11 可选项，默认关闭。启用精简模式后，点击该行的**启用**，无需再次授权 UAC。它只为当前用户隐藏 Windows 开始菜单中的[推荐或最近区域](https://www.elevenforum.com/t/add-or-remove-recommended-section-on-start-menu-in-windows-11.21508/)、[最近添加的应用](https://www.elevenforum.com/t/add-or-remove-recently-added-apps-on-start-menu-in-windows-11.1157/)和[个性化提示](https://winhancesoftware.org/docs/features/customizations/start-menu/)。可隐藏的内容取决于 Windows 版本和开始菜单布局。它保留 NativeBar 开始菜单、文件资源管理器和跳转列表的最近文件设置，不阻止 `StartMenuExperienceHost.exe` 预加载，也不保证降低内存占用。

**原生资源管理器减负**是另一项默认关闭的 Windows 11 选项。启用精简模式后，点击该行的**启用**，无需再次授权 UAC。资源管理器默认打开[此电脑](https://support.microsoft.com/en-us/windows/experience/fileexplorer/file-explorer-in-windows)，主页隐藏最近文件、常用文件夹和[云端内容与推荐](https://support.microsoft.com/en-us/windows/experience/storage-filemanagement/find-your-files-and-apps-in-windows)，并收起[预览](https://www.elevenforum.com/t/show-or-hide-preview-pane-in-file-explorer-in-windows-11.1776/)和[详细信息](https://www.elevenforum.com/t/show-or-hide-details-pane-in-file-explorer-in-windows-11.1774/)窗格。保留缩略图、文件历史记录和现有 Shell。NativeBar 不会重启 Explorer 或定时清理内存。实际效果取决于 Windows 版本和使用习惯，内存占用未必下降。

两个减负项只影响当前用户，分别备份到 `HKCU\Software\NativeBar\LiteMode` 下的 `NativeStart` 和 `NativeExplorer`。还原全机精简设置不会撤销它们。卸载前请分别点击相应行的**还原**。NativeBar 会还原原值（包括原先未设置的项），保留外部更改。若后来切换了窗格，保留当前窗格选择。

**抑制原生开始菜单和搜索**位于精简模式的两个减负项下方。使用 Explorer 桌面时也可以直接点击**启用**，无需开启独立 Shell。两种模式共用一个开关，默认关闭，需要管理员授权，影响所有用户。启用或还原精简模式不会自动改变此项。卸载前请在这一行单独点**还原**。

这项实验功能适用于提供 `ShellAppRuntime.exe` 的 Windows 11，使用未公开的 `SuppressStartMenu` 设置，尝试阻止该运行时在下次启动时唤起原生开始菜单和搜索。效果取决于系统版本。Explorer 仍可能自行启动这两个进程，NativeBar 不会强制结束它们。

**独立 Shell（实验）**仅供普通权限的当前用户安装版，建议先在独立测试账户使用。点该行的**启用…**并确认替换 Explorer 后，将为当前用户设置 `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon\Shell`，由 apps/host 在下次登录时启动并监护任务栏和桌面。已有自定义 Shell 或相关策略时不会覆盖。打开文件夹等操作仍可能启动 Explorer，暂不支持完整的 Explorer 外壳扩展。

**独立 Shell 安全恢复中心**　在 Studio → 习惯与系统 → Windows 模式下方，可查看当前会话、下次登录设置、保护状态和文件管理器，或复制应急命令。选择**仅下次登录体验…**并确认后，Host 会在下次登录、启动桌面和任务栏前先恢复以后的登录设置。要取消体验，点上方**还原**。在独立 Shell 中，底栏的切换操作只影响本次会话，**还原**才会更改下次登录设置。

任务栏和桌面正常运行时，可分别确认重启。重启任务栏会清除临时窗口分组和托盘气泡历史，保留工作区设置和应用规则。桌面会等待文件操作完成再退出。如果保护暂停且两个窗口都在运行，可点**开启保护**重新接管。重启或重新接管不会重新执行登录自启。

**壁纸与 Windows 设置**　独立桌面在后台加载 Windows 当前的壁纸图片。登录后若只看到底色，可按 F5 或右键选择**刷新**重新读取。多屏共用一张图片，支持跨屏显示。纯色和高对比度模式使用系统底色。

独立 Shell 登录时不会主动启动 `ShellAppRuntime.exe`。通过 NativeBar 打开 Windows 设置或能识别的打包应用时，Host 才会尝试以普通权限启动它。打开 Arke 或普通桌面程序不会触发请求。从其他应用打开时可能绕过 NativeBar。约 5 分钟内没有新请求且未检测到打包应用窗口时，Host 会关闭自己启动的运行时。最小化的窗口也算打开。

右键选择**显示设置**或**个性化**后，若启动失败或 4 秒内没有响应，NativeBar 会提示一次。此时仍可打开文件。若设置一直未打开，可在 Studio 底栏选择**仅本次切回 Explorer**，确认后重试。

**桌面操作**　拖动图标可调整网格位置，支持留空、多屏和断开显示器后恢复原位置。右键空白处的**查看**可切换自动排列、三档大小和“此电脑”“回收站”“个人文件夹”。Ctrl+滚轮调整大小，双击空白处隐藏或显示图标。关闭自动排列后可恢复手动布局。最多保存 4096 个位置。

拖框、Ctrl、Shift 或 Ctrl+A 可多选。Ctrl+C/X/V 复制、剪切和粘贴，F2 改名，Ctrl+Shift+N 新建文件夹，右键还可新建文本文档或在文件夹中打开终端。新建和粘贴使用个人桌面。Delete 需确认移入回收站，不提供 Shift+Delete。拖入外部文件默认复制到个人桌面或所指的普通文件夹，桌面内部拖动只调整位置。**打开文件所在位置**定位所选文件或快捷方式本身，区分公共桌面与个人桌面。

**登录自启**　桌面和任务栏就绪后，apps/host 以普通用户权限处理当前用户和计算机的 `Run` 项，以及个人和公共启动文件夹。仅支持本地固定磁盘上的普通 `.exe` 和直接指向这类程序的 `.lnk`。会检查启动项禁用状态和策略，按程序路径与参数去重，并跳过 `RunOnce`、常见脚本宿主、安装器和请求提权的快捷方式。安全模式或登录时按住 Shift 可跳过这一步。其他计划任务由 Windows 管理，不参与此次去重。

**自启诊断**　在恢复中心点**刷新状态**和**查看自启详情**，可查看来源、启动请求、失败或跳过原因。“已请求启动”只表示系统接受了请求。报告仅在本次监护进程的内存中保留，最多列出 64 项，不记录命令行和目标路径。

**独立 Shell 文件管理器**　自动模式优先使用 Arke，也可选择 Arke、系统默认或自定义本地 .exe。可为 Win+E 设置默认位置、此电脑、桌面或下载，并让 Arke 总是打开新窗口。桌面的“此电脑”始终直接打开此电脑。自定义程序只接收普通目录路径，虚拟目录交给系统。Arke 支持定位并选中文件。程序不可用或定位失败时会回退到系统默认程序，此时可能不会选中目标。设置只在独立 Shell 会话生效，不改变 Windows 文件关联。

**窗口贴靠与分屏**　Win+←/→ 贴靠到左半屏或右半屏，Win+↑ 最大化，Win+↓ 先还原已最大化或已贴靠的窗口，普通窗口则最小化。Win+Shift+←/→ 跨屏移动。Win+M 最小化当前工作区中支持最小化的应用窗口，Win+Home 最小化其他窗口，保持同一窗口在前台再按一次可还原这批窗口。可在 Studio 的快捷键页更改或禁用这些按键。

按 Win+Z 打开分屏布局，选择对半、70/30、30/70、三栏、一大两小或四分屏。单击目标区域即可贴靠，也可按 1–6 选布局，方向键选区域，Enter 应用，Esc 取消。拖动可调整大小的窗口至屏幕左右边缘、顶部或四角可预览贴靠位置，松开鼠标应用。Explorer 任务栏存在时暂停拖动贴靠。窗口的最小尺寸和应用自身限制可能影响最终大小。

**任务视图与工作区**　Win+Tab、触控板上滑或点击任务视图按钮，查看当前工作区跨显示器的窗口缩略图。无法预览时仍可按标题选择。用方向键或 Tab 移动焦点，Enter 激活，滚轮或 Page Up/Down 翻页，Esc 退出。拖动窗口卡片到工作区或“新建”即可移动窗口。右键或 Shift+F10 可移动窗口、让窗口在所有工作区显示、分配应用或移除规则。

点击顶部标签切换工作区。“管理工作区…”可重命名（F2）、更改颜色、调整顺序或关闭当前工作区。任务栏的任务视图按钮显示当前编号，右击可快速管理，滚轮可切换。Win+Ctrl+D 新建，Win+Ctrl+←/→ 切换，Win+Ctrl+1/2/3 直达，Win+Ctrl+F4 关闭并将窗口和规则并入相邻工作区。

独立 Shell 最多支持 9 个工作区，通过最小化和还原窗口实现，与 Windows 原生虚拟桌面分开。主动切回其他工作区的窗口时会跟随切换，后台自行还原的窗口可能加入当前工作区。切换时优先恢复上次焦点，用户自行最小化的窗口保持最小化。异常退出后部分窗口可能仍处于最小化状态。

工作区名称、颜色、顺序和最多 128 条应用规则保存在 `%LOCALAPPDATA%\NativeBar\workspaces.json`。规则按完整程序路径匹配新识别到的窗口，不启动应用，也不按通用宿主程序批量归类。手动移动、跨工作区显示和焦点历史仅在本次任务栏会话中有效。

**系统快捷键**　Win+S 或 Win+Q 打开应用搜索，Win+A 打开快捷设置，Win+N 打开通知，Win+P 打开投影，Win+I 打开设置，Win+Pause 打开系统信息，Win+U 打开辅助功能显示设置。Win+1 至 Win+9 和 Win+0 对应前十个任务栏按钮。可在 Studio 的快捷键页调整工作区和面板快捷键。

Win+N 也保留本次任务栏收到的最近 32 条传统托盘气泡，同一来源的相同内容在 6 秒内去重。静音时可在面板回看。开始菜单的电源确认默认选中取消，用 Tab 或左右键切换，再按 Enter 或空格确认。

**故障恢复**　apps/host 在启动后每 15 秒检查一次任务栏和桌面。任一窗口无响应时，每 3 秒复查，连续 5 次失败才启动恢复。apps/host 会尝试还原下次登录的 Shell，等待任务栏保存数据，并在确认 Explorer 的桌面和任务栏响应、原生任务栏可见后关闭 NativeBar 桌面。若任务栏无法退出，强制关闭前会先征得确认，未保存的便签可能丢失。选择“否”会打开任务管理器并等待任务栏退出。若两次尝试后仍无法确认 Explorer 接管，可以重试或选择“取消”打开任务管理器。

**独立 Shell 热更新**。用当前用户的普通权限打开新版 `NativeBar-Setup.exe`，点击**立即热更新**或**热更新 / 修复**。只要已安装的 Host 正在保护任务栏和桌面，且支持分别重启，就无需还原独立 Shell 或注销。安装器依次重启任务栏和桌面，两者可能分别短暂消失。新版 Host 核对两个窗口后接替旧版，安装器确认两个窗口仍有响应且已受新版 Host 保护，才会提交更新。交接期间 Windows 设置的运行时可能短暂中断。下次登录选择和自启动项保持不变。

若未确认重启，请先完成保存和桌面文件操作。文件回滚后，已重启的窗口可能仍在运行新版。请在 Studio 的独立 Shell 安全恢复中心检查保护状态，再重新热更新。若更新中断，重新打开安装器进行恢复。

**还原与应急**。暂停、卸载、用 ZIP 脚本更新或修复缺失的程序文件前，请点击独立 Shell 右侧的**还原**并重新登录。旧版 Host 不支持分步重启时也请使用这个方法。独立会话启动超时或子进程异常退出时，apps/host 会尝试撤销设置并启动 Explorer。若无法打开 Studio，按 Ctrl+Shift+Esc 打开任务管理器，在“运行新任务”中以当前用户普通权限运行 `"%LOCALAPPDATA%\Programs\NativeBar\NativeBarHost.exe" --restore-shell`，然后重新登录。可单独运行 `explorer.exe` 临时恢复桌面。请勿直接删除安装目录。

## NativeBar 运行权限

NativeBar 默认以普通用户权限启动。从旧版自动提权的版本升级时，也会切换为普通权限。机器版安装器、更改精简模式策略及更改**抑制原生开始菜单和搜索**设置需要管理员授权。

如果点击管理员程序的托盘图标没有反应，可以在 **NativeBar Studio → 习惯与系统 → 高级选项与出厂重置 → 以管理员身份运行** 中开启此选项。Windows 可能会请求授权。更改在下次登录时生效，后续更新会保留你的选择。建议平时保持关闭，方便普通权限的截图工具和文件拖放正常工作。

此开关仅适用于已配置 NativeBar 登录任务的机器版。用户版和沙盒试用均不支持提权。导入配置和恢复出厂设置均不会改变此选项。

## 许可证

采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可。
