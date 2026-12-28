# WinRust Bar 1.0 — 第二阶段本地 Rust 工程实现计划与 Antigravity 接手指南

> **适用对象**：接手本地 Rust 开发、里程碑验收提交与安装包构建的工程师 / Antigravity Agent
> **配套产品与设计规范**：[`docs/design/ui-ux-redesign-spec.md`](ui-ux-redesign-spec.md)
> **配套架构决策记录**：[`docs/adr/0002-deep-modules-and-ui-architecture.md`](../adr/0002-deep-modules-and-ui-architecture.md)

---

## 1. 开发执行总纲与安全红线

### 1.1 用户确认的交付节奏
1. **不机械遵循旧 ADR-0001 的 300 行硬切上限**：采用已落地的 **ADR-0002 高内聚深模块（Deep Modules）架构**（单文件目标 200–650 行，软告警 800 行，硬上限 1,200 行，不含内联 `#[cfg(test)]` 与静态翻译大表）。
2. **按 Milestone 1 → Milestone 4 顺序逐步推进**：**每完成一个里程碑，必须通过自动化检查（`python -X utf8 scripts/check-adr-lines.py` + `powershell -ExecutionPolicy Bypass -File scripts\check.ps1`）后执行本地 `git commit` 入库，再进入下一里程碑**（仅本地提交，不要 `git push`）。
3. **全部 4 个里程碑提交完成后**：对 `4bf00db7..HEAD` 的全部改动执行一次**全面代码实现与性能专项 Review**（句柄生命周期、空闲 0 定时器、锁顺序、DPI 缩放、UIPI 消息过滤、无障碍对比度），修复所有隐患后运行 `scripts\build-all.ps1` 产出最终离线安装包供用户体验。

### 1.2 宿主机安全红线（严禁越界）
- **未经用户明确要求，严禁在宿主机直接执行会改动真实桌面状态的命令**：
  - 禁止运行 `plugin-launcher install | uninstall | update | rollback`
  - 禁止运行 `scripts\update-plugin.ps1`
  - 禁止直接启动 `topbar.exe`（启动后会隐藏宿主 Windows 原生任务栏）
  - 禁止绕过 UAC
- 所有 UI 渲染、布局不重叠、WCAG 对比度与状态机验证均通过 **`winrust-ui::headless::audit_scene` 离屏 DIB 渲染测试**与纯单元测试完成。

---

## 2. 当前工作区已落地的代码基线（Milestone 1 已完成编码）

> **重要提示（Antigravity 接手必读）**：当前工作区基于基线提交 `4bf00db7` 已完成了 **Milestone 1 的全部代码编写与全工作区 Clippy 零警告验证**（尚未执行 `git commit`）。接手后请先查看并复用以下已就绪模块，**切勿回滚或重复造轮子**。

### 2.1 当前磁盘上已完成修改 / 新增的文件清单

| 路径 | 状态 | 已实现职责与对外核心 API |
|---|---|---|
| `docs/adr/0001-module-size-and-structure.md` | 已更新 | 状态标记为 `Superseded by ADR-0002` |
| `docs/adr/0002-deep-modules-and-ui-architecture.md` | 新增 | 确立 5-Crate 分层架构、深模块行数准则（800/1200）、无头验证与空闲 0 定时器规范 |
| `scripts/check-adr-lines.py` | 已升级 | 执行 ADR-0002 行数阈值检查 + 架构分层守卫（禁止 `common/` 依赖 `winrust_ui`，禁止 `crates/winrust-ui/` 调用 `notepad.exe`） |
| `.github/workflows/build.yml` | 已更新 | CI 步骤同步升级为 `Check ADR-0002 deep-module & layering rules` |
| `common/src/autodark.rs` | 新增 | **三态 AutoDark 核心领域引擎**：`AutoDarkMode::{Fixed, FollowSystem, Schedule}`、`ScheduleKind::{Custom, SunriseSunset}`、`ManualOverride`（跨下一调度边界自动过期）、离线太阳赤纬算法 `approx_sun_bounds_for_day`、`local_clock_now`、防回声死循环标记 `mark_self_theme_write` / `is_self_theme_echo`、旧 `windows-looks.txt` 自动平滑迁移、`active_look()`、`toggle_quick_tile()` + 完整单元测试 |
| `common/src/profile.rs` | 新增 | **统一工作区预设、三态托盘规则与 `.wrprofile` 快照引擎**：`WorkspacePreset::{Win11Pro, FloatingDock, DevTopbar, OledStealth}`、`TrayRule::{Bar, Overflow, Hidden}`（持久化至 `%APPDATA%\WinRust\tray-rules.txt` 并自动一次性迁移旧 `topbar-hide-tray-icons.txt`）、`ProfileSnapshot`（`WRP2` 格式 + SHA-256 完整性校验印章 + `WINRUST-PROFILE-1:` Base64URL 分享码 + 旧 `WR1` `.wrbar` 向后兼容导入）+ 完整单元测试 |
| `common/src/ipc.rs` | 新增 | **跨进程通信与看门狗心跳探针**：`StudioAnchor`（`0..=11` 对应 5 大支柱与细分卡片锚点）、`open_studio_msg()`、`reload_opts_msg()`、`sandbox_stop_msg()`、`request_open_studio(anchor)`、`reshell_is_alive()`（通过 `OpenMutexW` 探测 `Local\reshell-hotkeys` 与 `Local\winrust-reshell-heartbeat`）、沙盒租约 `sandbox_remaining_secs()` + 单元测试 |
| `common/src/lib.rs` & `common/src/style/{mod,bar,storage}.rs` | 已接线 | 导出 `autodark`、`ipc`、`profile`；`SHARED_FILES` 纳入 `"autodark.txt"`；`style::bar_style()`、`style::bar_opacity()` 与 `style::reload()` 已优先接入 `autodark::active_look()` 与 `profile::reload_tray_rules()` |
| `Cargo.toml` & `Cargo.lock` | 已更新 | `[workspace] members` 已注册 `"crates/winrust-ui"`，且离线 `Cargo.lock` 已同步（支持 `--locked`） |
| `crates/winrust-ui/Cargo.toml` & `src/lib.rs` | 新增 | 统一原生 Direct2D/DirectWrite UI 设计系统 crate |
| `crates/winrust-ui/src/tokens.rs` | 新增 | 三层语义令牌 `Tokens`、`Metrics`、WCAG 2.2 `relative_luminance` / `contrast_ratio` / `ensure_contrast`，含 4 套内置风格 × 普通/高对比度 AA/AAA 对比度测试 |
| `crates/winrust-ui/src/layout.rs` | 新增 | 纯 Rust 确定性几何布局：`RectI`（含 `intersect`、`split_left/right/top`）、`FlexCol`、`FlexRow`、`grid_cells`、`ScrollViewport` + 无重叠单元测试 |
| `crates/winrust-ui/src/motion.rs` | 新增 | 速度保持二阶解析弹簧 `SpringSpec`、`SpringTrack`、`SpringBank`（支持 `Reduced Motion` 瞬时收敛，静止态 `has_active() == false` 零定时器）+ 单元测试 |
| `crates/winrust-ui/src/focus.rs` | 新增 | 语义控件角色 `UiRole`、`UiNode`、`FocusTree`（顶层命中测试 `hit_test` + `Tab`/方向键循环焦点导航 `step_focus`）+ 单元测试 |
| `crates/winrust-ui/src/canvas.rs` | 新增 | 基于 `ID2D1DCRenderTarget`（`D2D1_RENDER_TARGET_TYPE_SOFTWARE`）+ `KeptD2d` 线程退出防死锁守卫 + `dwrite::draw_text_clipped` 的抗锯齿矢量画布 `D2dCanvas` |
| `crates/winrust-ui/src/widgets.rs` | 新增 | 统一标准组件库：`draw_sidebar_tab`、`draw_search_input`、`draw_live_bar_stage`（动态预览台）、`draw_section_header`、`draw_card_shell`、`draw_switch_row`、`draw_segmented_row`、`draw_slider_row`、`draw_button`、`draw_preset_card`、`draw_day_night_pair_row`（日夜主题配对器）、`draw_tray_rule_row`（三态托盘行）、`draw_hotkey_recorder_row`（行内热键录制行）、`draw_scrollbar` |
| `crates/winrust-ui/src/headless.rs` | 新增 | 32-bpp 离屏 DIB 渲染器 `render_offscreen`、零外部依赖纯 Rust PNG 编码器 `to_png()`、自动化非空白/WCAG/热区尺寸/零重叠审计器 `audit_scene` + 全风格回归测试 |

---

## 3. 五层 Crate 深度模块架构（ADR-0002）

```text
                +-------------------------------------------+
                |              winrust-common               |
                |  i18n, style, autodark, profile, ipc,     |
                |  shortcuts, reg, audio, radios, dwrite    |
                +---------------------+---------------------+
                                      |
                      +---------------+---------------+
                      |                               |
                      v                               v
        +---------------------------+   +---------------------------+
        |        winrust-ui         |   |          reshell          |
        | tokens, layout, motion,   |   |  watchdog + heartbeat     |
        | focus, canvas, widgets,   |   |  mutex + crash recovery   |
        | headless DIB/PNG/WCAG     |   +---------------------------+
        +-------------+-------------+
                      |
          +-----------+-----------+
          |                       |
          v                       v
+-------------------+   +-------------------+
|      topbar       |   |  plugin-launcher  |
| 5-zone shell,     |   | single-product    |
| flyouts, AutoDark |   | Setup Hub + 15m   |
| runtime, 5-pillar |   | zero-registry     |
| WinRust Studio    |   | Sandbox Trial     |
+-------------------+   +-------------------+
```

### 3.1 仓库级关键工程不变量（必须在后续里程碑严格遵守）
1. **Direct2D 线程局部 `Kept` 守卫**：Windows 线程退出时在 Loader Lock 下析构 `thread_local!`；若在此期间释放最后一个 Direct2D/D3D COM 对象，部分 AMD 显卡驱动会与自身的驱动工作线程互相等待导致进程退出死锁。所有线程局部 Direct2D 对象必须用 `Drop` 中执行 `std::mem::forget(self.0.take())` 的 `Kept` 包装（参见 `common/src/dwrite/engine.rs` 与 `crates/winrust-ui/src/canvas.rs`）。
2. **Direct2D `BindDC` 滚动裁剪规则**：`ID2D1DCRenderTarget::BindDC` 不稳定遵循 GDI `IntersectClipRect`。凡在滚动视口内绘制控件与文字，必须通过 `D2dCanvas::with_clip(viewport_rect, ...)` 同时收缩 `BindDC` 绑定矩形与 `dwrite::draw_text_clipped` 的 `clip` 参数。
3. **单元测试俄语基线**：`common/src/lib.rs` 中 `lang!()` 在 `cfg!(test)` 下固定返回 `Lang::Ru`。所有可测试业务代码必须使用 `lang!()` / `en!()` / `t!()` / `tf!()`，禁止直接调 `winrust_common::lang()`。
4. **可信系统目录查找**：`common::launch::{program_files_dir, program_data_dir, windows_dir}` 通过 `SHGetKnownFolderPath` 读取真实系统路径，忽略被污染的环境变量（由 `system_folders_ignore_bogus_environment` 测试守护），切勿破坏。
5. **安装器单元测试注册**：根包 `plugin-launcher` 因 `app.manifest` 要求管理员权限，在根 `Cargo.toml` 中设置了 `test = false`。为安装器新增任何纯逻辑或无头 UI 模块（如 `src/trial.rs`、`src/ui/`）编写测试时，需在根 `Cargo.toml` 中显式注册对应的 `[[test]]` 目标（参考现有 `install-selection`、`install-preview` 写法）。
6. **禁止运行 `cargo fmt`**：仓库 `rustfmt.toml` 设置了 `disable_all_formatting = true`，保持与周边代码一致的手工排版风格。

---

## 4. 分里程碑落地开发与验收清单（Milestone 1 → Milestone 4）

### Milestone 1：架构底座、`common` 领域升级与 `winrust-ui` 设计系统入库
**当前进度**：代码已 100% 编写完成并通过 Clippy 检查，待在完整桌面权限终端执行最终测试确认并提交 `git commit`。

- **接手执行步骤**：
  1. 运行架构与行数守卫：
     ```powershell
     python -X utf8 scripts/check-adr-lines.py
     ```
  2. 运行全工作区严格检查（Clippy `-D warnings` + 全量单元测试，含 `winrust-ui` 无头 Direct2D 离屏渲染与 WCAG/无重叠测试）：
     ```powershell
     powershell -ExecutionPolicy Bypass -File scripts\check.ps1
     ```
  3. 确认全部通过后提交 Milestone 1（注意将 `docs/design/` 设计与实施文档一并纳入提交或单独提交）：
     ```powershell
     git add Cargo.toml Cargo.lock .github/workflows/build.yml scripts/check-adr-lines.py docs/ common/ crates/winrust-ui/ AGENTS.md
     git commit -m "feat(ui,common): establish ADR-0002 deep-module architecture, 3-mode AutoDark/profile core, and winrust-ui kit"
     ```

---

### Milestone 2：任务栏主壳体净化、三态 AutoDark 运行时、快捷中心分体磁贴与 `ReShell` 心跳
**目标**：将 `common::autodark` 与 `common::ipc` 接入 `topbar` 与 `ReShell` 实时运行循环，移除主栏高危裸露电源按钮，并完成快捷控制中心三态 AutoDark 分体磁贴。

- **具体改造文件与实现要点**：
  1. **移除主任务栏裸露电源按钮（保留开始菜单二次确认电源栏）**：
     - 检查 `plugins/topbar/src/power.rs`（及子模块 `power/actions.rs`、`power/paint.rs`）、`layout_state.rs`、`bar_click.rs`：
     - 将主栏上的裸露关机/重启/休眠按钮槽位（`l.power` / `power_shown()` 主栏渲染与点击分支）彻底下线或恒定置空（`l.power = (0, 0)`），不再在主任务栏上绘制裸露电源图标；**保留** `Start` 菜单底部的 `start_power`（带 `PowerGo` / `PowerNo` 行内二次确认）与右键 `Win+X` 菜单完好无损。
     - 同步更新 `plugins/topbar/src/power.rs` 内联测试 `taskbar_icon_sizes_reach_every_button_and_tray`（去掉对主栏 `l.power` 像素跨度的旧断言，保留齿轮/搜索/任务视图/回收站/托盘图标尺寸缩放断言）。
  2. **新增 `plugins/topbar/src/autodark_rt.rs`（三态 AutoDark 实时调度与沙盒租约运行时）**：
     - **分钟级调度检查**：在 `bar_timer.rs` 的常规低频节拍（每秒或每 15 秒检查一次当前本地分钟数 `local_clock_now()` 是否变化）中调用 `autodark_rt::tick(bar_hwnd)`；仅当分钟跨越导致 `autodark::active_look()` 发生日/夜切换时：
       - 调用 `winrust_common::style::reload()`；
       - 若 `cfg.sync_windows_theme` 开启，先调用 `autodark::mark_self_theme_write()`，再将目标深浅色（`1` = Light，`0` = Dark）写入 `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` 的 `AppsUseLightTheme` 与 `SystemUsesLightTheme`，并发送异步 `SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, w!("ImmersiveColorSet"))`；
       - 调用 `crate::system_theme::sync()` 刷新托盘应用图标明暗对比度，并触发主栏/副栏/浮层/Studio 重绘。
     - **系统主题变更监听与防回声保护**：在 `bar_proc.rs` 的 `WM_SETTINGCHANGE` 分支中，当 `lparam` 匹配 `"ImmersiveColorSet"` 时，先检查 `if autodark::is_self_theme_echo() { return 0; }`，非自身回声时刷新 `autodark::reload()` 与外观重绘。
     - **Studio 锚点消息路由**：在 `bar_proc.rs` 中监听 `winrust_common::ipc::open_studio_msg()`（以及兼容原有 `style::bar_settings_msg()`），提取 `StudioAnchor::from_wparam(wparam)` 打开并定位 Studio 对应分类卡片；监听 `ipc::reload_opts_msg()` 执行配置热重载。
     - **沙盒试用模式命令行支持（`--sandbox <minutes>`）**：在 `plugins/topbar/src/startup.rs` 解析 `--sandbox <mins>`，记录到期时间戳并监听 `ipc::sandbox_stop_msg()`；租约到期或收到停止消息时自动调用原生任务栏恢复流程（等同 `--restore`）并干净退出进程。
  3. **升级快捷控制中心（Quick Settings）深浅色磁贴为三态 AutoDark 分体磁贴**：
     - 在 `plugins/topbar/src/fly/tiles.rs`、`fly/actions.rs`、`fly/draw/` 中找到现有深浅色主题切换磁贴：
     - **主磁贴点击（`Act::Tile(...)`）**：改为调用 `winrust_common::autodark::toggle_quick_tile()`（自动处理 Fixed 直接切换 vs FollowSystem/Schedule 临时手动覆盖直至下次边界恢复），并在开启 `sync_windows_theme` 时联动同步系统注册表。
     - **磁贴右上角 `›` 更多按钮（`more(id)` -> 新增 `Act::AutoDarkSettings`）**：关闭快捷浮层并直接调用 Studio 打开至 `StudioAnchor::AutoDark`。
     - **磁贴文案与状态副标题**：主标题显示当前生效的日/夜状态（如 `深色` / `浅色`），副标题或角标清晰呈现当前模式（`自动 · 跟随系统` / `自动 · 定时` / `临时覆盖` / `固定`）。
  4. **硬件遥测胶囊防抖确认**：
     - 检查 `plugins/topbar/src/widgets/` 中 CPU / RAM / GPU / 网速胶囊宽度测量，确保数字变化在预留的等宽最大槽位内绘制，不触发每 2 秒一次的托盘区整体水平位移。
  5. **`ReShell` 看门狗心跳互斥量暴露**：
     - 在 `ReShell/src/watchdog.rs`（或 `ReShell/src/main.rs` 启动初始化处）除现有 `Local\reshell-hotkeys` 外，创建并持有命名互斥量 `Local\winrust-reshell-heartbeat`（对应 `common::ipc::RESHELL_HEARTBEAT_MUTEX`），使 `winrust_common::ipc::reshell_is_alive()` 在任何运行模式下都能 O(1) 无闪烁探测看门狗存活状态。
- **Milestone 2 验收与提交**：
  - 为 `autodark_rt` 状态转移、磁贴三态文案与分体热区编写单元测试。
  - 执行 `python -X utf8 scripts/check-adr-lines.py` 与 `powershell -ExecutionPolicy Bypass -File scripts\check.ps1` 全部通过后执行 `git commit`。

---

### Milestone 3：WinRust Studio 五大支柱可视化工作台重构（彻底消灭 `notepad.exe`）
**目标**：基于 `crates/winrust-ui` 重构 `plugins/topbar/src/settings/`，将旧版 10 个零散文本分类升级为商业级 **5-Pillar WinRust Studio**，100% 淘汰记事本配置弹窗。

- **必须保持向后兼容的模块导出签名**（供 `topbar` 其余模块无缝调用）：
  - `pub(crate) use dialogs::{ask_color, pick_file};`
  - `pub(crate) mod clock_format;`
  - `pub(crate) fn bar_settings();` + 新增 `pub(crate) fn open_studio_at(anchor: winrust_common::ipc::StudioAnchor);`
  - `pub(crate) fn is_open() -> bool;`
  - 保留窗口类名 `const CLASS: &str = "WinRustBarSettings";`（`fg_covers()` 依赖该类名避免将设置窗误判为全屏游戏遮挡任务栏！）。
- **推荐的高内聚深模块拆分结构（`plugins/topbar/src/settings/`）**：
  - `mod.rs`：Studio 状态结构体 `StudioState`（集中封装当前激活支柱 `active_pillar`、高亮锚点 `anchor_highlight`、搜索词 `search_query`、滚动视口 `ScrollViewport`、`FocusTree`、`SpringBank`、热键录制状态 `recording_action`、二次确认按钮状态 `armed_confirm`，取代散落的全局 `thread_local!`）、对外入口函数。
  - `wnd.rs`：Per-Monitor DPI V2 窗口生命周期、双缓冲 `WM_PAINT`（创建内存兼容位图 -> 交由 `winrust_ui::D2dCanvas` 绘制 -> `BitBlt` 上屏）、鼠标滚轮/拖拽滚动条、键盘导航（`Tab`/`Shift+Tab`/方向键/`Space`/`Enter`/`Esc`/`Ctrl+F`）以及**热键录制模式下的原始按键捕获**，弹簧收敛后立即 `KillTimer` 保持空闲 **0 活跃定时器**。
  - `stage.rs`：顶部 **Interactive Live Bar Stage（可交互动态预览台）** 与底部 **`ReShell` 看门狗实时健康度 + 一键恢复原生任务栏安全底栏**。点击预览台 5 个语义区块（`Start`、`Apps`、`Telemetry`、`Tray`、`Clock`）自动跳转对应支柱并高亮目标卡片。
  - `pillar_appearance.rs`（支柱 1 — 外观与 AutoDark）：
    - 4 套工作区预设卡片（调用 `profile::apply_preset` 并同步刷新 `topbar` 对应 `Opt` 项）
    - `.wrprofile` 导入 / 导出文件（复用 `pick_file`）与剪贴板 `WINRUST-PROFILE-1:` 分享码一键复制/粘贴导入
    - **三态 AutoDark 可视化卡片**：模式分段切换（`Fixed` / `FollowSystem` / `Schedule`）、`draw_day_night_pair_row` 日间/夜间主题可视化双槽配对器、定时方式切换（自定义日出/日落时间步进器 vs 离线日出日落自动推算纬度档位）、同步切换 Windows 全局深浅色开关（`sync_windows_theme`）
    - 自定义调色板微调（调用 `ask_color`）、不透明度滑块、圆角风格、扁平栏、OLED 空闲暗化。
  - `pillar_layout.rs`（支柱 2 — 布局与多屏）：
    - 四边屏幕停靠选择器、悬浮 Dock（`style::set_floating`）、内容自适应宽度（`Opt::FitContent`）、三态自动隐藏（`style::set_autohide_mode`）、栏高度/图标尺寸/按钮间距、垂直栏窗口标题、多显示器主屏选择与副屏模块开关。
  - `pillar_modules.rs`（支柱 3 — 模块、托盘与时钟）：
    - 居中/左对齐、搜索展现形态、任务视图与回收站开关
    - 硬件遥测胶囊开关组（CPU 关闭/%/波形图、RAM、GPU、网速单位、双行紧凑模式）
    - **可视化三态系统托盘图标管理器**：合并当前运行中的 `tray` 图标列表（进程名/标题）与 `winrust_common::profile::tray_rules()` 已保存规则，每行使用 `winrust_ui::widgets::draw_tray_rule_row` 渲染 `Bar | Overflow | Hidden` 三态切换；同时在 `plugins/topbar/src/tray/`（`order.rs` 与 `proc.rs` / 隐藏判定处）接入 `winrust_common::profile::tray_rule_for(&exe_or_guid)`，点击立即刷新主栏与抽屉，**彻底移除打开 `notepad.exe` 编辑 `topbar-hide-tray-icons.txt` 的旧代码**。
    - 开始菜单网格/列表与分组偏好（`start_prefs`）、时钟格式可视化开关组（`clock_format`）。
  - `pillar_interaction.rs`（支柱 4 — 交互与快捷键）：
    - 窗口分组、运行指示条样式、中键动作、任务栏滚轮音量/亮度手势、单按 `F1` 拦截开关
    - **行内可视化快捷键录制器**：遍历 `winrust_common::shortcuts` 动作表，使用 `draw_hotkey_recorder_row` 渲染；点击录制框在窗口内直接捕获修饰键（`Win`/`Ctrl`/`Alt`/`Shift`）+ 主键，实时调用 `shortcuts::conflict_for` 显示冲突提示，通过 `shortcuts::set` 原子保存并广播热重载，**彻底移除打开 `notepad.exe` 编辑 `shortcuts.txt` 的旧代码**
    - 任务栏右键菜单开关编排（`winrust_common::barmenu`）。
  - `pillar_system.rs`（支柱 5 — 系统、无障碍与安全）：
    - 高对比度模式、减弱动画参考提示、单色图标对比度增强、字体大小缩放（`85%–125%`）与自定义 UI 字体、15 国语言实时切换（`winrust_common::set_lang` + `style::broadcast`）
    - `ReShell` 看门狗实时在线徽章（`ipc::reshell_is_alive()`）、一键暂停并恢复系统原生任务栏、带行内二次确认（`ButtonKind::Danger` -> `ButtonKind::ConfirmArmed`）的分节重置与恢复出厂设置。
  - `dialogs.rs` & `clock_format.rs`：保留原有颜色拾取器、文件对话框与时钟格式化纯逻辑模块。
  - `tests.rs`：**无头视觉与无障碍回归测试套件** —— 使用 `winrust_ui::headless::audit_scene` 在 4 套内置风格 + 高对比度模式（共 8 种主题态）下对 Studio 全部 5 大支柱页面与全局搜索态执行离屏渲染审计，断言非空白、WCAG AA/AAA 达标、零兄弟热区重叠，且验证 `plugins/topbar/src/settings/` 下没有任何 `notepad.exe` 调用。
- **Milestone 3 验收与提交**：
  - 执行 `python -X utf8 scripts/check-adr-lines.py` 与 `powershell -ExecutionPolicy Bypass -File scripts\check.ps1` 全部通过后执行 `git commit`。

---

### Milestone 4：单产品生命周期中枢与 15 分钟零注册表沙盒试用（`plugin-launcher`）+ 文档同步
**目标**：将 `plugin-launcher`（`WinRust.exe`）从遗留“多插件勾选器”升级为基于 `winrust-ui` 的商业级 **Setup & 15-Minute Sandbox Trial Hub**，并保持 CLI 完全向后兼容。

- **具体改造文件与实现要点**：
  1. **新增 `src/trial.rs`（15 分钟零注册表沙盒试用引擎）并在根 `Cargo.toml` 注册 `[[test]]`**：
     - 解压内嵌 `topbar.exe` 至隔离临时目录 `%TEMP%\WinRust-Trial\`（**不写开机计划任务、不改 `%ProgramFiles%`、不写卸载注册表项**）。
     - 将用户在安装器界面预选的 `WorkspacePreset` 应用到配置目录（若用户尚无现存个人配置），调用 `winrust_common::ipc::write_sandbox_lease(duration_secs)` 记录试用租约，并以 `--sandbox 15` 启动临时 `topbar.exe`。
     - 提供 `stop_trial()`：向运行中的沙盒 `topbar` 发送 `ipc::sandbox_stop_msg()` 并调用临时 `topbar.exe --restore` 兜底确保原生 Windows 任务栏 100% 恢复可见，随后清理租约文件。
     - CLI 扩展（`src/cli.rs`）：新增子命令 `plugin-launcher try [minutes]`（默认 15 分钟）与 `plugin-launcher try --stop`，同时**完整保留**现有 `install topbar|all`、`uninstall`、`update`、`rollback`、`list`、`--dry-run --json` 全部参数与输出兼容性（确保 `cli_list`、`install_preview`、`install_selection` 既有测试 100% 通过）。
  2. **升级 `src/ui/` 至 `winrust-ui` 统一视觉体系**：
     - 使用 `winrust_ui::{D2dCanvas, Tokens, FocusTree, widgets}` 重构安装器窗口：
       - **2×2 工作区预设速选卡片**（`draw_preset_card`：`Win11 Pro` / `Floating Dock` / `Dev Topbar` / `OLED Stealth`）+ 顶部 `draw_live_bar_stage` 实时联动预览。
       - **三态主界面自动切换**：`Fresh`（一键正式安装 vs 15 分钟免安装沙盒试用）、`TrialRunning`（每秒刷新沙盒剩余倒计时、一键转正安装、立即停止并恢复系统任务栏）、`Installed`（打开 Studio、检测 `STALE` 一键 `swap` 热更新、暂停恢复原生任务栏、卸载并提供“保留个人配置 / 彻底清除配置”行内开关）。
       - **底部可折叠透明改动清单（System Touch Audit）**：展示将写入的目标目录与计划任务摘要。
     - 为安装器三态界面新增基于 `winrust_ui::headless::audit_scene` 的 `[[test]]` 离屏渲染与热区无重叠测试。
  3. **清理历史残留并同步中英文档**：
     - 检查 `src/install/sweep.rs`，在保留现有 `install_sweep` 测试契约的前提下清理无意义的过时注释。
     - 同步更新 `README.md` 与 `README.zh.md`：补充 15 分钟沙盒试用（GUI & `WinRust.exe try`）、5 大支柱 WinRust Studio、三态 AutoDark（固定/跟随系统/日出日落定时 + 全局同步 + 快捷磁贴）、可视化三态托盘管理、行内热键录制器及 `.wrprofile` 配置快照说明。
- **Milestone 4 验收与提交**：
  - 执行 `python -X utf8 scripts/check-adr-lines.py` 与 `powershell -ExecutionPolicy Bypass -File scripts\check.ps1` 全部通过后执行 `git commit`。

---

## 5. 全量代码与性能专项 Review 清单 + 生产级安装包构建

在 Milestone 1–4 全部提交入库后，必须对照 `git diff 4bf00db7..HEAD` 逐项完成以下上线前专项审查（若有修复需补充测试并提交独立 `fix:` commit）：

1. **GDI / Direct2D / Win32 句柄零泄漏审查**：
   - 检查每次 `CreateCompatibleDC` / `CreateDIBSection` / `CreateCompatibleBitmap` / `CreateSolidBrush` / `CreatePen` / `OpenMutexW` / `OpenProcess` 是否在所有早退分支均配对 `SelectObject(old)` + `DeleteObject` / `DeleteDC` / `CloseHandle`。
   - 检查所有线程局部 Direct2D COM 实例是否均受 `Kept`（线程退出 `mem::forget`）保护。
2. **空闲零定时器（0% Idle CPU）与渲染热路径审查**：
   - 确认 Studio 与安装器窗口在无活跃弹簧动画（`!springs.has_active()`）且非沙盒倒计时显示态时立即 `KillTimer`，静止状态下不产生任何 60fps 空转重绘。
   - 确认 AutoDark 分钟级检查不在每秒 tick 上重复读写磁盘或注册表（仅在缓存分钟数跨越边界或收到非回声 `WM_SETTINGCHANGE` 时触发）。
3. **跨权限 UIPI 与并发锁安全审查**：
   - 确认新增的自定义窗口消息（`WinRustOpenStudio`、`WinRustReloadBarOpts`、`WinRustSandboxStop`）在 `topbar` 主窗口创建时已通过 `ChangeWindowMessageFilterEx(..., MSGFLT_ALLOW, ...)` 放行，确保未提权进程与提权进程之间通信畅通。
   - 确认不存在跨 `Mutex` 嵌套加锁或主消息循环阻塞 I/O。
4. **多 DPI 与无障碍审查**：
   - 确认 Studio 与安装器响应 `WM_DPICHANGED`，按新 DPI 建议矩形调整窗口并重建 `Tokens::active(new_scale, font_pct)`。
   - 确认所有无头 `audit_scene` 测试在 100%/125%/150% 缩放及 High Contrast 模式下均零违规。

### 5.1 制作最终离线生产安装包
审查全部通过后，依次执行完整构建与回归验收：

```powershell
# 1. 构建 release 版 topbar.exe + reshell.exe 注入 payload\，并编译嵌有最新 payload 的离线安装包
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1

# 2. 全工作区最终 Clippy (-D warnings)、ADR-0002 与测试总验收
python -X utf8 scripts/check-adr-lines.py
powershell -ExecutionPolicy Bypass -File scripts\check.ps1
```

- **最终交付产物路径**：`target\release\plugin-launcher.exe`（可同时按需复制一份命名为 `target\release\WinRust.exe` 方便用户直接双击体验 15 分钟沙盒试用或正式安装）。
- 构建完成后核验文件存在、体积合理且内嵌的 `payload\topbar.exe` 与 `payload\reshell.exe` 时间戳为最新编译产物，即可交付用户体验。
