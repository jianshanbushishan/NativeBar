//! Minimalist WinRust Studio Live Bar Stage (mirroring live Pomodoro, To-Do, Telemetry, Privacy,
//! Lunar Clock, 4-edge docking, floating/fit-content, indicator & flat/dim states) and ReShell
//! safety footer with real working-set RAM readout.

use super::*;
use winrust_common::{
    ipc::StudioAnchor,
    style::Side,
};
use winrust_ui::{
    TextAlign,
    layout::{FlexRow, RectI},
    widgets::{ButtonKind, LiveStageConfig, StageZoneSpec, UiCtx, draw_button, draw_studio_live_stage},
};

pub(super) fn draw_top_stage(state: &mut StudioState, ctx: &mut UiCtx<'_>, r: RectI) {
    let privacy_on = state.view().opt(Opt::PrivacyMode) != 0;
    let is_vert = state.view().vertical();

    let (bar_cnt, ov_cnt, priv_hidden) = state.view().tray.counts;
    let tray_lbl = if privacy_on {
        if is_vert { format!("-{priv_hidden}") } else { format!("{} -{priv_hidden}", t!("Приват.", "Privacy", zh: "隐私")) }
    } else if is_vert {
        format!("{bar_cnt}")
    } else if ov_cnt > 0 {
        format!("{} {bar_cnt}+{ov_cnt}", t!("Трей", "Tray", zh: "托盘"))
    } else {
        format!("{} {bar_cnt}", t!("Трей", "Tray", zh: "托盘"))
    };

    let pomo = &state.view().live.pomo;
    let show_pomo = state.view().opt(Opt::PomoPill) != 0 || pomo.active();
    let pomo_lbl = if is_vert { pomo.mmss() } else { format!("🍅 {}", pomo.mmss()) };

    let show_todo = state.view().opt(Opt::TodoPill) != 0 && !is_vert;
    let (todo_done, total) = state.view().live.todos;
    let todo_lbl = format!("✓ {todo_done}/{}", total);

    let tel_on = state.view().opt(Opt::CpuWidget) != 0
        || state.view().opt(Opt::MemWidget) != 0
        || state.view().opt(Opt::GpuWidget) != 0
        || state.view().opt(Opt::NetWidget) != 0;

    let show_clock = state.view().opt(Opt::NoClock) == 0;
    let clk_lbl = state.view().live.stage_time.clone();

    let mut zones: Vec<StageZoneSpec<'_>> = Vec::with_capacity(7);
    zones.push(StageZoneSpec {
        id: 20,
        label: t!("Пуск", "Start", zh: "开始", tw: "開始", ja: "スタート"),
        glyph: '\u{E71D}',
        weight: 2,
        highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::Modules)),
    });
    state.bind(20, StudioAction::JumpAnchor(StudioAnchor::Modules));

    zones.push(StageZoneSpec {
        id: 21,
        label: t!("Окна", "Apps", zh: "应用", tw: "應用", ja: "アプリ"),
        glyph: '\u{E737}',
        weight: 3,
        highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::Layout | StudioAnchor::MultiMonitor)),
    });
    state.bind(21, StudioAction::JumpAnchor(StudioAnchor::Layout));

    if show_pomo {
        zones.push(StageZoneSpec {
            id: 26,
            label: &pomo_lbl,
            glyph: '\0',
            weight: 2,
            highlighted: false,
        });
        state.bind(26, StudioAction::TogglePomodoro);
    }
    if show_todo {
        zones.push(StageZoneSpec {
            id: 27,
            label: &todo_lbl,
            glyph: '\0',
            weight: 2,
            highlighted: false,
        });
        state.bind(27, StudioAction::JumpAnchor(StudioAnchor::Telemetry));
    }
    if tel_on {
        zones.push(StageZoneSpec {
            id: 22,
            label: t!("Монит.", "Stats", zh: "监控", tw: "監控", ja: "監視"),
            glyph: '\u{E9D9}',
            weight: 2,
            highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::Telemetry)),
        });
        state.bind(22, StudioAction::JumpAnchor(StudioAnchor::Telemetry));
    }
    zones.push(StageZoneSpec {
        id: 23,
        label: &tray_lbl,
        glyph: '\u{E712}',
        weight: 2,
        highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::TrayManager)),
    });
    state.bind(23, StudioAction::JumpAnchor(StudioAnchor::TrayManager));

    if show_clock {
        zones.push(StageZoneSpec {
            id: 24,
            label: &clk_lbl,
            glyph: '\u{E823}',
            weight: if state.view().opt(Opt::ShowLunar) != 0 && !is_vert { 3 } else { 2 },
            highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::ClockFormat)),
        });
        state.bind(24, StudioAction::JumpAnchor(StudioAnchor::ClockFormat));
    }

    state.bind(25, StudioAction::TogglePreviewCollapse);

    let side_idx = match state.view().side {
        Side::Bottom => 0,
        Side::Top => 1,
        Side::Left => 2,
        Side::Right => 3,
    };
    let p = state.view().pal;
    let cfg = LiveStageConfig {
        title: t!("Предпросмотр", "Live Preview", zh: "实时预览", tw: "即時預覽", ja: "プレビュー"),
        privacy_badge: privacy_on.then_some(t!("Приватность скрыта", "Privacy hidden", zh: "隐私已隐藏")),
        collapse_id: 25,
        collapse_label: if state.preview_collapsed {
            t!("Показать", "Show", zh: "展开", tw: "展開")
        } else {
            t!("Скрыть", "Hide", zh: "收起", tw: "收合")
        },
        collapsed: state.preview_collapsed,
        side_idx,
        floating: state.view().dock,
        fit_content: state.view().opt(Opt::FitContent) != 0,
        square_corners: state.view().corners == Corners::Square,
        flat: state.view().opt(Opt::FlatBar) != 0,
        dim_idle: state.view().opt(Opt::DimIdle) != 0,
        indicator_style: state.view().opt(Opt::IndicatorStyle).min(3) as u8,
        bar_bg: p.bg,
        bar_fg: p.text,
        bar_accent: p.accent,
    };
    draw_studio_live_stage(ctx, r, &cfg, &zones);
}

pub(super) fn draw_safety_footer(state: &mut StudioState, ctx: &mut UiCtx<'_>, r: RectI) {
    let m = ctx.tok.metrics;
    ctx.cv.fill_rect(r, ctx.tok.bg_sidebar);
    ctx.cv.hline(r.left as f32, r.right as f32, r.top as f32, ctx.tok.border_subtle, 1.0);

    let inner = r.inset(m.px(14), m.px(6));
    let mut row = FlexRow::new(inner, m.px(10));

    let restore_id = 30u32;
    let armed = state.armed_confirm == Some(restore_id);
    let restore_label = if armed {
        t!("Нажмите ещё раз для выхода", "Click again to restore & exit", zh: "再次点击确认恢复并退出")
    } else {
        t!("Приостановить и вернуть панель Windows", "Pause & Restore Taskbar", zh: "暂停并恢复原生任务栏")
    };
    let (rw, _) = ctx.cv.measure(restore_label, m.font_caption, 600, 0, false);
    let btn_w = (rw + m.px(24)).max(m.px(196)).min(inner.w() * 54 / 100);
    let btn_r = row.take_right(btn_w);
    state.bind(restore_id, StudioAction::PauseAndRestore);
    draw_button(
        ctx,
        restore_id,
        btn_r,
        restore_label,
        if armed { ButtonKind::ConfirmArmed } else { ButtonKind::Danger },
        true,
    );

    let alive = state.view().live.alive;
    let badge_col = if alive { ctx.tok.good } else { ctx.tok.warn };
    let dot_r = row.take_left(m.px(12));
    ctx.cv.circle(
        (dot_r.left + dot_r.right) as f32 * 0.5,
        (dot_r.top + dot_r.bottom) as f32 * 0.5,
        4.0 * m.scale,
        Some(badge_col),
        None,
    );
    let mem_mb = state.view().live.mem_mb;
    let mem_suffix = if mem_mb > 0.1 { format!(" · {mem_mb:.1} MB") } else { String::new() };
    let status = if let Some(rem) = state.view().live.remaining {
        tf!(
            "Песочница: {:02}:{:02}{}",
            "Sandbox trial: {:02}:{:02}{}",
            zh: "沙盒试用剩余 {:02}:{:02}{}",
            rem / 60,
            rem % 60,
            mem_suffix
        )
    } else if alive {
        format!("{}{mem_suffix}", t!("Автозащита активна", "Auto-recovery active", zh: "自动保护运行中"))
    } else {
        t!("Защита приостановлена", "Recovery paused", zh: "保护已暂停").to_string()
    };
    if !alive && state.view().live.remaining.is_none() {
        let rem_area = row.remaining();
        let en_lbl = t!("Включить", "Enable", zh: "开启保护");
        let (ew, _) = ctx.cv.measure(en_lbl, m.font_caption, 600, 0, false);
        let en_w = (ew + m.px(22)).max(m.px(78)).min(rem_area.w() / 2);
        let (tw, _) = ctx.cv.measure(&status, m.font_caption, 550, 0, false);
        let (txt_r, act_r) = rem_area.split_left((tw + m.px(8)).min((rem_area.w() - en_w - m.px(8)).max(0)), m.px(8));
        ctx.cv.text(&status, txt_r, m.font_caption, 550, ctx.tok.ink_secondary, TextAlign::Left, false);
        state.bind(33, StudioAction::StartWatchdog);
        draw_button(ctx, 33, act_r.split_left(en_w, 0).0, en_lbl, ButtonKind::Subtle, true);
    } else {
        ctx.cv.text(&status, row.remaining(), m.font_caption, 550, ctx.tok.ink_secondary, TextAlign::Left, false);
    }
}
