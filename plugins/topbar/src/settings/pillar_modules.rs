//! Studio Pillar 2 — Navigation, Start Menu, Hardware Telemetry, Visual 3-State System Tray Manager
//! (inline visual controls), and Clock & Calendar Format.

use super::*;
use winrust_common::{
    ipc::StudioAnchor,
    profile::{self, TrayRule},
    style as st,
};
use winrust_ui::{
    TextAlign,
    layout::FlexCol,
    widgets::{UiCtx, draw_segmented_row, draw_switch_row, draw_tray_rule_row},
};

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;

    // 1. Navigation & Start Menu
    let start_power_ids = crate::fly::base_power_order();
    let mod_heights = vec![row_h; 8 + start_power_ids.len()];
    let mod_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Modules),
        ('\u{E8A9}', t!("Навигация и меню Пуск", "Navigation & Start Menu", zh: "导航区与开始菜单"), None),
        &mod_heights,
        |ctx, inner| {
            let align_l = st::align_left();
            state.bind(3000, StudioAction::SetAlignLeft(false));
            state.bind(3001, StudioAction::SetAlignLeft(true));
            draw_segmented_row(ctx, 3000, inner.next(row_h), t!("Выравнивание кнопок", "App Alignment", zh: "应用图标对齐"), "", &[t!("По центру", "Centered", zh: "居中"), t!("Слева", "Left", zh: "靠左")], usize::from(align_l));

            let sl = st::start_left();
            let sl_t = state.switch_val(3010, sl);
            state.bind(3010, StudioAction::ToggleStartLeft);
            draw_switch_row(ctx, 3010, inner.next(row_h), t!("Пуск в углу", "Pin Start to Corner", zh: "开始按钮固定最左侧"), "", sl, sl_t);

            let logo_idx = crate::paint::StartLogoStyle::from_opt(crate::opt(Opt::StartLogo)) as usize;
            for i in 0..3u32 {
                state.bind(3020 + i, StudioAction::SetOpt(Opt::StartLogo, i));
            }
            draw_segmented_row(ctx, 3020, inner.next(row_h), t!("Логотип Пуска", "Start Logo", zh: "开始徽标风格"), "", &[t!("Тема", "Theme", zh: "随主题"), "Win10", "Win11"], logo_idx.min(2));

            let srch_on = crate::opt(Opt::NoSearch) == 0;
            let srch_t = state.switch_val(3030, srch_on);
            state.bind(3030, StudioAction::ToggleOpt(Opt::NoSearch));
            draw_switch_row(ctx, 3030, inner.next(row_h), t!("Поиск на панели", "Search Button", zh: "任务栏搜索入口"), "", srch_on, srch_t);

            let tv_on = crate::opt(Opt::NoTaskView) == 0;
            let tv_t = state.switch_val(3031, tv_on);
            state.bind(3031, StudioAction::ToggleOpt(Opt::NoTaskView));
            draw_switch_row(ctx, 3031, inner.next(row_h), t!("Представление задач", "Task View", zh: "任务视图按钮"), "", tv_on, tv_t);

            let rb_on = crate::opt(Opt::RecycleBin) != 0;
            let rb_t = state.switch_val(3032, rb_on);
            state.bind(3032, StudioAction::ToggleOpt(Opt::RecycleBin));
            draw_switch_row(ctx, 3032, inner.next(row_h), t!("Корзина на панели", "Recycle Bin Shortcut", zh: "回收站快捷入口"), "", rb_on, rb_t);

            let grid_on = crate::start_prefs::grid();
            let grid_t = state.switch_val(3033, grid_on);
            state.bind(3033, StudioAction::ToggleOpt(Opt::StartGrid));
            draw_switch_row(ctx, 3033, inner.next(row_h), t!("Пуск плиткой", "Start Grid Layout", zh: "开始菜单网格布局"), "", grid_on, grid_t);

            let pconf = crate::power_confirm();
            let pc_t = state.switch_val(3034, pconf);
            state.bind(3034, StudioAction::ToggleOpt(Opt::NoPowerConfirm));
            draw_switch_row(ctx, 3034, inner.next(row_h), t!("Подтверждение питания", "Confirm Start Power Actions", zh: "电源操作二次确认"), t!("На самой панели опасные кнопки питания убраны", "Bare power buttons are retired from the main bar", zh: "主任务栏已移除裸露电源键防误触"), pconf, pc_t);

            let mask = crate::opt(Opt::HideStartPower);
            for (idx, &pid) in start_power_ids.iter().enumerate() {
                let id = 3040 + idx as u32;
                let (_, lbl) = crate::fly::power_face(pid);
                let on = crate::start_power_shown(mask, pid);
                let tv = state.switch_val(id, on);
                state.bind(id, StudioAction::ToggleStartPowerBit(pid));
                draw_switch_row(ctx, id, inner.next(row_h), lbl, "", on, tv);
            }
        },
    );
    state.note_anchor(StudioAnchor::Modules, mod_card.top);

    // 2. Hardware Telemetry Pills
    let tel_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Telemetry),
        ('\u{E9D9}', t!("Мониторинг оборудования", "Hardware Telemetry Pills", zh: "硬件遥测胶囊"), None),
        &[row_h, row_h, row_h, row_h, row_h],
        |ctx, inner| {
            let cpu_mode = crate::opt(Opt::CpuWidget).min(2) as usize;
            for i in 0..3u32 {
                state.bind(3100 + i, StudioAction::SetOpt(Opt::CpuWidget, i));
            }
            draw_segmented_row(ctx, 3100, inner.next(row_h), "CPU", t!("Фиксированная ширина без дрожания", "Tabular width — zero tray jitter", zh: "等宽预留槽位，消除右侧托盘跳动"), &[t!("Выкл.", "Off", zh: "关闭"), "%", t!("График", "Graph", zh: "波形")], cpu_mode);

            let mem = crate::opt(Opt::MemWidget) != 0;
            let mem_t = state.switch_val(3110, mem);
            state.bind(3110, StudioAction::ToggleOpt(Opt::MemWidget));
            draw_switch_row(ctx, 3110, inner.next(row_h), "RAM", "", mem, mem_t);

            let gpu = crate::opt(Opt::GpuWidget) != 0;
            let gpu_t = state.switch_val(3111, gpu);
            state.bind(3111, StudioAction::ToggleOpt(Opt::GpuWidget));
            draw_switch_row(ctx, 3111, inner.next(row_h), "GPU", "", gpu, gpu_t);

            let net = crate::opt(Opt::NetWidget).min(3) as usize;
            for i in 0..4u32 {
                state.bind(3120 + i, StudioAction::SetOpt(Opt::NetWidget, i));
            }
            draw_segmented_row(ctx, 3120, inner.next(row_h), t!("Скорость сети", "Network Speed", zh: "网络速率"), "", &[t!("Выкл.", "Off", zh: "关"), "Auto", "MB/s", "Mb/s"], net);

            let cmp = crate::opt(Opt::CompactStats) != 0;
            let cmp_t = state.switch_val(3130, cmp);
            state.bind(3130, StudioAction::ToggleOpt(Opt::CompactStats));
            draw_switch_row(ctx, 3130, inner.next(row_h), t!("Компактный стек (2 строки)", "Compact 2-Line Stack", zh: "双行紧凑堆叠 (CPU+RAM)"), "", cmp, cmp_t);
        },
    );
    state.note_anchor(StudioAnchor::Telemetry, tel_card.top);

    // 3. Visual 3-State System Tray Manager
    let tray_entries = collect_tray_entries();
    let max_rows = tray_entries.len().min(20);
    let mut tray_heights = vec![row_h];
    if max_rows == 0 {
        tray_heights.push(m.px(36));
    } else {
        tray_heights.extend(std::iter::repeat_n(row_h, max_rows));
    }
    let tray_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::TrayManager),
        ('\u{E712}', t!("Визуальный менеджер трея", "Visual 3-State Tray Manager", zh: "可视化三态系统托盘管理"), None),
        &tray_heights,
        |ctx, inner| {
            let all_on = st::tray_all();
            let all_t = state.switch_val(3200, all_on);
            state.bind(3200, StudioAction::ToggleTrayAll);
            draw_switch_row(
                ctx,
                3200,
                inner.next(row_h),
                t!("Показывать все значки", "Always Show All Icons", zh: "默认展开全部托盘图标"),
                t!("Явные правила «В меню» и «Скрыть» ниже имеют приоритет", "Per-app Drawer / Hide rules below still take priority", zh: "下方单独设为「抽屉」或「隐藏」的应用依然生效"),
                all_on,
                all_t,
            );

            if max_rows == 0 {
                ctx.cv.text(
                    t!("Нет зарегистрированных значков трея", "No active or saved tray icons yet", zh: "当前暂无活跃托盘图标或已保存规则"),
                    inner.next(m.px(36)).inset(m.px(12), 0),
                    m.font_caption,
                    500,
                    ctx.tok.ink_secondary,
                    TextAlign::Center,
                    false,
                );
            } else {
                let slot_labels = [
                    t!("Панель", "Bar", zh: "主栏"),
                    t!("Меню", "Drawer", zh: "抽屉"),
                    t!("Скрыть", "Hide", zh: "隐藏"),
                ];
                for (i, (key, title, rule)) in tray_entries.into_iter().take(max_rows).enumerate() {
                    let base = 3210 + (i as u32) * 3;
                    state.bind(base, StudioAction::SetTrayRule(key.clone(), TrayRule::Bar));
                    state.bind(base + 1, StudioAction::SetTrayRule(key.clone(), TrayRule::Overflow));
                    state.bind(base + 2, StudioAction::SetTrayRule(key.clone(), TrayRule::Hidden));
                    draw_tray_rule_row(ctx, base, inner.next(row_h), &title, &key, rule as usize, slot_labels);
                }
            }
        },
    );
    state.note_anchor(StudioAnchor::TrayManager, tray_card.top);

    // 4. Clock & Calendar Format
    let cf = clock_format::current();
    let clk_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::ClockFormat),
        ('\u{E823}', t!("Часы и календарь", "Clock & Calendar Format", zh: "时钟与日历格式"), None),
        &[row_h, row_h, row_h, row_h, row_h, row_h, row_h, row_h],
        |ctx, inner| {
            let show_clk = crate::opt(Opt::NoClock) == 0;
            let sc_t = state.switch_val(3400, show_clk);
            state.bind(3400, StudioAction::ToggleOpt(Opt::NoClock));
            draw_switch_row(ctx, 3400, inner.next(row_h), t!("Показывать часы", "Show Clock on Bar", zh: "在任务栏显示时钟"), "", show_clk, sc_t);

            let h_idx = match cf.hour { 12 => 1, 24 => 2, _ => 0 };
            state.bind(3410, StudioAction::SetClockHour(0));
            state.bind(3411, StudioAction::SetClockHour(12));
            state.bind(3412, StudioAction::SetClockHour(24));
            draw_segmented_row(ctx, 3410, inner.next(row_h), t!("Формат времени", "Time Format", zh: "时间制式"), "", &[t!("Сист.", "Sys", zh: "系统"), "12 h", "24 h"], h_idx);

            for i in 0..4u8 {
                state.bind(3420 + i as u32, StudioAction::SetClockDate(i));
            }
            draw_segmented_row(ctx, 3420, inner.next(row_h), t!("Формат даты", "Date Format", zh: "日期格式"), "", &[t!("Сист.", "Sys", zh: "系统"), "Y-M-D", "D/M/Y", "ROC"], cf.date.min(3) as usize);

            let sec_t = state.switch_val(3430, cf.seconds);
            state.bind(3430, StudioAction::ToggleClockSeconds);
            draw_switch_row(ctx, 3430, inner.next(row_h), t!("Секунды", "Show Seconds", zh: "显示秒数"), "", cf.seconds, sec_t);

            let wd_t = state.switch_val(3431, cf.weekday);
            state.bind(3431, StudioAction::ToggleClockWeekday);
            draw_switch_row(ctx, 3431, inner.next(row_h), t!("День недели", "Show Weekday", zh: "显示星期"), "", cf.weekday, wd_t);

            let df_t = state.switch_val(3432, cf.date_first);
            state.bind(3432, StudioAction::ToggleClockDateFirst);
            draw_switch_row(ctx, 3432, inner.next(row_h), t!("Сначала дата", "Date First", zh: "日期排在时间之前"), "", cf.date_first, df_t);

            let inl_t = state.switch_val(3433, cf.inline);
            state.bind(3433, StudioAction::ToggleClockInline);
            draw_switch_row(ctx, 3433, inner.next(row_h), t!("В одну строку", "Single Line", zh: "日期与时间单行显示"), "", cf.inline, inl_t);

            let cal_clk = crate::opt(Opt::CalClock) != 0;
            let cc_t = state.switch_val(3434, cal_clk);
            state.bind(3434, StudioAction::ToggleOpt(Opt::CalClock));
            draw_switch_row(ctx, 3434, inner.next(row_h), t!("Живые часы в календаре", "Live Clock in Calendar", zh: "日历顶部显示实时大时钟"), "", cal_clk, cc_t);
        },
    );
    state.note_anchor(StudioAnchor::ClockFormat, clk_card.top);
}

fn collect_tray_entries() -> Vec<(String, String, TrayRule)> {
    let saved = profile::tray_rules();
    let mut merged: std::collections::BTreeMap<String, (String, TrayRule)> = std::collections::BTreeMap::new();
    for (k, r) in &saved {
        let title = k.trim_end_matches(".exe").to_string();
        merged.insert(k.clone(), (title, *r));
    }
    for (k, title) in crate::tray::snapshot_icons() {
        let rule = saved.get(&k).copied().unwrap_or(TrayRule::Overflow);
        merged.insert(k, (title, rule));
    }
    merged.into_iter().map(|(k, (t, r))| (k, t, r)).collect()
}
