# WinRust Bar 1.0 — 端到端 UI/UX 重设计与设计系统规范

> **状态**：Phase 1 交互原型与产品规范已由用户体验确认（2026-12-28）
> **配套架构决策**：[`docs/adr/0002-deep-modules-and-ui-architecture.md`](../adr/0002-deep-modules-and-ui-architecture.md)
> **配套工程落地手册**：[`docs/design/phase2-implementation-plan.md`](phase2-implementation-plan.md)

## 1. 背景诊断与产品重新定位

### 1.1 现状问题盘点
仓库从早期多插件套件精简为单一核心产品（`plugin-launcher` 安装器 + `topbar` 原生任务栏 + `reshell` 崩溃守护进程 + `winrust-common` 公共层）后，工程具备扎实的性能与系统级能力（约 7 MB 常驻内存、完整 `Shell_TrayWnd` 协议兼容、`ReShell` 5 秒级崩溃自愈），但界面与交互层残留明显历史包袱：

1. **安装器仍保留“多插件勾选套件”外壳**：`PLUGINS` 表仅剩 `topbar` 一项，却仍呈现多插件列表结构；缺乏无负担试用闭环，用户首次面对“隐藏系统任务栏”警告时心理门槛高。
2. **主任务栏存在高危误触入口**：主栏可直接暴露裸露的关机 / 重启 / 休眠图标（`POW_R` / `POW_S` / `POW_H`），紧邻常用固定应用与托盘区，违背商业级桌面 Shell 的防误触原则。
3. **设置面板（10 个平铺分类 + 80+ 零散项）认知负荷过重且体验割裂**：
   - 外观、布局、行为、多屏、右键菜单、开始菜单等 10 个一级分组缺乏视觉主次与实时空间映射。
   - **托盘图标显隐管理**与**快捷键绑定修改**依赖弹出外部 `notepad.exe` 编辑纯文本文件（`topbar-hide-tray-icons.txt`、`shortcuts.txt`），严重破坏商业软件的一体化体验。
4. **配置持久化高度碎片化**：`%ProgramData%\WinRust\` 与 `%APPDATA%\WinRust\` 下散落 80 余个 `topbar-*.txt`、`style.txt`、`colors.txt`、`windows-looks.txt`，而旧 `.wrbar` 备份仅保存 5 个字节的局部开关，无法承载完整工作区快照迁移。
5. **三套手写自绘 UI 栈各自为政**：安装器（GDI+ 硬编码暗色常量）、任务栏浮层（GDI/GDI+ 混排）、设置窗口（自建 `Row` 列表绘制）没有共享语义 Token、焦点环与无头视觉回归机制。

### 1.2 重新定义的产品定位与核心设计目标
- **产品定位**：**WinRust Bar 1.0** —— 面向专业开发者、多屏效率用户与 OLED 桌面玩家的**商业级零臃肿原生 Windows 10/11 任务栏与桌面控制中枢**。
- **五大北极星指标**：
  1. **零信任摩擦转化闭环（Conversion & Trust）**：提供 **15 分钟零注册表沙盒试用（Sandbox Trial）** + 可展开的系统改动透明清单（Dry-Run Touch Audit） + `ReShell` 实时守护状态徽章与一键退回原生任务栏逃生舱。
  2. **所见即所得配置体验（WYSIWYG Studio）**：以 **5 大支柱分类 + 顶部可交互动态预览台（Interactive Live Bar Stage）** 取代 10 组平铺列表，**100% 消灭外部 `notepad.exe` 弹窗**。
  3. **全天候三态 AutoDark 智能外观**：统一支持 **固定主题 / 跟随 Windows 系统 / 内置日夜定时（自定义时间或离线日出日落推算）**，配对日间与夜间完整主题外观，并支持可选同步切换 Windows 全局应用/Shell 深浅色与快捷控制中心临时覆盖。
  4. **无障碍与一致性（Accessibility & Consistency）**：共享 `winrust-ui` 三层语义 Token，内置 WCAG 2.2 AA（次级文本/控件 $\ge 4.5:1$）与 AAA（主文本 $\ge 7.0:1$）对比度自动兜底、高对比度模式（High Contrast）、减弱动画（Reduced Motion）、完整键盘焦点环与 `85%–125%` 字体缩放。
  5. **极致原生性能底线（Zero-Bloat Performance）**：维持 `topbar.exe` **~7 MB 常驻内存**、静态空闲时 **0 活跃动画定时器（0% Idle CPU）**、毫秒级浮层唤醒。

---

## 2. 功能取舍矩阵（保留 / 废弃 / 新增）

| 决策类别 | 具体功能项 | 取舍理由 |
|---|---|---|
| **保留并强化（Core Keep）** | 4 边停靠 / 悬浮 Dock / 自适应宽度（`FitContent`） / 三态智能自动隐藏（关闭 / 窗口遮挡时 / 总是） | 任务栏替代工具的核心空间价值，覆盖大屏、带鱼屏与极简桌面场景 |
| **保留并强化（Core Keep）** | 多显示器独立拓扑（主副屏任务栏、仅显示当前屏窗口、副屏模块裁剪） | 多屏高阶用户的核心刚需 |
| **保留并强化（Core Keep）** | 原生接管浮层套件（开始菜单含固定分组与字母索引、快捷控制中心、Wi-Fi/蓝牙面板、音量混音、月历与通知、DWM 实时缩略图预览） | 构成完整闭环桌面 Shell，避免回退系统卡顿 XAML 浮层 |
| **保留并强化（Core Keep）** | 硬件遥测胶囊（CPU 百分比/波形图、RAM、GPU、网速）与边缘滚轮音量/亮度手势 + OSD | 高频效率增值亮点；重设计中统一采用等宽数字（Tabular Nums）消除跳字抖动 |
| **保留并强化（Core Keep）** | `ReShell` 独立看门狗进程与 `--restore` 安全恢复机制 | 商业级系统工具的生命线，重设计中将其从幕后显性化为可见信任徽章 |
| **废弃 / 收敛（Deprecate）** | **主任务栏裸露电源按钮（`POW_R` 重启 / `POW_S` 关机 / `POW_H` 休眠）** | 主栏高频点击区直接放一键关机/重启极易造成灾难性误触；电源操作统一收敛至**开始菜单底部带二次行内确认的电源栏**与 `Win+X` 菜单 |
| **废弃 / 替换（Deprecate）** | **所有弹出外部 `notepad.exe` 编辑配置的交互**（托盘隐藏列表、快捷键文本编辑） | 破坏产品完整性且容易因手写语法错误失效；全面替换为 Studio 内置**可视化三态托盘管理器**与**行内快捷键录制器** |
| **废弃 / 升级（Deprecate）** | **多插件勾选列表安装界面**与 **5 字节旧 `.wrbar` 备份格式** | 套件已精简为单产品；升级为单产品三态安装生命周期中枢与带 SHA-256 校验的 `WRP2` `.wrprofile` 全量快照（向后兼容导入旧 `.wrbar`） |
| **废弃 / 整合（Deprecate）** | 旧 `windows-looks.txt` 仅支持“被动跟随系统”的二元开关交互 | 自动平滑迁移并升级为完整的**三态 AutoDark 引擎（`autodark.txt`）** |
| **核心新增（New）** | **15 分钟零注册表沙盒试用（`WinRust.exe try` / GUI 一键试用）** | 无需写入开机启动或系统目录，在隔离临时目录运行 `topbar --sandbox 15`，到期或点击退出立即恢复系统原生任务栏，彻底打消首次安装顾虑 |
| **核心新增（New）** | **WinRust Studio 顶部可交互动态预览台（Interactive Live Bar Stage）** | 实时映射当前风格/圆角/悬浮/模块状态；点击预览台上的 `Start / Apps / Telemetry / Tray / Clock` 任一区域直接跳转并高亮对应设置卡片 |
| **核心新增（New）** | **完整三态 AutoDark 引擎 + 日夜主题可视化配对器 + 全局 Windows 深浅色双向同步 + 快捷磁贴临时覆盖** | 满足全天候桌面光环境自适应需求，无需额外安装第三方 Auto Dark Mode 工具 |
| **核心新增（New）** | **4 套一键工作区预设（Workspace Presets）** + `.wrprofile` 文件/剪贴板分享码（`WINRUST-PROFILE-1:`） | 新用户 3 秒内即可获得大师级调校配置，支持跨设备一键克隆与社区分享 |

---

## 3. 技术路线评估：`anomalyco/rune` 对比与融合架构

我们对 [`https://github.com/anomalyco/rune`](https://github.com/anomalyco/rune)（74 个 crate、`wgpu` DX12 + `Taffy` Flexbox + `Windfoil` 组件层）进行了源码与架构级评估：

1. **为什么不直接引入 `rune`（`wgpu` DX12 渲染栈）替换现有渲染层**：
   - **常驻内存膨胀 15–20 倍**：`wgpu` 在 Windows 上初始化 DX12 SwapChain、着色器管线与命令队列即占用约 40 MB CPU 内存 + ~90 MB GPU 显存，直接摧毁 WinRust `topbar` ~7 MB 常驻内存的核心竞争壁垒。
   - **版本成熟度与依赖体积**：`rune` 处于 `0.0.0-dev` 早期阶段，引入 70+ 外部依赖会破坏当前仓库 `--locked` 离线快速构建与单文件轻量分发体积。
   - **系统级 Win32 Shell 互操作刚需**：任务栏必须精细控制 `SHAppBarMessage`、`Shell_TrayWnd` / `TrayNotifyWnd` 消息转发、`DwmRegisterThumbnail` 窗口缩略图、`WS_EX_NOACTIVATE` 非激活输入法/面板窗口与 UIPI 跨权限消息过滤，原生 Win32 + 软件光栅化 Direct2D（`ID2D1DCRenderTarget` + `D2D1_RENDER_TARGET_TYPE_SOFTWARE`）仍是零拷贝、零 3D 驱动开销的最优解。
2. **如何吸纳 `rune` 的设计精髓（新建内部 `crates/winrust-ui` 设计系统 crate）**：
   - **三层语义设计令牌（3-Tier Semantic Tokens）**：移植 `Foundation -> Semantic -> Component Metrics` 架构，统一管理 4 套内置风格与高对比度模式下的背景、边框、强调色与对比度校验。
   - **速度保持解析弹簧动画（Velocity-Preserving Analytic Springs）**：在中途反向切换开关或滑块时保持动量连续，且一旦收敛（误差 $< 0.001$）立即释放定时器，保证空闲 **0 Timer Wakeups**。
   - **无头离屏位图与无障碍树快照审计（Headless DIB + PNG + FocusTree Audit）**：无需在宿主机创建真实窗口或隐藏真实任务栏，即可在 `cargo test` 中将完整 UI 渲染至 32-bpp 离屏位图，自动导出 PNG 并断言**非空白渲染、WCAG AA/AAA 对比度达标、最小点击热区合规、兄弟交互控件零像素重叠**。

---

## 4. 全域信息架构与核心界面交互规范

### 4.1 界面一：Setup & 15-Minute Sandbox Trial Hub（`plugin-launcher` / `WinRust.exe`）
摒弃旧版“多插件勾选框”，重构为面向单一旗舰产品的**三态生命周期中枢**：

- **顶部产品头部与信任状态栏**：品牌图标、版本号、内存占用徽章（`~7 MB Native Win32`）、`ReShell` 看门狗保护说明。
- **前置工作区预设速选区（Upfront Workspace Preset Picker，2×2 卡片带迷你预览）**：
  1. `Win11 Pro`（默认：居中图标、`Win11Dark/Light` 跟随系统 AutoDark、圆角、精简托盘）
  2. `Floating Dock`（悬浮胶囊 Dock、自适应内容宽度 `FitContent`、遮挡时智能自动隐藏）
  3. `Dev Topbar`（顶部边缘停靠、左对齐、开启 CPU 波形 + RAM + 网速遥测胶囊、显示完整时钟秒数）
  4. `OLED Stealth`（纯黑低亮度高对比外观、空闲自动暗化 `OLED Dimming`、全自动隐藏防烧屏）
- **三种生命周期主操作态**：
  - **状态 A：`Fresh`（未安装）**
    - 主按钮（Primary）：**`安装并启用 WinRust Bar`**（写入选定预设，一键安装 `topbar` + `reshell`）
    - 次主按钮（Secondary Accent）：**`免安装沙盒试用 15 分钟`**（零注册表持久化，解压至 `%TEMP%\WinRust-Trial\` 并以 `--sandbox 15` 启动，带浮动倒计时或随时停止恢复）
  - **状态 B：`TrialRunning`（沙盒试用中）**
    - 实时显示剩余试用分钟/秒数进度条。
    - 主按钮：**`满意并转为正式安装`**（保留试用期间在 Studio 中调整的全部配置）
    - 次按钮：**`立即结束试用并恢复原生任务栏`**
  - **状态 C：`Installed`（已安装）**
    - 显示当前运行状态、`ReShell` 守护心跳、是否有嵌入式新版可热更新（`swap`）。
    - 操作组：**`打开 WinRust Studio 设置`** | **`热更新至当前版本`**（当 `STALE` 为真时高亮） | **`暂停并恢复系统任务栏`** | **`卸载 WinRust`**（提供“保留个人配置文件”与“彻底清除全部痕迹”两项行内切换）。
- **底部可展开透明改动审计（Collapsible System Touch Audit）**：复用 `--dry-run` 真实计划数据，清晰列出将写入的文件路径（`%ProgramFiles%\topbar\`、`%ProgramData%\WinRust\`）与登录计划任务项，零黑盒操作。

### 4.2 界面二：5-Zone Live Taskbar & Cohesive Flyouts（`topbar.exe`）
主任务栏按视觉动线与职责严格划分为 **5 个语义区域（5 Semantic Zones）**：

1. **Zone 1 — Start & Navigation（导航区）**：Start 徽标（左键开始菜单，右键 `Win+X`）、可选搜索框/图标、任务视图、回收站快捷入口（**已移除裸露电源图标**）。
2. **Zone 2 — App Strip（应用与窗口区）**：支持居中或左对齐、固定应用与运行窗口分组、底部运行状态指示条（药丸宽度区分活跃前台窗口与后台多实例窗口）、DWM 实时预览缩略图与进度条叠层。
3. **Zone 3 — Hardware Telemetry Pills（硬件遥测区，可选）**：CPU（百分比或 6 采样点微型折线图）、RAM、GPU、上下行网速胶囊；数字采用等宽度量，固定槽位最大宽度，杜绝数值变化引发右侧托盘水平抖动。
4. **Zone 4 — Dynamic 3-State System Tray（三态系统托盘区）**：根据 `tray-rules.txt` 实时将每个后台进程图标路由至 **`Bar`（常驻主栏）**、**`Overflow`（收纳进 `^` 抽屉浮层）** 或 **`Hidden`（完全隐藏）**，支持拖拽排序与单色图标对比度自动增强。
5. **Zone 5 — Status, Clock & Quick Settings（状态与快捷控制中心）**：
   - 输入法指示、网络/音量/电量组合胶囊（点击打开 Quick Settings 控制中心，悬停边缘滚轮直接调节音量/亮度并弹出顶部轻量 OSD）、日期时钟胶囊（点击打开月历与通知抽屉）。
   - **Quick Settings 三态 AutoDark 快捷分体磁贴（Split Tile）**：
     - **左侧主磁贴区点击**：调用 `autodark::toggle_quick_tile()` —— 若当前处于 `Fixed` 模式则直接在日间/夜间主题间切换；若处于 `FollowSystem` 或 `Schedule` 自动模式，则触发**临时手动覆盖（Manual Override）**立即切换深浅色（磁贴副标题显示 `临时覆盖 · 下次自动恢复`），并在跨过下一个计划日夜边界时自动解除覆盖恢复自动调度；若开启了“同步切换 Windows 全局深浅色”，同时更新系统注册表并广播刷新。
     - **右侧 `›` 展开按钮点击**：关闭浮层并直接唤起 **WinRust Studio** 定位高亮至 `StudioAnchor::AutoDark` 配对设置卡片。

### 4.3 界面三：5-Pillar WinRust Studio（内置可视化设置工作台）
彻底取代旧版 10 节文本列表设置窗，采用 **`左侧 5 大支柱导航 + 右上可交互动态预览台 + 右下卡片式滚动视口 + 底部看门狗安全状态栏`** 架构：

- **全局顶栏 / 侧栏搜索框**：支持中英双语/多语言标题与副标题即时过滤，带独立无重叠清空按钮（`×`）与 `Ctrl+F` 快捷键聚焦。
- **顶部可交互动态预览台（Interactive Live Bar Stage）**：
  - 实时按当前 `Tokens`、`floating`、`bar_opacity`、主题配色渲染微缩桌面与任务栏 5 大区域胶囊。
  - 点击预览台上的 `Start`、`Apps`、`Telemetry`、`Tray`、`Clock` 任一区块，自动切换至对应支柱页、平滑滚动至目标卡片并触发高亮边框反馈。
- **五大支柱（5 Pillars）完整信息映射**：
  1. **支柱 1：外观与 AutoDark（`Appearance & AutoDark`）**
     - 4 套一键工作区预设卡片（`Win11 Pro` / `Floating Dock` / `Dev Topbar` / `OLED Stealth`）
     - `.wrprofile` 配置快照管理（导出文件、导入 `.wrprofile` / 旧 `.wrbar`、复制/粘贴 `WINRUST-PROFILE-1:` 分享码）
     - **三态 AutoDark 核心卡片**（`StudioAnchor::AutoDark`）：
       - 模式三选一分段控件：`固定主题 (Fixed)` | `跟随 Windows (Follow System)` | `定时日夜切换 (Schedule)`
       - **日间 `☀ Day` / 夜间 `☾ Night` 主题可视化双槽配对器**（实时标出当前生效槽位 `LIVE`，点击循环或选择内置风格与自定义保存的外观 `Theme`）
       - 定时子选项（当模式为 `Schedule` 时展开）：`自定义时间`（日出切换时刻 / 日落切换时刻步进调节） vs `日出日落推算`（基于纬度离线太阳赤纬公式自动计算全年每日日出日落时刻，零网络权限依赖）
       - **同步切换 Windows 全局深浅色开关**（`sync_windows_theme`：联动修改 `HKCU\...\Personalize` 下 `AppsUseLightTheme` 与 `SystemUsesLightTheme`，带 `mark_self_theme_write()` 防回声死循环保护）
     - 自定义主色/背景微调、任务栏不透明度滑块（`20%–100%`）、圆角/直角风格、扁平无边框模式、OLED 空闲自动暗化。
  2. **支柱 2：布局与多屏（`Layout & Docking`）**
     - 四边屏幕停靠可视化选择器（底部 / 顶部 / 左侧 / 右侧）
     - 悬浮 Dock 模式（`Floating`）、内容自适应收缩（`FitContent`）
     - 三态智能自动隐藏（`关闭` / `窗口遮挡时隐藏` / `总是自动隐藏`）
     - 任务栏高度、图标尺寸、按钮间距分段调节、侧边栏垂直模式窗口标题开关
     - 多显示器拓扑（主栏所在显示器选择、副屏任务栏开关、仅显示当前显示器窗口、副屏托盘/时钟显隐）。
  3. **支柱 3：模块、托盘与时钟（`Modules, Tray & Clock`）**
     - 应用区居中 vs 左对齐、导航区图标显隐（搜索模式、任务视图、回收站）
     - 硬件遥测胶囊开关组（CPU 关闭/百分比/波形图、RAM、GPU、网速单位、双行紧凑堆叠）
     - **可视化三态系统托盘图标管理器**（枚举当前活跃 `TAPPS` + 已保存 `tray-rules.txt` 历史进程，每行提供 `主栏 (Bar) | 抽屉 (Overflow) | 隐藏 (Hidden)` 三态分段控件，点击即刻生效，**零记事本弹窗**）
     - 开始菜单布局（网格 vs 列表、首字母分组）与时钟格式可视化构建器（秒数、星期、双行日期、24 小时制及自定义格式预览）。
  4. **支柱 4：交互与快捷键（`Interaction & Shortcuts`）**
     - 窗口合并策略、运行指示器样式、中键点击应用按钮动作（新建实例 vs 关闭窗口）、边缘滚轮调节音量/亮度开关、屏蔽单按 `F1` 误触帮助键
     - **行内可视化快捷键录制器（Inline Visual Shortcut Recorder）**：列出全部可配置全局热键，点击录制框直接进入 `按下组合键...` 捕获态，`Esc` 取消，`Backspace`/`Reset` 恢复默认，实时调用 `shortcuts::conflict_for` 在行内展示冲突告警徽章（**零记事本弹窗**）
     - 任务栏右键菜单可视化编排器。
  5. **支柱 5：系统、无障碍与安全（`System, A11y & Safety`）**
     - 无障碍专区：高对比度覆盖（High Contrast）、减弱动态效果（Reduced Motion）、单色图标对比度增强、UI 字体缩放（`85%–125%`）与自定义字体选择、15 国语言实时热切换
     - **安全守护与逃生舱专区**：`ReShell` 看门狗进程实时在线状态徽章（探测 `Local\reshell-hotkeys` / `Local\winrust-reshell-heartbeat`）、**一键暂停并恢复 Windows 原生任务栏**（执行 `--restore` 并安全退出）、当前分类重置与带行内二次确认的恢复出厂设置。

---

## 5. 统一设计系统规范（`crates/winrust-ui`）

### 5.1 三层语义令牌（3-Tier Tokens）
所有界面禁止硬编码 `rgb(...)` 魔法颜色，统一通过 `winrust_ui::Tokens` 读取：

- **Layer 1 — Foundation Palette**：继承 `winrust_common::style::PALS` 四套基础调色板（`Normal` 石墨蓝、`Dock` 深邃毛玻璃、`Win11Light` 浅色云母、`Win11Dark` 深色云母）及用户自定义调色覆盖。
- **Layer 2 — Semantic Surface & Ink Tokens**：
  - 容器层级：`bg_window` -> `bg_sidebar` -> `bg_stage` -> `bg_card` -> `bg_card_hover` / `bg_card_active` -> `bg_input`
  - 边界与焦点：`border_subtle`、`border_strong`、`focus_ring`（相对窗口背景对比度强制 $\ge 3.2:1$；高对比模式下强制亮黄 `#FACC15` `3px`）
  - 文本与强调色：`ink_primary`（强制 `ensure_contrast >= 7.0` 达标 WCAG AAA）、`ink_secondary`（强制 `ensure_contrast >= 4.6` 达标 WCAG AA）、`accent`、`accent_soft`、`on_accent`（自动择优深/浅前景色满足 $\ge 4.5:1$）
  - 语义状态色：`good`、`warn`、`bad`（根据浅色/深色底色自动切换高可读度色阶）。
- **Layer 3 — Spatial & Typographic Metrics（`Metrics`）**：
  - 统一按显示器 `dpi_scale`（Per-Monitor DPI V2）与 `font_pct`（`85..=125`）计算像素值：
  - 字阶：`font_title = 18px`、`font_section = 14px`、`font_body = 13px`（≥ 24px 自动切换 `Segoe UI Variable Display` 光学字族）、`font_caption = 11px`
  - 几何圆角：`radius_window = 14px`、`radius_card = 12px`、`radius_ctrl = 8px`、`radius_pill = 999px`（直角风格下自动收敛为 `2px–4px`）
  - 触控与点击基线：设置行最小高度 `row_min_h = 42px`，标准内嵌控件高度 `ctrl_h = 32px`，所有可交互节点最小有效点击热区 $\ge 16 \times 16\text{ px}$ 且兄弟热区**严禁重叠**。

### 5.2 动效、键盘导航与无障碍准则
- **解析弹簧参数（`SpringSpec`）**：
  - `snappy()`（开关、分段滑块、悬停过渡）：$\omega = 26.0,\ \zeta = 0.88$
  - `gentle()`（面板展开、视口平滑定位）：$\omega = 18.0,\ \zeta = 0.92$
  - 当系统开启 `Reduced Motion`（`winrust_common::motion::animations_enabled() == false`）时，`SpringTrack::set_target` 立即跳变至终点，耗时 `0ms`。
- **全键盘可达性（`FocusTree`）**：
  - `Tab` / `Shift+Tab` 与方向键在所有已注册的启用控件间循环移动焦点，自动驱动 `ScrollViewport::ensure_visible` 将焦点项滚入视口中央，并在键盘模式下绘制高可见度 `focus_ring`；`Space` / `Enter` 激活当前焦点控件，`Esc` 退出快捷键录制或关闭窗口。
