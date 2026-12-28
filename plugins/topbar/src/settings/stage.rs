//! Minimalist WinRust Studio Live Bar Stage (with collapse toggle & 4-edge live preview)
//! and plain-language ReShell safety footer.

use super::*;
use winrust_common::{
    ipc::{self, StudioAnchor},
    style::{self as st, Side},
};
use winrust_ui::{
    TextAlign,
    layout::{FlexRow, RectI},
    widgets::{ButtonKind, StageZoneSpec, UiCtx, draw_button, draw_studio_live_stage},
};

pub(super) fn draw_top_stage(state: &mut StudioState, ctx: &mut UiCtx<'_>, r: RectI) {
    let zones = [
        StageZoneSpec {
            id: 20,
            label: t!("Пуск", "Start", zh: "开始", tw: "開始", ja: "スタート"),
            glyph: '\u{E71D}',
            weight: 2,
            highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::Modules)),
        },
        StageZoneSpec {
            id: 21,
            label: t!("Приложения", "Apps", zh: "应用", tw: "應用", ja: "アプリ"),
            glyph: '\u{E737}',
            weight: 5,
            highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::Layout | StudioAnchor::MultiMonitor)),
        },
        StageZoneSpec {
            id: 22,
            label: t!("Монитор", "Stats", zh: "监控", tw: "監控", ja: "監視"),
            glyph: '\u{E9D9}',
            weight: 2,
            highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::Telemetry)),
        },
        StageZoneSpec {
            id: 23,
            label: t!("Трей", "Tray", zh: "托盘", tw: "系統匣", ja: "トレイ"),
            glyph: '\u{E712}',
            weight: 2,
            highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::TrayManager)),
        },
        StageZoneSpec {
            id: 24,
            label: t!("Часы", "Clock", zh: "时钟", tw: "時鐘", ja: "時計"),
            glyph: '\u{E823}',
            weight: 2,
            highlighted: matches!(state.anchor_highlight, Some(StudioAnchor::ClockFormat)),
        },
    ];
    for (id, anchor) in [
        (20u32, StudioAnchor::Modules),
        (21, StudioAnchor::Layout),
        (22, StudioAnchor::Telemetry),
        (23, StudioAnchor::TrayManager),
        (24, StudioAnchor::ClockFormat),
    ] {
        state.bind(id, StudioAction::JumpAnchor(anchor));
    }
    state.bind(25, StudioAction::TogglePreviewCollapse);

    let side_idx = match st::side() {
        Side::Bottom => 0,
        Side::Top => 1,
        Side::Left => 2,
        Side::Right => 3,
    };
    let p = st::pal();
    let title = t!("Предпросмотр", "Live Preview", zh: "实时预览", tw: "即時預覽", ja: "プレビュー");
    let col_lbl = if state.preview_collapsed {
        t!("Показать", "Show", zh: "展开", tw: "展開")
    } else {
        t!("Скрыть", "Hide", zh: "收起", tw: "收合")
    };
    draw_studio_live_stage(
        ctx,
        r,
        title,
        25,
        col_lbl,
        state.preview_collapsed,
        &zones,
        side_idx,
        st::floating() || style() == Style::Dock,
        crate::opt(Opt::FlatBar) != 0,
        p.bg,
        p.text,
        p.accent,
    );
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
    let btn_w = m.px(if armed { 220 } else { 196 }).min(inner.w() * 46 / 100);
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

    let alive = ipc::reshell_is_alive();
    let badge_col = if alive { ctx.tok.good } else { ctx.tok.warn };
    let dot_r = row.take_left(m.px(12));
    ctx.cv.circle(
        (dot_r.left + dot_r.right) as f32 * 0.5,
        (dot_r.top + dot_r.bottom) as f32 * 0.5,
        4.0 * m.scale,
        Some(badge_col),
        None,
    );
    let status = if let Some(rem) = ipc::sandbox_remaining_secs() {
        tf!(
            "Песочница: {:02}:{:02}",
            "Sandbox trial: {:02}:{:02}",
            zh: "沙盒试用剩余 {:02}:{:02}",
            rem / 60,
            rem % 60
        )
    } else if alive {
        t!(
            "Автозащита от сбоев активна",
            "Crash recovery active",
            zh: "自动保护运行中"
        )
        .to_string()
    } else {
        t!(
            "Автозащита не запущена",
            "Crash recovery paused",
            zh: "自动保护未运行"
        )
        .to_string()
    };
    ctx.cv.text(&status, row.remaining(), m.font_caption, 550, ctx.tok.ink_secondary, TextAlign::Left, false);
}
