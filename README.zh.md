<p align="center"><img src="assets/logo.svg" alt="NativeBar" width="120"></p>

<h1 align="center">NativeBar 1.0</h1>

<p align="center"><b>基于 Rust + 原生 Win32 构建的轻量级 Windows 10 / 11 任务栏替代工具。</b></p>

<p align="center"><a href="README.md">English</a> · <b>简体中文</b></p>

<p align="center"><img src="docs/screenshots/taskbar.webp" alt="NativeBar 任务栏" width="100%"></p>

## 包含内容

NativeBar 由 5 个 Rust crate 组成，使用原生 Win32，不依赖 Electron、.NET 或 WebView2。[早期空闲测试](docs/design/winrust-idle-results.zh.md)中，主进程的私有驻留内存平均为 6.90 MiB。实际占用随显示设置、加载的组件和打开的面板而变化。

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

若上次更新中断，请先用当时的安装器完成恢复。若旧版曾在登录时替代 Explorer，请先在旧版 Studio → 习惯与系统 → Windows 模式中还原 Explorer，注销并重新登录后再更新或卸载。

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

- 底栏优先显示 NativeBar 主进程的私有驻留内存，空间足够时也显示包含共享页的总工作集，单位为 MiB。两者都包含已打开的设置窗口，不含守护进程。系统无法提供私有驻留数据时只显示总工作集。
- 浏览开始菜单首页时只加载可见的固定图标。首次搜索、查看全部应用或打开应用右键菜单时才在后台扫描应用目录。正在检查的菜单项会暂时不可用。弹窗在需要输入文字时关联输入法，使用过的输入法组件可能在关闭后继续驻留。
- 如需一次性本地诊断，可创建空文件 `%LOCALAPPDATA%\NativeBar\trace-next-login.flag`。下次以普通用户启动 NativeBar 时会消耗标记，并在同目录写入 5 分钟的 `login-*.csv`。仅记录原生开始菜单抑制设置的核验结果、指定的外壳进程名称、进程和父进程 ID、创建时间、工作集、线程数、面板开关和堆回收事件。不会记录窗口标题、输入文字或便笺内容。不可用的计数器记为零。仅凭父进程 ID 无法确定通过系统代理请求激活的应用。
- 在同一次 Studio 会话中，按 `Ctrl+Z` 可逐次撤销最近 12 次已保存的配置更改。
- 时钟默认跟随 Windows；切换显示秒数只影响 NativeBar。
- 试用中的设置、待办和专注次数保存在独立目录。Windows 任务栏固定项在试用期间只读，缺少快捷方式文件的项目可能不会显示。休眠唤醒后，过期提醒会显示原定时间，番茄钟会计入已过去的时间。

### Windows 模式

打开 **NativeBar Studio → 习惯与系统 → Windows 模式**。精简模式默认关闭，可在此启用或还原。操作结果会在设置窗口底部显示 3 秒。更改成功后请注销并重新登录。试用和预览不可操作，导入配置、出厂重置和 Ctrl+Z 不改变系统模式。

**精简模式**需要管理员批准，影响本机所有用户。用户版需使用安装账户确认 UAC。它禁用 [Windows 搜索界面](https://learn.microsoft.com/zh-cn/windows/client-management/mdm/policy-csp-search#disablesearch)、[文件资源管理器窗口预加载](https://learn.microsoft.com/zh-cn/windows/client-management/mdm/policy-csp-fileexplorer#disablefileexplorerprelaunch)和[小组件](https://learn.microsoft.com/zh-cn/windows/client-management/mdm/policy-csp-newsandinterests#allownewsandinterests)。各项支持情况取决于系统版本，搜索策略需要 Windows 11 22H2 或更高版本，窗口预加载策略需要 24H2 26100.8099 或更高版本。不会卸载 WebView2、停用输入法或强制结束系统进程，也不保证相关进程消失。

在 Windows 11 上，精简模式还会在 `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion` 下写入两个影响所有用户的 DWORD 值。`StartMenu\PrelaunchOverride=0` 尝试限制开始菜单预加载。`ImmersiveShell\Launcher\AllowAutoAppRestartOnCrash=0` 尝试限制崩溃后自动重启，也可能影响 Windows 搜索。实际效果取决于系统版本。Windows 10 仍只应用原有三项策略。

升级后若显示**已启用 3/5 项**，可点**补齐**，备份并应用新增两项。也可保留原有三项，或直接点**还原**只撤销这三项。

启用、补齐和还原都会向 Windows 请求管理员权限，是否显示 UAC 弹窗由系统决定。如果提示“Windows 拒绝启动提权程序（5）”，请联系管理员检查提权策略。如果显示“策略读取受限”，说明当前账户能读取原值备份，但无法核验全部设置，仍可点击**还原**。

如果显示**备份异常**，说明 Studio 无法读取或校验原值备份。NativeBar 会保留备份，暂停该项操作并阻止卸载。请确认使用的是原账户并检查备份访问权限后再试，切勿删除备份来消除提示。

精简模式将设置更改和原值备份（`HKLM\SOFTWARE\NativeBar\LiteMode`）一起提交。点击精简模式右侧的**还原**可一次恢复所有已备份的设置，包括原先未设置的情况。若其他工具改过其中某项，保留该项当前值。还原新增两项时，只有由精简模式新建且已清空的注册表键才会被删除。卸载前请先还原。

**原生开始菜单减负**是精简模式下的 Windows 11 可选项，默认关闭。启用精简模式后，点击该行的**启用**，无需再次授权 UAC。它只为当前用户隐藏 Windows 开始菜单中的[推荐或最近区域](https://www.elevenforum.com/t/add-or-remove-recommended-section-on-start-menu-in-windows-11.21508/)、[最近添加的应用](https://www.elevenforum.com/t/add-or-remove-recently-added-apps-on-start-menu-in-windows-11.1157/)和[个性化提示](https://winhancesoftware.org/docs/features/customizations/start-menu/)。可隐藏的内容取决于 Windows 版本和开始菜单布局。它保留 NativeBar 开始菜单、文件资源管理器和跳转列表的最近文件设置，不阻止 `StartMenuExperienceHost.exe` 预加载，也不保证降低内存占用。

**原生资源管理器减负**是另一项默认关闭的 Windows 11 选项。启用精简模式后，点击该行的**启用**，无需再次授权 UAC。资源管理器默认打开[此电脑](https://support.microsoft.com/en-us/windows/experience/fileexplorer/file-explorer-in-windows)，主页隐藏最近文件、常用文件夹和[云端内容与推荐](https://support.microsoft.com/en-us/windows/experience/storage-filemanagement/find-your-files-and-apps-in-windows)，并收起[预览](https://www.elevenforum.com/t/show-or-hide-preview-pane-in-file-explorer-in-windows-11.1776/)和[详细信息](https://www.elevenforum.com/t/show-or-hide-details-pane-in-file-explorer-in-windows-11.1774/)窗格。保留缩略图、文件历史记录和现有 Shell。NativeBar 不会重启 Explorer 或定时清理内存。实际效果取决于 Windows 版本和使用习惯，内存占用未必下降。

两个减负项只影响当前用户，分别备份到 `HKCU\Software\NativeBar\LiteMode` 下的 `NativeStart` 和 `NativeExplorer`。还原全机精简设置不会撤销它们。卸载前请分别点击相应行的**还原**。NativeBar 会还原原值（包括原先未设置的项），保留外部更改。若后来切换了窗格，保留当前窗格选择。

**抑制原生开始菜单和搜索**位于精简模式的两个减负项下方。该选项默认关闭，需要管理员授权，影响所有用户。启用或还原精简模式不会自动改变此项。卸载前请在这一行单独点**还原**。

这项实验功能适用于提供 `ShellAppRuntime.exe` 的 Windows 11，使用未公开的 `SuppressStartMenu` 设置，尝试阻止该运行时在下次启动时唤起原生开始菜单和搜索。效果取决于系统版本。Explorer 仍可能自行启动这两个进程，NativeBar 不会强制结束它们。“已配置”表示已核对设置值。

**重新登录后请打开 Studio 验证。** 如果精简模式已完整启用，或已配置**抑制原生开始菜单和搜索**，Studio 会在打开时或更改模式后检查当前会话。若检测到原生开始菜单或搜索界面进程，Windows 模式区域底部会显示提示。未显示提示也不能证明系统阻止了启动。

## NativeBar 运行权限

NativeBar 默认以普通用户权限启动。从旧版自动提权的版本升级时，也会切换为普通权限。机器版安装器、更改精简模式策略及更改**抑制原生开始菜单和搜索**设置需要管理员授权。

如果点击管理员程序的托盘图标没有反应，可以在 **NativeBar Studio → 习惯与系统 → 高级选项与出厂重置 → 以管理员身份运行** 中开启此选项。Windows 可能会请求授权。更改在下次登录时生效，后续更新会保留你的选择。建议平时保持关闭，方便普通权限的截图工具和文件拖放正常工作。

此开关仅适用于已配置 NativeBar 登录任务的机器版。用户版和沙盒试用均不支持提权。导入配置和恢复出厂设置均不会改变此选项。

## 许可证

采用 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE) 双许可。
