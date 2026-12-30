//! Studio Tab 1 — Layout & Multi-Monitor:
//! - Card 1: Screen edge, icon alignment, bar height, Floating Dock, Auto-Hide, plus collapsible
//!   "More layout tweaks" drawer (icon spacing, fit-content width, pin Start left, side titles).
//! - Card 2: Multi-monitor primary selector + secondary bars & module toggles.

use super::*;
use winrust_common::{
    ipc::StudioAnchor,
    style::{AutoHide, BAR_SIZES, Side},
};
use winrust_ui::{
    TextAlign,
    layout::{FlexCol, grid_cells, grid_total_height},
    widgets::{
        UiCtx, draw_chip_button, draw_expander_row, draw_monitor_card, draw_segmented_row,
        draw_switch_tile, row_cells,
    },
};

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    draw_docking(state, ctx, col);
    draw_monitors(state, ctx, col);
}

fn draw_docking(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(46);
    let hide_mode = state.view().hide;
    let hide_on = hide_mode != AutoHide::Off;
    let is_vert = state.view().vertical();

    let mut heights = vec![row_h, row_h, row_h, tile_h];
    if hide_on {
        heights.push(row_h);
    }
    heights.push(m.px(32));
    if state.expand_layout {
        heights.extend([row_h, tile_h]);
        if is_vert {
            heights.push(tile_h);
        }
    }

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Layout),
        ('\u{E740}', t!("Положение и размер", "Position & Size", zh: "停靠位置与尺寸", tw: "停靠位置與尺寸"), None),
        &heights,
        |ctx, inner| {
            let s_idx = match state.view().side {
                Side::Bottom => 0,
                Side::Top => 1,
                Side::Left => 2,
                Side::Right => 3,
            };
            state.bind(2000, StudioAction::SetSide(Side::Bottom));
            state.bind(2001, StudioAction::SetSide(Side::Top));
            state.bind(2002, StudioAction::SetSide(Side::Left));
            state.bind(2003, StudioAction::SetSide(Side::Right));
            draw_segmented_row(
                ctx,
                2000,
                inner.next(row_h),
                t!("Край экрана", "Screen Edge", zh: "停靠位置"),
                "",
                &[side_name(Side::Bottom), side_name(Side::Top), side_name(Side::Left), side_name(Side::Right)],
                s_idx,
            );

            let align_l = state.view().align_left;
            state.bind(2005, StudioAction::SetAlignLeft(false));
            state.bind(2006, StudioAction::SetAlignLeft(true));
            draw_segmented_row(
                ctx,
                2005,
                inner.next(row_h),
                t!("Выравнивание", "Icon Alignment", zh: "图标对齐"),
                "",
                &[t!("По центру", "Centered", zh: "居中"), t!("Слева", "Left", zh: "靠左")],
                usize::from(align_l),
            );

            let sz_idx = BAR_SIZES.iter().position(|&v| v == state.view().size).unwrap_or(2);
            for (i, &sz) in BAR_SIZES.iter().enumerate() {
                state.bind(2060 + i as u32, StudioAction::SetBarSize(sz));
            }
            let sz_labels: Vec<&str> = BAR_SIZES.iter().map(|&n| size_name(n)).collect();
            draw_segmented_row(ctx, 2060, inner.next(row_h), t!("Высота", "Taskbar Size", zh: "任务栏高度"), "", &sz_labels, sz_idx);

            let cells = row_cells(inner.next(tile_h), 2, m.gap_row);
            let is_bottom = state.view().side == Side::Bottom;
            let is_dock_style = ctx.tok.style == Style::Dock;
            let fl = is_bottom && (is_dock_style || state.view().floating);
            let fl_sub = if !is_bottom {
                t!("Только снизу", "Bottom edge only", zh: "仅底部停靠可用")
            } else if is_dock_style {
                t!("Активно в стиле «Док»", "On in Dock style", zh: "当前悬浮主题默认启用")
            } else {
                t!("Отступ и скругление", "Floating pill dock", zh: "留白并圆角悬浮")
            };
            let fl_t = state.switch_val(2010, fl);
            state.bind(2010, StudioAction::ToggleFloating);
            draw_switch_tile(
                ctx,
                2010,
                cells[0],
                t!("Плавающий док", "Floating Dock", zh: "悬浮胶囊 (Dock)"),
                fl_sub,
                fl,
                fl_t,
                !state.locked && is_bottom && !is_dock_style,
            );

            let ah_t = state.switch_val(2020, hide_on);
            state.bind(2020, StudioAction::SetAutoHide(if hide_on { AutoHide::Off } else { AutoHide::Smart }));
            let ah_sub = match hide_mode {
                AutoHide::Off => t!("Всегда на экране", "Always visible", zh: "常驻屏幕边缘"),
                AutoHide::Smart => t!("При перекрытии окном", "When overlapped", zh: "窗口遮挡时隐藏"),
                AutoHide::Always => t!("Всегда скрывать", "Always auto-hide", zh: "始终自动隐藏"),
            };
            draw_switch_tile(
                ctx,
                2020,
                cells[1],
                t!("Автоскрытие", "Auto-Hide", zh: "自动隐藏"),
                ah_sub,
                hide_on,
                ah_t,
                !state.locked,
            );

            if hide_on {
                let mode_idx = usize::from(hide_mode == AutoHide::Always);
                state.bind(2021, StudioAction::SetAutoHide(AutoHide::Smart));
                state.bind(2022, StudioAction::SetAutoHide(AutoHide::Always));
                draw_segmented_row(
                    ctx,
                    2021,
                    inner.next(row_h),
                    t!("Способ скрытия", "Hide Behavior", zh: "隐藏方式"),
                    "",
                    &[t!("При перекрытии", "Smart", zh: "仅窗口遮挡时"), t!("Всегда", "Always", zh: "始终隐藏")],
                    mode_idx,
                );
            }

            state.bind(2090, StudioAction::ToggleExpand(1));
            draw_expander_row(
                ctx,
                2090,
                inner.next(m.px(32)),
                t!("Дополнительные настройки макета", "More layout tweaks", zh: "更多布局微调"),
                t!("Интервал · ширина · Пуск", "Spacing · fit · Start", zh: "间距 · 随图标收缩 · 开始靠左"),
                state.expand_layout,
            );

            if state.expand_layout {
                let sp_choices = [1u32, 2, 0, 3, 4];
                let cur_sp = state.view().opt(Opt::Spacing);
                let sp_sel = sp_choices.iter().position(|&v| v == cur_sp).unwrap_or(2);
                for (i, &v) in sp_choices.iter().enumerate() {
                    state.bind(2080 + i as u32, StudioAction::SetOpt(Opt::Spacing, v));
                }
                draw_segmented_row(ctx, 2080, inner.next(row_h), t!("Интервал", "Icon Spacing", zh: "图标间距"), "", &["XS", "S", "M", "L", "XL"], sp_sel);

                let mcells = row_cells(inner.next(tile_h), 2, m.gap_row);
                let fit = state.view().opt(Opt::FitContent) != 0;
                let fit_t = state.switch_val(2011, fit);
                state.bind(2011, StudioAction::ToggleOpt(Opt::FitContent));
                draw_switch_tile(
                    ctx,
                    2011,
                    mcells[0],
                    t!("Ширина по значкам", "Fit Content Width", zh: "随图标收缩宽度"),
                    "",
                    fit,
                    fit_t,
                    !state.locked,
                );

                let sl = state.view().start_left;
                let sl_t = state.switch_val(2012, sl);
                state.bind(2012, StudioAction::ToggleStartLeft);
                draw_switch_tile(
                    ctx,
                    2012,
                    mcells[1],
                    t!("Пуск в углу", "Pin Start Left", zh: "开始按钮固定最左"),
                    if align_l { t!("Только при центре", "Centered mode only", zh: "居中对齐时生效") } else { "" },
                    sl,
                    sl_t,
                    !state.locked && !align_l,
                );

                if is_vert {
                    let st_on = state.view().opt(Opt::SideTitles) != 0;
                    let st_t = state.switch_val(2050, st_on);
                    state.bind(2050, StudioAction::ToggleOpt(Opt::SideTitles));
                    draw_switch_tile(
                        ctx,
                        2050,
                        inner.next(tile_h),
                        t!("Заголовки на боковой панели", "Window Titles on Side Bar", zh: "侧边栏显示窗口标题"),
                        "",
                        st_on,
                        st_t,
                        !state.locked,
                    );
                }
            }
        },
    );
    state.note_anchor(StudioAnchor::Layout, card.top);
}

fn draw_monitors(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let tile_h = m.px(44);
    let mon_card_h = m.px(54);
    let sec_on = state.view().second;
    let mons = state.view().monitors.clone();
    let multi = mons.len() > 1;

    let mut heights = Vec::new();
    if multi {
        let mon_cols = mons.len().clamp(1, 3);
        heights.push(grid_total_height(mon_cols, mon_card_h, m.gap_row, mons.len().min(3)));
    } else {
        heights.push(m.px(22));
    }
    heights.push(tile_h);
    if sec_on {
        heights.push(m.ctrl_h);
    }

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::MultiMonitor),
        ('\u{E7F4}', t!("Несколько мониторов", "Multi-Monitor", zh: "多显示器", tw: "多螢幕"), None),
        &heights,
        |ctx, inner| {
            if multi {
                let chosen_dev = state.view().chosen.clone();
                let list: Vec<_> = mons.iter().take(3).enumerate().map(|(i, (dev, rect, is_pri))| {
                    let w = rect[2] - rect[0];
                    let h = rect[3] - rect[1];
                    let name = if *is_pri {
                        tf!("Монитор {} (осн.)", "Display {} (Primary)", zh: "主显示器 #{}", i + 1)
                    } else {
                        tf!("Монитор {}", "Display {}", zh: "副屏 #{}", i + 1)
                    };
                    (dev.clone(), name, format!("{w}×{h}"), *is_pri)
                }).collect();
                let mon_cols = list.len().clamp(1, 3);
                let mg = inner.next(grid_total_height(mon_cols, mon_card_h, m.gap_row, list.len()));
                let cells = grid_cells(mg, mon_cols, mon_card_h, m.gap_row, m.gap_row, list.len());
                for (i, ((dev, name, res, is_pri), &cell)) in list.into_iter().zip(cells.iter()).enumerate() {
                    let id = 2100 + i as u32;
                    let selected = match &chosen_dev {
                        None => i == 0 || is_pri,
                        Some(c) => *c == dev,
                    };
                    state.bind(id, StudioAction::SetMonitor(dev));
                    draw_monitor_card(
                        ctx,
                        id,
                        cell,
                        &name,
                        &res,
                        selected.then_some(t!("Главн.", "Main", zh: "主栏")),
                        selected,
                        !state.locked,
                    );
                }
            } else {
                ctx.cv.text(
                    t!(
                        "Обнаружен 1 экран. При подключении второго здесь появится выбор главного монитора.",
                        "Single monitor detected. Connect another display to choose the primary taskbar screen.",
                        zh: "当前检测到 1 台显示器；接入扩展屏后可在此选择主任务栏屏幕。"
                    ),
                    inner.next(m.px(22)).inset(m.px(6), 0),
                    m.font_caption,
                    450,
                    ctx.tok.ink_secondary,
                    TextAlign::Left,
                    false,
                );
            }

            let c1 = row_cells(inner.next(tile_h), 2, m.gap_row);
            let sec_t = state.switch_val(2110, sec_on);
            state.bind(2110, StudioAction::ToggleSecondBars);
            draw_switch_tile(ctx, 2110, c1[0], t!("Панель на всех экранах", "Secondary Bars", zh: "副屏独立任务栏"), "", sec_on, sec_t, !state.locked);

            let own = state.view().opt(Opt::OwnMonitor) != 0;
            let own_t = state.switch_val(2111, own);
            state.bind(2111, StudioAction::ToggleOpt(Opt::OwnMonitor));
            draw_switch_tile(ctx, 2111, c1[1], t!("Только окна своего экрана", "Own Screen Windows", zh: "仅显示各自屏幕窗口"), "", own, own_t, !state.locked);

            if sec_on {
                let row_r = inner.next(m.ctrl_h);
                let (lbl_r, chips_r) = row_r.split_left(m.px(92), m.px(8));
                ctx.cv.text(t!("На 2-м экране", "Secondary", zh: "副屏组件"), lbl_r.inset(m.px(6), 0), m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
                let items = [
                    (2120u32, Opt::SecondNoStart, t!("Пуск", "Start", zh: "开始")),
                    (2121, Opt::SecondNoPins, t!("Закрепл.", "Pins", zh: "固定应用")),
                    (2122, Opt::SecondNoTray, t!("Трей", "Tray", zh: "托盘")),
                    (2123, Opt::SecondNoClock, t!("Часы", "Clock", zh: "时钟")),
                ];
                let chip_cells = row_cells(chips_r, 4, m.px(6));
                for ((id, opt_k, label), &cr) in items.into_iter().zip(chip_cells.iter()) {
                    let on = state.view().opt(opt_k) == 0;
                    let txt = if on { format!("✓ {label}") } else { label.to_string() };
                    state.bind(id, StudioAction::ToggleOpt(opt_k));
                    draw_chip_button(ctx, id, cr, &txt, on, !state.locked);
                }
            }
        },
    );
    state.note_anchor(StudioAnchor::MultiMonitor, card.top);
}
