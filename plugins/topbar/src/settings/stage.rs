//! ReShell crash-recovery safety footer with real working-set RAM readout and two-click restore.

use super::*;
use winrust_ui::{
    TextAlign,
    layout::{FlexRow, RectI},
    widgets::{ButtonKind, UiCtx, draw_button},
};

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
        t!("Вернуть панель Windows", "Pause & Restore Taskbar", zh: "暂停并恢复原生任务栏")
    };
    let (rw, _) = ctx.cv.measure(restore_label, m.font_caption, 600, 0, false);
    let btn_w = (rw + m.px(24)).max(m.px(164)).min(inner.w() * 54 / 100);
    let btn_r = row.take_right(btn_w);
    state.bind(restore_id, StudioAction::PauseAndRestore);
    draw_button(
        ctx,
        restore_id,
        btn_r,
        restore_label,
        if armed { ButtonKind::ConfirmArmed } else { ButtonKind::Danger },
        state.pending_save.is_none(),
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
    let status = if state.failed_save() {
        t!("Не сохранено", "Unsaved changes", zh: "修改尚未保存").to_string()
    } else if state.pending_save.is_some() {
        t!("Сохранение…", "Saving…", zh: "正在保存…").to_string()
    } else if let Some(rem) = state.view().live.remaining {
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
        let en_w = (ew + m.px(22)).max(m.px(76)).min(rem_area.w() / 2);
        let (tw, _) = ctx.cv.measure(&status, m.font_caption, 550, 0, false);
        let (txt_r, act_r) = rem_area.split_left((tw + m.px(8)).min((rem_area.w() - en_w - m.px(8)).max(0)), m.px(8));
        ctx.cv.text(&status, txt_r, m.font_caption, 550, ctx.tok.ink_secondary, TextAlign::Left, false);
        state.bind(33, StudioAction::StartWatchdog);
        draw_button(ctx, 33, act_r.split_left(en_w, 0).0, en_lbl, ButtonKind::Subtle, true);
    } else {
        ctx.cv.text(&status, row.remaining(), m.font_caption, 550, ctx.tok.ink_secondary, TextAlign::Left, false);
    }
}
