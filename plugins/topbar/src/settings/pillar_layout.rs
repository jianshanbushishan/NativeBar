//! Studio Pillar 1 — Docking, Floating Dock, Smart Auto-Hide, Sizing, and Multi-Monitor Topology.

use super::*;
use winrust_common::{
    ipc::StudioAnchor,
    style::{self as st, AutoHide, BAR_SIZES, ICON_SIZES, Side},
};
use winrust_ui::{
    layout::FlexCol,
    widgets::{UiCtx, draw_segmented_row, draw_switch_row},
};

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let hide_mode = st::autohide_mode();
    let hide_on = st::autohide();
    let is_vert = crate::vert();

    let mut lay_heights = vec![row_h, row_h, row_h, row_h];
    if hide_on {
        lay_heights.push(row_h);
        lay_heights.push(row_h);
    }
    if is_vert {
        lay_heights.push(row_h);
    }
    lay_heights.extend([row_h, row_h, row_h]);

    let lay_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Layout),
        ('\u{E740}', t!("Положение, док и автоскрытие", "Docking, Floating & Auto-Hide", zh: "四边停靠、悬浮 Dock 与自动隐藏"), None),
        &lay_heights,
        |ctx, inner| {
            let sides = [Side::Bottom, Side::Top, Side::Left, Side::Right];
            let s_idx = sides.iter().position(|&s| s == st::side()).unwrap_or(0);
            for (i, &s) in sides.iter().enumerate() {
                state.bind(2000 + i as u32, StudioAction::SetSide(s));
            }
            let s_labels: Vec<&str> = sides.iter().map(|&s| side_name(s)).collect();
            draw_segmented_row(ctx, 2000, inner.next(row_h), t!("Край экрана", "Screen Edge", zh: "停靠边缘"), "", &s_labels, s_idx);

            let fl = st::floating();
            let fl_t = state.switch_val(2010, fl);
            state.bind(2010, StudioAction::ToggleFloating);
            draw_switch_row(ctx, 2010, inner.next(row_h), t!("Плавающая панель (Dock)", "Floating Capsule Dock", zh: "悬浮胶囊模式 (Floating)"), t!("Отступ от края экрана со скруглениями", "Lifts the bar off the edge with pill corners", zh: "与屏幕边缘留白并显示圆角胶囊"), fl, fl_t);

            let fit = crate::opt(Opt::FitContent) != 0;
            let fit_t = state.switch_val(2011, fit);
            state.bind(2011, StudioAction::ToggleOpt(Opt::FitContent));
            draw_switch_row(ctx, 2011, inner.next(row_h), t!("Ширина по содержимому", "Fit Content Width", zh: "自适应内容宽度 (FitContent)"), t!("Сжимает панель до значков", "Shrinks bar length to fit active icons", zh: "随图标数量自动收缩任务栏长度"), fit, fit_t);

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
                t!("Выкл., под окнами или всегда", "Off, smart under windows, or always", zh: "关闭、窗口遮挡时隐藏或始终隐藏"),
                &[t!("Выкл.", "Off", zh: "关闭"), t!("Умное", "Smart", zh: "遮挡时"), t!("Всегда", "Always", zh: "始终")],
                ah_idx,
            );

            if hide_on {
                let delays = [(1u32, "0s"), (500, "0.5s"), (2000, "2s"), (5000, "5s")];
                let cur_d = match crate::opt(Opt::HideDelay) { 0 => 2000, v => v };
                let d_idx = delays.iter().position(|&(k, _)| k == cur_d).unwrap_or(2);
                for (i, &(v, _)) in delays.iter().enumerate() {
                    state.bind(2030 + i as u32, StudioAction::SetHideDelay(v));
                }
                let d_labels: Vec<&str> = delays.iter().map(|&(_, l)| l).collect();
                draw_segmented_row(ctx, 2030, inner.next(row_h), t!("Задержка скрытия", "Hide Delay", zh: "隐藏延迟"), "", &d_labels, d_idx);

                let sp_idx = crate::anim::slide_speed() as usize;
                for i in 0..3u32 {
                    state.bind(2040 + i, StudioAction::SetHideSlide(i));
                }
                draw_segmented_row(ctx, 2040, inner.next(row_h), t!("Анимация скрытия", "Slide Speed", zh: "滑出动画"), "", &[t!("Обычн.", "Normal", zh: "标准"), t!("Быстр.", "Fast", zh: "快速"), t!("Выкл.", "Off", zh: "关闭")], sp_idx.min(2));
            }

            if is_vert {
                let st_on = crate::opt(Opt::SideTitles) != 0;
                let st_t = state.switch_val(2050, st_on);
                state.bind(2050, StudioAction::ToggleOpt(Opt::SideTitles));
                draw_switch_row(ctx, 2050, inner.next(row_h), t!("Заголовки на боковой панели", "Window Titles on Side Bar", zh: "侧边栏显示窗口标题"), "", st_on, st_t);
            }

            let sz_idx = BAR_SIZES.iter().position(|&v| v == st::bar_size()).unwrap_or(2);
            for (i, &sz) in BAR_SIZES.iter().enumerate() {
                state.bind(2060 + i as u32, StudioAction::SetBarSize(sz));
            }
            let sz_labels: Vec<&str> = BAR_SIZES.iter().map(|&n| size_name(n)).collect();
            draw_segmented_row(ctx, 2060, inner.next(row_h), t!("Высота панели", "Bar Height", zh: "任务栏高度"), "", &sz_labels, sz_idx);

            let ic_idx = ICON_SIZES.iter().position(|&v| v == st::icon_size()).unwrap_or(1);
            let ic_labels: Vec<String> = ICON_SIZES.iter().map(|v| format!("{v}%")).collect();
            let ic_refs: Vec<&str> = ic_labels.iter().map(String::as_str).collect();
            for (i, &ic) in ICON_SIZES.iter().enumerate() {
                state.bind(2070 + i as u32, StudioAction::SetIconSize(ic));
            }
            draw_segmented_row(ctx, 2070, inner.next(row_h), t!("Размер значков", "Icon Size", zh: "图标尺寸"), "", &ic_refs, ic_idx);

            let sp_choices = [1u32, 2, 0, 3, 4];
            let cur_sp = crate::opt(Opt::Spacing);
            let sp_sel = sp_choices.iter().position(|&v| v == cur_sp).unwrap_or(2);
            for (i, &v) in sp_choices.iter().enumerate() {
                state.bind(2080 + i as u32, StudioAction::SetOpt(Opt::Spacing, v));
            }
            draw_segmented_row(
                ctx,
                2080,
                inner.next(row_h),
                t!("Интервал кнопок", "Button Spacing", zh: "按钮间距"),
                "",
                &["XS", "S", "M", "L", "XL"],
                sp_sel,
            );
        },
    );
    state.note_anchor(StudioAnchor::Layout, lay_card.top);

    // Multi-Monitor Topology Card
    let sec_on = second::enabled();
    let mons = unsafe { crate::barmon::all() };
    let mut mm_heights = vec![row_h, row_h, row_h, row_h];
    if sec_on {
        mm_heights.extend([row_h; 5]);
    }
    let mm_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::MultiMonitor),
        ('\u{E7F4}', t!("Несколько мониторов", "Multi-Monitor Topology", zh: "多显示器拓扑"), None),
        &mm_heights,
        |ctx, inner| {
            let mut devs = vec![String::new()];
            let mut labels = vec![t!("Основной", "Primary", zh: "主显示器").to_string()];
            for (i, (dev, _, _)) in mons.iter().take(3).enumerate() {
                devs.push(dev.clone());
                labels.push(format!("#{}", i + 1));
            }
            let cur_mon = crate::barmon::chosen().and_then(|c| devs.iter().position(|d| *d == c)).unwrap_or(0);
            for (i, dev) in devs.into_iter().enumerate() {
                state.bind(2100 + i as u32, StudioAction::SetMonitor(dev));
            }
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            draw_segmented_row(ctx, 2100, inner.next(row_h), t!("Главный монитор", "Primary Bar Monitor", zh: "主任务栏显示器"), "", &refs, cur_mon);

            let sec_t = state.switch_val(2110, sec_on);
            state.bind(2110, StudioAction::ToggleSecondBars);
            draw_switch_row(ctx, 2110, inner.next(row_h), t!("Панель на каждом мониторе", "Taskbar on Secondary Monitors", zh: "副屏显示独立任务栏"), "", sec_on, sec_t);

            let own = crate::opt(Opt::OwnMonitor) != 0;
            let own_t = state.switch_val(2111, own);
            state.bind(2111, StudioAction::ToggleOpt(Opt::OwnMonitor));
            draw_switch_row(ctx, 2111, inner.next(row_h), t!("Только окна своего экрана", "Show Only Monitor's Windows", zh: "仅显示当前屏幕窗口"), "", own, own_t);

            let at_mon = st::alttab_per_monitor();
            let at_t = state.switch_val(2112, at_mon);
            state.bind(2112, StudioAction::ToggleAltTabMon);
            draw_switch_row(ctx, 2112, inner.next(row_h), t!("Alt+Tab по монитору", "Per-Monitor Alt+Tab", zh: "Alt+Tab 仅切换当前屏窗口"), "", at_mon, at_t);

            if sec_on {
                let items = [
                    (2120, Opt::SecondNoStart, t!("Пуск на доп. экранах", "Start on Secondary Bars", zh: "副屏显示开始按钮")),
                    (2121, Opt::SecondNoSearch, t!("Поиск на доп. экранах", "Search on Secondary Bars", zh: "副屏显示搜索按钮")),
                    (2122, Opt::SecondNoPins, t!("Закреплённые на доп. экранах", "Pinned Apps on Secondary Bars", zh: "副屏显示固定应用")),
                    (2123, Opt::SecondNoTray, t!("Трей на доп. экранах", "Tray Icons on Secondary Bars", zh: "副屏显示系统托盘")),
                    (2124, Opt::SecondNoClock, t!("Часы на доп. экранах", "Clock on Secondary Bars", zh: "副屏显示时钟")),
                ];
                for (id, opt_k, label) in items {
                    let on = crate::opt(opt_k) == 0;
                    let tv = state.switch_val(id, on);
                    state.bind(id, StudioAction::ToggleOpt(opt_k));
                    draw_switch_row(ctx, id, inner.next(row_h), label, "", on, tv);
                }
            }
        },
    );
    state.note_anchor(StudioAnchor::MultiMonitor, mm_card.top);
}
