//! Pure `winrust-ui` layout and scene renderer for the WinRust 1.0 Installer & Sandbox Trial Hub.
//!
//! Shared between the live installer window (`wnd.rs`) and headless WCAG/DPI/non-overlap audit
//! tests (`[[test]] installer-hub-ui`). Contains zero Win32 window handles or blocking I/O.

use std::collections::HashMap;
use crate::trial::TrialSnapshot;
use winrust_common::{
    profile::{PRESETS, WorkspacePreset},
    style::{PALS, mix},
    t,
};
use winrust_ui::{
    D2dCanvas, FocusTree, RectI, ScrollViewport, SpringBank, SpringSpec, TextAlign, Tokens,
    layout::{FlexCol, FlexRow, grid_cells, grid_total_height},
    widgets::{ButtonKind, StageZoneSpec, UiCtx, draw_button, draw_card_shell, draw_live_bar_stage, draw_preset_card, draw_switch_row},
};

pub(crate) const HUB_W: i32 = 900;
pub(crate) const HUB_H: i32 = 680;
pub(crate) const MIN_W: i32 = 700;
pub(crate) const MIN_H: i32 = 520;
pub(crate) const DEFAULT_TRIAL_SECS: u64 = 15 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BarRuntime {
    Paused,
    Running,
    MissingGuard,
    GuardOnly,
    Unresponsive,
}

impl BarRuntime {
    pub(crate) fn observe(process: bool, responsive: bool, guard: bool) -> Self {
        match (process, responsive, guard) {
            (_, true, true) => Self::Running,
            (_, true, false) => Self::MissingGuard,
            (true, false, _) => Self::Unresponsive,
            (false, false, true) => Self::GuardOnly,
            (false, false, false) => Self::Paused,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum HubMode {
    Fresh,
    TrialRunning { remaining_secs: u64, snapshot: TrialSnapshot },
    RecoveryRequired,
    Installed { stale: bool, runtime: BarRuntime },
    Working { label: String, close_when_done: bool },
    Done { ok: bool, message: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HubAction {
    SelectPreset(WorkspacePreset),
    Install,
    StartTrial,
    ResumeTrial,
    AcceptSaved,
    StopTrial,
    KeepAndInstall,
    RecoverInstall,
    OpenStudio,
    HotUpdate,
    PauseBar,
    ResumeBar,
    ToggleKeepSettings,
    UninstallArmed,
    ToggleAudit,
    OpenLangMenu,
    BackToHub,
    CloseApp,
}

/// Complete encapsulated mutable state for the Installer Hub window.
pub(crate) struct HubState {
    pub(crate) mode: HubMode,
    pub(crate) selected_preset: WorkspacePreset,
    pub(crate) keep_settings: bool,
    pub(crate) per_user: bool,
    pub(crate) audit_expanded: bool,
    pub(crate) armed: Option<HubAction>,
    pub(crate) scroll: ScrollViewport,
    pub(crate) dpi_scale: f32,
    pub(crate) version: String,
    pub(crate) lang_name: &'static str,
    pub(crate) touch_lines: Vec<String>,
    pub(crate) focus: FocusTree,
    pub(crate) springs: SpringBank<u32>,
    pub(crate) hover_id: Option<u32>,
    pub(crate) pressed_id: Option<u32>,
    pub(crate) actions: HashMap<u32, HubAction>,
    pub(crate) lang_btn_rect: RectI,
    pub(crate) countdown_rects: [RectI; 2],
}

impl HubState {
    pub(crate) fn new(mode: HubMode, version: String, lang_name: &'static str, touch_lines: Vec<String>) -> Self {
        Self {
            mode,
            selected_preset: WorkspacePreset::Win11Pro,
            keep_settings: true,
            per_user: false,
            audit_expanded: false,
            armed: None,
            scroll: ScrollViewport::default(),
            dpi_scale: 1.0,
            version,
            lang_name,
            touch_lines,
            focus: FocusTree::new(),
            springs: SpringBank::new(),
            hover_id: None,
            pressed_id: None,
            actions: HashMap::new(),
            lang_btn_rect: RectI::default(),
            countdown_rects: [RectI::default(); 2],
        }
    }

    pub(crate) fn bind(&mut self, id: u32, act: HubAction) {
        self.actions.insert(id, act);
    }

    pub(crate) fn paint(&mut self, cv: &mut D2dCanvas, tok: &Tokens, dirty: RectI) {
        let mut focus = std::mem::take(&mut self.focus);
        focus.begin_frame();
        cv.with_damage(dirty, |cv| {
            let mut ctx = UiCtx {
                cv, tok, focus: &mut focus, hover_id: self.hover_id, pressed_id: self.pressed_id,
            };
            render_hub(self, &mut ctx);
        });
        self.focus = focus;
    }

    pub(crate) fn pointer_down(&mut self, x: i32, y: i32) -> Option<HubAction> {
        self.pressed_id = self.focus.hit_test(x, y).map(|node| node.id);
        self.focus.set_focus(self.pressed_id, false);
        self.focused_action()
    }

    pub(crate) fn focused_action(&self) -> Option<HubAction> {
        let node = self.focus.focused_node().filter(|node| node.enabled)?;
        self.actions.get(&node.id).copied()
    }

    /// The commit starts when the job is dispatched. Once it owns the installation,
    /// keep pumping messages until the worker has committed or rolled back.
    pub(crate) fn request_close(&mut self) -> bool {
        if let HubMode::Working { close_when_done, .. } = &mut self.mode {
            *close_when_done = true;
            false
        } else {
            true
        }
    }

    pub(crate) fn finish_job(&mut self, result: HubMode) -> bool {
        let close = matches!(self.mode, HubMode::Working { close_when_done: true, .. })
            && !matches!(result, HubMode::Done { ok: false, .. });
        self.mode = result;
        self.scroll.offset = 0;
        self.focus.set_focus(None, false);
        self.actions.clear();
        self.armed = None;
        close
    }

    pub(crate) fn confirm(&mut self, action: HubAction) -> bool {
        if self.armed.take() == Some(action) { return true; }
        self.armed = Some(action);
        false
    }

    pub(crate) fn set_phase(&mut self, phase: &str) -> bool {
        if let HubMode::Working { label, .. } = &mut self.mode && label != phase {
            phase.clone_into(label);
            return true;
        }
        false
    }
}

fn preset_preview(p: WorkspacePreset) -> (u32, u32, bool) {
    match p {
        WorkspacePreset::Win11Pro => (PALS[3].bg, PALS[3].accent, false),
        WorkspacePreset::FloatingDock => (PALS[1].bg, PALS[1].accent, true),
        WorkspacePreset::DevTopbar => (PALS[0].bg, PALS[0].accent, false),
        WorkspacePreset::OledStealth => (0x000A_0A0C, PALS[3].accent, false),
    }
}

fn format_mm_ss(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

fn draw_badge(ctx: &mut UiCtx<'_>, r: RectI, text: &str, color: u32) {
    let m = ctx.tok.metrics;
    let bg = mix(ctx.tok.bg_card, color, if ctx.tok.is_light { 0.16 } else { 0.24 });
    let fg = winrust_ui::ensure_contrast(color, bg, 4.6);
    ctx.cv.round_box(r, m.radius_pill, Some(bg), Some((mix(bg, color, 0.45), 1.0)));
    ctx.cv.text(text, r.inset(m.px(6), 0), m.font_caption, 650, fg, TextAlign::Center, false);
}

fn draw_stage_preview(ctx: &mut UiCtx<'_>, r: RectI, preset: WorkspacePreset, caption: &str) {
    let (bg, acc, floating) = preset_preview(preset);
    let fg = if winrust_ui::is_light_color(bg) { 0x001A_1A1A } else { 0x00F4_F4F4 };
    let zones = [
        StageZoneSpec { id: 901, label: t!("Пуск", "Start", zh: "开始"), glyph: '\u{E700}', weight: 1, highlighted: false },
        StageZoneSpec { id: 902, label: t!("Окна", "Apps", zh: "应用"), glyph: '\u{E8A9}', weight: 2, highlighted: true },
        StageZoneSpec { id: 903, label: "CPU", glyph: '\u{E9D9}', weight: 1, highlighted: false },
        StageZoneSpec { id: 904, label: t!("Трей", "Tray", zh: "托盘"), glyph: '\u{E70E}', weight: 1, highlighted: false },
        StageZoneSpec { id: 905, label: "12:00", glyph: '\u{E823}', weight: 1, highlighted: false },
    ];
    // This is an illustration. The five preview zones have no installer actions.
    let mut preview = UiCtx { cv: ctx.cv, tok: ctx.tok, focus: &mut FocusTree::new(), hover_id: None, pressed_id: None };
    draw_live_bar_stage(&mut preview, r, caption, &zones, floating, bg, fg, acc);
}

/// Pure scene renderer for all Hub lifecycle modes.
pub(crate) fn render_hub(state: &mut HubState, ctx: &mut UiCtx<'_>) {
    state.actions.clear();
    let m = ctx.tok.metrics;
    let bounds = ctx.cv.bounds();
    ctx.cv.fill_rect(bounds, ctx.tok.bg_window);

    let pad = m.px(16);
    let inner = bounds.inset(pad, pad);
    let (header_r, rest) = inner.split_top(m.px(44), m.px(12));

    let audit_h = if state.audit_expanded {
        m.px(6) * 2 + m.px(26) + state.touch_lines.len() as i32 * (m.px(19) + m.px(4))
    } else {
        m.px(38)
    };
    let audit_top = (rest.bottom - audit_h).max(rest.top);
    let view = RectI::new(rest.left, rest.top, rest.right, (audit_top - m.px(10)).max(rest.top));
    let audit_r = RectI::new(rest.left, audit_top, rest.right, rest.bottom);

    draw_header(state, ctx, header_r);
    state.scroll.view_h = view.h();
    state.scroll.content_h = view.h().max(m.px(284));
    state.scroll.clamp();
    let main_r = RectI::from_xywh(view.left, view.top - state.scroll.offset, view.w(), state.scroll.content_h);
    ctx.cv.with_clip(view, |cv| {
        let ctx = &mut UiCtx { cv, tok: ctx.tok, focus: ctx.focus, hover_id: ctx.hover_id, pressed_id: ctx.pressed_id };
        match state.mode.clone() {
            HubMode::Fresh => draw_fresh(state, ctx, main_r),
            HubMode::TrialRunning { remaining_secs, snapshot } => draw_trial(state, ctx, main_r, remaining_secs, snapshot),
            HubMode::RecoveryRequired => draw_recovery(state, ctx, main_r),
            HubMode::Installed { stale, runtime } => draw_installed(state, ctx, main_r, stale, runtime),
            HubMode::Working { label, close_when_done } => draw_working(ctx, main_r, &label, close_when_done),
            HubMode::Done { ok, message } => draw_done(state, ctx, main_r, ok, &message),
        }
    });
    draw_audit_footer(state, ctx, audit_r);
}

fn draw_hub_logo(ctx: &mut UiCtx<'_>, r: RectI) {
    let m = ctx.tok.metrics;
    ctx.cv.round_box(r, m.radius_ctrl, Some(ctx.tok.accent), None);
    let inner = r.inset(m.px(7), m.px(7));
    let gap = m.px(3).max(2);
    let bar_h = m.px(5).max(3);
    let bar_gap = m.px(4).max(2);
    let top_h = (inner.h() - bar_h - bar_gap).max(m.px(10));
    let left_w = ((inner.w() - gap) * 44 / 100).max(m.px(6));
    let pane_h = ((top_h - gap) / 2).max(m.px(4));
    let right_x = inner.left + left_w + gap;
    let right_w = (inner.right - right_x).max(m.px(6));
    let fg = ctx.tok.on_accent;
    let fg_soft = mix(ctx.tok.accent, fg, 0.80);
    let rad_sm = m.px(2).max(1) as f32;

    // Two left Windows panes + right modular Rust arc block + bottom docked taskbar bar.
    ctx.cv.round_box(RectI::from_xywh(inner.left, inner.top, left_w, pane_h), rad_sm, Some(fg), None);
    ctx.cv.round_box(RectI::from_xywh(inner.left, inner.top + top_h - pane_h, left_w, pane_h), rad_sm, Some(fg_soft), None);

    let arc_r = RectI::from_xywh(right_x, inner.top, right_w, top_h);
    ctx.cv.round_box(arc_r, (right_w as f32) * 0.48, Some(fg), None);
    let hole_w = (right_w / 3).max(2);
    let hole_h = (top_h * 42 / 100).max(3);
    let hole_r = RectI::from_xywh(
        arc_r.left + (right_w - hole_w) / 2,
        arc_r.top + (top_h - hole_h) / 2,
        hole_w,
        hole_h,
    );
    ctx.cv.round_box(hole_r, (hole_w as f32) * 0.5, Some(ctx.tok.accent), None);

    let bar_r = RectI::from_xywh(inner.left, inner.bottom - bar_h, inner.w(), bar_h);
    ctx.cv.round_box(bar_r, (bar_h as f32) * 0.5, Some(fg), None);
}

fn draw_header(state: &mut HubState, ctx: &mut UiCtx<'_>, r: RectI) {
    let m = ctx.tok.metrics;
    let mut row = FlexRow::new(r, m.px(10));
    let logo_r = RectI::from_xywh(row.take_left(m.px(38)).left, r.top + (r.h() - m.px(38)) / 2, m.px(38), m.px(38));
    draw_hub_logo(ctx, logo_r);

    let lang_w = m.px(116);
    let lang_slot = row.take_right(lang_w);
    let lang_r = RectI::from_xywh(lang_slot.left, r.top + (r.h() - m.ctrl_h) / 2, lang_slot.w(), m.ctrl_h);
    state.lang_btn_rect = lang_r;
    let editable = !matches!(state.mode, HubMode::Working { .. } | HubMode::RecoveryRequired);
    if editable { state.bind(1, HubAction::OpenLangMenu); }
    draw_button(ctx, 1, lang_r, state.lang_name, ButtonKind::Secondary, editable);

    let badge_h = m.px(24);
    let by = r.top + (r.h() - badge_h) / 2;
    let b1 = row.take_right(m.px(126));
    draw_badge(ctx, RectI::from_xywh(b1.left, by, b1.w(), badge_h), "~7 MB Native Win32", ctx.tok.accent);

    let b2_col = match state.mode {
        HubMode::Installed { runtime: BarRuntime::Running | BarRuntime::GuardOnly, .. } => ctx.tok.good,
        HubMode::Installed { runtime: BarRuntime::MissingGuard, .. } => ctx.tok.warn,
        _ => ctx.tok.ink_secondary,
    };
    let b2 = row.take_right(m.px(108));
    draw_badge(ctx, RectI::from_xywh(b2.left, by, b2.w(), badge_h), "ReShell Guard", b2_col);

    let title_area = row.remaining();
    let mid = title_area.top + m.px(24);
    ctx.cv.text("WinRust Bar 1.0", RectI::new(title_area.left, title_area.top, title_area.right, mid), m.font_title, 700, ctx.tok.ink_primary, TextAlign::Left, false);
    let sub = format!("{} · {}", state.version, if state.per_user {
        t!("Только для меня", "Current user · No admin required", zh: "仅当前用户 · 无需管理员权限")
    } else { t!("Лёгкая панель задач Win32 на Rust", "Lightweight native Win32 taskbar in Rust", zh: "基于 Rust + 原生 Win32 构建的轻量任务栏") });
    ctx.cv.text(&sub, RectI::new(title_area.left, mid, title_area.right, title_area.bottom), m.font_caption, 450, ctx.tok.ink_secondary, TextAlign::Left, false);
}

fn draw_fresh(state: &mut HubState, ctx: &mut UiCtx<'_>, r: RectI) {
    let m = ctx.tok.metrics;
    draw_card_shell(ctx, r, false);
    let compact = r.h() < m.px(396);
    let mut col = FlexCol::new(r.inset(m.px(18), m.px(if compact { 8 } else { 16 })), m.px(if compact { 6 } else { 10 }));

    let hdr_r = col.next(m.px(42));
    let mid = hdr_r.top + m.px(22);
    ctx.cv.text(
        t!("Выберите стартовый пресет и попробуйте без следов", "Choose a starting preset or try zero-registry first", zh: "选择起始预设，或先体验 15 分钟零注册表沙盒"),
        RectI::new(hdr_r.left, hdr_r.top, hdr_r.right, mid),
        m.font_section,
        650,
        ctx.tok.ink_primary,
        TextAlign::Left,
        false,
    );
    ctx.cv.text(
        t!("Режим песочницы не меняет реестр, Program Files и планировщик задач.", "Sandbox trial leaves registry, Program Files, and Task Scheduler completely untouched.", zh: "沙盒试用不会写入任何注册表键、Program Files 或计划任务。"),
        RectI::new(hdr_r.left, mid, hdr_r.right, hdr_r.bottom),
        m.font_caption,
        450,
        ctx.tok.ink_secondary,
        TextAlign::Left,
        false,
    );

    if !compact {
        let stage_r = col.next(m.px(76));
        draw_stage_preview(ctx, stage_r, state.selected_preset, state.selected_preset.title());
    }

    let card_h = m.px(if compact { 74 } else { 78 });
    let grid_h = grid_total_height(2, card_h, m.px(10), PRESETS.len());
    let gr = col.next(grid_h);
    let cells = grid_cells(gr, 2, card_h, m.px(10), m.px(10), PRESETS.len());
    for (idx, (&preset, &cell)) in PRESETS.iter().zip(cells.iter()).enumerate() {
        let id = 100 + idx as u32;
        let (pbg, pacc, pfloat) = preset_preview(preset);
        state.bind(id, HubAction::SelectPreset(preset));
        draw_preset_card(ctx, id, cell, preset.title(), preset.subtitle(), pbg, pacc, pfloat, state.selected_preset == preset);
    }

    col.skip(m.px(4));
    let btn_row = col.next(m.px(40));
    let slots = grid_cells(btn_row, 2, m.px(40), m.px(12), 0, 2);
    state.bind(120, HubAction::Install);
    draw_button(
        ctx,
        120,
        slots[0],
        t!("Установить и включить WinRust Bar", "Install & Enable WinRust Bar", zh: "安装并启用 WinRust Bar"),
        ButtonKind::Primary,
        true,
    );
    state.bind(121, HubAction::StartTrial);
    draw_button(
        ctx,
        121,
        slots[1],
        t!("Песочница 15 мин (без реестра)", "Try 15-Min Zero-Registry Sandbox", zh: "15 分钟零注册表沙盒体验"),
        ButtonKind::Secondary,
        true,
    );
}

fn draw_recovery(state: &mut HubState, ctx: &mut UiCtx<'_>, r: RectI) {
    let m = ctx.tok.metrics;
    draw_card_shell(ctx, r, true);
    let mut col = FlexCol::new(r.inset(m.px(24), m.px(30)), m.px(12));
    ctx.cv.text(t!("Незавершённая операция", "Setup needs recovery", zh: "上次操作尚未完成"),
        col.next(m.px(36)), m.font_section, 700, ctx.tok.ink_primary, TextAlign::Left, false);
    ctx.cv.text(t!("Программа отменит незавершённую установку или закончит удаление либо очистку. Можно вернуться позже.",
        "Setup will roll back an interrupted installation or finish pending removal or cleanup. You can close this window and return later.",
        zh: "恢复时将按上次操作记录，回滚未完成的安装，或继续完成卸载或清理。也可以关闭窗口，稍后再处理。"),
        col.next(m.px(72)), m.font_body, 450, ctx.tok.ink_secondary, TextAlign::Left, true);
    let slots = grid_cells(col.next(m.px(42)), 2, m.px(42), m.px(12), 0, 2);
    state.bind(210, HubAction::RecoverInstall);
    draw_button(ctx, 210, slots[0], t!("Восстановить", "Complete recovery", zh: "继续恢复"), ButtonKind::Primary, true);
    state.bind(211, HubAction::CloseApp);
    draw_button(ctx, 211, slots[1], t!("Закрыть", "Close", zh: "关闭"), ButtonKind::Secondary, true);
}

fn draw_trial(state: &mut HubState, ctx: &mut UiCtx<'_>, r: RectI, remaining_secs: u64, snapshot: TrialSnapshot) {
    let m = ctx.tok.metrics;
    draw_card_shell(ctx, r, true);
    let review = snapshot.needs_review();
    let compact = r.h() < m.px(370);
    let mut col = FlexCol::new(r.inset(m.px(20), m.px(12)), m.px(if compact { 8 } else { 14 }));

    let hero = col.next(m.px(92));
    let mut hr = FlexRow::new(hero, m.px(12));
    let cd_r = hr.take_right(m.px(110));
    let cd_box = RectI::from_xywh(cd_r.left, hero.top + (hero.h() - m.px(42)) / 2, cd_r.w(), m.px(42));
    ctx.cv.round_box(cd_box, m.radius_ctrl, Some(ctx.tok.accent_soft), Some((ctx.tok.accent, 1.4)));
    ctx.cv.text(&format_mm_ss(remaining_secs), cd_box, m.font_title, 700, ctx.tok.ink_primary, TextAlign::Center, false);

    let txt_r = hr.remaining();
    let mid = txt_r.top + m.px(26);
    ctx.cv.text(
        if snapshot.preset.is_none() {
            t!("Профиль неполный", "Trial profile incomplete", zh: "试用配置不完整")
        } else if review {
            t!("Проверьте настройки", "Trial save failed or was interrupted", zh: "试用设置保存失败或意外中断")
        } else if remaining_secs == 0 {
            t!("Требуется проверка песочницы", "Trial needs attention", zh: "试用已结束或无法确认运行状态")
        } else {
            t!("Песочница активна — реестр не изменён", "Zero-Registry Sandbox Trial Active", zh: "零注册表沙盒试用正在运行")
        },
        RectI::new(txt_r.left, txt_r.top, txt_r.right, mid),
        m.font_section,
        700,
        ctx.tok.ink_primary,
        TextAlign::Left,
        false,
    );
    ctx.cv.text(
        if snapshot.preset.is_none() {
            t!("Восстановите панель Windows и удалите неполную копию.", "Restore the Windows taskbar and discard the incomplete copy.", zh: "可恢复 Windows 任务栏并丢弃不完整的试用配置。")
        } else if review {
            t!("Проверьте настройки в Studio. Подтверждение завершит сеанс и сохранит только записанные данные.",
                "Check your changes in Studio. Confirming ends the trial and keeps only settings already saved to disk.",
                zh: "请在 Studio 中核对并重新保存需要的修改。确认后会结束试用，只保留已写入磁盘的设置。")
        } else if remaining_secs == 0 {
            t!("Продолжите с сохранёнными настройками или установите WinRust.", "Resume with your saved settings or install WinRust.", zh: "可以沿用已保存的配置继续试用，或保留设置并正式安装。")
        } else {
            t!("По истечении времени панель задач Windows восстановится автоматически.", "When the timer ends, the stock Windows taskbar restores automatically.", zh: "倒计时结束后将自动退出沙盒并恢复原生 Windows 任务栏。")
        },
        RectI::new(txt_r.left, mid, txt_r.right, txt_r.bottom),
        m.font_body,
        450,
        ctx.tok.ink_secondary,
        TextAlign::Left,
        true,
    );

    let bar_r = col.next(m.px(14));
    state.countdown_rects = [cd_box, bar_r].map(|rect| rect.inset(-m.px(2), -m.px(2)).intersect(r));
    ctx.cv.round_box(bar_r, m.radius_pill, Some(ctx.tok.bg_input), Some((ctx.tok.border_subtle, 1.0)));
    let frac = (remaining_secs as f32 / DEFAULT_TRIAL_SECS as f32).clamp(0.0, 1.0);
    let fw = ((bar_r.w() as f32) * frac).round() as i32;
    if fw > 0 {
        ctx.cv.round_box(RectI::from_xywh(bar_r.left, bar_r.top, fw, bar_r.h()), m.radius_pill, Some(ctx.tok.accent), None);
    }

    if let Some(preset) = snapshot.preset {
        if !compact {
            draw_stage_preview(ctx, col.next(m.px(78)), preset, t!("Начальный пресет", "Starting preset", zh: "试用初始预设"));
        }
        let slots = grid_cells(col.next(m.px(42)), 2, m.px(42), m.px(12), 0, 2);
        let studio = if remaining_secs == 0 {
            t!("Продолжить в Studio (15 мин)", "Resume in Studio (15 min)", zh: "沿用配置重开 Studio（15 分钟）")
        } else {
            t!("Открыть Studio", "Open Studio", zh: "打开 Studio")
        };
        if review {
            state.bind(202, HubAction::ResumeTrial);
            draw_button(ctx, 202, slots[0], studio, ButtonKind::Primary, true);
            state.bind(203, HubAction::AcceptSaved);
            let label = if state.armed == Some(HubAction::AcceptSaved) {
                t!("Завершить сеанс и подтвердить", "Confirm and end trial", zh: "再次点击确认并结束试用")
            } else {
                t!("Принять сохранённые данные", "Use saved settings", zh: "使用已保存的设置")
            };
            draw_button(ctx, 203, slots[1], label, ButtonKind::Secondary, true);
        } else {
            state.bind(200, HubAction::KeepAndInstall);
            draw_button(ctx, 200, slots[0], t!("Сохранить и установить", "Keep Settings & Install", zh: "保留体验并正式安装"), ButtonKind::Primary, true);
            state.bind(202, HubAction::ResumeTrial);
            draw_button(ctx, 202, slots[1], studio, ButtonKind::Secondary, true);
        }
    }
    state.bind(201, HubAction::StopTrial);
    let (label, kind) = if state.armed == Some(HubAction::StopTrial) {
        (t!("Подтвердить удаление настроек", "Confirm discarding trial settings", zh: "再次点击确认丢弃试用设置"), ButtonKind::ConfirmArmed)
    } else {
        (t!("Вернуть панель Windows и удалить настройки песочницы", "Restore Windows taskbar & discard trial settings", zh: "恢复 Windows 任务栏并丢弃试用设置"), ButtonKind::Danger)
    };
    draw_button(ctx, 201, col.next(m.px(42)), label, kind, true);
}

fn draw_installed(state: &mut HubState, ctx: &mut UiCtx<'_>, r: RectI, stale: bool, runtime: BarRuntime) {
    let m = ctx.tok.metrics;
    let compact = r.h() < m.px(330);
    let mut outer = FlexCol::new(r, m.px(if compact { 8 } else { 12 }));

    // Status & Primary Controls Card
    let top_card = outer.next(m.px(if compact { 158 } else { 196 }));
    draw_card_shell(ctx, top_card, stale);
    let mut col = FlexCol::new(top_card.inset(m.px(18), m.px(if compact { 8 } else { 16 })), m.px(if compact { 6 } else { 12 }));

    let hero = col.next(m.px(52));
    let mut hr = FlexRow::new(hero, m.px(10));
    let b_col = if stale { ctx.tok.warn } else { ctx.tok.accent };
    let b_txt = if stale { t!("Есть обновление", "Update Ready", zh: "可热更新") } else { t!("Установлено", "Installed", zh: "已安装") };
    let b_slot = hr.take_right(m.px(124));
    draw_badge(ctx, RectI::from_xywh(b_slot.left, hero.top + m.px(12), b_slot.w(), m.px(26)), b_txt, b_col);

    let txt_r = hr.remaining();
    let mid = txt_r.top + m.px(24);
    ctx.cv.text(
        if state.per_user {
            t!("WinRust Bar установлен для вас", "Installed for this user", zh: "WinRust Bar 已为当前用户安装")
        } else {
            t!("WinRust Bar установлен в системе", "WinRust Bar is installed", zh: "WinRust Bar 已安装到系统")
        },
        RectI::new(txt_r.left, txt_r.top, txt_r.right, mid),
        m.font_section,
        700,
        ctx.tok.ink_primary,
        TextAlign::Left,
        false,
    );
    let guard_txt = match runtime {
        BarRuntime::Running => t!("Панель и ReShell работают", "Bar running · ReShell active", zh: "任务栏运行中 · ReShell 崩溃恢复已启用"),
        BarRuntime::MissingGuard => t!("Панель работает без защиты ReShell", "Bar running · ReShell unavailable", zh: "任务栏运行中 · ReShell 守护异常"),
        BarRuntime::GuardOnly => t!("Работает только ReShell", "Bar stopped · ReShell still active", zh: "任务栏已停止 · ReShell 仍在运行"),
        BarRuntime::Paused => t!("Панель и ReShell приостановлены", "Bar and ReShell paused", zh: "任务栏和 ReShell 已暂停"),
        BarRuntime::Unresponsive => t!("Панель запускается или не отвечает", "Bar starting or unresponsive", zh: "任务栏正在启动或未响应"),
    };
    ctx.cv.text(guard_txt, RectI::new(txt_r.left, mid, txt_r.right, txt_r.bottom), m.font_caption, 500, if runtime == BarRuntime::Running { ctx.tok.good } else { ctx.tok.warn }, TextAlign::Left, false);

    let stage_r = col.next(m.px(if compact { 34 } else { 48 }));
    draw_badge(
        ctx,
        stage_r,
        if stale {
            t!("Встроенная сборка отличается от установленной: выполните горячее обновление.", "Bundled payload differs from installed binaries — run Hot-Update.", zh: "检测到内置离线包与已安装版本不一致，建议点击热更新。")
        } else {
            t!("Настройте темы, AutoDark, трей и горячие клавиши прямо в WinRust Studio.", "Customize themes, AutoDark, tray icons, and shortcuts inside WinRust Studio.", zh: "可在 WinRust Studio 中实时可视化调整主题、AutoDark、托盘图标与快捷键。")
        },
        if stale { ctx.tok.warn } else { ctx.tok.accent },
    );

    let row_btns = col.next(m.px(40));
    let count = if runtime == BarRuntime::MissingGuard { 4 } else { 3 };
    let slots = grid_cells(row_btns, count, m.px(40), m.px(10), 0, count);
    let (action, label) = match runtime {
        BarRuntime::Running | BarRuntime::MissingGuard => (HubAction::OpenStudio, t!("Открыть Studio", "Open Studio", zh: "打开 Studio")),
        BarRuntime::Paused | BarRuntime::GuardOnly => (HubAction::ResumeBar, t!("Возобновить", "Resume WinRust Bar", zh: "恢复 WinRust Bar")),
        BarRuntime::Unresponsive => (HubAction::BackToHub, t!("Проверить снова", "Check again", zh: "重新检查")),
    };
    state.bind(300, action);
    draw_button(ctx, 300, slots[0], label, if stale { ButtonKind::Secondary } else { ButtonKind::Primary }, true);
    state.bind(301, HubAction::HotUpdate);
    draw_button(ctx, 301, slots[1], if stale { t!("Горячее обновление", "Hot-Update Now", zh: "立即热更新") } else { t!("Переустановить / Обновить", "Hot-Update / Repair", zh: "热更新 / 修复") }, if stale { ButtonKind::Primary } else { ButtonKind::Secondary }, true);
    if runtime == BarRuntime::Paused {
        state.bind(302, HubAction::BackToHub);
        draw_button(ctx, 302, slots[2], t!("Проверить снова", "Check again", zh: "重新检查"), ButtonKind::Secondary, true);
    } else {
        state.bind(302, HubAction::PauseBar);
        draw_button(ctx, 302, slots[2], t!("Вернуть Windows", "Pause & Restore", zh: "暂停并恢复系统任务栏"), ButtonKind::Secondary, true);
    }
    if runtime == BarRuntime::MissingGuard {
        state.bind(303, HubAction::ResumeBar);
        draw_button(ctx, 303, slots[3], t!("Запустить ReShell", "Start ReShell", zh: "启动 ReShell"), ButtonKind::Secondary, true);
    }

    // Uninstall Card
    let bot_card = outer.next(m.px(116));
    draw_card_shell(ctx, bot_card, false);
    let mut ucol = FlexCol::new(bot_card.inset(m.px(16), m.px(12)), m.px(8));
    let sw_r = ucol.next(m.row_min_h);
    if state.per_user {
        ctx.cv.text(t!("Личные настройки будут сохранены", "Uninstall keeps your personal settings.", zh: "卸载后将保留个人设置和便笺。"),
            sw_r, m.font_body, 500, ctx.tok.ink_secondary, TextAlign::Left, false);
    } else {
        let sw_t = state.springs.track(310, if state.keep_settings { 1.0 } else { 0.0 }, SpringSpec::SNAPPY);
        state.bind(310, HubAction::ToggleKeepSettings);
        draw_switch_row(
            ctx,
            310,
            sw_r,
            t!("Сохранить личные настройки", "Keep personal settings on uninstall", zh: "卸载时保留个人设置与配置文件"),
            "",
            state.keep_settings,
            sw_t,
        );
    }
    let ur = ucol.next(m.px(38));
    state.bind(311, HubAction::UninstallArmed);
    let (ulbl, ukind) = if state.armed == Some(HubAction::UninstallArmed) {
        (t!("Подтвердить удаление и вернуть Windows", "Confirm Uninstall & Restore Taskbar", zh: "再次点击确认卸载并恢复原生任务栏"), ButtonKind::ConfirmArmed)
    } else {
        (t!("Удалить WinRust Bar", "Uninstall WinRust Bar", zh: "卸载 WinRust Bar"), ButtonKind::Danger)
    };
    draw_button(ctx, 311, ur, ulbl, ukind, true);
}

fn draw_working(ctx: &mut UiCtx<'_>, r: RectI, label: &str, close_when_done: bool) {
    let m = ctx.tok.metrics;
    draw_card_shell(ctx, r, false);
    let mut col = FlexCol::new(r.inset(m.px(32), m.px(44)), m.px(16));
    ctx.cv.text(label, col.next(m.px(36)), m.font_section, 650, ctx.tok.ink_primary, TextAlign::Center, false);
    if close_when_done {
        ctx.cv.text(
            t!("Окно закроется после завершения операции.", "This window will close when the operation completes.", zh: "操作完成后将自动关闭窗口。"),
            col.next(m.px(48)), m.font_body, 500, ctx.tok.ink_secondary, TextAlign::Center, true,
        );
    }
}

fn draw_done(state: &mut HubState, ctx: &mut UiCtx<'_>, r: RectI, ok: bool, message: &str) {
    let m = ctx.tok.metrics;
    draw_card_shell(ctx, r, !ok);
    let mut col = FlexCol::new(r.inset(m.px(28), m.px(36)), m.px(16));
    let badge_r = col.next(m.px(36));
    draw_badge(
        ctx,
        badge_r.inset(m.px(220), 0),
        if ok { t!("Готово", "Completed", zh: "操作完成") } else { t!("Ошибка", "Failed", zh: "操作失败") },
        if ok { ctx.tok.good } else { ctx.tok.bad },
    );
    ctx.cv.text(message, col.next(m.px(72)), m.font_body, 550, ctx.tok.ink_primary, TextAlign::Center, true);
    let btns = col.next(m.px(40)).inset(m.px(160), 0);
    let slots = grid_cells(btns, 2, m.px(40), m.px(12), 0, 2);
    state.bind(400, HubAction::BackToHub);
    draw_button(ctx, 400, slots[0], t!("Назад", "Back to Hub", zh: "返回主界面"), ButtonKind::Secondary, true);
    state.bind(401, HubAction::CloseApp);
    draw_button(ctx, 401, slots[1], t!("Закрыть", "Close", zh: "关闭"), ButtonKind::Primary, true);
}

fn draw_audit_footer(state: &mut HubState, ctx: &mut UiCtx<'_>, r: RectI) {
    let m = ctx.tok.metrics;
    draw_card_shell(ctx, r, false);
    let mut col = FlexCol::new(r.inset(m.px(12), m.px(6)), m.px(4));
    let hdr_r = col.next(m.px(26));
    let (lbl_r, btn_r) = hdr_r.split_right(m.px(92), m.px(8));
    ctx.cv.text(
        t!("Прозрачный аудит изменений системы", "System Touch Audit", zh: "系统变更透明审计"),
        lbl_r,
        m.font_caption,
        650,
        ctx.tok.ink_secondary,
        TextAlign::Left,
        false,
    );
    state.bind(500, HubAction::ToggleAudit);
    draw_button(
        ctx,
        500,
        btn_r,
        if state.audit_expanded { t!("Скрыть", "Hide", zh: "收起") } else { t!("Показать", "Inspect", zh: "展开详情") },
        ButtonKind::Subtle,
        true,
    );
    if state.audit_expanded {
        for line in &state.touch_lines {
            ctx.cv.text(line, col.next(m.px(19)), m.font_caption, 450, ctx.tok.ink_secondary, TextAlign::Left, false);
        }
    }
}
