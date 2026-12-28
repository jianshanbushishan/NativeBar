//! Studio Pillar 4 — Accessibility, Typography, 15 Languages, Watchdog Status & Safe Resets.

use super::*;
use winrust_common::{
    Lang,
    ipc::{self, StudioAnchor},
    style as st,
};
use winrust_ui::{
    TextAlign,
    layout::{FlexCol, grid_cells, grid_total_height},
    widgets::{ButtonKind, UiCtx, draw_button, draw_segmented_row, draw_switch_row},
};

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;

    // 1. Accessibility & Typography
    let fonts = [
        ("", t!("По умолч.", "System", zh: "系统默认")),
        ("Segoe UI Variable Text", "Variable"),
        ("Microsoft YaHei UI", "YaHei"),
        ("JetBrains Mono", "Mono"),
    ];
    let cur_font = st::custom_ui_font().unwrap_or_default();
    let f_idx = fonts.iter().position(|&(k, _)| k.eq_ignore_ascii_case(&cur_font)).unwrap_or(0);

    let langs = [
        Lang::En, Lang::Ru, Lang::Zh, Lang::ZhTw, Lang::Ja, Lang::Ko,
        Lang::De, Lang::Fr, Lang::Es, Lang::Pt, Lang::Cs, Lang::Tr,
        Lang::Uk, Lang::Ar, Lang::Pl,
    ];
    let lang_grid_h = grid_total_height(3, m.ctrl_h, m.px(6), langs.len());

    draw_card_block(
        ctx,
        col,
        false,
        ('\u{E776}', t!("Доступность, шрифт и язык", "Accessibility, Typography & Language", zh: "无障碍、字体缩放与 15 国语言"), None),
        &[row_h, row_h, row_h, row_h, lang_grid_h],
        |ctx, inner| {
            let hc = st::high_contrast();
            let rm = !winrust_common::motion::enabled();
            let info = tf!(
                "Контраст: {} · Анимация: {}",
                "OS High Contrast: {} · Motion: {}",
                zh: "系统高对比度：{} · 动态效果：{}",
                if hc { "ON" } else { "OFF" },
                if rm { "Reduced" } else { "Full" }
            );
            ctx.cv.text(&info, inner.next(row_h).inset(m.px(12), 0), m.font_body, 550, ctx.tok.ink_secondary, TextAlign::Left, false);

            let ic = crate::opt(Opt::NoIconContrast) == 0;
            let ic_t = state.switch_val(5000, ic);
            state.bind(5000, StudioAction::ToggleOpt(Opt::NoIconContrast));
            draw_switch_row(ctx, 5000, inner.next(row_h), t!("Коррекция контраста иконок", "Monochrome Icon Contrast Boost", zh: "单色图标对比度自动增强"), "", ic, ic_t);

            let pcts = [85u32, 100, 110, 125];
            let cur_pct = match crate::opt(Opt::FontPct) { 0 => 100, v => v };
            let p_idx = pcts.iter().position(|&v| v == cur_pct).unwrap_or(1);
            for (i, &v) in pcts.iter().enumerate() {
                state.bind(5010 + i as u32, StudioAction::SetOpt(Opt::FontPct, if v == 100 { 0 } else { v }));
            }
            draw_segmented_row(ctx, 5010, inner.next(row_h), t!("Масштаб текста", "UI Font Scale", zh: "界面字体缩放"), "", &["85%", "100%", "110%", "125%"], p_idx);

            for (i, &(name, _)) in fonts.iter().enumerate() {
                state.bind(5020 + i as u32, StudioAction::SetCustomFont(name.to_string()));
            }
            let f_refs: Vec<&str> = fonts.iter().map(|&(_, l)| l).collect();
            draw_segmented_row(ctx, 5020, inner.next(row_h), t!("Шрифт интерфейса", "UI Font Family", zh: "自定义界面字体"), "", &f_refs, f_idx);

            let gr = inner.next(lang_grid_h);
            let cells = grid_cells(gr, 3, m.ctrl_h, m.px(6), m.px(6), langs.len());
            let cur_lang = lang!();
            for (i, (&l, &cell)) in langs.iter().zip(cells.iter()).enumerate() {
                let id = 5100 + i as u32;
                state.bind(id, StudioAction::SetLang(l));
                draw_button(ctx, id, cell, l.name(), if l == cur_lang { ButtonKind::Primary } else { ButtonKind::Secondary }, true);
            }
        },
    );

    // 2. Safety & Watchdog
    let alive = ipc::reshell_is_alive();
    let badge = if alive {
        (t!("Защита OK", "Active", zh: "看门狗在线"), ctx.tok.good)
    } else {
        (t!("Ожидание", "Standby", zh: "未运行"), ctx.tok.warn)
    };
    let saf_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::SystemSafety),
        ('\u{E777}', t!("Безопасность и сброс", "Watchdog Safety & Resets", zh: "安全守护与恢复出厂"), Some(badge)),
        &[row_h, m.ctrl_h, m.ctrl_h],
        |ctx, inner| {
            let desc = if alive {
                t!("ReShell отслеживает состояние topbar и вернёт панель Windows при сбое.", "ReShell monitors topbar and automatically restores Explorer's taskbar on crash.", zh: "ReShell 实时守护 topbar，异常崩溃时自动拉起或恢复系统原生任务栏。")
            } else {
                t!("Вы можете безопасно приостановить topbar и вернуть панель Windows в любой момент.", "You can safely pause topbar and restore the stock Windows taskbar anytime.", zh: "可随时点击下方按钮安全暂停并恢复 Windows 原生任务栏。")
            };
            ctx.cv.text(desc, inner.next(row_h).inset(m.px(12), 0), m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, true);

            let rp_id = 5200u32;
            let rp_armed = state.armed_confirm == Some(rp_id);
            state.bind(rp_id, StudioAction::ResetPillar(state.active_pillar));
            draw_button(
                ctx,
                rp_id,
                inner.next(m.ctrl_h),
                if rp_armed {
                    t!("Подтвердить сброс раздела", "Click again to reset this pillar", zh: "再次点击确认重置")
                } else {
                    t!("Сбросить текущий раздел", "Reset Current Pillar", zh: "重置当前分类")
                },
                if rp_armed { ButtonKind::ConfirmArmed } else { ButtonKind::Secondary },
                !state.locked,
            );

            let ra_id = 5201u32;
            let ra_armed = state.armed_confirm == Some(ra_id);
            state.bind(ra_id, StudioAction::ResetAll);
            draw_button(
                ctx,
                ra_id,
                inner.next(m.ctrl_h),
                if ra_armed {
                    t!("Подтвердить полный сброс!", "Click again to factory reset all!", zh: "再次点击确认恢复出厂设置！")
                } else {
                    t!("Сбросить все настройки до заводских", "Factory Reset All Settings", zh: "恢复全部出厂默认设置")
                },
                if ra_armed { ButtonKind::ConfirmArmed } else { ButtonKind::Danger },
                !state.locked,
            );
        },
    );
    state.note_anchor(StudioAnchor::SystemSafety, saf_card.top);
}
