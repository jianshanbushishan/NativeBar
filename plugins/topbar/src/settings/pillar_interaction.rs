//! Studio Pillar 3 — Window/Pointer Behavior, Inline Visual Shortcut Recorder,
//! and Taskbar Right-Click Menu Editor.

use super::*;
use winrust_common::{
    ipc::StudioAnchor,
    shortcuts,
};
use winrust_ui::{
    layout::{FlexCol, FlexRow, RectI},
    widgets::{ButtonKind, UiCtx, draw_button, draw_hotkey_recorder_row, draw_segmented_row, draw_switch_row},
    TextAlign,
};

pub(super) fn draw(state: &mut StudioState, ctx: &mut UiCtx<'_>, col: &mut FlexCol) {
    let m = ctx.tok.metrics;
    let row_h = m.row_min_h;

    // 1. Window & Pointer Behavior
    let int_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Interaction),
        ('\u{E765}', t!("Окна, мышь и жесты", "Windows, Pointer & Gestures", zh: "窗口分组、鼠标与边缘滚轮"), None),
        &[row_h; 10],
        |ctx, inner| {
            let nc = crate::opt(Opt::NeverCombine) != 0;
            let nc_t = state.switch_val(4000, nc);
            state.bind(4000, StudioAction::ToggleOpt(Opt::NeverCombine));
            draw_switch_row(ctx, 4000, inner.next(row_h), t!("Не группировать окна", "Never Combine Buttons", zh: "从不合并窗口按钮"), "", nc, nc_t);

            let ind = crate::opt(Opt::IndicatorStyle).min(3) as usize;
            for i in 0..4u32 {
                state.bind(4010 + i, StudioAction::SetOpt(Opt::IndicatorStyle, i));
            }
            draw_segmented_row(ctx, 4010, inner.next(row_h), t!("Индикатор запуска", "Running Indicator", zh: "运行状态指示条"), "", &[t!("Полоска", "Pill", zh: "药丸"), t!("Точка", "Dot", zh: "圆点"), t!("Широк.", "Wide", zh: "宽条"), t!("Нет", "None", zh: "无")], ind);

            let mid = crate::opt(Opt::MidNew).min(2) as usize;
            for i in 0..3u32 {
                state.bind(4020 + i, StudioAction::SetOpt(Opt::MidNew, i));
            }
            draw_segmented_row(ctx, 4020, inner.next(row_h), t!("Средний клик", "Middle Click", zh: "鼠标中键点击"), "", &[t!("Закрыть", "Close", zh: "关闭"), t!("Новое", "New", zh: "新开"), t!("Нет", "None", zh: "无")], mid);

            let gc = crate::opt(Opt::GroupClick).min(2) as usize;
            for i in 0..3u32 {
                state.bind(4030 + i, StudioAction::SetOpt(Opt::GroupClick, i));
            }
            draw_segmented_row(ctx, 4030, inner.next(row_h), t!("Клик по группе", "Group Click", zh: "分组图标点击"), "", &[t!("Превью", "Default", zh: "默认"), t!("Сверн.", "Min", zh: "最小化"), t!("Цикл", "Cycle", zh: "轮换")], gc);

            let wh_b = crate::opt(Opt::WheelBright) != 0;
            let wb_t = state.switch_val(4040, wh_b);
            state.bind(4040, StudioAction::ToggleOpt(Opt::WheelBright));
            draw_switch_row(ctx, 4040, inner.next(row_h), t!("Колесо меняет яркость (слева)", "Scroll Left Half for Brightness", zh: "左侧滚轮调节亮度"), t!("Правая половина — громкость", "Right half adjusts volume", zh: "右侧滚轮调节音量"), wh_b, wb_t);

            let wh_w = crate::opt(Opt::WheelWindow) != 0;
            let ww_t = state.switch_val(4041, wh_w);
            state.bind(4041, StudioAction::ToggleOpt(Opt::WheelWindow));
            draw_switch_row(ctx, 4041, inner.next(row_h), t!("Колесо над кнопкой сворачивает", "Scroll Button to Min/Max", zh: "应用按钮滚轮最小化/最大化"), "", wh_w, ww_t);

            let f1 = preferences::get("BlockF1", 0) != 0;
            let f1_t = state.switch_val(4042, f1);
            state.bind(4042, StudioAction::TogglePref("BlockF1", false));
            draw_switch_row(ctx, 4042, inner.next(row_h), t!("Блокировать одиночную F1", "Block Lone F1 Key", zh: "屏蔽单按 F1 帮助键"), "", f1, f1_t);

            let dp = preferences::get("DragPreviews", 0) != 0;
            let dp_t = state.switch_val(4043, dp);
            state.bind(4043, StudioAction::TogglePref("DragPreviews", false));
            draw_switch_row(ctx, 4043, inner.next(row_h), t!("Перетаскивать превью окон", "Drag to Reorder Previews", zh: "允许拖拽排序缩略图"), "", dp, dp_t);

            let cf = crate::opt(Opt::ClassicFlyouts) != 0;
            let cf_t = state.switch_val(4044, cf);
            state.bind(4044, StudioAction::ToggleOpt(Opt::ClassicFlyouts));
            draw_switch_row(ctx, 4044, inner.next(row_h), t!("Раздельные панели звука/сети", "Separate Win10 Flyouts", zh: "独立音量与网络浮层 (Win10)"), "", cf, cf_t);

            let nk = crate::opt(Opt::NoKill) == 0;
            let nk_t = state.switch_val(4045, nk);
            state.bind(4045, StudioAction::ToggleOpt(Opt::NoKill));
            draw_switch_row(ctx, 4045, inner.next(row_h), t!("«Завершить процесс» в меню", "Show 'End Process' in Menu", zh: "右键菜单显示「结束进程」"), "", nk, nk_t);
        },
    );
    state.note_anchor(StudioAnchor::Interaction, int_card.top);

    // 2. Inline Visual Shortcut Recorder
    let table = shortcuts::snapshot();
    let sc_heights = vec![row_h; shortcuts::ALL.len()];
    let sc_card = draw_card_block(
        ctx,
        col,
        state.is_highlighted(StudioAnchor::Shortcuts),
        ('\u{E92E}', t!("Редактор горячих клавиш", "Inline Shortcut Recorder", zh: "行内可视化快捷键录制器"), None),
        &sc_heights,
        |ctx, inner| {
            for (idx, &act) in shortcuts::ALL.iter().enumerate() {
                let rec_id = 4100 + (idx as u32) * 2;
                let clr_id = rec_id + 1;
                let is_rec = state.recording_action == Some(act);
                let sc = table[act as usize];
                let binding = if is_rec {
                    t!("Нажмите клавиши…", "Press shortcut…", zh: "请按下组合键…").to_string()
                } else {
                    sc.display()
                };
                let conflict = shortcuts::conflict_for(act, sc, &table, false)
                    .map(|other| tf!("Конфликт: {}", "Conflicts with {}", zh: "冲突：{}", other.label()));
                state.bind(rec_id, StudioAction::RecordShortcut(act));
                state.bind(clr_id, StudioAction::ResetShortcut(act));
                draw_hotkey_recorder_row(
                    ctx,
                    rec_id,
                    clr_id,
                    inner.next(row_h),
                    act.label(),
                    &binding,
                    is_rec,
                    conflict.as_deref(),
                    t!("Сброс", "Reset", zh: "默认"),
                );
            }
        },
    );
    state.note_anchor(StudioAnchor::Shortcuts, sc_card.top);

    // 3. Taskbar Right-Click Menu Editor
    let entries = crate::barmenu::order();
    let op = winrust_common::style::bar_opacity();
    let menu_items = crate::barmenu::CATALOG;
    let mut menu_heights = vec![row_h; menu_items.len()];
    menu_heights.push(row_h);
    menu_heights.push(m.ctrl_h);

    draw_card_block(
        ctx,
        col,
        false,
        ('\u{E700}', t!("Меню правого клика панели", "Taskbar Right-Click Menu", zh: "任务栏右键菜单编排"), None),
        &menu_heights,
        |ctx, inner| {
            for (idx, &item) in menu_items.iter().enumerate() {
                let id_base = 4200 + (idx as u32) * 3;
                let visible = entries.iter().any(|e| matches!(e, crate::barmenu::Entry::Item(x) if *x == item));
                let r = inner.next(row_h);
                let mut row = FlexRow::new(r.inset(m.px(12), m.px(4)), m.px(6));
                let ch = m.ctrl_h.min(r.h() - m.px(6));
                let cy = r.top + (r.h() - ch) / 2;
                let toggle_r = row.take_right(m.px(74));
                let dn_r = row.take_right(m.px(32));
                let up_r = row.take_right(m.px(32));
                ctx.cv.text(&crate::fly::menus::bar_menu_label(item, op), row.remaining(), m.font_body, 550, if visible { ctx.tok.ink_primary } else { ctx.tok.ink_secondary }, TextAlign::Left, false);

                state.bind(id_base, StudioAction::ToggleBarMenuItem(item));
                state.bind(id_base + 1, StudioAction::ShiftBarMenuItem(item, true));
                state.bind(id_base + 2, StudioAction::ShiftBarMenuItem(item, false));
                draw_button(ctx, id_base + 1, RectI::from_xywh(up_r.left, cy, up_r.w(), ch), "↑", ButtonKind::Secondary, visible);
                draw_button(ctx, id_base + 2, RectI::from_xywh(dn_r.left, cy, dn_r.w(), ch), "↓", ButtonKind::Secondary, visible);
                draw_button(ctx, id_base, RectI::from_xywh(toggle_r.left, cy, toggle_r.w(), ch), if visible { t!("Показ", "Shown", zh: "显示") } else { t!("Скрыт", "Hidden", zh: "隐藏") }, if visible { ButtonKind::Primary } else { ButtonKind::Subtle }, true);
            }

            let hints_on = crate::opt(Opt::NoMenuHints) == 0;
            let ht = state.switch_val(4300, hints_on);
            state.bind(4300, StudioAction::ToggleOpt(Opt::NoMenuHints));
            draw_switch_row(ctx, 4300, inner.next(row_h), t!("Подсказки клавиш в меню", "Show Shortcut Hints", zh: "显示快捷键提示"), "", hints_on, ht);

            state.bind(4301, StudioAction::ResetBarMenu);
            draw_button(ctx, 4301, inner.next(m.ctrl_h), t!("Порядок как в Windows 10", "Reset Menu to Default Order", zh: "恢复默认菜单顺序"), ButtonKind::Secondary, true);
        },
    );
}
