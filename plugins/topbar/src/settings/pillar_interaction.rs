//! Studio Tab 4 — Standalone Keyboard Shortcuts page with inline search, group filter chips,
//! live key recorder, and one-click Replace / Swap conflict resolution.

use super::*;
use winrust_common::{ipc::StudioAnchor, shortcuts};
use winrust_ui::{
    TextAlign,
    layout::{FlexCol, FlexRow},
    widgets::{
        ButtonKind, UiCtx, draw_button, draw_chip_button, draw_hotkey_recorder_row_ex,
        draw_search_input, row_cells,
    },
};

pub(super) fn draw_shortcuts(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;
    let table = state.view().shortcuts;
    let sq = state.shortcut_search.trim().to_lowercase();
    let visible_acts: Vec<shortcuts::Action> = shortcuts::ALL
        .into_iter()
        .filter(|&a| {
            let group_ok = state.shortcut_group == 0 || shortcut_group_of(a) == state.shortcut_group;
            let key_txt = table[a as usize].display().to_lowercase();
            group_ok && (sq.is_empty() || a.label().to_lowercase().contains(&sq) || key_txt.contains(&sq))
        })
        .collect();

    let mut heights = vec![m.ctrl_h];
    if visible_acts.is_empty() {
        heights.push(m.px(52));
    } else {
        heights.extend(std::iter::repeat_n(row_h, visible_acts.len()));
    }

    let card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Shortcuts),
        ('\u{E92E}', t!("Горячие клавиши", "Keyboard Shortcuts", zh: "快捷键设置", tw: "快捷鍵設定"), None),
        &heights,
        |ctx, inner| {
            let mut row = FlexRow::new(inner.next(m.ctrl_h), m.px(6));
            let reset_r = row.take_right(m.px(96));
            state.bind(4099, StudioAction::ResetAllShortcuts);
            draw_button(ctx, 4099, reset_r, t!("Сбросить", "Reset All", zh: "全部默认"), ButtonKind::Subtle, !state.locked && state.pending_save.is_none());

            let sr = row.take_left(m.px(140).min(row.remaining().w() / 3));
            state.bind(4096, StudioAction::FocusShortcutSearch);
            state.bind(4097, StudioAction::ClearShortcutSearch);
            draw_search_input(
                ctx,
                4096,
                Some(4097),
                sr,
                &state.shortcut_search,
                t!("Поиск…", "Search…", zh: "搜索动作…"),
                state.active_input == ActiveInput::ShortcutSearch,
            );

            let counts = [
                shortcuts::ALL.len(),
                shortcuts::ALL.iter().filter(|&&a| shortcut_group_of(a) == 1).count(),
                shortcuts::ALL.iter().filter(|&&a| shortcut_group_of(a) == 2).count(),
                shortcuts::ALL.iter().filter(|&&a| shortcut_group_of(a) == 3).count(),
            ];
            let labels = [
                format!("{} {}", t!("Все", "All", zh: "全部"), counts[0]),
                format!("{} {}", t!("Система", "Sys", zh: "系统"), counts[1]),
                format!("{} {}", t!("Панель", "Bar", zh: "任务栏"), counts[2]),
                format!("{} {}", t!("Столы", "Desk", zh: "桌面"), counts[3]),
            ];
            let chip_cells = row_cells(row.remaining(), 4, m.px(4));
            for (i, (lbl, &cr)) in labels.iter().zip(chip_cells.iter()).enumerate() {
                let id = 4090 + i as u32;
                state.bind(id, StudioAction::SetShortcutGroup(i as u8));
                draw_chip_button(ctx, id, cr, lbl, state.shortcut_group as usize == i, true);
            }

            if visible_acts.is_empty() {
                ctx.cv.text(
                    t!("Совпадений не найдено", "No shortcuts match your filter", zh: "未找到匹配的快捷键"),
                    inner.next(m.px(52)).inset(m.px(12), 0),
                    m.font_caption,
                    500,
                    ctx.tok.ink_secondary,
                    TextAlign::Center,
                    false,
                );
                return;
            }

            let action_labels = [
                t!("Сброс", "Reset", zh: "默认"),
                t!("Замен.", "Take", zh: "替换"),
                t!("Обмен", "Swap", zh: "互换"),
            ];
            for act in visible_acts {
                let base = 4100 + (act as u32) * 4;
                let rec_id = base;
                let clr_id = base + 1;
                let rep_id = base + 2;
                let swp_id = base + 3;
                let is_rec = state.recording_action == Some(act);
                let sc = table[act as usize];
                let binding = if is_rec {
                    t!("Нажмите клавиши…", "Press keys…", zh: "按下组合键…").to_string()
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
                    !state.locked && state.pending_save.is_none(),
                );
            }
        },
    );
    state.note_anchor(StudioAnchor::Shortcuts, card.top);
}
