//! WinRust Studio — 5-Pillar Visual Settings Workbench built on `winrust-ui`.
//!
//! Replaces the legacy 10-section text list and eliminates all external text-editor delegates.
//! Preserves `CLASS = "WinRustBarSettings"` so fullscreen detection and idle dimming never misclassify
//! the Studio window.

use super::*;
use std::collections::HashMap;
use winrust_common::{
    autodark::{AutoDarkMode, ScheduleKind},
    ipc::StudioAnchor,
    profile::{TrayRule, WorkspacePreset},
    shortcuts::Action as ScAction,
    style::{AutoHide, Corners, Side, Style},
};
use winrust_ui::{
    FocusTree, RectI, ScrollViewport, SpringBank, Tokens,
    layout::FlexCol,
    widgets::{UiCtx, draw_button, draw_card_shell, draw_scrollbar, draw_search_input, draw_sidebar_tab, ButtonKind},
    TextAlign,
};

const CLASS: &str = "WinRustBarSettings";

pub(crate) mod clock_format;
mod actions;
mod dialogs;
mod pillar_appearance;
mod pillar_interaction;
mod pillar_layout;
mod pillar_modules;
mod pillar_system;
mod preferences;
mod reset;
mod stage;
mod wnd;
#[cfg(test)]
mod tests;

pub(crate) use dialogs::{ask_color, pick_file};
pub(crate) use wnd::{bar_settings, invalidate, is_open, open_studio_at};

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

pub(super) fn opt_name(o: Opt) -> &'static str {
    match o {
        Opt::CompactStats => "CompactStats",
        Opt::CpuWidget => "CpuWidget",
        Opt::DimIdle => "DimIdle",
        Opt::FitContent => "FitContent",
        Opt::FlatBar => "FlatBar",
        Opt::GpuWidget => "GpuWidget",
        Opt::IndicatorStyle => "IndicatorStyle",
        Opt::MemWidget => "MemWidget",
        Opt::NetWidget => "NetWidget",
        Opt::NeverCombine => "NeverCombine",
        Opt::NoSearch => "NoSearch",
        Opt::Spacing => "Spacing",
        _ => "",
    }
}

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

pub(super) fn apply_bar_opts(pairs: &[(String, u32)]) {
    // Reset preset-controlled options first so switching presets leaves no stale flags behind.
    for &(o, _) in &crate::OPTS {
        if !opt_name(o).is_empty() {
            crate::set_opt(o, 0);
        }
    }
    for (k, v) in pairs {
        if let Some(&(o, _)) = crate::OPTS.iter().find(|&&(opt, _)| opt_name(opt) == k) {
            crate::set_opt(o, *v);
        }
    }
    crate::widgets::poll();
}

pub(super) fn pillar_meta(idx: usize) -> (char, &'static str) {
    match idx {
        0 => ('\u{E790}', t!("Внешний вид и AutoDark", "Appearance", zh: "外观与 AutoDark", tw: "外觀與 AutoDark", ja: "外観と AutoDark")),
        1 => ('\u{E740}', t!("Макет и экраны", "Layout & Screens", zh: "布局与多屏", tw: "版面與多螢幕", ja: "レイアウト")),
        2 => ('\u{E8A9}', t!("Модули, трей и часы", "Modules & Tray", zh: "模块、托盘与时钟", tw: "模組、系統匣與時鐘", ja: "モジュールとトレイ")),
        3 => ('\u{E765}', t!("Ввод и клавиши", "Input & Keys", zh: "交互与快捷键", tw: "互動與快捷鍵", ja: "操作とキー")),
        _ => ('\u{E713}', t!("Система и защита", "System & Safety", zh: "系统、无障碍与安全", tw: "系統、無障礙與安全", ja: "システムと保護")),
    }
}

#[derive(Clone, Debug)]
pub(super) enum StudioAction {
    SelectPillar(usize),
    JumpAnchor(StudioAnchor),
    FocusSearch,
    ClearSearch,
    ApplyPreset(WorkspacePreset),
    ExportProfile,
    ImportProfile,
    CopyShareCode,
    PasteShareCode,
    SetAutoDarkMode(AutoDarkMode),
    SetScheduleKind(ScheduleKind),
    CycleDayStyle,
    CycleNightStyle,
    StepLightMins(i16),
    StepDarkMins(i16),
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
    SetSide(Side),
    ToggleFloating,
    SetAutoHide(AutoHide),
    SetHideDelay(u32),
    SetHideSlide(u32),
    SetBarSize(u8),
    SetIconSize(u8),
    SetMonitor(String),
    ToggleSecondBars,
    ToggleAltTabMon,
    SetAlignLeft(bool),
    ToggleStartLeft,
    ToggleTrayAll,
    ToggleStartPowerBit(u8),
    SetTrayRule(String, TrayRule),
    SetClockHour(u8),
    SetClockDate(u8),
    ToggleClockSeconds,
    ToggleClockWeekday,
    ToggleClockDateFirst,
    ToggleClockInline,
    TogglePref(&'static str, bool),
    RecordShortcut(ScAction),
    ResetShortcut(ScAction),
    ToggleBarMenuItem(crate::barmenu::Item),
    ShiftBarMenuItem(crate::barmenu::Item, bool),
    ResetBarMenu,
    SetCustomFont(String),
    SetLang(i18n::Lang),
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
    pub(super) anchor_highlight: Option<StudioAnchor>,
    pub(super) search_query: String,
    pub(super) search_focused: bool,
    pub(super) scroll: ScrollViewport,
    pub(super) focus: FocusTree,
    pub(super) springs: SpringBank<u32>,
    pub(super) hover_id: Option<u32>,
    pub(super) pressed_id: Option<u32>,
    pub(super) recording_action: Option<ScAction>,
    pub(super) armed_confirm: Option<u32>,
    pub(super) status_msg: Option<(String, bool)>,
    pub(super) slider_tracks: Vec<(u32, RectI)>,
    pub(super) dragging_slider: Option<(u32, RectI)>,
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
            anchor_highlight: None,
            search_query: String::new(),
            search_focused: false,
            scroll: ScrollViewport::default(),
            focus: FocusTree::new(),
            springs: SpringBank::new(),
            hover_id: None,
            pressed_id: None,
            recording_action: None,
            armed_confirm: None,
            status_msg: None,
            slider_tracks: Vec::new(),
            dragging_slider: None,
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
}

fn search_catalog() -> Vec<(&'static str, &'static str, StudioAnchor)> {
    vec![
        ("Presets & Profiles", "工作区预设 .wrprofile share code", StudioAnchor::Appearance),
        ("AutoDark Mode", "自动深浅色 fixed follow windows schedule sunrise sunset", StudioAnchor::AutoDark),
        ("Bar Opacity & Colors", "透明度 配色 圆角 扁平 OLED dim", StudioAnchor::Appearance),
        ("Docking & Floating", "四边停靠 悬浮 自适应 自动隐藏 autohide", StudioAnchor::Layout),
        ("Multi-Monitor", "多显示器 副屏 任务栏 Alt+Tab", StudioAnchor::MultiMonitor),
        ("Start Menu & Navigation", "开始菜单 搜索 任务视图 回收站 居中", StudioAnchor::Modules),
        ("Hardware Telemetry", "CPU RAM GPU 网速 遥测 波形图", StudioAnchor::Telemetry),
        ("System Tray Manager", "托盘 图标 常驻 抽屉 隐藏 tray rules", StudioAnchor::TrayManager),
        ("Clock & Calendar Format", "时钟 日期 秒数 星期 单行 日历", StudioAnchor::ClockFormat),
        ("Window & Pointer Behavior", "合并 中键 滚轮 亮度 预览 F1", StudioAnchor::Interaction),
        ("Keyboard Shortcuts", "快捷键 录制 冲突 hotkey recorder", StudioAnchor::Shortcuts),
        ("Accessibility & Watchdog", "无障碍 高对比度 字体 语言 ReShell 恢复", StudioAnchor::SystemSafety),
    ]
}

/// Pure scene renderer shared between live `WM_PAINT` and headless `winrust_ui::headless::audit_scene` tests.
pub(super) fn render_studio(state: &mut StudioState, ctx: &mut UiCtx<'_>) {
    state.actions.clear();
    state.slider_tracks.clear();
    state.anchor_tops.clear();

    let m = ctx.tok.metrics;
    let bounds = ctx.cv.bounds();
    let footer_h = m.px(48);
    let (body_r, footer_r) = (
        RectI::new(bounds.left, bounds.top, bounds.right, (bounds.bottom - footer_h).max(bounds.top)),
        RectI::new(bounds.left, (bounds.bottom - footer_h).max(bounds.top), bounds.right, bounds.bottom),
    );
    let side_w = m.px(214).min(body_r.w() / 3);
    let (side_r, main_r) = (
        RectI::new(body_r.left, body_r.top, body_r.left + side_w, body_r.bottom),
        RectI::new(body_r.left + side_w, body_r.top, body_r.right, body_r.bottom),
    );

    // Sidebar background & pillar tabs
    ctx.cv.fill_rect(side_r, ctx.tok.bg_sidebar);
    ctx.cv.hline((side_r.right - 1) as f32, side_r.right as f32, side_r.top as f32, ctx.tok.border_subtle, 0.0);
    let mut nav = FlexCol::new(side_r.inset(m.px(12), m.px(14)), m.px(6));
    let brand_r = nav.next(m.px(32));
    ctx.cv.text("WinRust Studio", brand_r, m.font_title, 700, ctx.tok.ink_primary, TextAlign::Left, false);

    let search_r = nav.next(m.px(34));
    state.bind(1, StudioAction::FocusSearch);
    state.bind(2, StudioAction::ClearSearch);
    draw_search_input(
        ctx,
        1,
        Some(2),
        search_r,
        &state.search_query,
        t!("Поиск настроек…", "Search settings…", zh: "搜索设置…", tw: "搜尋設定…", ja: "設定を検索…"),
        state.search_focused,
    );
    nav.skip(m.px(6));

    for idx in 0..5usize {
        let (glyph, label) = pillar_meta(idx);
        let tab_r = nav.next(m.px(40));
        let tab_id = 10 + idx as u32;
        state.bind(tab_id, StudioAction::SelectPillar(idx));
        draw_sidebar_tab(ctx, tab_id, tab_r, glyph, label, state.search_query.trim().is_empty() && state.active_pillar == idx);
    }

    // Subtle divider between sidebar and main workspace
    ctx.cv.fill_rect(RectI::new(side_r.right - 1, side_r.top, side_r.right, side_r.bottom), ctx.tok.border_subtle);

    // Right pane: Top Live Bar Stage + optional status banner + clipped ScrollViewport
    let main_inner = main_r.inset(m.px(16), m.px(14));
    let (stage_r, rest_r) = main_inner.split_top(m.px(76), m.px(12));
    stage::draw_top_stage(state, ctx, stage_r);

    let content_area = if let Some((msg, ok)) = state.status_msg.clone() {
        let (banner_r, after_r) = rest_r.split_top(m.px(34), m.px(10));
        let col = if ok { ctx.tok.good } else { ctx.tok.bad };
        ctx.cv.round_box(banner_r, m.radius_ctrl, Some(winrust_common::style::mix(ctx.tok.bg_card, col, 0.16)), Some((col, 1.0)));
        let (txt_r, close_r) = banner_r.inset(m.px(10), 0).split_right(m.px(56), m.px(8));
        ctx.cv.text(&msg, txt_r, m.font_caption, 600, ctx.tok.ink_primary, TextAlign::Left, false);
        state.bind(31, StudioAction::DismissStatus);
        draw_button(ctx, 31, close_r.inset(0, m.px(4)), "OK", ButtonKind::Subtle, true);
        after_r
    } else {
        rest_r
    };

    let sb_w = m.px(6);
    let (view_r, sb_track) = content_area.split_right(sb_w, m.px(6));
    state.scroll.view_h = view_r.h().max(1);
    state.scroll_track = sb_track;

    let origin_y = view_r.top - state.scroll.offset;
    let total_h = {
        let mut total = 0;
        let query = state.search_query.trim().to_lowercase();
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
            } else {
                match pillar {
                    0 => pillar_appearance::draw(state, &mut sub_ctx, &mut col),
                    1 => pillar_layout::draw(state, &mut sub_ctx, &mut col),
                    2 => pillar_modules::draw(state, &mut sub_ctx, &mut col),
                    3 => pillar_interaction::draw(state, &mut sub_ctx, &mut col),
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
    for (idx, (title, keywords, anchor)) in matches.into_iter().enumerate() {
        let id = 100 + idx as u32;
        let row_r = rows.next(m.row_min_h);
        state.bind(id, StudioAction::JumpAnchor(anchor));
        let (lbl_r, btn_r) = row_r.split_right(m.px(88), m.px(8));
        ctx.cv.text(title, lbl_r, m.font_body, 600, ctx.tok.ink_primary, TextAlign::Left, false);
        let _ = keywords;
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
    let hdr_h = m.px(26);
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

pub(super) fn _unused_marker(_tok: &Tokens) {}
