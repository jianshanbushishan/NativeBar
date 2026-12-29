//! Studio Tab 8 — System & Safety (`sub 0`: Accessibility, Font & 15 Languages;
//! `sub 1`: Crash Recovery Status with live RAM & Enable CTA, Explicit Target-Tab Reset & Factory Reset).

use super::*;
use winrust_common::{
    Lang,
    ipc::{self, StudioAnchor},
    style as st,
};
use winrust_ui::{
    TextAlign,
    layout::{FlexCol, FlexRow, grid_cells, grid_total_height},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_chip_button, draw_segmented_row, draw_switch_tile,
        row_cells,
    },
};

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol, sub: usize) {
    if sub == 1 {
        draw_safety(state, ctx, col);
    } else {
        draw_a11y(state, ctx, col);
    }
}

fn draw_a11y(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(44);
    let hc = st::high_contrast();
    let rm = !winrust_common::motion::enabled();
    let show_notice = hc || rm;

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

    let mut heights = Vec::new();
    if show_notice {
        heights.push(m.px(28));
    }
    heights.extend([row_h, row_h, tile_h, lang_grid_h]);

    draw_card_block(
        ctx,
        col,
        false,
        ('\u{E776}', t!("Доступность и язык", "Accessibility & Language", zh: "无障碍与语言"), None),
        &heights,
        |ctx, inner| {
            if show_notice {
                let msg = match (hc, rm) {
                    (true, true) => t!("Включены высокий контраст и уменьшение анимации", "High Contrast & Reduced Motion active", zh: "已启用高对比度与减弱动画"),
                    (true, false) => t!("Включён режим высокого контраста", "High Contrast active", zh: "已启用高对比度外观"),
                    _ => t!("Включено уменьшение анимации", "Reduced Motion active", zh: "已减弱动态效果"),
                };
                ctx.cv.text(msg, inner.next(m.px(28)).inset(m.px(10), 0), m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
            }

            let pcts = [85u32, 100, 110, 125];
            let cur_pct = match crate::opt(Opt::FontPct) { 0 => 100, v => v };
            let p_idx = pcts.iter().position(|&v| v == cur_pct).unwrap_or(1);
            for (i, &v) in pcts.iter().enumerate() {
                state.bind(5010 + i as u32, StudioAction::SetOpt(Opt::FontPct, if v == 100 { 0 } else { v }));
            }
            draw_segmented_row(ctx, 5010, inner.next(row_h), t!("Масштаб текста", "Font Scale", zh: "界面字体缩放"), "", &["85%", "100%", "110%", "125%"], p_idx);

            for (i, &(name, _)) in fonts.iter().enumerate() {
                state.bind(5020 + i as u32, StudioAction::SetCustomFont(name.to_string()));
            }
            let f_refs: Vec<&str> = fonts.iter().map(|&(_, l)| l).collect();
            draw_segmented_row(ctx, 5020, inner.next(row_h), t!("Шрифт", "UI Font", zh: "界面字体族"), "", &f_refs, f_idx);

            let ic = crate::opt(Opt::NoIconContrast) == 0;
            let ic_t = state.switch_val(5000, ic);
            state.bind(5000, StudioAction::ToggleOpt(Opt::NoIconContrast));
            draw_switch_tile(ctx, 5000, inner.next(tile_h), t!("Коррекция контраста иконок", "Icon Contrast Boost", zh: "单色图标对比度自动增强"), t!("Автоинверсия под фон", "Adapts to bar surface", zh: "随深浅背景自动反色提亮"), ic, ic_t, !state.locked);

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
}

fn draw_safety(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let alive = ipc::reshell_is_alive();
    let mem_mb = winrust_common::proc::current_working_set_mb();
    let badge_txt = if alive {
        if mem_mb > 0.1 {
            tf!("Работает · {mem_mb:.1} MB", "Active · {mem_mb:.1} MB", zh: "运行中 · {mem_mb:.1} MB")
        } else {
            t!("Работает", "Active", zh: "运行中").to_string()
        }
    } else {
        t!("Защита на паузе", "Paused", zh: "保护已暂停").to_string()
    };
    let badge_col = if alive { ctx.tok.good } else { ctx.tok.warn };
    let chip_grid_h = grid_total_height(4, m.ctrl_h, m.px(6), 8);

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::SystemSafety),
        ('\u{E777}', t!("Защита и сброс", "Safety & Resets", zh: "崩溃自动保护与重置"), Some((badge_txt.as_str(), badge_col))),
        &[m.px(40), chip_grid_h, m.ctrl_h],
        |ctx, inner| {
            let desc_r = inner.next(m.px(40));
            ctx.cv.round_box(desc_r, m.radius_ctrl, Some(ctx.tok.bg_input), Some((ctx.tok.border_subtle, 1.0)));
            let mut row = FlexRow::new(desc_r.inset(m.px(10), m.px(6)), m.px(10));
            if !alive {
                let en_lbl = t!("Включить защиту", "Enable Recovery", zh: "一键开启保护");
                let (ew, _) = ctx.cv.measure(en_lbl, m.font_caption, 600, 0, false);
                let btn_w = (ew + m.px(24)).max(m.px(116)).min(row.remaining().w() / 2);
                let btn_r = row.take_right(btn_w);
                state.bind(5180, StudioAction::StartWatchdog);
                draw_button(ctx, 5180, btn_r, en_lbl, ButtonKind::Primary, true);
            }
            let desc = if alive {
                t!("При сбое процесса панель автоматически перезапустится или вернёт панель Windows.", "If topbar crashes, recovery automatically restarts it or restores Windows' taskbar.", zh: "进程异常退出时将在 5 秒内自动拉起或恢复 Windows 原生任务栏。")
            } else {
                t!("Служба защиты не запущена. Включите её для автоматического восстановления.", "Recovery service is currently paused. Enable it to protect your taskbar.", zh: "保护服务当前未运行，建议立即开启确保桌面稳定。")
            };
            ctx.cv.text(desc, row.remaining(), m.font_caption, 500, ctx.tok.ink_secondary, TextAlign::Left, true);

            let gr = inner.next(chip_grid_h);
            let cells = grid_cells(gr, 4, m.ctrl_h, m.px(6), m.px(6), 8);
            for (idx, &cell) in cells.iter().enumerate() {
                let (_, lbl) = tab_meta(idx);
                let id = 5190 + idx as u32;
                state.bind(id, StudioAction::SetResetTarget(idx));
                draw_chip_button(ctx, id, cell, lbl, state.reset_target == idx, !state.locked);
            }

            let action_row = row_cells(inner.next(m.ctrl_h), 2, m.gap_row);
            let rp_id = 5200u32;
            let rp_armed = state.armed_confirm == Some(rp_id);
            state.bind(rp_id, StudioAction::ResetPillar(state.reset_target));
            draw_button(
                ctx,
                rp_id,
                action_row[0],
                if rp_armed {
                    t!("Подтвердить сброс", "Click again to reset", zh: "再次点击确认重置")
                } else {
                    t!("Сбросить выбранный раздел", "Reset Selected Tab", zh: "重置所选分类")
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
                action_row[1],
                if ra_armed {
                    t!("Подтвердить полный сброс!", "Click again to factory reset!", zh: "再次点击恢复出厂！")
                } else {
                    t!("Сбросить всё", "Factory Reset All", zh: "恢复全部出厂设置")
                },
                if ra_armed { ButtonKind::ConfirmArmed } else { ButtonKind::Danger },
                !state.locked,
            );
        },
    );
    state.note_anchor(StudioAnchor::SystemSafety, card.top);
}
