//! Studio Tab 1 — Layout & Multi-Monitor (`sub 0`: Visual 4-edge picker with center label,
//! docking & sizing; `sub 1`: Clickable monitor topology cards & secondary bar modules).

use super::*;
use winrust_common::{
    ipc::StudioAnchor,
    style::{AutoHide, BAR_SIZES, Side},
};
use winrust_ui::{
    TextAlign,
    layout::{FlexCol, grid_cells, grid_total_height},
    widgets::{UiCtx, draw_edge_picker, draw_monitor_card, draw_segmented_row, draw_switch_tile, row_cells},
};

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol, sub: usize) {
    if sub == 1 {
        draw_monitors(state, ctx, col);
    } else {
        draw_docking(state, ctx, col);
    }
}

fn draw_docking(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(48);
    let top_h = m.px(108);
    let hide_mode = state.view().hide;
    let hide_on = hide_mode != AutoHide::Off;
    let is_vert = state.view().vertical();

    let mut heights = vec![top_h, row_h];
    if hide_on {
        heights.push(row_h);
        heights.push(row_h);
    }
    if is_vert {
        heights.push(tile_h);
    }
    heights.extend([row_h, row_h, row_h]);

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Layout),
        ('\u{E740}', t!("Положение и размер", "Docking & Sizing", zh: "停靠边缘、形态与尺寸"), None),
        &heights,
        |ctx, inner| {
            let top_r = inner.next(top_h);
            let (edge_r, right_r) = top_r.split_left(m.px(208), m.px(14));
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
            draw_edge_picker(
                ctx,
                2000,
                edge_r,
                s_idx,
                [side_name(Side::Bottom), side_name(Side::Top), side_name(Side::Left), side_name(Side::Right)],
                t!("Экран", "Screen", zh: "屏幕"),
                !state.locked,
            );

            let mut rc = FlexCol::new(right_r, m.gap_row);
            let is_bottom = state.view().side == Side::Bottom;
            let is_dock_style = ctx.tok.style == Style::Dock;
            let fl = is_bottom && (is_dock_style || state.view().floating || state.view().opt(Opt::FloatDock) != 0);
            let fl_sub = if !is_bottom {
                t!("Только у нижнего края", "Bottom edge only", zh: "仅在底部停靠时生效")
            } else if is_dock_style {
                t!("Всегда в стиле «Док»", "Always on in Dock style", zh: "当前「悬浮停靠」主题默认启用")
            } else {
                t!("Отступ от края экрана", "Lifted pill style", zh: "与边缘留白并圆角显示")
            };
            let fl_t = state.switch_val(2010, fl);
            state.bind(2010, StudioAction::ToggleFloating);
            draw_switch_tile(
                ctx,
                2010,
                rc.next(tile_h),
                t!("Плавающая капсула", "Floating Dock", zh: "悬浮胶囊模式 (Dock)"),
                fl_sub,
                fl,
                fl_t,
                !state.locked && is_bottom && !is_dock_style,
            );

            let fit = state.view().opt(Opt::FitContent) != 0;
            let fit_t = state.switch_val(2011, fit);
            state.bind(2011, StudioAction::ToggleOpt(Opt::FitContent));
            draw_switch_tile(
                ctx,
                2011,
                rc.next(tile_h),
                t!("Ширина по значкам", "Fit Content Width", zh: "自适应内容宽度"),
                t!("Сжимает до иконок", "Shrinks to active icons", zh: "随图标数量自动收缩"),
                fit,
                fit_t,
                !state.locked,
            );

            let ah_idx = match hide_mode {
                AutoHide::Off => 0,
                AutoHide::Smart => 1,
                AutoHide::Always => 2,
            };
            state.bind(2020, StudioAction::SetAutoHide(AutoHide::Off));
            state.bind(2021, StudioAction::SetAutoHide(AutoHide::Smart));
            state.bind(2022, StudioAction::SetAutoHide(AutoHide::Always));
            draw_segmented_row(
                ctx,
                2020,
                inner.next(row_h),
                t!("Автоскрытие", "Auto-Hide", zh: "智能自动隐藏"),
                "",
                &[t!("Выкл.", "Off", zh: "关闭"), t!("Умное", "Smart", zh: "窗口遮挡时"), t!("Всегда", "Always", zh: "始终隐藏")],
                ah_idx,
            );

            if hide_on {
                let delays = [(1u32, "0s"), (500, "0.5s"), (2000, "2s"), (5000, "5s")];
                let cur_d = match state.view().opt(Opt::HideDelay) { 0 => 2000, v => v };
                let d_idx = delays.iter().position(|&(k, _)| k == cur_d).unwrap_or(2);
                for (i, &(v, _)) in delays.iter().enumerate() {
                    state.bind(2030 + i as u32, StudioAction::SetHideDelay(v));
                }
                let d_labels: Vec<&str> = delays.iter().map(|&(_, l)| l).collect();
                draw_segmented_row(ctx, 2030, inner.next(row_h), t!("Задержка", "Hide Delay", zh: "隐藏延迟"), "", &d_labels, d_idx);

                let sp_idx = state.view().slide;
                for i in 0..3u32 {
                    state.bind(2040 + i, StudioAction::SetHideSlide(i));
                }
                draw_segmented_row(ctx, 2040, inner.next(row_h), t!("Анимация", "Slide Speed", zh: "滑出动画"), "", &[t!("Обычн.", "Normal", zh: "标准"), t!("Быстр.", "Fast", zh: "快速"), t!("Выкл.", "Off", zh: "关闭")], sp_idx.min(2));
            }

            if is_vert {
                let st_on = state.view().opt(Opt::SideTitles) != 0;
                let st_t = state.switch_val(2050, st_on);
                state.bind(2050, StudioAction::ToggleOpt(Opt::SideTitles));
                draw_switch_tile(ctx, 2050, inner.next(tile_h), t!("Заголовки на боковой панели", "Window Titles on Side Bar", zh: "侧边栏显示窗口标题"), "", st_on, st_t, !state.locked);
            }

            let sz_idx = BAR_SIZES.iter().position(|&v| v == state.view().size).unwrap_or(2);
            for (i, &sz) in BAR_SIZES.iter().enumerate() {
                state.bind(2060 + i as u32, StudioAction::SetBarSize(sz));
            }
            let sz_labels: Vec<&str> = BAR_SIZES.iter().map(|&n| size_name(n)).collect();
            draw_segmented_row(ctx, 2060, inner.next(row_h), t!("Высота", "Bar Height", zh: "任务栏高度"), "", &sz_labels, sz_idx);

            let ic_choices = [0u32, 16, 20, 24, 28, 32];
            let cur_ic = state.view().opt(Opt::AppIconPx);
            let ic_idx = ic_choices.iter().position(|&v| v == cur_ic).unwrap_or(0);
            let ic_labels = [t!("Авто", "Auto", zh: "自动"), "16", "20", "24", "28", "32"];
            for (i, &ic) in ic_choices.iter().enumerate() {
                state.bind(2070 + i as u32, StudioAction::SetOpt(Opt::AppIconPx, ic));
            }
            draw_segmented_row(ctx, 2070, inner.next(row_h), t!("Значки", "Icon Size", zh: "应用图标尺寸"), "", &ic_labels, ic_idx);

            let sp_choices = [1u32, 2, 0, 3, 4];
            let cur_sp = state.view().opt(Opt::Spacing);
            let sp_sel = sp_choices.iter().position(|&v| v == cur_sp).unwrap_or(2);
            for (i, &v) in sp_choices.iter().enumerate() {
                state.bind(2080 + i as u32, StudioAction::SetOpt(Opt::Spacing, v));
            }
            draw_segmented_row(ctx, 2080, inner.next(row_h), t!("Интервал", "Spacing", zh: "按钮间距"), "", &["XS", "S", "M", "L", "XL"], sp_sel);
        },
    );
    state.note_anchor(StudioAnchor::Layout, card.top);
}

fn draw_monitors(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let tile_h = m.px(44);
    let mon_card_h = m.px(58);
    let sec_on = state.view().second;
    let mons = state.view().monitors.clone();

    let mut entries: Vec<(String, String, String)> = Vec::new();
    let chosen_dev = state.view().chosen.clone();
    if mons.is_empty() {
        entries.push((String::new(), t!("Основной монитор", "Primary Display", zh: "主显示器").into(), "—".into()));
    } else {
        for (i, (dev, rect, is_pri)) in mons.iter().take(3).enumerate() {
            let w = rect[2] - rect[0];
            let h = rect[3] - rect[1];
            let name = if *is_pri {
                tf!("Монитор {} (осн.)", "Display {} (Primary)", zh: "主显示器 #{}", i + 1)
            } else {
                tf!("Монитор {}", "Display {}", zh: "副屏 #{}", i + 1)
            };
            entries.push((dev.clone(), name, format!("{w}×{h}")));
        }
    }
    let mon_cols = entries.len().clamp(1, 3);
    let mon_grid_h = grid_total_height(mon_cols, mon_card_h, m.gap_row, entries.len());

    let mut heights = vec![mon_grid_h, tile_h, tile_h];
    if sec_on {
        heights.push(m.px(20));
        heights.push(tile_h);
        heights.push(tile_h);
    }
    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::MultiMonitor),
        ('\u{E7F4}', t!("Несколько мониторов", "Multi-Monitor", zh: "选择主任务栏显示器"), None),
        &heights,
        |ctx, inner| {
            let mg = inner.next(mon_grid_h);
            let cells = grid_cells(mg, mon_cols, mon_card_h, m.gap_row, m.gap_row, entries.len());
            for (i, ((dev, name, res), &cell)) in entries.into_iter().zip(cells.iter()).enumerate() {
                let id = 2100 + i as u32;
                let selected = match &chosen_dev {
                    None => i == 0 || mons.get(i).is_some_and(|m| m.2),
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

            let c1 = row_cells(inner.next(tile_h), 2, m.gap_row);
            let sec_t = state.switch_val(2110, sec_on);
            state.bind(2110, StudioAction::ToggleSecondBars);
            draw_switch_tile(ctx, 2110, c1[0], t!("Панель на всех экранах", "Secondary Bars", zh: "副屏独立任务栏"), "", sec_on, sec_t, !state.locked);

            let own = state.view().opt(Opt::OwnMonitor) != 0;
            let own_t = state.switch_val(2111, own);
            state.bind(2111, StudioAction::ToggleOpt(Opt::OwnMonitor));
            draw_switch_tile(ctx, 2111, c1[1], t!("Только окна своего экрана", "Own Screen Windows", zh: "仅当前屏窗口"), "", own, own_t, !state.locked);

            let at_mon = state.view().per_monitor;
            let at_t = state.switch_val(2112, at_mon);
            state.bind(2112, StudioAction::ToggleAltTabMon);
            draw_switch_tile(ctx, 2112, inner.next(tile_h), t!("Alt+Tab по монитору", "Per-Monitor Alt+Tab", zh: "Alt+Tab 按屏隔离"), "", at_mon, at_t, !state.locked);

            if sec_on {
                ctx.cv.text(t!("Модули на втором экране", "Secondary Bar Modules", zh: "副屏显示模块"), inner.next(m.px(20)).inset(m.px(4), 0), m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
                let items = [
                    (2120, Opt::SecondNoStart, t!("Пуск", "Start", zh: "开始按钮")),
                    (2122, Opt::SecondNoPins, t!("Закреплённые", "Pinned Apps", zh: "固定应用")),
                    (2123, Opt::SecondNoTray, t!("Трей", "System Tray", zh: "系统托盘")),
                    (2124, Opt::SecondNoClock, t!("Часы", "Clock", zh: "时钟")),
                ];
                for pair in items.chunks(2) {
                    let cells = row_cells(inner.next(tile_h), 2, m.gap_row);
                    for (j, &(id, opt_k, label)) in pair.iter().enumerate() {
                        let on = state.view().opt(opt_k) == 0;
                        let tv = state.switch_val(id, on);
                        state.bind(id, StudioAction::ToggleOpt(opt_k));
                        draw_switch_tile(ctx, id, cells[j], label, "", on, tv, !state.locked);
                    }
                }
            }
        },
    );
    state.note_anchor(StudioAnchor::MultiMonitor, card.top);
}
