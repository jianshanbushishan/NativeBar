//! Studio Tabs 2 & 3:
//! - Tab 2 (`draw_start_and_clock`): Start Menu pinned grid + Bento cards + collapsible logo/power
//!   drawer, followed by Clock, Lunar Calendar & Task View card.
//! - Tab 3 (`draw_tray`): System Tray icons manager with search, status filter chips, and
//!   3-state per-app placement (Bar / Drawer / Hide).

use super::*;
use nativebar_common::{
    ipc::StudioAnchor,
    profile::TrayRule,
};
use nativebar_ui::{
    TextAlign,
    layout::{FlexCol, FlexRow, RectI, grid_cells, grid_total_height},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_chip_button, draw_expander_row, draw_search_input,
        draw_segmented_row, draw_switch_tile, draw_tray_row, row_cells,
    },
};

pub(super) fn collapse_patch() -> ConfigPatch {
    crate::tray::snapshot_icons().into_iter().filter(|entry| entry.can_collapse())
        .fold(ConfigPatch::default(), |patch, entry| patch.tray_rule(&entry.key, Some(TrayRule::Overflow)))
}

pub(super) fn draw_start_and_clock(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    draw_start_card(state, ctx, col);
    draw_clock_card(state, ctx, col);
}

fn draw_start_card(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let sp = state.view().start_prefs;
    let is_compact = sp.cols() == 4 && sp.rows() == 2;
    let is_roomy = sp.cols() == 5 && sp.rows() == 3;
    let show_custom = state.custom_start_grid || (!is_compact && !is_roomy);
    let density_idx = if show_custom { 2 } else if is_roomy { 1 } else { 0 };

    let bento_h = grid_total_height(3, m.ctrl_h, m.px(6), 5);
    let power_ids = state.view().power;
    let power_h = grid_total_height(4, m.ctrl_h, m.px(6), power_ids.len().max(1));

    let mut heights = vec![row_h];
    if show_custom {
        heights.extend([row_h, row_h]);
    }
    heights.extend([m.px(20), bento_h, m.px(32)]);
    if state.expand_start {
        heights.extend([row_h, power_h]);
    }

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Modules),
        ('\u{E8A9}', t!("Start Menu & Bento Cards", "开始菜单与信息卡片"), None),
        &heights,
        |ctx, inner| {
            state.bind(3050, StudioAction::SetStartGrid(4, 2));
            state.bind(3051, StudioAction::SetStartGrid(5, 3));
            state.bind(3052, StudioAction::ToggleCustomStartGrid);
            draw_segmented_row(
                ctx,
                3050,
                inner.next(row_h),
                t!("Pinned Layout", "固定应用布局"),
                "",
                &[
                    t!("Compact 4×2", "精简 4×2"),
                    t!("Roomy 5×3", "宽敞 5×3"),
                    t!("Custom", "自定义"),
                ],
                density_idx,
            );

            if show_custom {
                let col_idx = (sp.cols().saturating_sub(3)).min(3);
                let row_idx = (sp.rows().saturating_sub(1)).min(3);
                for (i, c) in [3u8, 4, 5, 6].into_iter().enumerate() {
                    state.bind(3060 + i as u32, StudioAction::SetStartPinCols(c));
                }
                draw_segmented_row(ctx, 3060, inner.next(row_h), t!("Columns", "列数"), "", &["3", "4", "5", "6"], col_idx);

                for (i, r_cnt) in [1u8, 2, 3, 4].into_iter().enumerate() {
                    state.bind(3064 + i as u32, StudioAction::SetStartPinRows(r_cnt));
                }
                draw_segmented_row(ctx, 3064, inner.next(row_h), t!("Rows", "行数"), "", &["1", "2", "3", "4"], row_idx);
            }

            ctx.cv.text(
                t!("Start Menu Bento Cards", "开始菜单信息卡片 (Bento)"),
                inner.next(m.px(20)).inset(m.px(6), 0),
                m.font_caption,
                600,
                ctx.tok.ink_secondary,
                TextAlign::Left,
                false,
            );

            let widgets = [
                (3070u32, 0u8, t!("Weather", "天气"), sp.show_weather),
                (3071, 1, t!("Poetry", "案头一诗"), sp.show_poetry),
                (3072, 2, t!("Pomodoro", "番茄专注"), sp.show_pomo),
                (3073, 3, t!("To-Do", "今日待办"), sp.show_todo),
                (3074, 4, t!("Now Playing", "正在播放"), sp.show_media),
            ];
            let w_cells = grid_cells(inner.next(bento_h), 3, m.ctrl_h, m.px(6), m.px(6), 5);
            for ((id, widx, lbl, on), &cr) in widgets.into_iter().zip(w_cells.iter()) {
                let txt = if on { format!("✓ {lbl}") } else { lbl.to_string() };
                state.bind(id, StudioAction::ToggleStartWidget(widx));
                draw_chip_button(ctx, id, cr, &txt, on, !state.locked);
            }

            state.bind(3080, StudioAction::ToggleExpand(2));
            draw_expander_row(
                ctx,
                3080,
                inner.next(m.px(32)),
                t!("More Start Menu settings", "更多开始菜单设置"),
                t!("Logo · power buttons", "徽标风格 · 电源按钮项"),
                state.expand_start,
            );

            if state.expand_start {
                let logo_idx = usize::from(
                    crate::paint::resolve_start_logo(state.view().opt(Opt::StartLogo))
                        == crate::paint::ResolvedStartLogo::Win10,
                );
                state.bind(3020, StudioAction::SetOpt(Opt::StartLogo, 0));
                state.bind(3021, StudioAction::SetOpt(Opt::StartLogo, 1));
                draw_segmented_row(ctx, 3020, inner.next(row_h), t!("Start Logo", "开始徽标风格"), "", &["Win11", "Win10"], logo_idx);

                let pr = inner.next(power_h);
                let (lbl_r, chips_r) = pr.split_left(m.px(96), m.px(8));
                let lbl_row1 = RectI::new(lbl_r.left, lbl_r.top, lbl_r.right, lbl_r.top + m.ctrl_h);
                ctx.cv.text(t!("Power Items", "电源按钮项"), lbl_row1.inset(m.px(6), 0), m.font_caption, 600, ctx.tok.ink_secondary, TextAlign::Left, false);
                let mask = state.view().opt(Opt::HideStartPower);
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
            }
        },
    );
    state.note_anchor(StudioAnchor::Modules, card.top);
}

fn draw_clock_card(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(44);
    let cf = state.view().clock;
    let show_clk = state.view().opt(Opt::NoClock) == 0;
    let show_lunar = state.view().opt(Opt::ShowLunar) != 0;
    let show_sec = state.view().seconds;
    let cal_no_notif = state.view().opt(Opt::CalNoNotifs) != 0;
    let show_tv = state.view().opt(Opt::NoTaskView) == 0;
    let notes_pos = (state.view().opt(Opt::NotesPos) as usize).min(3);
    let show_bar_pomo = state.view().opt(Opt::HideBarPomo) == 0;
    let preview_badge = state.view().live.preview.clone();

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::ClockFormat),
        (
            '\u{E823}',
            t!("Clock, Calendar & Navigation", "时钟、日历与导航"),
            Some((preview_badge.as_str(), ctx.tok.accent)),
        ),
        &[row_h, row_h, tile_h, tile_h, tile_h, tile_h],
        |ctx, inner| {
            let h_idx = match cf.hour { 12 => 1, 24 => 2, _ => 0 };
            state.bind(3410, StudioAction::SetClockHour(0));
            state.bind(3411, StudioAction::SetClockHour(12));
            state.bind(3412, StudioAction::SetClockHour(24));
            draw_segmented_row(ctx, 3410, inner.next(row_h), t!("Time Format", "时间制式"), "", &[t!("System", "跟随系统"), "12 h", "24 h"], h_idx);

            for i in 0..4u32 {
                state.bind(3440 + i, StudioAction::SetOpt(Opt::NotesPos, i));
            }
            draw_segmented_row(
                ctx,
                3440,
                inner.next(row_h),
                t!("Sticky Notes", "任务栏便笺"),
                "",
                &[
                    t!("Left", "左侧"),
                    t!("Tray", "托盘旁"),
                    t!("Clock", "时钟旁"),
                    t!("Hide", "隐藏"),
                ],
                notes_pos,
            );

            let pairs: [[(u32, &str, bool, StudioAction); 2]; 3] = [
                [
                    (3400, t!("Show Clock", "显示任务栏时钟"), show_clk, StudioAction::ToggleOpt(Opt::NoClock)),
                    (3437, t!("Lunar & Solar Terms", "农历与 24 节气"), show_lunar, StudioAction::ToggleOpt(Opt::ShowLunar)),
                ],
                [
                    (3430, t!("Show Seconds", "显示秒数"), show_sec, StudioAction::ToggleClockSeconds),
                    (3431, t!("Show Weekday", "显示星期"), cf.weekday, StudioAction::ToggleClockWeekday),
                ],
                [
                    (3435, t!("Hide Calendar Alerts", "隐藏日历通知"), cal_no_notif, StudioAction::ToggleOpt(Opt::CalNoNotifs)),
                    (3031, t!("Task View Button", "任务视图按钮"), show_tv, StudioAction::ToggleOpt(Opt::NoTaskView)),
                ],
            ];
            for pair in pairs {
                let cells = row_cells(inner.next(tile_h), 2, m.gap_row);
                for (j, (id, lbl, on, act)) in pair.into_iter().enumerate() {
                    let tv = state.switch_val(id, on);
                    state.bind(id, act);
                    draw_switch_tile(ctx, id, cells[j], lbl, "", on, tv, !state.locked);
                }
            }
            let pomo_t = state.switch_val(3445, show_bar_pomo);
            state.bind(3445, StudioAction::ToggleOpt(Opt::HideBarPomo));
            draw_switch_tile(
                ctx,
                3445,
                inner.next(tile_h),
                t!("Taskbar Pomodoro", "任务栏番茄钟"),
                t!("Icon & countdown", "显示番茄图标与剩余时间"),
                show_bar_pomo,
                pomo_t,
                !state.locked,
            );
        },
    );
    state.note_anchor(StudioAnchor::ClockFormat, card.top);
}

impl StudioState {
    fn matches_tray(&self, entry: &crate::tray::TrayEntry, query: &str) -> bool {
        (self.tray_filter == 0 || self.tray_filter == entry.rule as u8 + 1)
            && (query.is_empty() || entry.key.contains(query) || entry.app.contains(query)
                || entry.title.to_lowercase().contains(query))
    }

    // Reject stale clicks and key presses between a filter/model change and WM_PAINT.
    pub(super) fn visible_tray_key(&self, key: &str) -> bool {
        self.active_pillar == 3 && !self.show_modified_only && self.search_query.trim().is_empty()
            && self.view().tray.rows.iter().any(|row| row.key == key
                && self.matches_tray(row, &self.tray_search.trim().to_lowercase()))
    }
}

pub(super) fn draw_tray(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(44);
    let all_entries = state.view().tray.rows.clone();
    let can_collapse = all_entries.iter().any(|entry| entry.can_collapse());
    let count_all = all_entries.len();
    let count_bar = all_entries.iter().filter(|e| e.rule == TrayRule::Bar).count();
    let count_ov = all_entries.iter().filter(|e| e.rule == TrayRule::Overflow).count();
    let count_hid = all_entries.iter().filter(|e| e.rule == TrayRule::Hidden).count();

    let tq = state.tray_search.trim().to_lowercase();
    let filtered: Vec<_> = all_entries
        .iter()
        .filter(|entry| state.matches_tray(entry, &tq))
        .collect();

    // Keep IDs stable across reordering, never recycle a departed app's ID.
    // Only retain visible keys. A filtered-out selection loses focus permanently.
    if let Some(id) = ctx.focus.focused_id() && id >= 0x10000
        && !filtered.iter().any(|e| state.tray_bases.get(&e.key).is_some_and(|&base| id >= base && id < base + 3)) {
        ctx.focus.set_focus(None, false);
    }
    if filtered.len() != state.tray_bases.len() || filtered.iter().any(|e| !state.tray_bases.contains_key(&e.key)) {
        let mut previous = std::mem::take(&mut state.tray_bases);
        for entry in &filtered {
            let base = previous.remove(&entry.key).unwrap_or_else(|| {
                let base = state.next_tray_base;
                state.next_tray_base += 3;
                base
            });
            state.tray_bases.insert(entry.key.clone(), base);
        }
    }

    let mut heights = vec![tile_h, m.ctrl_h];
    if filtered.is_empty() {
        heights.push(m.px(52));
    } else {
        heights.extend(std::iter::repeat_n(row_h, filtered.len()));
    }

    let badge_txt = tf!("{count_all}", "{count_all} 项");
    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::TrayManager),
        ('\u{E712}', t!("System Tray", "系统托盘图标"), Some((badge_txt.as_str(), ctx.tok.accent))),
        &heights,
        |ctx, inner| {
            let all_on = state.view().tray_all;
            let all_t = state.switch_val(3200, all_on);
            state.bind(3200, StudioAction::ToggleTrayAll);
            draw_switch_tile(
                ctx,
                3200,
                inner.next(tile_h),
                t!("Always Show All Icons", "默认展开全部托盘图标"),
                t!("Per-app rules below take priority", "下方单独设为「抽屉」或「隐藏」的规则仍优先"),
                all_on,
                all_t,
                !state.locked,
            );

            let mut row = FlexRow::new(inner.next(m.ctrl_h), m.px(6));
            let bulk_r = row.take_right(m.px(98));
            state.bind(3209, StudioAction::CollapseAllTrayToOverflow);
            draw_button(ctx, 3209, bulk_r, t!("All Drawer", "全收抽屉"), ButtonKind::Subtle, !state.locked && state.pending_save.is_none() && can_collapse);

            let sr = row.take_left(m.px(140).min(row.remaining().w() / 3));
            state.bind(3206, StudioAction::FocusTraySearch);
            state.bind(3207, StudioAction::ClearTraySearch);
            draw_search_input(
                ctx,
                3206,
                Some(3207),
                sr,
                &state.tray_search,
                t!("Filter…", "筛选应用…"),
                state.active_input == ActiveInput::TraySearch,
            );

            let labels = [
                format!("{} {count_all}", t!("All", "全部")),
                format!("{} {count_bar}", t!("Bar", "主栏")),
                format!("{} {count_ov}", t!("Drawer", "抽屉")),
                format!("{} {count_hid}", t!("Hide", "隐藏")),
            ];
            let chip_cells = row_cells(row.remaining(), 4, m.px(4));
            for (i, (lbl, &cr)) in labels.iter().zip(chip_cells.iter()).enumerate() {
                let id = 3201 + i as u32;
                state.bind(id, StudioAction::SetTrayFilter(i as u8));
                draw_chip_button(ctx, id, cr, lbl, state.tray_filter as usize == i, true);
            }

            if filtered.is_empty() {
                ctx.cv.text(
                    t!("No tray icons match this filter", "当前筛选下暂无托盘图标"),
                    inner.next(m.px(52)).inset(m.px(12), 0),
                    m.font_caption,
                    500,
                    ctx.tok.ink_secondary,
                    TextAlign::Center,
                    false,
                );
            } else {
                let slot_labels = [
                    t!("Bar", "主栏"),
                    t!("Drawer", "抽屉"),
                    t!("Hide", "隐藏"),
                ];
                for entry in filtered {
                    let key = &entry.key;
                    let base = state.tray_bases[key];
                    state.bind(base, StudioAction::SetTrayRule(key.clone(), TrayRule::Bar));
                    state.bind(base + 1, StudioAction::SetTrayRule(key.clone(), TrayRule::Overflow));
                    state.bind(base + 2, StudioAction::SetTrayRule(key.clone(), TrayRule::Hidden));
                    draw_tray_row(
                        ctx,
                        base,
                        inner.next(row_h),
                        &entry.title,
                        &entry.app,
                        entry.icon.as_deref(),
                        entry.rule as usize,
                        slot_labels,
                        !state.locked,
                    );
                }
            }
        },
    );
    state.note_anchor(StudioAnchor::TrayManager, card.top);
}
