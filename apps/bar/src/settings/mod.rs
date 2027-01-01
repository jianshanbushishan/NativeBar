//! NativeBar Studio — Compact 6-Tab Settings Window built on `nativebar-ui`.
//!
//! Flat 6-tab navigation (0 sub-tabs, no embedded live preview), progressive disclosure drawers,
//! independent opacity sliders for the taskbar, Start, Calendar, Notes panel and desktop notes,
//! unified Location driving both AutoDark Sunrise/Sunset and Start Menu Weather, and undo support.
//! Preserves `CLASS = "NativeBarStudio"` so fullscreen detection never misclassifies Studio.

use super::*;
use std::collections::HashMap;
use nativebar_common::{
    autodark::{AutoDarkMode, ScheduleKind},
    ipc::{self, StudioAnchor},
    profile::{Applied, ConfigPatch, TrayRule},
    shortcuts::{self, Action as ScAction},
    style::{AutoHide, Corners, Side, Style},
};
use nativebar_ui::{
    FocusTree, RectI, ScrollViewport, SpringBank, TextAlign, Tokens,
    layout::FlexCol,
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_card_shell, draw_progress_bar, draw_scrollbar,
        draw_search_input, draw_sidebar_tab_badge,
    },
};

pub(crate) const ICON_RES: u16 = 2;
const CLASS: &str = "NativeBarStudio";

pub(super) const SLIDER_BAR: u32 = 1011;
pub(super) const SLIDER_START: u32 = 1021;
pub(super) const SLIDER_CAL: u32 = 1031;
pub(super) const SLIDER_NOTES: u32 = 1041;
pub(super) const SLIDER_DESKTOP_NOTES: u32 = 1051;

fn slider_option(id: u32) -> Option<Opt> {
    match id {
        SLIDER_START => Some(Opt::StartOpacity),
        SLIDER_CAL => Some(Opt::CalOpacity),
        SLIDER_NOTES => Some(Opt::NotesOpacity),
        SLIDER_DESKTOP_NOTES => Some(Opt::DesktopNotesOpacity),
        _ => None,
    }
}

pub(crate) mod clock_format;
mod actions;
mod dialogs;
mod draft;
mod frame;
mod modified;
mod pillar_appearance;
mod pillar_interaction;
mod pillar_layout;
mod pillar_modules;
mod pillar_system;
mod reset;
mod save;
mod stage;
mod view;
mod windows_modes;
mod wnd;
#[cfg(test)]
mod tests;

pub(crate) use dialogs::ask_color;
pub(crate) use save::{READY as SAVE_READY, TIMER as SAVE_TIMER, apply as apply_settings};
pub(crate) use wnd::{
    bar_settings, can_release_frames, defer_trial_stop, finish_save, has_window, hide_bar_pomo, invalidate, is_hwnd,
    is_open, open_studio_at, refresh_live, saving, tray_changed,
};

pub(crate) fn style_name(s: Style) -> &'static str {
    s.title()
}

pub(crate) fn side_name(s: Side) -> &'static str {
    match s {
        Side::Bottom => t!("Bottom", "底部"),
        Side::Top => t!("Top", "顶部"),
        Side::Left => t!("Left", "左侧"),
        Side::Right => t!("Right", "右侧"),
    }
}

pub(crate) fn size_name(n: u8) -> &'static str {
    match n {
        3 => t!("XS", "极小"),
        0 => t!("Small", "小"),
        2 => t!("Large", "大"),
        _ => t!("Normal", "标准"),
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

#[cfg(test)]
pub(super) use nativebar_common::profile::bar_options::opt_name;

pub(super) const TAB_COUNT: usize = 6;

pub(super) fn tab_meta(idx: usize) -> (char, &'static str) {
    match idx {
        0 => ('\u{E790}', t!("Appearance", "外观与半透")),
        1 => ('\u{E90C}', t!("Layout", "位置与布局")),
        2 => ('\u{E8A9}', t!("Start & Clock", "开始与时钟")),
        3 => ('\u{E712}', t!("System Tray", "系统托盘")),
        4 => ('\u{E92E}', t!("Shortcuts", "快捷键")),
        _ => ('\u{E713}', t!("System", "习惯与系统")),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ActiveInput {
    None,
    GlobalSearch,
    TraySearch,
    ShortcutSearch,
    LocationInput,
}

#[derive(Clone, Debug)]
pub(super) enum StudioAction {
    SelectPillar(usize),
    JumpAnchor(StudioAnchor),
    ToggleModifiedOnly,
    RevertModified(&'static str),
    ToggleExpand(u8),
    FocusSearch,
    ClearSearch,
    FocusTraySearch,
    ClearTraySearch,
    FocusShortcutSearch,
    ClearShortcutSearch,
    FocusLocationInput,
    ClearLocationInput,
    SubmitLocationInput,
    UndoLast,
    SetGlassPreset(u8, u8, u8),
    SetOpacity(u32, u8),
    StepOpacity(i16),
    StepFlyoutOpacity(Opt, i16),
    SetAutoDarkMode(AutoDarkMode),
    SetScheduleKind(ScheduleKind),
    CycleDayStyle,
    CycleNightStyle,
    StepLightMins(i16),
    StepDarkMins(i16),
    ToggleAutoDarkOverride,
    ToggleSyncGlobalApps,
    SetStyle(Style),
    ApplyColorPreset(usize),
    ToggleQuickLightDark,
    SetCorners(Corners),
    PickColor(usize),
    ResetColors,
    FixColorContrast,
    SetSide(Side),
    ToggleFloating,
    SetAutoHide(AutoHide),
    SetBarSize(u8),
    SetMonitor(String),
    ToggleSecondBars,
    SetAlignLeft(bool),
    ToggleStartLeft,
    SetStartGrid(u8, u8),
    SetStartPinCols(u8),
    SetStartPinRows(u8),
    ToggleCustomStartGrid,
    ToggleStartWidget(u8),
    ToggleStartPowerBit(u8),
    SetClockHour(u8),
    ToggleClockSeconds,
    ToggleClockWeekday,
    ToggleTrayAll,
    SetTrayFilter(u8),
    CollapseAllTrayToOverflow,
    SetTrayRule(String, TrayRule),
    SetShortcutGroup(u8),
    RecordShortcut(ScAction),
    ResetShortcut(ScAction),
    ResetAllShortcuts,
    ResolveShortcutConflict(ScAction, ScAction, bool),
    ToggleOpt(Opt),
    SetOpt(Opt, u32),
    SetLocation(usize),
    SetCustomLocation(String, i32, i32),
    SetCustomFont(String),
    SetLang(i18n::Lang),
    ToggleRunAsAdmin,
    SetWindowsMode(crate::modes::Mode, bool),
    StartWatchdog,
    LaunchInstaller,
    PauseAndRestore,
    ResetAll,
    DismissStatus,
    RetrySave,
    DiscardSave,
}

/// Complete encapsulated mutable state for the NativeBar Studio window (ADR-0002).
pub(super) struct StudioState {
    pub(super) hwnd: HWND,
    pub(super) was_iconic: bool,
    pub(super) dpi_scale: f32,
    pub(super) active_pillar: usize,
    pub(super) show_modified_only: bool,
    pub(super) expand_appearance: bool,
    pub(super) expand_layout: bool,
    pub(super) expand_start: bool,
    pub(super) expand_system: bool,
    pub(super) custom_start_grid: bool,
    pub(super) tray_filter: u8,
    pub(super) tray_search: String,
    pub(super) shortcut_group: u8,
    pub(super) shortcut_search: String,
    pub(super) location_input: String,
    login_task: pillar_system::LoginTask,
    modes: crate::modes::Snapshot,
    system_polling: bool,
    mode_tip: Option<windows_modes::Tip>,
    pending_save: Option<save::Pending>,
    model: Option<view::StudioViewModel>,
    frame: Option<frame::WindowFrame>,
    layout: Option<frame::StudioLayout>,
    tray_pending: bool,
    tray_bases: HashMap<String, u32>,
    next_tray_base: u32,
    pub(super) undo_stack: Vec<ConfigPatch>,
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
    pub(super) dragging_slider: Option<(u32, RectI)>,
    pub(super) drag_slider: Option<(u32, u8)>,
    flyout_preview: Option<(Opt, u32)>,
    pub(super) dragging_scroll: Option<(i32, i32)>,
    pub(super) actions: HashMap<u32, StudioAction>,
    pub(super) locked: bool,
    pub(super) pending_scroll_anchor: Option<StudioAnchor>,
    pub(super) anchor_tops: Vec<(StudioAnchor, i32)>,
}

impl Default for StudioState {
    fn default() -> Self {
        Self { model: Some(view::StudioViewModel::capture(1.0)), ..Self::closed() }
    }
}

impl StudioState {
    fn view(&self) -> &view::StudioViewModel {
        self.model.as_ref().expect("only an open Studio can paint")
    }

    fn closed() -> Self {
        Self {
            hwnd: null_mut(),
            was_iconic: false,
            dpi_scale: 1.0,
            active_pillar: 0,
            show_modified_only: false,
            expand_appearance: false,
            expand_layout: false,
            expand_start: false,
            expand_system: false,
            custom_start_grid: false,
            tray_filter: 0,
            tray_search: String::new(),
            shortcut_group: 0,
            shortcut_search: String::new(),
            location_input: String::new(),
            login_task: pillar_system::LoginTask::default(),
            modes: crate::modes::Snapshot::default(),
            system_polling: false,
            mode_tip: None,
            pending_save: None,
            model: None,
            frame: None,
            layout: None,
            tray_pending: false,
            tray_bases: HashMap::new(),
            next_tray_base: 0x10000,
            undo_stack: Vec::new(),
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
            dragging_slider: None,
            drag_slider: None,
            flyout_preview: None,
            dragging_scroll: None,
            actions: HashMap::new(),
            locked: false,
            pending_scroll_anchor: None,
            anchor_tops: Vec::new(),
        }
    }

    fn can_start_watchdog(&self) -> bool {
        !self.modes.busy() && self.view().live.remaining.is_none()
    }

    fn bind_watchdog(&mut self, id: u32) -> bool {
        let enabled = self.can_start_watchdog();
        if enabled { self.bind(id, StudioAction::StartWatchdog); }
        enabled
    }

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
        self.springs.track(id, if on { 1.0 } else { 0.0 }, nativebar_ui::SpringSpec::SNAPPY)
    }

    fn push_undo(&mut self, patch: ConfigPatch) {
        if patch.is_empty() { return; }
        self.undo_stack.push(patch);
        if self.undo_stack.len() > 12 {
            self.undo_stack.remove(0);
        }
    }
}

pub(super) fn shortcut_group_of(act: ScAction) -> u8 {
    match act {
        ScAction::BarToggle | ScAction::BarHdr | ScAction::BarNotes => 2,
        ScAction::Desktop1 | ScAction::Desktop2 | ScAction::Desktop3 | ScAction::DesktopPrev => 3,
        _ => 1,
    }
}

fn search_catalog() -> Vec<(&'static str, &'static str, StudioAnchor)> {
    vec![
        (t!("Taskbar, Start & Calendar Opacity", "任务栏、开始菜单与日历半透明"), "opacity glass translucent 半透 透明 不透明度 开始菜单 日历", StudioAnchor::Appearance),
        (t!("Notes Panel & Desktop Notes Opacity", "便笺弹窗与桌面便利贴不透明度"), "opacity translucent sticky notes desktop panel 便笺 便签 弹窗 桌面便利贴 透明度", StudioAnchor::Appearance),
        (t!("Theme, AutoDark & Colors", "主题配色与日出日落深浅切换"), "autodark theme color corners indicator 主题 配色 自动 深色 浅色 圆角 指示条", StudioAnchor::AutoDark),
        (t!("Edge, Floating Dock & Auto-Hide", "停靠边缘、对齐、悬浮与自动隐藏"), "side dock floating autohide spacing height align 顶部 底部 左侧 右侧 悬浮 高度 间距 对齐", StudioAnchor::Layout),
        (t!("Multi-Monitor Setup", "多显示器与副屏任务栏"), "monitor multi secondary 多屏 副屏 主显示器", StudioAnchor::MultiMonitor),
        (t!("Start Menu & Bento Cards", "开始菜单网格、Bento 卡片与电源"), "start bento weather poetry pomo todo media note power logo 开始 卡片 天气 诗词 番茄 待办 电源", StudioAnchor::Modules),
        (t!("Clock, Calendar & Task View", "时钟、便笺、番茄钟与导航"), "clock seconds weekday lunar notifications taskview notes sticky pomodoro 时钟 秒数 星期 农历 节气 通知 任务视图 便笺 便利贴 番茄钟", StudioAnchor::ClockFormat),
        (t!("System Tray Icons", "系统托盘图标管理"), "tray overflow drawer hide 托盘 常驻 抽屉 隐藏", StudioAnchor::TrayManager),
        (t!("Keyboard Shortcuts", "快捷键录制与冲突处理"), "hotkey shortcut conflict 快捷键 录制 冲突 互换", StudioAnchor::Shortcuts),
        (t!("Window & Mouse Habits", "窗口分组与鼠标滚轮/中键"), "combine wheel middle click group 合并 滚轮 亮度 音量 中键 分组", StudioAnchor::Interaction),
        (t!("Location, Language, Font & Reset", "所在位置、中英语言、字体与出厂重置"), "location city sunrise sunset weather lang chinese english font admin reset 位置 城市 日出 日落 天气 语言 中文 英文 字体 管理员 重置", StudioAnchor::SystemSafety),
    ]
}

pub(super) fn window_title() -> &'static str {
    t!("Taskbar Settings", "任务栏设置")
}

/// Pure scene renderer shared between live `WM_PAINT` and headless `nativebar_ui::headless::audit_scene`.
pub(super) fn render_studio(state: &mut StudioState, ctx: &mut UiCtx<'_>) {
    ctx.cv.set_font_faces(state.view().faces);
    i18n::with_language(state.view().lang, || render_frame(state, ctx));
}

fn render_frame(state: &mut StudioState, ctx: &mut UiCtx<'_>) {
    let ok = ctx.cv.paint_batch(|cv| {
        cv.fill_rect(cv.bounds(), ctx.tok.bg_window);
        let mut pass = UiCtx {
            cv, tok: ctx.tok, focus: ctx.focus, hover_id: ctx.hover_id, pressed_id: ctx.pressed_id,
        };
        draw_contents(state, &mut pass);
    });
    if !ok {
        ctx.focus.begin_frame();
        ctx.cv.fill_rect(ctx.cv.bounds(), ctx.tok.bg_window);
        draw_contents(state, ctx);
    }
}

fn draw_contents(state: &mut StudioState, ctx: &mut UiCtx<'_>) {
    state.actions.clear();
    state.anchor_tops.clear();

    let m = ctx.tok.metrics;
    let query = state.search_query.trim().to_lowercase();
    let layout = state.layout(ctx.cv.bounds(), m);
    let side_r = layout.sidebar;

    ctx.cv.fill_rect(side_r, ctx.tok.bg_sidebar);
    let mut nav = FlexCol::new(side_r.inset(m.px(10), m.px(10)), m.px(4));
    let search_r = nav.next(m.px(32));
    state.bind(1, StudioAction::FocusSearch);
    state.bind(2, StudioAction::ClearSearch);
    draw_search_input(
        ctx,
        1,
        Some(2),
        search_r,
        &state.search_query,
        t!("Search… (Ctrl+K)", "搜索设置…"),
        state.active_input == ActiveInput::GlobalSearch,
    );

    let changes = state.view().changes.clone();
    let mod_count = changes.len();
    if mod_count > 0 || state.show_modified_only {
        let mr = nav.next(m.px(28));
        state.bind(3, StudioAction::ToggleModifiedOnly);
        let mlbl = tf!("Modified ({mod_count})", "已修改 ({mod_count})");
        draw_button(ctx, 3, mr, &mlbl, if state.show_modified_only { ButtonKind::Primary } else { ButtonKind::Secondary }, true);
    }
    nav.skip(m.px(4));

    let tray_count_label = state.view().tray.rows.len().to_string();
    let has_sc_conflict = state.view().conflict;
    for idx in 0..TAB_COUNT {
        let (glyph, label) = tab_meta(idx);
        let tab_r = nav.next(m.px(32));
        let tab_id = 10 + idx as u32;
        let badge = if idx == 3 {
            Some((tray_count_label.as_str(), ctx.tok.ink_secondary))
        } else if idx == 4 && has_sc_conflict {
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

    // Sidebar bottom version & build-time metadata + optional trial / watchdog recovery card above it
    let nav_bottom = side_r.top + m.px(10) + nav.total_height();
    let meta_h = m.px(50);
    let meta_r = RectI::new(
        side_r.left + m.px(10),
        side_r.bottom - m.px(10) - meta_h,
        side_r.right - m.px(10),
        side_r.bottom - m.px(10),
    );
    let mut cards_bottom = side_r.bottom - m.px(10);
    if meta_r.top > nav_bottom + m.px(6) {
        draw_sidebar_version_meta(ctx, meta_r);
        cards_bottom = meta_r.top - m.px(8);
    }

    if let Some(rem) = state.view().live.remaining {
        let card_h = m.px(78);
        let bot_r = RectI::new(side_r.left + m.px(10), cards_bottom - card_h, side_r.right - m.px(10), cards_bottom);
        if bot_r.top > nav_bottom + m.px(8) {
            draw_card_shell(ctx, bot_r, false);
            let mut bc = FlexCol::new(bot_r.inset(m.px(10), m.px(8)), m.px(5));
            let msg = tf!("Trial {:02}:{:02}", "试用 {:02}:{:02}", rem / 60, rem % 60);
            ctx.cv.text(&msg, bc.next(m.px(18)), m.font_caption, 650, ctx.tok.warn, TextAlign::Left, false);
            draw_progress_bar(ctx, bc.next(m.px(6)), rem as f32 / 900.0, ctx.tok.warn);
            state.bind(4, StudioAction::LaunchInstaller);
            draw_button(ctx, 4, bc.next(m.px(28)), t!("Install Full", "正式安装"), ButtonKind::Primary, true);
        }
    } else if !state.view().live.alive {
        let card_h = m.px(64);
        let bot_r = RectI::new(side_r.left + m.px(10), cards_bottom - card_h, side_r.right - m.px(10), cards_bottom);
        if bot_r.top > nav_bottom + m.px(8) {
            ctx.cv.round_box(bot_r, m.radius_card, Some(ctx.tok.bg_card), Some((ctx.tok.warn, 1.2)));
            let mut bc = FlexCol::new(bot_r.inset(m.px(10), m.px(8)), m.px(6));
            ctx.cv.text(t!("Recovery paused", "保护已暂停"), bc.next(m.px(18)), m.font_caption, 650, ctx.tok.warn, TextAlign::Left, false);
            let enabled = state.bind_watchdog(5);
            draw_button(ctx, 5, bc.next(m.px(26)), t!("Enable", "开启保护"), ButtonKind::Primary, enabled);
        }
    }

    ctx.cv.fill_rect(RectI::new(side_r.right - 1, side_r.top, side_r.right, side_r.bottom), ctx.tok.border_subtle);

    if let Some(lock_r) = layout.policy {
        ctx.cv.round_box(lock_r, m.radius_ctrl, Some(nativebar_common::style::mix(ctx.tok.bg_card, ctx.tok.warn, 0.16)), Some((ctx.tok.warn, 1.0)));
        ctx.cv.text(
            t!("Taskbar editing is locked by Group Policy", "组策略已锁定任务栏修改，语言切换与恢复仍可用"),
            lock_r.inset(m.px(10), 0),
            m.font_caption,
            600,
            ctx.tok.ink_primary,
            TextAlign::Left,
            false,
        );
    }

    if let (Some((msg, ok)), Some(banner_r)) = (state.status_msg.clone(), layout.banner) {
        let col = if ok { ctx.tok.good } else { ctx.tok.bad };
        ctx.cv.round_box(banner_r, m.radius_ctrl, Some(nativebar_common::style::mix(ctx.tok.bg_card, col, 0.16)), Some((col, 1.0)));
        let can_undo = !state.undo_stack.is_empty() && state.pending_save.is_none();
        let retry = state.failed_save();
        let right_w = if retry { m.px(155) } else if can_undo { m.px(116) } else { m.px(52) };
        let (txt_r, btn_area) = banner_r.inset(m.px(10), 0).split_right(right_w, m.px(8));
        ctx.cv.text(&msg, txt_r, m.font_caption, 600, ctx.tok.ink_primary, TextAlign::Left, false);
        if retry {
            let (retry_r, discard_r) = btn_area.inset(0, m.px(4)).split_left(m.px(72), m.px(6));
            state.bind(34, StudioAction::RetrySave);
            state.bind(35, StudioAction::DiscardSave);
            draw_button(ctx, 34, retry_r, t!("Retry", "重试"), ButtonKind::Primary, true);
            draw_button(ctx, 35, discard_r, t!("Discard", "放弃草稿"), ButtonKind::Danger, true);
        } else if can_undo {
            let (undo_r, ok_r) = btn_area.inset(0, m.px(4)).split_left(m.px(58), m.px(6));
            state.bind(32, StudioAction::UndoLast);
            draw_button(ctx, 32, undo_r, t!("Undo", "撤销"), ButtonKind::Secondary, true);
            state.bind(31, StudioAction::DismissStatus);
            draw_button(ctx, 31, ok_r, "OK", ButtonKind::Subtle, true);
        } else {
            state.bind(31, StudioAction::DismissStatus);
            draw_button(ctx, 31, btn_area.inset(0, m.px(4)), "OK", ButtonKind::Subtle, true);
        }
    }

    let (view_r, sb_track) = (layout.viewport, layout.scrollbar);
    state.scroll.view_h = view_r.h().max(1);

    let origin_y = view_r.top - state.scroll.offset;
    let total_h = {
        let mut total = 0;
        let pillar = state.active_pillar;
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
                    0 => pillar_appearance::draw(state, &mut sub_ctx, &mut col),
                    1 => pillar_layout::draw(state, &mut sub_ctx, &mut col),
                    2 => pillar_modules::draw_start_and_clock(state, &mut sub_ctx, &mut col),
                    3 => pillar_modules::draw_tray(state, &mut sub_ctx, &mut col),
                    4 => pillar_interaction::draw_shortcuts(state, &mut sub_ctx, &mut col),
                    _ => pillar_system::draw(state, &mut sub_ctx, &mut col),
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

    stage::draw_safety_footer(state, ctx, layout.footer);
    let lang = state.view().lang;
    if let Some(tip) = &mut state.mode_tip { tip.draw(ctx, view_r, lang); }
}

fn draw_search_results(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol, query: &str) {
    let m = ctx.tok.metrics;
    let matches: Vec<_> = search_catalog()
        .into_iter()
        .map(|(label, keywords, anchor)| (label, keywords, StudioAction::JumpAnchor(anchor)))
        .chain([(
            windows_modes::title(state.view().lang),
            "lite mode explorer widgets search preload simplify the native start menu recommendations recent items recently added apps personalized tips \
             native file explorer this pc recent files frequent folders cloud suggestions preview pane details pane \
             shellappruntime suppress windows start and search 抑制原生开始菜单和搜索 \
             登录 精简模式 文件资源管理器 搜索 小组件 预加载 还原 原生开始菜单减负 推荐 最近项目 最近添加的应用 个性化提示 \
             原生资源管理器减负 此电脑 最近文件 常用文件夹 云端推荐 预览窗格 详细信息窗格",
            StudioAction::SelectPillar(5),
        )])
        .filter(|(t, kw, _)| t.to_lowercase().contains(query) || kw.to_lowercase().contains(query))
        .collect();
    if matches.is_empty() {
        let r = col.next(m.px(58));
        draw_card_shell(ctx, r, false);
        ctx.cv.text(
            t!("No matching settings found", "未找到匹配的设置项"),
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
    for (idx, (title, _keywords, action)) in matches.into_iter().enumerate() {
        let id = 100 + idx as u32;
        let row_r = rows.next(m.row_min_h);
        state.bind(id, action);
        let (lbl_r, btn_r) = row_r.split_right(m.px(80), m.px(8));
        ctx.cv.text(title, lbl_r, m.font_body, 600, ctx.tok.ink_primary, TextAlign::Left, false);
        draw_button(ctx, id, btn_r.inset(0, m.px(4)), t!("Open", "前往"), ButtonKind::Secondary, true);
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
    nativebar_ui::widgets::draw_section_header(ctx, hr, header.0, header.1, header.2);
    draw_rows(ctx, &mut inner);
    card
}

/// Compact sidebar version badge and build-time card with clear typographic hierarchy.
fn draw_sidebar_version_meta(ctx: &mut UiCtx<'_>, r: RectI) {
    let m = ctx.tok.metrics;
    let card_bg = if ctx.tok.high_contrast {
        ctx.tok.bg_card
    } else {
        nativebar_common::style::mix(ctx.tok.bg_sidebar, ctx.tok.bg_card, 0.72)
    };
    ctx.cv.round_box(r, m.radius_ctrl, Some(card_bg), Some((ctx.tok.border_subtle, 1.0)));

    let inner = r.inset(m.px(9), m.px(7));
    let mut mc = FlexCol::new(inner, m.px(4));
    let title_font = ((m.font_caption as f32) * 0.94).round().max(10.0) as i32;
    let meta_font = ((m.font_caption as f32) * 0.84).round().max(10.0) as i32;

    let row1 = mc.next(m.px(18));
    let ver = env!("NATIVEBAR_VERSION");
    let (vw, _) = ctx.cv.measure(ver, meta_font, 650, 0, false);
    let pill_w = (vw + m.px(10)).min(inner.w() / 2);
    let pill_h = m.px(16).min(row1.h());
    let (name_r, raw_pill) = row1.split_right(pill_w, m.px(4));
    let pill_r = RectI::from_xywh(raw_pill.left, row1.top + (row1.h() - pill_h) / 2, pill_w, pill_h);
    let pill_bg = if ctx.tok.high_contrast {
        ctx.tok.accent_soft
    } else {
        nativebar_common::style::mix(card_bg, ctx.tok.accent, if ctx.tok.is_light { 0.14 } else { 0.22 })
    };
    let pill_fg = nativebar_ui::ensure_contrast(ctx.tok.accent, pill_bg, 4.6);
    ctx.cv.round_box(pill_r, m.radius_pill, Some(pill_bg), None);
    ctx.cv.text(ver, pill_r, meta_font, 650, pill_fg, TextAlign::Center, false);
    ctx.cv.text("NativeBar", name_r, title_font, 600, ctx.tok.ink_primary, TextAlign::Left, false);

    let row2 = mc.next(m.px(14));
    let build_lbl = t!("Built", "构建");
    let build_time = env!("NATIVEBAR_BUILD_TIME");
    let (lw, _) = ctx.cv.measure(build_lbl, meta_font, 450, 0, false);
    let (tw, _) = ctx.cv.measure(build_time, meta_font, 450, 0, false);
    if lw + m.px(4) + tw <= row2.w() {
        let (lbl_r, time_r) = row2.split_right(tw, m.px(4));
        ctx.cv.text(build_lbl, lbl_r, meta_font, 450, ctx.tok.ink_secondary, TextAlign::Left, false);
        ctx.cv.text(build_time, time_r, meta_font, 450, ctx.tok.ink_secondary, TextAlign::Right, false);
    } else {
        let (icon_r, time_r) = row2.split_left(m.px(12), m.px(3));
        ctx.cv.glyph('\u{E823}', icon_r, meta_font, ctx.tok.ink_secondary);
        ctx.cv.text(build_time, time_r, meta_font, 450, ctx.tok.ink_secondary, TextAlign::Left, false);
    }
}

/// Converts a `COLORREF` to a readable `#RRGGBB` label for color-picker buttons.
pub(super) fn hex_rgb(c: u32) -> String {
    format!("#{:02X}{:02X}{:02X}", c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF)
}

#[cfg(test)]
pub(crate) fn render_studio_png(style: Style, scale: f32, pillar: usize, lang: i18n::Lang) -> Vec<u8> {
    i18n::with_language(lang, || {
        let tok = Tokens::for_style(style, false, scale, 100);
        let w = (780.0 * scale).round() as i32;
        let h = (520.0 * scale).round() as i32;
        let mut state = StudioState { dpi_scale: scale, active_pillar: pillar, ..StudioState::default() };
        let view = state.model.as_mut().unwrap();
        view.lang = lang;
        view.tokens = tok;
        view.live.alive = true;
        view.live.memory = nativebar_common::proc::WorkingSet { total_mib: 57.8, private_mib: Some(6.8) };
        let frame = nativebar_ui::render_offscreen(&tok, w, h, None, None, |ctx| {
            render_studio(&mut state, ctx);
        });
        frame.to_png()
    })
}
