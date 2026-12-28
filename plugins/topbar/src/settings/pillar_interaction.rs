//! Studio Tab 6 (Behavior & Menu sub-tabs) and Tab 7 (Standalone Keyboard Shortcuts page
//! with domain filter chips and inline Replace / Swap conflict resolution).

use super::*;
use winrust_common::{ipc::StudioAnchor, shortcuts};
use winrust_ui::{
    TextAlign,
    layout::{FlexCol, FlexRow, RectI},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_chip_button, draw_hotkey_recorder_row_ex,
        draw_segmented_row, draw_switch_tile, row_cells,
    },
};

pub(super) fn draw_interaction(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol, sub: usize) {
    if sub == 1 {
        draw_menu_and_advanced(state, ctx, col);
    } else {
        draw_behavior(state, ctx, col);
    }
}

fn draw_behavior(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let tile_h = m.px(44);

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Interaction),
        ('\u{E765}', t!("Окна и жесты", "Windows & Pointer", zh: "行为与手势"), None),
        &[row_h, row_h, row_h, tile_h, tile_h],
        |ctx, inner| {
            let ind = crate::opt(Opt::IndicatorStyle).min(3) as usize;
            for i in 0..4u32 {
                state.bind(4010 + i, StudioAction::SetOpt(Opt::IndicatorStyle, i));
            }
            draw_segmented_row(ctx, 4010, inner.next(row_h), t!("Индикатор", "Indicator", zh: "运行指示条"), "", &[t!("Полоска", "Pill", zh: "药丸"), t!("Точка", "Dot", zh: "圆点"), t!("Широк.", "Wide", zh: "宽条"), t!("Нет", "None", zh: "无")], ind);

            let mid = crate::opt(Opt::MidNew).min(2) as usize;
            for i in 0..3u32 {
                state.bind(4020 + i, StudioAction::SetOpt(Opt::MidNew, i));
            }
            draw_segmented_row(ctx, 4020, inner.next(row_h), t!("Средний клик", "Middle Click", zh: "鼠标中键"), "", &[t!("Закрыть", "Close", zh: "关闭"), t!("Новое", "New", zh: "新开"), t!("Нет", "None", zh: "无")], mid);

            let gc = crate::opt(Opt::GroupClick).min(2) as usize;
            for i in 0..3u32 {
                state.bind(4030 + i, StudioAction::SetOpt(Opt::GroupClick, i));
            }
            draw_segmented_row(ctx, 4030, inner.next(row_h), t!("Клик по группе", "Group Click", zh: "分组点击"), "", &[t!("Превью", "Preview", zh: "预览"), t!("Сверн.", "Min", zh: "最小化"), t!("Цикл", "Cycle", zh: "轮换")], gc);

            let c1 = row_cells(inner.next(tile_h), 2, m.gap_row);
            let nc = crate::opt(Opt::NeverCombine) != 0;
            let nc_t = state.switch_val(4000, nc);
            state.bind(4000, StudioAction::ToggleOpt(Opt::NeverCombine));
            draw_switch_tile(ctx, 4000, c1[0], t!("Не группировать окна", "Never Combine", zh: "从不合并窗口"), "", nc, nc_t, !state.locked);

            let wh_b = crate::opt(Opt::WheelBright) != 0;
            let wb_t = state.switch_val(4040, wh_b);
            state.bind(4040, StudioAction::ToggleOpt(Opt::WheelBright));
            draw_switch_tile(ctx, 4040, c1[1], t!("Колесо: яркость/звук", "Scroll Bright/Volume", zh: "滚轮调亮度/音量"), t!("Слева яркость · справа звук", "Left bright · right vol", zh: "左亮度 · 右音量"), wh_b, wb_t, !state.locked);

            let wh_w = crate::opt(Opt::WheelWindow) != 0;
            let ww_t = state.switch_val(4041, wh_w);
            state.bind(4041, StudioAction::ToggleOpt(Opt::WheelWindow));
            draw_switch_tile(ctx, 4041, inner.next(tile_h), t!("Колесо над кнопкой сворачивает", "Scroll Button Min/Max", zh: "应用按钮滚轮最小化/最大化"), "", wh_w, ww_t, !state.locked);
        },
    );
    state.note_anchor(StudioAnchor::Interaction, card.top);
}

fn draw_menu_and_advanced(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let tile_h = m.px(44);
    let entries = crate::barmenu::order();
    let op = winrust_common::style::bar_opacity();
    let menu_items = crate::barmenu::CATALOG;
    let menu_rows = menu_items.len().div_ceil(2);

    let mut heights = vec![tile_h, tile_h, tile_h];
    heights.extend(std::iter::repeat_n(m.px(36), menu_rows));
    heights.push(m.ctrl_h);

    draw_card_block(
        ctx,
        col,
        false,
        ('\u{E700}', t!("Дополнительно и меню", "Advanced & Right-Click Menu", zh: "右键与进阶"), None),
        &heights,
        |ctx, inner| {
            let pairs = [
                [
                    (4042, t!("Блокировать F1", "Block Lone F1", zh: "屏蔽单按 F1"), preferences::get("BlockF1", 0) != 0, StudioAction::TogglePref("BlockF1", false)),
                    (4043, t!("Перетаскивать превью", "Drag Previews", zh: "拖拽排序缩略图"), preferences::get("DragPreviews", 0) != 0, StudioAction::TogglePref("DragPreviews", false)),
                ],
                [
                    (4044, t!("Панели Win10", "Win10 Flyouts", zh: "独立 Win10 浮层"), crate::opt(Opt::ClassicFlyouts) != 0, StudioAction::ToggleOpt(Opt::ClassicFlyouts)),
                    (4045, t!("«Завершить процесс»", "Show 'End Process'", zh: "右键显示结束进程"), crate::opt(Opt::NoKill) == 0, StudioAction::ToggleOpt(Opt::NoKill)),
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

            let hints_on = crate::opt(Opt::NoMenuHints) == 0;
            let ht = state.switch_val(4300, hints_on);
            state.bind(4300, StudioAction::ToggleOpt(Opt::NoMenuHints));
            draw_switch_tile(ctx, 4300, inner.next(tile_h), t!("Подсказки клавиш в меню", "Show Menu Shortcut Hints", zh: "右键菜单显示快捷键提示"), "", hints_on, ht, !state.locked);

            for chunk in menu_items.chunks(2).enumerate() {
                let (ri, pair) = chunk;
                let cells = row_cells(inner.next(m.px(36)), 2, m.gap_row);
                for (ci, &item) in pair.iter().enumerate() {
                    let idx = ri * 2 + ci;
                    let id_base = 4200 + (idx as u32) * 3;
                    let visible = entries.iter().any(|e| matches!(e, crate::barmenu::Entry::Item(x) if *x == item));
                    let cell = cells[ci];
                    ctx.cv.round_box(cell, m.radius_ctrl, Some(ctx.tok.bg_input), Some((ctx.tok.border_subtle, 1.0)));
                    let mut row = FlexRow::new(cell.inset(m.px(8), m.px(4)), m.px(4));
                    let ch = (cell.h() - m.px(8)).max(20);
                    let cy = cell.top + (cell.h() - ch) / 2;
                    let tg_r = row.take_right(m.px(46));
                    let dn_r = row.take_right(m.px(24));
                    let up_r = row.take_right(m.px(24));
                    ctx.cv.text(&crate::fly::menus::bar_menu_label(item, op), row.remaining(), m.font_caption, 550, if visible { ctx.tok.ink_primary } else { ctx.tok.ink_secondary }, TextAlign::Left, false);

                    state.bind(id_base, StudioAction::ToggleBarMenuItem(item));
                    state.bind(id_base + 1, StudioAction::ShiftBarMenuItem(item, true));
                    state.bind(id_base + 2, StudioAction::ShiftBarMenuItem(item, false));
                    draw_button(ctx, id_base + 1, RectI::from_xywh(up_r.left, cy, up_r.w(), ch), "↑", ButtonKind::Secondary, visible && !state.locked);
                    draw_button(ctx, id_base + 2, RectI::from_xywh(dn_r.left, cy, dn_r.w(), ch), "↓", ButtonKind::Secondary, visible && !state.locked);
                    draw_button(ctx, id_base, RectI::from_xywh(tg_r.left, cy, tg_r.w(), ch), if visible { t!("Да", "On", zh: "显") } else { t!("Нет", "Off", zh: "隐") }, if visible { ButtonKind::Primary } else { ButtonKind::Subtle }, !state.locked);
                }
            }

            state.bind(4301, StudioAction::ResetBarMenu);
            draw_button(ctx, 4301, inner.next(m.ctrl_h), t!("Сбросить порядок меню", "Reset Menu Order", zh: "恢复默认菜单顺序"), ButtonKind::Secondary, !state.locked);
        },
    );
}

pub(super) fn draw_shortcuts(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let table = shortcuts::snapshot();
    let visible_acts: Vec<shortcuts::Action> = shortcuts::ALL
        .into_iter()
        .filter(|&a| state.shortcut_group == 0 || shortcut_group_of(a) == state.shortcut_group)
        .collect();

    let mut heights = vec![m.ctrl_h];
    heights.extend(std::iter::repeat_n(row_h, visible_acts.len()));

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Shortcuts),
        ('\u{E92E}', t!("Горячие клавиши", "Keyboard Shortcuts", zh: "快捷键"), None),
        &heights,
        |ctx, inner| {
            // Group filter chips + Reset All button
            let fr = inner.next(m.ctrl_h);
            let mut row = FlexRow::new(fr, m.px(6));
            let reset_r = row.take_right(m.px(108));
            state.bind(4099, StudioAction::ResetAllShortcuts);
            draw_button(ctx, 4099, reset_r, t!("Сбросить все", "Reset All", zh: "全部默认"), ButtonKind::Subtle, !state.locked);

            let counts = [
                shortcuts::ALL.len(),
                shortcuts::ALL.iter().filter(|&&a| shortcut_group_of(a) == 1).count(),
                shortcuts::ALL.iter().filter(|&&a| shortcut_group_of(a) == 2).count(),
                shortcuts::ALL.iter().filter(|&&a| shortcut_group_of(a) == 3).count(),
            ];
            let labels = [
                format!("{} {}", t!("Все", "All", zh: "全部"), counts[0]),
                format!("{} {}", t!("Система", "System", zh: "系统"), counts[1]),
                format!("{} {}", t!("Панель", "Bar", zh: "任务栏"), counts[2]),
                format!("{} {}", t!("Столы", "Desktops", zh: "桌面"), counts[3]),
            ];
            let chip_cells = row_cells(row.remaining(), 4, m.px(6));
            for (i, (lbl, &cr)) in labels.iter().zip(chip_cells.iter()).enumerate() {
                let id = 4090 + i as u32;
                state.bind(id, StudioAction::SetShortcutGroup(i as u8));
                draw_chip_button(ctx, id, cr, lbl, state.shortcut_group as usize == i, true);
            }

            let action_labels = [
                t!("Сброс", "Reset", zh: "默认"),
                t!("Замен.", "Take", zh: "替换"),
                t!("Обмен", "Swap", zh: "互换"),
            ];
            for (idx, act) in visible_acts.into_iter().enumerate() {
                let base = 4100 + (idx as u32) * 4;
                let rec_id = base;
                let clr_id = base + 1;
                let rep_id = base + 2;
                let swp_id = base + 3;
                let is_rec = state.recording_action == Some(act);
                let sc = table[act as usize];
                let binding = if is_rec {
                    t!("Нажмите клавиши…", "Press shortcut…", zh: "按下组合键…").to_string()
                } else {
                    sc.display()
                };
                let other_opt = shortcuts::conflict_for(act, sc, &table, false);
                let conflict_msg = other_opt.map(|o| tf!("Конфликт: {}", "Conflicts: {}", zh: "冲突：{}", o.label()));

                state.bind(rec_id, StudioAction::RecordShortcut(act));
                state.bind(clr_id, StudioAction::ResetShortcut(act));
                if let Some(other) = other_opt {
                    state.bind(rep_id, StudioAction::ResolveShortcutConflict(act, other, false));
                    state.bind(swp_id, StudioAction::ResolveShortcutConflict(act, other, true));
                }
                draw_hotkey_recorder_row_ex(
                    ctx,
                    rec_id,
                    clr_id,
                    rep_id,
                    swp_id,
                    inner.next(row_h),
                    act.label(),
                    &binding,
                    is_rec,
                    conflict_msg.as_deref(),
                    action_labels,
                    !state.locked,
                );
            }
        },
    );
    state.note_anchor(StudioAnchor::Shortcuts, card.top);
}
