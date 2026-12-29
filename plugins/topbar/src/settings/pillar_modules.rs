//! Studio Tabs 2–5 — Standalone single-responsibility pages for:
//! - Tab 2: Start & Navigation (`draw_nav`, compact 2-col grid + check-prefixed power chips)
//! - Tab 3: Stats & Focus (`draw_widgets`, Pomodoro/To-Do pill switches + hardware telemetry)
//! - Tab 4: Clock & Lunar (`draw_clock`, live formatted header badge + M/D/Y + offline lunar switch)
//! - Tab 5: System Tray (`draw_tray`, inline search + status filter chips + monogram & privacy tags)

use super::*;
use winrust_common::{
    ipc::StudioAnchor,
    profile::{self, TrayRule},
    style as st,
};
use winrust_ui::{
    TextAlign,
    layout::{FlexCol, FlexRow, RectI, grid_cells, grid_total_height},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_chip_button, draw_search_input, draw_segmented_row,
        draw_switch_tile, draw_tray_row_ex, monogram_color, row_cells,
    },
};

pub(super) fn tray_total_count() -> usize {
    let saved = profile::tray_rules();
    let mut extra = 0usize;
    for (k, _) in crate::tray::snapshot_icons() {
        if !saved.contains_key(&k) {
            extra += 1;
        }
    }
    saved.len() + extra
}

pub(super) fn draw_nav(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(44);
    let power_ids = crate::fly::base_power_order();
    let power_h = grid_total_height(4, m.ctrl_h, m.px(6), power_ids.len().max(1));

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Modules),
        ('\u{E8A9}', t!("Пуск и навигация", "Start & Navigation", zh: "导航与开始"), None),
        &[row_h, row_h, tile_h, tile_h, tile_h, power_h],
        |ctx, inner| {
            let align_l = st::align_left();
            state.bind(3000, StudioAction::SetAlignLeft(false));
            state.bind(3001, StudioAction::SetAlignLeft(true));
            draw_segmented_row(ctx, 3000, inner.next(row_h), t!("Выравнивание", "Alignment", zh: "应用图标对齐"), "", &[t!("По центру", "Centered", zh: "居中"), t!("Слева", "Left", zh: "靠左")], usize::from(align_l));

            let logo_idx = usize::from(crate::paint::resolve_start_logo(crate::opt(Opt::StartLogo)) == crate::paint::ResolvedStartLogo::Win10);
            state.bind(3020, StudioAction::SetOpt(Opt::StartLogo, 0));
            state.bind(3021, StudioAction::SetOpt(Opt::StartLogo, 1));
            draw_segmented_row(ctx, 3020, inner.next(row_h), t!("Логотип Пуска", "Start Logo", zh: "开始徽标风格"), "", &["Win11", "Win10"], logo_idx);

            let sl = st::start_left();
            let tv = crate::opt(Opt::NoTaskView) == 0;
            let rb = crate::opt(Opt::RecycleBin) != 0;
            let grid = crate::start_prefs::grid();
            let pconf = crate::power_confirm();

            let r1 = row_cells(inner.next(tile_h), 2, m.gap_row);
            let sl_t = state.switch_val(3010, sl);
            state.bind(3010, StudioAction::ToggleStartLeft);
            draw_switch_tile(ctx, 3010, r1[0], t!("Пуск в углу", "Pin Start Left", zh: "开始按钮固定最左侧"), "", sl, sl_t, !state.locked);
            let tv_t = state.switch_val(3031, tv);
            state.bind(3031, StudioAction::ToggleOpt(Opt::NoTaskView));
            draw_switch_tile(ctx, 3031, r1[1], t!("Представление задач", "Task View", zh: "显示任务视图按钮"), "", tv, tv_t, !state.locked);

            let r2 = row_cells(inner.next(tile_h), 2, m.gap_row);
            let rb_t = state.switch_val(3032, rb);
            state.bind(3032, StudioAction::ToggleOpt(Opt::RecycleBin));
            draw_switch_tile(ctx, 3032, r2[0], t!("Корзина", "Recycle Bin", zh: "任务栏回收站入口"), "", rb, rb_t, !state.locked);
            let g_t = state.switch_val(3033, grid);
            state.bind(3033, StudioAction::ToggleOpt(Opt::StartGrid));
            draw_switch_tile(ctx, 3033, r2[1], t!("Пуск плиткой", "Start Grid Layout", zh: "开始菜单网格布局"), "", grid, g_t, !state.locked);

            let pc_t = state.switch_val(3034, pconf);
            state.bind(3034, StudioAction::ToggleOpt(Opt::NoPowerConfirm));
            draw_switch_tile(ctx, 3034, inner.next(tile_h), t!("Подтверждать действия питания", "Confirm Power Actions", zh: "电源操作二次确认"), "", pconf, pc_t, !state.locked);

            let pr = inner.next(power_h);
            let (lbl_r, chips_r) = pr.split_left(m.px(114), m.px(6));
            let lbl_row1 = RectI::new(lbl_r.left, lbl_r.top, lbl_r.right, lbl_r.top + m.ctrl_h);
            ctx.cv.text(t!("Кнопки в «Пуске»", "Start Power Items", zh: "开始菜单电源项"), lbl_row1, m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
            let mask = crate::opt(Opt::HideStartPower);
            let count = power_ids.len().max(1);
            let chip_cells = grid_cells(chips_r, 4, m.ctrl_h, m.px(6), m.px(6), count);
            for (idx, (&pid, &cr)) in power_ids.iter().zip(chip_cells.iter()).enumerate() {
                let id = 3040 + idx as u32;
                let (_, lbl) = crate::fly::power_face(pid);
                let on = crate::start_power_shown(mask, pid);
                let chip_lbl = if on { format!("✓ {lbl}") } else { lbl.to_string() };
                state.bind(id, StudioAction::ToggleStartPowerBit(pid));
                draw_chip_button(ctx, id, cr, &chip_lbl, on, !state.locked);
            }
        },
    );
    state.note_anchor(StudioAnchor::Modules, card.top);
}

pub(super) fn draw_widgets(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(48);

    let pomo = crate::pomodoro::snapshot();
    let now = unsafe { crate::display_now() };
    let today = (now.wYear as i32, now.wMonth as i32, now.wDay as i32);
    let todos = crate::todo::list_for(today, false);
    let todo_done = todos.iter().filter(|t| t.done).count();

    let focus_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Telemetry),
        ('\u{E823}', t!("Фокус и задачи", "Focus & Tasks", zh: "效率增强胶囊"), None),
        &[tile_h, m.px(28), m.ctrl_h],
        |ctx, inner| {
            let cells = row_cells(inner.next(tile_h), 2, m.gap_row);
            let pomo_pin = crate::opt(Opt::PomoPill) != 0;
            let pp_t = state.switch_val(3155, pomo_pin);
            state.bind(3155, StudioAction::ToggleOpt(Opt::PomoPill));
            draw_switch_tile(
                ctx,
                3155,
                cells[0],
                t!("Помодоро (25м / 5м)", "Pomodoro Pill (25m / 5m)", zh: "番茄钟胶囊 (25m / 5m)"),
                t!("Клик в превью: старт/пауза", "Click preview to toggle", zh: "点击预览台可暂停或继续"),
                pomo_pin,
                pp_t,
                !state.locked,
            );

            let todo_pin = crate::opt(Opt::TodoPill) != 0;
            let tp_t = state.switch_val(3156, todo_pin);
            state.bind(3156, StudioAction::ToggleOpt(Opt::TodoPill));
            draw_switch_tile(
                ctx,
                3156,
                cells[1],
                &tf!("Задачи ({todo_done}/{})", "To-Do Pill ({todo_done}/{})", zh: "微待办进度 ({todo_done}/{})", todos.len()),
                "",
                todo_pin,
                tp_t,
                !state.locked,
            );

            let mode_lbl = match pomo.mode {
                crate::pomodoro::PomoMode::Focus => t!("Фокус", "Focus", zh: "专注"),
                crate::pomodoro::PomoMode::Break => t!("Перерыв", "Break", zh: "休息"),
            };
            let summary = tf!(
                "Таймер: {} · {} (сегодня: {}) · Задач: {todo_done}/{}",
                "Timer: {} {} (today {}) · Tasks {todo_done}/{}",
                zh: "当前：{} {}（今日完成 {} 轮）· 待办 {todo_done}/{}",
                mode_lbl,
                pomo.mmss(),
                pomo.completed_today,
                todos.len()
            );
            ctx.cv.text(&summary, inner.next(m.px(28)).inset(m.px(8), 0), m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);

            let btns = row_cells(inner.next(m.ctrl_h), 3, m.px(8));
            state.bind(3150, StudioAction::TogglePomodoro);
            state.bind(3151, StudioAction::ResetPomodoro);
            state.bind(3152, StudioAction::OpenCalendarFlyout);
            let run_lbl = if pomo.running {
                t!("Пауза", "Pause Timer", zh: "暂停番茄钟")
            } else {
                t!("Старт", "Start Timer", zh: "开始番茄钟")
            };
            draw_button(ctx, 3150, btns[0], run_lbl, if pomo.running { ButtonKind::Secondary } else { ButtonKind::Primary }, true);
            draw_button(ctx, 3151, btns[1], t!("Сброс", "Reset Timer", zh: "重置计时"), ButtonKind::Secondary, true);
            draw_button(ctx, 3152, btns[2], t!("Календарь и задачи", "Open Calendar", zh: "打开日历待办"), ButtonKind::Subtle, true);
        },
    );
    state.note_anchor(StudioAnchor::Telemetry, focus_card.top);

    draw_card_block(
        ctx,
        col,
        false,
        ('\u{E9D9}', t!("Мониторинг оборудования", "Hardware Telemetry", zh: "硬件监控胶囊"), None),
        &[row_h, row_h, m.px(44)],
        |ctx, inner| {
            let cpu_mode = crate::opt(Opt::CpuWidget).min(2) as usize;
            for i in 0..3u32 {
                state.bind(3100 + i, StudioAction::SetOpt(Opt::CpuWidget, i));
            }
            draw_segmented_row(ctx, 3100, inner.next(row_h), "CPU", "", &[t!("Выкл.", "Off", zh: "关闭"), "%", t!("График", "Graph", zh: "实时波形")], cpu_mode);

            let net = crate::opt(Opt::NetWidget).min(3) as usize;
            for i in 0..4u32 {
                state.bind(3120 + i, StudioAction::SetOpt(Opt::NetWidget, i));
            }
            draw_segmented_row(ctx, 3120, inner.next(row_h), t!("Сеть", "Network", zh: "网络速率"), "", &[t!("Выкл.", "Off", zh: "关闭"), "Auto", "MB/s", "Mb/s"], net);

            let cells = row_cells(inner.next(m.px(44)), 3, m.gap_row);
            let mem = crate::opt(Opt::MemWidget) != 0;
            let mem_t = state.switch_val(3110, mem);
            state.bind(3110, StudioAction::ToggleOpt(Opt::MemWidget));
            draw_switch_tile(ctx, 3110, cells[0], t!("Память (RAM)", "RAM", zh: "内存 (RAM)"), "", mem, mem_t, !state.locked);

            let gpu = crate::opt(Opt::GpuWidget) != 0;
            let gpu_t = state.switch_val(3111, gpu);
            state.bind(3111, StudioAction::ToggleOpt(Opt::GpuWidget));
            draw_switch_tile(ctx, 3111, cells[1], t!("Графика (GPU)", "GPU", zh: "显卡 (GPU)"), "", gpu, gpu_t, !state.locked);

            let cmp = crate::opt(Opt::CompactStats) != 0;
            let cmp_t = state.switch_val(3130, cmp);
            state.bind(3130, StudioAction::ToggleOpt(Opt::CompactStats));
            draw_switch_tile(ctx, 3130, cells[2], t!("2 строки", "Compact 2-Line", zh: "双行紧凑堆叠"), "", cmp, cmp_t, !state.locked);
        },
    );
}

pub(super) fn draw_clock(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(44);
    let cf = clock_format::current();
    let now = unsafe { crate::display_now() };
    let show_lunar = crate::opt(Opt::ShowLunar) != 0;
    let show_sec = clock_format::seconds();
    let base_time = if show_sec {
        format!("{:02}:{:02}:{:02}", now.wHour, now.wMinute, now.wSecond)
    } else {
        format!("{:02}:{:02}", now.wHour, now.wMinute)
    };
    let (live_t, live_d) = clock_format::render_with_lunar(
        &now,
        (base_time, format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay)),
        show_lunar,
    );
    let preview_badge = if live_d.is_empty() { live_t } else { format!("{live_t} {live_d}") };

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::ClockFormat),
        (
            '\u{E823}',
            t!("Часы и календарь", "Clock & Lunar", zh: "时钟与农历"),
            Some((preview_badge.as_str(), ctx.tok.accent)),
        ),
        &[row_h, row_h, tile_h, tile_h, tile_h, tile_h],
        |ctx, inner| {
            let h_idx = match cf.hour { 12 => 1, 24 => 2, _ => 0 };
            state.bind(3410, StudioAction::SetClockHour(0));
            state.bind(3411, StudioAction::SetClockHour(12));
            state.bind(3412, StudioAction::SetClockHour(24));
            draw_segmented_row(ctx, 3410, inner.next(row_h), t!("Время", "Time", zh: "时间制式"), "", &[t!("Сист.", "Sys", zh: "系统"), "12 h", "24 h"], h_idx);

            for i in 0..5u8 {
                state.bind(3420 + i as u32, StudioAction::SetClockDate(i));
            }
            draw_segmented_row(ctx, 3420, inner.next(row_h), t!("Дата", "Date", zh: "日期格式"), "", &[t!("Сист.", "Sys", zh: "系统"), "Y-M-D", "D/M/Y", "ROC", "M/D/Y"], cf.date.min(4) as usize);

            let show_clk = crate::opt(Opt::NoClock) == 0;
            let cal_no_notif = crate::opt(Opt::CalNoNotifs) != 0;

            let pairs: [[(u32, &str, &str, bool, StudioAction); 2]; 3] = [
                [
                    (3400, t!("Показывать часы", "Show Clock", zh: "在任务栏显示时钟"), "", show_clk, StudioAction::ToggleOpt(Opt::NoClock)),
                    (3437, t!("Лунный календарь", "Lunar & Solar Terms", zh: "显示农历与 24 节气"), t!("Оффлайн", "Offline", zh: "离线推算"), show_lunar, StudioAction::ToggleOpt(Opt::ShowLunar)),
                ],
                [
                    (3430, t!("Секунды", "Seconds", zh: "显示秒数"), "", show_sec, StudioAction::ToggleClockSeconds),
                    (3431, t!("День недели", "Weekday", zh: "显示星期"), "", cf.weekday, StudioAction::ToggleClockWeekday),
                ],
                [
                    (3432, t!("Сначала дата", "Date First", zh: "日期排在时间之前"), "", cf.date_first, StudioAction::ToggleClockDateFirst),
                    (3433, t!("В одну строку", "Single Line", zh: "日期与时间单行显示"), "", cf.inline, StudioAction::ToggleClockInline),
                ],
            ];
            for pair in pairs {
                let cells = row_cells(inner.next(tile_h), 2, m.gap_row);
                for (j, (id, lbl, sub, on, act)) in pair.into_iter().enumerate() {
                    let tv = state.switch_val(id, on);
                    state.bind(id, act);
                    draw_switch_tile(ctx, id, cells[j], lbl, sub, on, tv, !state.locked);
                }
            }
            let cn_t = state.switch_val(3435, cal_no_notif);
            state.bind(3435, StudioAction::ToggleOpt(Opt::CalNoNotifs));
            draw_switch_tile(ctx, 3435, inner.next(tile_h), t!("Скрыть уведомления", "Hide Notifications", zh: "隐藏日历通知"), "", cal_no_notif, cn_t, !state.locked);
        },
    );
    state.note_anchor(StudioAnchor::ClockFormat, card.top);
}

pub(super) fn draw_tray(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(44);
    let all_entries = collect_tray_entries();
    let count_all = all_entries.len();
    let count_bar = all_entries.iter().filter(|e| e.2 == TrayRule::Bar).count();
    let count_ov = all_entries.iter().filter(|e| e.2 == TrayRule::Overflow).count();
    let count_hid = all_entries.iter().filter(|e| e.2 == TrayRule::Hidden).count();

    let tq = state.tray_search.trim().to_lowercase();
    let filtered: Vec<_> = all_entries
        .into_iter()
        .filter(|(k, title, rule)| {
            let match_rule = match state.tray_filter {
                1 => *rule == TrayRule::Bar,
                2 => *rule == TrayRule::Overflow,
                3 => *rule == TrayRule::Hidden,
                _ => true,
            };
            match_rule && (tq.is_empty() || k.to_lowercase().contains(&tq) || title.to_lowercase().contains(&tq))
        })
        .collect();

    let mut heights = vec![tile_h, m.ctrl_h];
    if filtered.is_empty() {
        heights.push(m.px(52));
    } else {
        heights.extend(std::iter::repeat_n(row_h, filtered.len()));
    }

    let badge_txt = tf!("{count_all} шт.", "{count_all}", zh: "{count_all} 项");
    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::TrayManager),
        ('\u{E712}', t!("Значки трея", "System Tray", zh: "系统托盘"), Some((badge_txt.as_str(), ctx.tok.accent))),
        &heights,
        |ctx, inner| {
            let all_on = st::tray_all();
            let all_t = state.switch_val(3200, all_on);
            state.bind(3200, StudioAction::ToggleTrayAll);
            draw_switch_tile(
                ctx,
                3200,
                inner.next(tile_h),
                t!("Показывать все значки", "Always Show All Icons", zh: "默认展开全部图标到主栏"),
                t!("Правила ниже имеют приоритет", "Per-app rules below take priority", zh: "下方单独设为「抽屉」或「隐藏」的规则仍优先"),
                all_on,
                all_t,
                !state.locked,
            );

            // Search box + status filter chips + bulk move button
            let mut row = FlexRow::new(inner.next(m.ctrl_h), m.px(6));
            let bulk_r = row.take_right(m.px(108));
            state.bind(3209, StudioAction::CollapseAllTrayToOverflow);
            draw_button(ctx, 3209, bulk_r, t!("Всё в меню", "All to Drawer", zh: "全部移入抽屉"), ButtonKind::Subtle, !state.locked && count_bar > 0);

            let sr = row.take_left(m.px(164).min(row.remaining().w() / 3));
            state.bind(3206, StudioAction::FocusTraySearch);
            state.bind(3207, StudioAction::ClearTraySearch);
            draw_search_input(
                ctx,
                3206,
                Some(3207),
                sr,
                &state.tray_search,
                t!("Фильтр…", "Filter apps…", zh: "筛选应用名或进程…"),
                state.active_input == ActiveInput::TraySearch,
            );

            let labels = [
                format!("{} {count_all}", t!("Все", "All", zh: "全部")),
                format!("{} {count_bar}", t!("Панель", "Bar", zh: "主栏")),
                format!("{} {count_ov}", t!("Меню", "Drawer", zh: "抽屉")),
                format!("{} {count_hid}", t!("Скрыт.", "Hidden", zh: "隐藏")),
            ];
            let chip_cells = row_cells(row.remaining(), 4, m.px(5));
            for (i, (lbl, &cr)) in labels.iter().zip(chip_cells.iter()).enumerate() {
                let id = 3201 + i as u32;
                state.bind(id, StudioAction::SetTrayFilter(i as u8));
                draw_chip_button(ctx, id, cr, lbl, state.tray_filter as usize == i, true);
            }

            if filtered.is_empty() {
                ctx.cv.text(
                    t!("Нет значков в этой категории", "No tray icons match this filter", zh: "当前筛选下暂无托盘应用"),
                    inner.next(m.px(52)).inset(m.px(12), 0),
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
                let priv_lbl = t!("Прив.", "Priv", zh: "隐私");
                for (i, (key, title, rule)) in filtered.into_iter().enumerate() {
                    let base = 3300 + (i as u32) * 4;
                    let priv_id = base + 3;
                    let sensitive = profile::is_tray_key_sensitive(&key);
                    state.bind(base, StudioAction::SetTrayRule(key.clone(), TrayRule::Bar));
                    state.bind(base + 1, StudioAction::SetTrayRule(key.clone(), TrayRule::Overflow));
                    state.bind(base + 2, StudioAction::SetTrayRule(key.clone(), TrayRule::Hidden));
                    state.bind(priv_id, StudioAction::ToggleTraySensitive(key.clone()));
                    draw_tray_row_ex(
                        ctx,
                        base,
                        priv_id,
                        inner.next(row_h),
                        &title,
                        &key,
                        monogram_color(&key),
                        sensitive,
                        priv_lbl,
                        rule as usize,
                        slot_labels,
                        !state.locked,
                    );
                }
            }
        },
    );
    state.note_anchor(StudioAnchor::TrayManager, card.top);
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
