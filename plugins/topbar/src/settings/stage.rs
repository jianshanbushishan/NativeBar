//! WinRust Studio Interactive Live Bar Stage (top preview) & ReShell Safety Footer.

use super::*;
use winrust_common::ipc::{self, StudioAnchor};
use winrust_ui::layout::{FlexRow, RectI};
use winrust_ui::widgets::{ButtonKind, StageZoneSpec, UiCtx, draw_button, draw_live_bar_stage};
use winrust_ui::{TextAlign, UiRole};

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
            label: t!("Мониторинг", "Telemetry", zh: "遥测", tw: "遙測", ja: "テレメトリ"),
            glyph: '\u{E9D9}',
            weight: 3,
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
    let anchors = [
        (20u32, StudioAnchor::Modules),
        (21, StudioAnchor::Layout),
        (22, StudioAnchor::Telemetry),
        (23, StudioAnchor::TrayManager),
        (24, StudioAnchor::ClockFormat),
    ];
    for (id, anchor) in anchors {
        state.bind(id, StudioAction::JumpAnchor(anchor));
    }
    let p = i18n::style::pal();
    let caption = t!(
        "Интерактивный предпросмотр — нажмите область для перехода к настройкам",
        "Interactive Live Bar Stage — click any zone to jump to its settings",
        zh: "可交互动态预览台 — 点击任意区块直接跳转并高亮对应设置",
        tw: "互動式即時預覽台 — 點擊任意區塊直接跳轉並醒目提示對應設定",
        ja: "インタラクティブ ライブ プレビュー — 各ゾーンをクリックして設定へ移動"
    );
    draw_live_bar_stage(
        ctx,
        r,
        caption,
        &zones,
        i18n::style::floating() || style() == Style::Dock,
        p.bg,
        p.text,
        p.accent,
    );
}

pub(super) fn draw_safety_footer(state: &mut StudioState, ctx: &mut UiCtx<'_>, r: RectI) {
    let m = ctx.tok.metrics;
    ctx.cv.fill_rect(r, ctx.tok.bg_sidebar);
    ctx.cv.hline(r.left as f32, r.right as f32, r.top as f32, ctx.tok.border_subtle, 1.0);

    let inner = r.inset(m.px(14), m.px(8));
    let mut row = FlexRow::new(inner, m.px(10));

    let restore_id = 30u32;
    let armed = state.armed_confirm == Some(restore_id);
    let restore_label = if armed {
        t!("Нажмите ещё раз для выхода", "Click again to restore & exit", zh: "再次点击以恢复并退出")
    } else {
        t!("Приостановить и вернуть панель Windows", "Pause & Restore Taskbar", zh: "暂停并恢复系统任务栏")
    };
    let btn_w = m.px(if armed { 220 } else { 200 }).min(inner.w() * 44 / 100);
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
    let dot_r = row.take_left(m.px(14));
    ctx.cv.circle(
        (dot_r.left + dot_r.right) as f32 * 0.5,
        (dot_r.top + dot_r.bottom) as f32 * 0.5,
        4.5 * m.scale,
        Some(badge_col),
        None,
    );
    let status = if let Some(rem) = ipc::sandbox_remaining_secs() {
        tf!(
            "Песочница: {:02}:{:02} · ReShell {}",
            "Sandbox Trial: {:02}:{:02} · ReShell {}",
            zh: "沙盒试用剩余 {:02}:{:02} · ReShell 守护{}",
            rem / 60,
            rem % 60,
            if alive { "OK" } else { "OFF" }
        )
    } else if alive {
        t!(
            "ReShell активен — защита от сбоев включена",
            "ReShell Watchdog active — crash recovery ready",
            zh: "ReShell 看门狗在线 — 崩溃自动恢复已就绪"
        )
        .to_string()
    } else {
        t!(
            "ReShell не обнаружен (безопасное восстановление доступно)",
            "ReShell standby — manual restore always available",
            zh: "ReShell 未运行（仍可随时一键恢复原生任务栏）"
        )
        .to_string()
    };
    let text_r = row.remaining();
    ctx.cv.text(&status, text_r, m.font_caption, 550, ctx.tok.ink_secondary, TextAlign::Left, false);

    let _ = UiRole::Button;
}
