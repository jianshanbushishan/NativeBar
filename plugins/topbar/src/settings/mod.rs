//! WinRust Studio — 9-Tab (3-group) Visual Settings Workbench built on `winrust-ui`.
//!
//! Splits heavy settings into single-responsibility views with inline sub-tabs, 2-column compact
//! switch tiles, undo stack, conflict resolution, and zero duplicate chrome or external editor popups.
//! Preserves `CLASS = "WinRustBarSettings"` so fullscreen detection and idle dimming never misclassify
//! the Studio window.

use super::*;
use std::collections::HashMap;
use winrust_common::{
    autodark::{AutoDarkMode, ScheduleKind},
    ipc::{self, StudioAnchor},
    profile::{ProfileSnapshot, TrayRule, WorkspacePreset},
    shortcuts::{self, Action as ScAction},
    style::{AutoHide, Corners, Side, Style},
};
use winrust_ui::{
    FocusTree, RectI, ScrollViewport, SpringBank, TextAlign, Tokens,
    layout::FlexCol,
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_card_shell, draw_progress_bar, draw_scrollbar,
        draw_search_input, draw_sidebar_tab_badge, draw_subtab_bar,
    },
};

const CLASS: &str = "WinRustBarSettings";

pub(crate) mod clock_format;
mod actions;
mod dialogs;
mod modified;
mod pillar_appearance;
mod pillar_interaction;
mod pillar_layout;
mod pillar_modules;
mod pillar_system;
pub(crate) mod preferences;
mod reset;
mod save;
mod stage;
mod wnd;
#[cfg(test)]
mod tests;

pub(crate) use dialogs::{ask_color, pick_file};
pub(crate) use wnd::{bar_settings, defer_trial_stop, invalidate, is_open, open_studio_at};

pub(crate) fn style_name(s: Style) -> &'static str {
    s.title()
}

pub(crate) fn side_name(s: Side) -> &'static str {
    match s {
        Side::Bottom => t!("Снизу", "Bottom", zh: "底部", tw: "底部", ja: "下"),
        Side::Top => t!("Сверху", "Top", zh: "顶部", tw: "頂端", ja: "上"),
        Side::Left => t!("Слева", "Left", zh: "左侧", tw: "左側", ja: "左"),
        Side::Right => t!("Справа", "Right", zh: "右侧", tw: "右側", ja: "右"),
    }
}

pub(crate) fn size_name(n: u8) -> &'static str {
    match n {
        3 => t!("Мин.", "XS", zh: "极小", tw: "極小", ja: "極小"),
        0 => t!("Малая", "Small", zh: "小", tw: "小", ja: "小"),
        2 => t!("Больш.", "Large", zh: "大", tw: "大", ja: "大"),
        _ => t!("Обычн.", "Normal", zh: "标准", tw: "標準", ja: "通常"),
    }
}

/// Repaints the live primary taskbar (and updates work area when `moved`).
pub(crate) unsafe fn relook(moved: bool) {
    let bar = BAR.load(Relaxed) as HWND;
    if bar.is_null() {
        return;
    }
    place(bar);
    if moved {
        fs_update(bar);
        bar_anim(bar);
    }
    crate::system_theme::sync();
    apply_opacity(bar);
    InvalidateRect(bar, null(), 0);
    bar_timer::sync_geom_snapshot();
}

/// Lightweight repaint for visual/theme/behavior changes that do not alter bar geometry or work area.
pub(crate) unsafe fn repaint_live_bar() {
    let bar = BAR.load(Relaxed) as HWND;
    if bar.is_null() {
        return;
    }
    crate::system_theme::sync();
    apply_opacity(bar);
    InvalidateRect(bar, null(), 0);
    second::invalidate_opacity();
}

/// Opacity-only repaint path (skips work area, monitor sync, and system theme checks).
pub(crate) unsafe fn repaint_bar_opacity() {
    let bar = BAR.load(Relaxed) as HWND;
    if bar.is_null() {
        return;
    }
    apply_opacity(bar);
    InvalidateRect(bar, null(), 0);
    second::invalidate_opacity();
}

pub(crate) unsafe fn apply_opacity(hwnd: HWND) {
    layer(hwnd, crate::paint::bar_alpha() < 255);
}

pub(super) fn bar_settings_locked() -> bool {
    i18n::policy::read_shell_policy().no_set_taskbar
}

pub(super) fn flip(o: Opt) {
    let on = if matches!(o, Opt::StartGrid) { crate::start_prefs::grid() } else { crate::opt(o) != 0 };
    crate::set_opt(o, u32::from(!on));
}

pub(super) use winrust_common::profile::bar_options::opt_name;

pub(super) fn capture_bar_opts() -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for &(o, _) in &crate::OPTS {
        let name = opt_name(o);
        if !name.is_empty() {
            let val = crate::opt(o);
            if val != 0 {
                out.push((name.to_string(), val));
            }
        }
    }
    out
}

fn profile_opts(pairs: &[(String, u32)]) -> impl Iterator<Item = (Opt, u32)> + '_ {
    crate::OPTS.into_iter().filter_map(move |(o, _)| {
        let name = opt_name(o);
        if name.is_empty() { return None; }
        let value = pairs.iter().rev().find(|(k, _)| k == name).map_or(0, |(_, v)| *v);
        Some((o, value))
    })
}

fn apply_bar_opts(pairs: &[(String, u32)]) {
    for (o, v) in profile_opts(pairs) {
        if crate::opt(o) != v { crate::options::set_opt_memory(o, v); }
    }
    crate::widgets::poll();
}

pub(super) const TAB_COUNT: usize = 9;

pub(super) fn tab_meta(idx: usize) -> (char, &'static str) {
    match idx {
        0 => ('\u{E790}', t!("Внешний вид", "Appearance", zh: "外观与主题", tw: "外觀與主題", ja: "外観とテーマ")),
        1 => ('\u{E740}', t!("Макет и экраны", "Layout & Screens", zh: "布局与多屏", tw: "版面與多螢幕", ja: "レイアウト")),
        2 => ('\u{E8A9}', t!("Пуск и навигация", "Start & Nav", zh: "导航与开始", tw: "導覽與開始", ja: "スタート")),
        3 => ('\u{E9D9}', t!("Монитор и фокус", "Stats & Focus", zh: "监控与效率", tw: "監控與效率", ja: "監視と集中")),
        4 => ('\u{E823}', t!("Часы и календарь", "Clock & Lunar", zh: "时钟与农历", tw: "時鐘與農曆", ja: "時計と暦")),
        5 => ('\u{E712}', t!("Трей", "System Tray", zh: "系统托盘", tw: "系統匣", ja: "トレイ")),
        6 => ('\u{E765}', t!("Поведение", "Behavior", zh: "交互与场景", tw: "互動與場景", ja: "動作と操作")),
        7 => ('\u{E92E}', t!("Клавиши", "Shortcuts", zh: "快捷键", tw: "快捷鍵", ja: "ショートカット")),
        _ => ('\u{E713}', t!("Система", "System & Safety", zh: "系统与安全", tw: "系統與安全", ja: "システムと保護")),
    }
}

pub(super) fn tab_group(idx: usize) -> &'static str {
    match idx {
        0 | 1 => t!("Вид и макет", "Visual", zh: "视觉与布局", tw: "視覺與版面"),
        2..=5 => t!("Компоненты", "Bar Items", zh: "任务栏组件", tw: "工作列元件"),
        _ => t!("Ввод и система", "Input & System", zh: "交互与系统", tw: "互動與系統"),
    }
}

pub(super) fn tab_sub_labels(tab: usize) -> Vec<&'static str> {
    match tab {
        0 => vec![
            t!("Пресеты", "Presets", zh: "预设方案", tw: "預設方案"),
            t!("Тема и материал", "Theme & Surface", zh: "智能主题与材质", tw: "智慧主題與材質"),
        ],
        1 => vec![
            t!("Положение", "Docking & Size", zh: "停靠与尺寸", tw: "停靠與尺寸"),
            t!("Мониторы", "Monitors", zh: "多显示器", tw: "多螢幕"),
        ],
        6 => vec![
            t!("Жесты и окна", "Behavior", zh: "行为与手势", tw: "行為與手勢"),
            t!("Умные сцены", "Smart Scenes", zh: "智能场景", tw: "智慧場景"),
            t!("Меню и прочее", "Menu & Extra", zh: "右键与进阶", tw: "右鍵與進階"),
        ],
        8 => vec![
            t!("Доступность", "Accessibility", zh: "无障碍与语言", tw: "無障礙與語言"),
            t!("Защита и сброс", "Safety & Reset", zh: "保护与重置", tw: "保護與重設"),
        ],
        _ => Vec::new(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ActiveInput {
    None,
    GlobalSearch,
    TraySearch,
    ShortcutSearch,
}

#[derive(Clone, Debug)]
pub(super) enum StudioAction {
    SelectPillar(usize),
    SelectSubTab(usize),
    JumpAnchor(StudioAnchor),
    TogglePreviewCollapse,
    ToggleShareDrawer,
    ToggleModifiedOnly,
    RevertModified(&'static str),
    FocusSearch,
    ClearSearch,
    FocusTraySearch,
    ClearTraySearch,
    FocusShortcutSearch,
    ClearShortcutSearch,
    UndoLast,
    ApplyPreset(WorkspacePreset),
    SaveCustomPreset,
    ApplyCustomPreset(String),
    DeleteCustomPreset(String),
    ExportProfile,
    ImportProfile,
    CopyShareCode,
    PasteShareCode,
    ConfirmImportProfile,
    CancelImportProfile,
    SetAutoDarkMode(AutoDarkMode),
    SetScheduleKind(ScheduleKind),
    SetSunLat(i16),
    CycleDayStyle,
    CycleNightStyle,
    StepLightMins(i16),
    StepDarkMins(i16),
    ToggleAutoDarkOverride,
    ToggleSyncGlobalApps,
    SetStyle(Style),
    StepOpacity(i16),
    SetCorners(Corners),
    ToggleOpt(Opt),
    SetOpt(Opt, u32),
    SetDimStrength(u32),
    SetDimDelay(u32),
    PickColor(usize),
    ResetColors,
    FixColorContrast,
    SetSide(Side),
    ToggleFloating,
    SetAutoHide(AutoHide),
    SetHideDelay(u32),
    SetHideSlide(u32),
    SetBarSize(u8),
    SetMonitor(String),
    ToggleSecondBars,
    ToggleAltTabMon,
    SetAlignLeft(bool),
    ToggleStartLeft,
    ToggleTrayAll,
    SetTrayFilter(u8),
    CollapseAllTrayToOverflow,
    ToggleTraySensitive(String),
    ToggleStartPowerBit(u8),
    SetTrayRule(String, TrayRule),
    TogglePomodoro,
    ResetPomodoro,
    OpenCalendarFlyout,
    SetClockHour(u8),
    SetClockDate(u8),
    ToggleClockSeconds,
    ToggleClockWeekday,
    ToggleClockDateFirst,
    ToggleClockInline,
    TogglePref(&'static str, bool),
    SetShortcutGroup(u8),
    RecordShortcut(ScAction),
    ResetShortcut(ScAction),
    ResetAllShortcuts,
    ResolveShortcutConflict(ScAction, ScAction, bool), // (target, other, swap)
    ToggleBarMenuItem(crate::barmenu::Item),
    ShiftBarMenuItem(crate::barmenu::Item, bool),
    ResetBarMenu,
    SetCustomFont(String),
    SetLang(i18n::Lang),
    ToggleRunAsAdmin,
    SetResetTarget(usize),
    StartWatchdog,
    LaunchInstaller,
    PauseAndRestore,
    ResetPillar(usize),
    ResetAll,
    DismissStatus,
}

/// Complete encapsulated mutable state for the WinRust Studio window (ADR-0002).
pub(super) struct StudioState {
    pub(super) hwnd: HWND,
    pub(super) dpi_scale: f32,
    pub(super) active_pillar: usize,
    pub(super) sub_tabs: [usize; TAB_COUNT],
    pub(super) preview_collapsed: bool,
    pub(super) share_drawer_open: bool,
    pub(super) show_modified_only: bool,
    pub(super) tray_filter: u8,
    pub(super) tray_search: String,
    pub(super) shortcut_group: u8,
    pub(super) shortcut_search: String,
    pub(super) reset_target: usize,
    login_task: pillar_system::LoginTask,
    pending_save: Option<save::Pending>,
    modified: Option<std::rc::Rc<[modified::ModifiedEntry]>>,
    pub(super) undo_stack: Vec<ProfileSnapshot>,
    pub(super) pending_import: Option<(String, ProfileSnapshot)>,
    pub(super) share_error: Option<String>,
    pub(super) anchor_highlight: Option<StudioAnchor>,
    pub(super) search_query: String,
    pub(super) active_input: ActiveInput,
    pub(super) scroll: ScrollViewport,
    pub(super) focus: FocusTree,
    pub(super) springs: SpringBank<u32>,
    pub(super) hover_id: Option<u32>,
    pub(super) pressed_id: Option<u32>,
    pub(super) recording_action: Option<ScAction>,
    pub(super) last_overwritten_shortcut: Option<(ScAction, shortcuts::Shortcut)>,
    pub(super) armed_confirm: Option<u32>,
    pub(super) status_msg: Option<(String, bool)>,
    pub(super) slider_tracks: Vec<(u32, RectI)>,
    pub(super) dragging_slider: Option<(u32, RectI)>,
    pub(super) drag_opacity_pct: Option<u8>,
    pub(super) scroll_track: RectI,
    pub(super) dragging_scroll: Option<(i32, i32)>,
    pub(super) actions: HashMap<u32, StudioAction>,
    pub(super) locked: bool,
    pub(super) pending_scroll_anchor: Option<StudioAnchor>,
    pub(super) anchor_tops: Vec<(StudioAnchor, i32)>,
}

impl Default for StudioState {
    fn default() -> Self {
        Self {
            hwnd: null_mut(),
            dpi_scale: 1.0,
            active_pillar: 0,
            sub_tabs: [0; TAB_COUNT],
            preview_collapsed: false,
            share_drawer_open: false,
            show_modified_only: false,
            tray_filter: 0,
            tray_search: String::new(),
            shortcut_group: 0,
            shortcut_search: String::new(),
            reset_target: 0,
            login_task: pillar_system::LoginTask::default(),
            pending_save: None,
            modified: None,
            undo_stack: Vec::new(),
            pending_import: None,
            share_error: None,
            anchor_highlight: None,
            search_query: String::new(),
            active_input: ActiveInput::None,
            scroll: ScrollViewport::default(),
            focus: FocusTree::new(),
            springs: SpringBank::new(),
            hover_id: None,
            pressed_id: None,
            recording_action: None,
            last_overwritten_shortcut: None,
            armed_confirm: None,
            status_msg: None,
            slider_tracks: Vec::new(),
            dragging_slider: None,
            drag_opacity_pct: None,
            scroll_track: RectI::default(),
            dragging_scroll: None,
            actions: HashMap::new(),
            locked: false,
            pending_scroll_anchor: None,
            anchor_tops: Vec::new(),
        }
    }
}

impl StudioState {
    pub(super) fn bind(&mut self, id: u32, act: StudioAction) {
        self.actions.insert(id, act);
    }

    pub(super) fn set_status(&mut self, text: impl Into<String>, ok: bool) {
        self.status_msg = Some((text.into(), ok));
    }

    pub(super) fn note_anchor(&mut self, anchor: StudioAnchor, top: i32) {
        self.anchor_tops.push((anchor, top));
    }

    pub(super) fn is_highlighted(&self, anchor: StudioAnchor) -> bool {
        self.anchor_highlight == Some(anchor)
    }

    pub(super) fn switch_val(&mut self, id: u32, on: bool) -> f32 {
        self.springs.track(id, if on { 1.0 } else { 0.0 }, winrust_ui::SpringSpec::SNAPPY)
    }

    pub(super) fn push_undo(&mut self) {
        let snap = ProfileSnapshot::capture(capture_bar_opts());
        self.undo_stack.push(snap);
        if self.undo_stack.len() > 12 {
            self.undo_stack.remove(0);
        }
    }
}

pub(super) fn shortcut_group_of(act: ScAction) -> u8 {
    match act {
        ScAction::BarToggle | ScAction::BarHdr => 2,
        ScAction::Desktop1 | ScAction::Desktop2 | ScAction::Desktop3 | ScAction::DesktopPrev => 3,
        _ => 1,
    }
}

fn has_any_shortcut_conflict() -> bool {
    let table = shortcuts::snapshot();
    shortcuts::ALL.iter().any(|&a| shortcuts::conflict_for(a, table[a as usize], &table, false).is_some())
}

fn search_catalog() -> Vec<(&'static str, &'static str, StudioAnchor)> {
    vec![
        (t!("Пресеты и профили", "Presets & Profiles", zh: "工作区预设与备份"), "preset wrprofile share 预设 分享 备份", StudioAnchor::Appearance),
        (t!("Автоматическая тема (AutoDark)", "AutoDark Mode", zh: "智能深浅色切换 (AutoDark)"), "autodark theme 自动 深色 浅色 定时 日出 日落", StudioAnchor::AutoDark),
        (t!("Прозрачность, цвета и OLED", "Opacity, Colors & OLED", zh: "透明度、配色与 OLED 暗化"), "opacity color oled 透明度 颜色 对比度 圆角 扁平", StudioAnchor::AutoDark),
        (t!("Положение, док и автоскрытие", "Docking, Floating & Auto-Hide", zh: "停靠边缘、悬浮与自动隐藏"), "side dock floating autohide 顶部 底部 悬浮 高度 间距", StudioAnchor::Layout),
        (t!("Несколько мониторов", "Multi-Monitor Topology", zh: "多显示器与副屏模块"), "monitor multi alt+tab 多屏 副屏 主显示器", StudioAnchor::MultiMonitor),
        (t!("Пуск и навигация", "Start Menu & Navigation", zh: "导航区与开始菜单电源"), "start taskview recycle power 开始 居中 回收站 电源", StudioAnchor::Modules),
        (t!("Мониторинг и таймер фокуса", "Telemetry & Pomodoro", zh: "硬件监控与番茄钟效率"), "cpu ram gpu net pomodoro todo 遥测 波形 番茄钟 待办", StudioAnchor::Telemetry),
        (t!("Часы и лунный календарь", "Clock & Lunar Calendar", zh: "时钟格式与农历节气"), "clock date seconds lunar 时钟 日期 秒数 星期 农历 节气", StudioAnchor::ClockFormat),
        (t!("Значки трея", "System Tray Icons", zh: "系统托盘图标管理"), "tray overflow hide 托盘 常驻 抽屉 隐藏", StudioAnchor::TrayManager),
        (t!("Окна, мышь и меню панели", "Window, Pointer & Bar Menu", zh: "窗口行为、手势与右键菜单"), "combine wheel f1 menu 合并 中键 滚轮 右键 菜单", StudioAnchor::Interaction),
        (t!("Горячие клавиши", "Keyboard Shortcuts", zh: "行内快捷键录制器"), "hotkey shortcut conflict 快捷键 录制 冲突 互换", StudioAnchor::Shortcuts),
        (pillar_system::admin_label(), "admin elevation uac startup login 管理员 权限 提权 登录 启动", StudioAnchor::SystemSafety),
        (t!("Доступность, язык и защита", "Accessibility, Language & Reset", zh: "无障碍、语言与重置"), "a11y font lang reset 无障碍 字体 语言 保护 重置 出厂", StudioAnchor::SystemSafety),
    ]
}

/// Pure scene renderer shared between live `WM_PAINT` and headless `winrust_ui::headless::audit_scene`.
pub(super) fn render_studio(state: &mut StudioState, ctx: &mut UiCtx<'_>) {
    let ok = ctx.cv.paint_batch(|cv| {
        let mut pass = UiCtx {
            cv, tok: ctx.tok, focus: ctx.focus, hover_id: ctx.hover_id, pressed_id: ctx.pressed_id,
        };
        draw_contents(state, &mut pass);
    });
    if !ok {
        // A lost target invalidates the whole pass. Rebuild hits only once for the fallback frame.
        ctx.focus.begin_frame();
        ctx.cv.fill_rect(ctx.cv.bounds(), ctx.tok.bg_window);
        draw_contents(state, ctx);
    }
}

fn draw_contents(state: &mut StudioState, ctx: &mut UiCtx<'_>) {
    state.actions.clear();
    state.slider_tracks.clear();
    state.anchor_tops.clear();

    let m = ctx.tok.metrics;
    let bounds = ctx.cv.bounds();
    let footer_h = m.px(44);
    let (body_r, footer_r) = (
        RectI::new(bounds.left, bounds.top, bounds.right, (bounds.bottom - footer_h).max(bounds.top)),
        RectI::new(bounds.left, (bounds.bottom - footer_h).max(bounds.top), bounds.right, bounds.bottom),
    );
    let side_w = m.px(220).min(body_r.w() / 3);
    let (side_r, main_r) = (
        RectI::new(body_r.left, body_r.top, body_r.left + side_w, body_r.bottom),
        RectI::new(body_r.left + side_w, body_r.top, body_r.right, body_r.bottom),
    );

    ctx.cv.fill_rect(side_r, ctx.tok.bg_sidebar);
    let mut nav = FlexCol::new(side_r.inset(m.px(10), m.px(10)), m.px(3));
    let search_r = nav.next(m.px(32));
    state.bind(1, StudioAction::FocusSearch);
    state.bind(2, StudioAction::ClearSearch);
    draw_search_input(
        ctx,
        1,
        Some(2),
        search_r,
        &state.search_query,
        t!("Поиск… (Ctrl+K)", "Search… (Ctrl+K)", zh: "搜索设置… (Ctrl+K)", tw: "搜尋設定… (Ctrl+K)"),
        state.active_input == ActiveInput::GlobalSearch,
    );

    let changes = state.modified.get_or_insert_with(|| modified::collect_modified().into()).clone();
    let mod_count = changes.len();
    if mod_count > 0 || state.show_modified_only {
        let mr = nav.next(m.px(28));
        state.bind(3, StudioAction::ToggleModifiedOnly);
        let mlbl = tf!("Изменённые ({mod_count})", "Modified ({mod_count})", zh: "仅看已修改 ({mod_count})");
        draw_button(ctx, 3, mr, &mlbl, if state.show_modified_only { ButtonKind::Primary } else { ButtonKind::Secondary }, true);
    }
    nav.skip(m.px(2));

    let tray_count_label = pillar_modules::tray_total_count().to_string();
    let has_sc_conflict = has_any_shortcut_conflict();
    let mut prev_grp = "";
    for idx in 0..TAB_COUNT {
        let grp = tab_group(idx);
        if grp != prev_grp {
            prev_grp = grp;
            let gr = nav.next(m.px(18));
            ctx.cv.text(grp, gr.inset(m.px(8), 0), m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
        }
        let (glyph, label) = tab_meta(idx);
        let tab_r = nav.next(m.px(30));
        let tab_id = 10 + idx as u32;
        let badge = if idx == 5 {
            Some((tray_count_label.as_str(), ctx.tok.ink_secondary))
        } else if idx == 7 && has_sc_conflict {
            Some(("", ctx.tok.warn))
        } else {
            None
        };
        state.bind(tab_id, StudioAction::SelectPillar(idx));
        draw_sidebar_tab_badge(
            ctx,
            tab_id,
            tab_r,
            glyph,
            label,
            state.search_query.trim().is_empty() && !state.show_modified_only && state.active_pillar == idx,
            badge,
        );
    }

    // Sidebar bottom conversion / watchdog recovery card
    if let Some(rem) = ipc::sandbox_remaining_secs() {
        let card_h = m.px(80);
        let bot_r = RectI::new(side_r.left + m.px(10), side_r.bottom - m.px(10) - card_h, side_r.right - m.px(10), side_r.bottom - m.px(10));
        if bot_r.top > side_r.top + nav.total_height() + m.px(8) {
            draw_card_shell(ctx, bot_r, false);
            let mut bc = FlexCol::new(bot_r.inset(m.px(10), m.px(8)), m.px(5));
            let msg = tf!("Проба: {:02}:{:02}", "Trial left {:02}:{:02}", zh: "沙盒试用 {:02}:{:02}", rem / 60, rem % 60);
            ctx.cv.text(&msg, bc.next(m.px(18)), m.font_caption, 650, ctx.tok.warn, TextAlign::Left, false);
            draw_progress_bar(ctx, bc.next(m.px(8)), rem as f32 / 900.0, ctx.tok.warn);
            state.bind(4, StudioAction::LaunchInstaller);
            draw_button(ctx, 4, bc.next(m.px(28)), t!("Установить", "Install Full", zh: "转为正式安装"), ButtonKind::Primary, true);
        }
    } else if !ipc::reshell_is_alive() {
        let card_h = m.px(66);
        let bot_r = RectI::new(side_r.left + m.px(10), side_r.bottom - m.px(10) - card_h, side_r.right - m.px(10), side_r.bottom - m.px(10));
        if bot_r.top > side_r.top + nav.total_height() + m.px(8) {
            ctx.cv.round_box(bot_r, m.radius_card, Some(ctx.tok.bg_card), Some((ctx.tok.warn, 1.2)));
            let mut bc = FlexCol::new(bot_r.inset(m.px(10), m.px(8)), m.px(6));
            ctx.cv.text(t!("Защита на паузе", "Recovery paused", zh: "保护已暂停"), bc.next(m.px(18)), m.font_caption, 650, ctx.tok.warn, TextAlign::Left, false);
            state.bind(5, StudioAction::StartWatchdog);
            draw_button(ctx, 5, bc.next(m.px(28)), t!("Включить защиту", "Enable Recovery", zh: "一键开启保护"), ButtonKind::Primary, true);
        }
    }

    // Divider
    ctx.cv.fill_rect(RectI::new(side_r.right - 1, side_r.top, side_r.right, side_r.bottom), ctx.tok.border_subtle);

    // Right pane: optional GPO banner + compact Live Stage + optional Sub-Tab bar + ScrollViewport
    let main_inner = main_r.inset(m.px(16), m.px(12));
    let mut area = main_inner;

    if state.locked {
        let (lock_r, after) = area.split_top(m.px(32), m.px(8));
        ctx.cv.round_box(lock_r, m.radius_ctrl, Some(winrust_common::style::mix(ctx.tok.bg_card, ctx.tok.warn, 0.16)), Some((ctx.tok.warn, 1.0)));
        ctx.cv.text(
            t!("Изменения заблокированы политикой Windows", "Taskbar editing is locked by Group Policy", zh: "管理员组策略已锁定修改，导出、语言切换与恢复仍可用"),
            lock_r.inset(m.px(10), 0),
            m.font_caption,
            600,
            ctx.tok.ink_primary,
            TextAlign::Left,
            false,
        );
        area = after;
    }

    let stage_h = if state.preview_collapsed {
        m.px(38)
    } else {
        m.px(88)
    };
    let (stage_r, rest_r) = area.split_top(stage_h, m.px(8));
    stage::draw_top_stage(state, ctx, stage_r);
    area = rest_r;

    if let Some((msg, ok)) = state.status_msg.clone() {
        let (banner_r, after_r) = area.split_top(m.px(34), m.px(8));
        let col = if ok { ctx.tok.good } else { ctx.tok.bad };
        ctx.cv.round_box(banner_r, m.radius_ctrl, Some(winrust_common::style::mix(ctx.tok.bg_card, col, 0.16)), Some((col, 1.0)));
        let can_undo = !state.undo_stack.is_empty();
        let right_w = if can_undo { m.px(116) } else { m.px(52) };
        let (txt_r, btn_area) = banner_r.inset(m.px(10), 0).split_right(right_w, m.px(8));
        ctx.cv.text(&msg, txt_r, m.font_caption, 600, ctx.tok.ink_primary, TextAlign::Left, false);
        if can_undo {
            let (undo_r, ok_r) = btn_area.inset(0, m.px(4)).split_left(m.px(58), m.px(6));
            state.bind(32, StudioAction::UndoLast);
            draw_button(ctx, 32, undo_r, t!("Отмена", "Undo", zh: "撤销"), ButtonKind::Secondary, true);
            state.bind(31, StudioAction::DismissStatus);
            draw_button(ctx, 31, ok_r, "OK", ButtonKind::Subtle, true);
        } else {
            state.bind(31, StudioAction::DismissStatus);
            draw_button(ctx, 31, btn_area.inset(0, m.px(4)), "OK", ButtonKind::Subtle, true);
        }
        area = after_r;
    }

    let query = state.search_query.trim().to_lowercase();
    let sub_labels = if query.is_empty() && !state.show_modified_only { tab_sub_labels(state.active_pillar) } else { Vec::new() };
    if !sub_labels.is_empty() {
        let (sub_r, after_r) = area.split_top(m.px(36), m.px(8));
        let cur_sub = state.sub_tabs[state.active_pillar].min(sub_labels.len() - 1);
        let dirty_flags: Vec<bool> = (0..sub_labels.len()).map(|si| changes.iter().any(|e| e.tab == state.active_pillar && e.sub == si)).collect();
        for i in 0..sub_labels.len() {
            state.bind(40 + i as u32, StudioAction::SelectSubTab(i));
        }
        draw_subtab_bar(ctx, 40, sub_r, &sub_labels, cur_sub, &dirty_flags);
        area = after_r;
    }

    let sb_w = m.px(6);
    let (view_r, sb_track) = area.split_right(sb_w, m.px(6));
    state.scroll.view_h = view_r.h().max(1);
    state.scroll_track = sb_track;

    let origin_y = view_r.top - state.scroll.offset;
    let total_h = {
        let mut total = 0;
        let pillar = state.active_pillar;
        let sub = state.sub_tabs[pillar];
        ctx.cv.with_clip(view_r, |cv| {
            let mut sub_ctx = UiCtx {
                cv,
                tok: ctx.tok,
                focus: ctx.focus,
                hover_id: ctx.hover_id,
                pressed_id: ctx.pressed_id,
            };
            let mut col = FlexCol::new(RectI::new(view_r.left, origin_y, view_r.right, origin_y + 10_000), m.gap_section);
            if !query.is_empty() {
                draw_search_results(state, &mut sub_ctx, &mut col, &query);
            } else if state.show_modified_only {
                modified::draw_modified_view(state, &mut sub_ctx, &mut col, &changes);
            } else {
                match pillar {
                    0 => pillar_appearance::draw(state, &mut sub_ctx, &mut col, sub),
                    1 => pillar_layout::draw(state, &mut sub_ctx, &mut col, sub),
                    2 => pillar_modules::draw_nav(state, &mut sub_ctx, &mut col),
                    3 => pillar_modules::draw_widgets(state, &mut sub_ctx, &mut col),
                    4 => pillar_modules::draw_clock(state, &mut sub_ctx, &mut col),
                    5 => pillar_modules::draw_tray(state, &mut sub_ctx, &mut col),
                    6 => pillar_interaction::draw_interaction(state, &mut sub_ctx, &mut col, sub),
                    7 => pillar_interaction::draw_shortcuts(state, &mut sub_ctx, &mut col),
                    _ => pillar_system::draw(state, &mut sub_ctx, &mut col, sub),
                }
            }
            total = col.total_height();
        });
        total
    };

    state.scroll.content_h = total_h;
    if let Some(target_anchor) = state.pending_scroll_anchor.take() {
        if let Some(&(_, abs_top)) = state.anchor_tops.iter().find(|(a, _)| *a == target_anchor) {
            let rel = (abs_top - origin_y).max(0);
            state.scroll.offset = rel.clamp(0, state.scroll.max_offset());
        }
    }
    state.scroll.clamp();
    draw_scrollbar(ctx.cv, ctx.tok, sb_track, state.scroll);

    stage::draw_safety_footer(state, ctx, footer_r);
}

fn draw_search_results(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol, query: &str) {
    let m = ctx.tok.metrics;
    let matches: Vec<_> = search_catalog()
        .into_iter()
        .filter(|(t, kw, _)| t.to_lowercase().contains(query) || kw.to_lowercase().contains(query))
        .collect();
    if matches.is_empty() {
        let r = col.next(m.px(58));
        draw_card_shell(ctx, r, false);
        ctx.cv.text(
            t!("Ничего не найдено", "No matching settings found", zh: "未找到匹配的设置项"),
            r.inset(m.pad_card, 0),
            m.font_body,
            500,
            ctx.tok.ink_secondary,
            TextAlign::Center,
            false,
        );
        return;
    }
    let card_h = m.pad_card * 2 + matches.len() as i32 * (m.row_min_h + m.gap_row) - m.gap_row;
    let card = col.next(card_h);
    draw_card_shell(ctx, card, false);
    let mut rows = FlexCol::new(card.inset(m.pad_card, m.pad_card), m.gap_row);
    for (idx, (title, _keywords, anchor)) in matches.into_iter().enumerate() {
        let id = 100 + idx as u32;
        let row_r = rows.next(m.row_min_h);
        state.bind(id, StudioAction::JumpAnchor(anchor));
        let (lbl_r, btn_r) = row_r.split_right(m.px(80), m.px(8));
        ctx.cv.text(title, lbl_r, m.font_body, 600, ctx.tok.ink_primary, TextAlign::Left, false);
        draw_button(ctx, id, btn_r.inset(0, m.px(4)), t!("Открыть", "Open", zh: "前往"), ButtonKind::Secondary, true);
    }
}

pub(super) fn draw_card_block(
    ctx: &mut UiCtx<'_>,
    col: &mut FlexCol,
    highlighted: bool,
    header: (char, &str, Option<(&str, u32)>),
    row_heights: &[i32],
    draw_rows: impl FnOnce(&mut UiCtx<'_>, &mut FlexCol),
) -> RectI {
    let m = ctx.tok.metrics;
    let hdr_h = m.px(24);
    let rows_sum: i32 = row_heights.iter().sum::<i32>() + (row_heights.len().saturating_sub(1) as i32) * m.gap_row;
    let total_h = m.pad_card * 2 + hdr_h + m.gap_row + rows_sum;
    let card = col.next(total_h);
    draw_card_shell(ctx, card, highlighted);
    let mut inner = FlexCol::new(card.inset(m.pad_card, m.pad_card), m.gap_row);
    let hr = inner.next(hdr_h);
    winrust_ui::widgets::draw_section_header(ctx, hr, header.0, header.1, header.2);
    draw_rows(ctx, &mut inner);
    card
}

/// Converts a `COLORREF` to a readable `#RRGGBB` label for color-picker buttons.
pub(super) fn hex_rgb(c: u32) -> String {
    format!("#{:02X}{:02X}{:02X}", c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF)
}
