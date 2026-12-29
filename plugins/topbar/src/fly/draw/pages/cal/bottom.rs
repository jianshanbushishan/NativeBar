#![allow(unsafe_op_in_unsafe_fn)]
//! Bottom card of the calendar flyout: stacked To-Do list (with scheduled HH:MM reminders)
//! and simplified 2-line Pomodoro timer.

use super::*;

const POMO_CORAL: u32 = rgb(255, 107, 87);
const POMO_INK: u32 = rgb(12, 16, 24);

unsafe fn filled_button(
    dc: HDC,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    act: Act,
    rc: RECT,
    bg: u32,
) {
    // glow only paints while hovered or pressed. Keep the base visible at rest.
    let rad = sc(7);
    fill(dc, rc, bg, rad);
    g(act, rc, bg, mix(bg, rgb(255, 255, 255), 0.14), rad);
}

unsafe fn draw_ring(dc: HDC, rc: RECT, frac: f32, track_col: u32, arc_col: u32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let to_argb = |c: u32| 0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    let stroke = sc(3) as f32;
    let x = rc.left as f32 + stroke;
    let y = rc.top as f32 + stroke;
    let d = ((rc.right - rc.left) as f32 - stroke * 2.0).max(4.0);

    let mut p_bg: *mut GpPen = null_mut();
    if GdipCreatePen1(to_argb(track_col), stroke, UnitPixel, &mut p_bg) == 0 && !p_bg.is_null() {
        GdipDrawArc(g, p_bg, x, y, d, d, 0.0, 360.0);
        GdipDeletePen(p_bg);
    }
    if frac > 0.005 {
        let mut p_fg: *mut GpPen = null_mut();
        if GdipCreatePen1(to_argb(arc_col), stroke, UnitPixel, &mut p_fg) == 0 && !p_fg.is_null() {
            GdipSetPenStartCap(p_fg, LineCapRound);
            GdipSetPenEndCap(p_fg, LineCapRound);
            GdipDrawArc(g, p_fg, x, y, d, d, -90.0, frac.clamp(0.0, 1.0) * 360.0);
            GdipDeletePen(p_fg);
        }
    }
    GdipDeleteGraphics(g);
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint(
    dc: HDC,
    w: i32,
    cm: CalMetrics,
    card_bg: u32,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_txt: HFONT,
    f_small: HFONT,
    f_semi: HFONT,
    f_label: HFONT,
    f_tiny: HFONT,
) {
    let p = pal();
    let by = cm.bottom_y;
    surface(dc, r(CARD_L, by, CARD_R, by + cm.bottom_h), card_bg, sc(11));

    let picked = pick_day();
    let today = local_ymd();
    let show_all = cal_todo_input::show_all();
    let todos = crate::todo::list_for(picked, show_all);
    let done_cnt = todos.iter().filter(|it| it.done).count();

    // ---- To-Do Header ----
    let scope_txt = if let Some((_, ((year, month, day), _))) = cal_todo_input::edit_rem() {
        format!("{year}-{month:02}-{day:02}")
    } else if show_all && cal_todo_input::draft_rem().is_none() {
        t!("Все", "All dates", zh: "全部日期", tw: "全部日期", ja: "すべて").to_string()
    } else if picked == today {
        tf!("Сегодня · {}/{}", "Today · {}/{}", zh: "今日 · {}月{}日", tw: "今日 · {}月{}日", ja: "今日 · {}/{}", picked.1, picked.2)
    } else {
        format!("{}/{}", picked.1, picked.2)
    };
    let head = format!("{} · {scope_txt}", t!("Задачи", "To-Do", zh: "待办事项", tw: "待辦事項", ja: "To-Do"));
    SelectObject(dc, f_semi);
    let error = crate::todo::error_text();
    text(dc, error.unwrap_or(&head), r(20, by + 5, w - 140, by + 29), if error.is_some() { POMO_CORAL } else { p.text }, DT_LEFT);

    let scope_rc = r(w - 134, by + 6, w - 66, by + 28);
    fill(dc, scope_rc, edge(card_bg), sc(6));
    fill(dc, inset(scope_rc, 1), card_bg, sc(5));
    g(Act::TodoScope, inset(scope_rc, 1), card_bg, mix(card_bg, p.text, 0.06), sc(5));
    SelectObject(dc, f_tiny);
    let scope_btn = if show_all {
        t!("За день", "By day", zh: "仅所选日", tw: "僅所選日", ja: "選択日")
    } else {
        t!("Все", "All", zh: "看全部", tw: "看全部", ja: "すべて")
    };
    text(dc, scope_btn, scope_rc, p.dim, DT_CENTER);
    text(dc, &format!("{done_cnt}/{}", todos.len()), r(w - 64, by + 5, w - 20, by + 29), p.dim, DT_RIGHT);

    // ---- Quick-Add Input + Reminder Toggle + Add Button ----
    let iy = cm.todo_input_y;
    let in_rc = r(20, iy, w - 124, iy + 28);
    let focused = cal_todo_input::focused();
    fill(dc, in_rc, if focused { p.accent } else { edge(card_bg) }, sc(7));
    fill(dc, inset(in_rc, 1), p.bg, sc(6));
    let draft = cal_todo_input::draft();
    let preedit = cal_todo_input::preedit();
    SelectObject(dc, f_small);
    let disp_rc = r(28, iy, w - 130, iy + 28);
    if draft.is_empty() && preedit.is_empty() {
        let ph = t!("Добавить задачу (Enter)…", "Add task (Enter)…", zh: "添加待办，按 Enter 创建…", tw: "新增待辦，按 Enter 建立…", ja: "タスクを追加 (Enter)…");
        text(dc, ph, disp_rc, p.dim, DT_LEFT);
        if focused {
            fill(dc, r(28, iy + 6, 30, iy + 22), p.accent, 0);
        }
    } else {
        let shown = if preedit.is_empty() { draft.clone() } else { format!("{draft}{preedit}") };
        text(dc, &shown, disp_rc, p.text, DT_LEFT);
        if focused {
            let (tw, _) = winrust_common::dwrite::measure_text(dc, &shown, 0, DT_SINGLELINE | DT_NOPREFIX);
            let cx = (sc(28) + tw + sc(1)).min(sc(w - 130));
            fill(dc, RECT { left: cx, top: sc(iy + 6), right: cx + sc(1).max(1), bottom: sc(iy + 22) }, p.accent, 0);
        }
    }

    // Draft reminder toggle button
    let drem_rc = r(w - 118, iy, w - 68, iy + 28);
    let drem = cal_todo_input::draft_rem();
    let rem_active = drem.is_some() || (cm.rem_bar_h > 0 && cal_todo_input::edit_rem().is_none());
    let drem_bg = if rem_active { mix(card_bg, p.accent, 0.16) } else { p.bg };
    fill(dc, drem_rc, if rem_active { p.accent } else { edge(card_bg) }, sc(7));
    fill(dc, inset(drem_rc, 1), drem_bg, sc(6));
    g(Act::TodoDraftRem, inset(drem_rc, 1), drem_bg, mix(drem_bg, p.text, 0.06), sc(6));
    SelectObject(dc, f_tiny);
    let drem_lbl = match drem {
        Some((h, m)) => format!("{h:02}:{m:02}"),
        None => t!("⏰", "Alert", zh: "提醒", tw: "提醒", ja: "通知").to_string(),
    };
    text(dc, &drem_lbl, drem_rc, if rem_active { p.accent } else { p.dim }, DT_CENTER);

    // Add button
    let add_rc = r(w - 62, iy, w - 20, iy + 28);
    filled_button(dc, g, Act::TodoAdd, add_rc, p.accent);
    SelectObject(dc, f_tiny);
    text(dc, t!("+", "Add", zh: "添加", tw: "新增", ja: "追加"), add_rc, on_accent(), DT_CENTER);

    // ---- Optional Inline Reminder Time Stepper ----
    if cm.rem_bar_h > 0 {
        let ry = cm.rem_bar_y;
        fill(dc, r(20, ry - 1, w - 20, ry + 25), p.bg, sc(6));
        let (rh, rm) = cal_todo_input::active_rem_hm();
        let btns = [
            (r(20, ry, 52, ry + 24), Act::RemStep(-60), "-1h"),
            (r(56, ry, 88, ry + 24), Act::RemStep(60), "+1h"),
            (r(150, ry, 180, ry + 24), Act::RemStep(-5), "-5m"),
            (r(184, ry, 214, ry + 24), Act::RemStep(5), "+5m"),
            (r(220, ry, 268, ry + 24), Act::RemStep(i16::MAX), "+15m"),
            (r(274, ry, 318, ry + 24), Act::RemClear, t!("Сброс", "Clear", zh: "清除", tw: "清除", ja: "消去")),
        ];
        SelectObject(dc, f_tiny);
        for (rc, act, lbl) in btns {
            g(act, rc, p.bg, mix(p.bg, p.text, 0.09), sc(5));
            let col = if act == Act::RemStep(i16::MAX) { p.accent } else { p.dim };
            text(dc, lbl, rc, col, DT_CENTER);
        }
        SelectObject(dc, f_label);
        text(dc, &format!("{rh:02}:{rm:02}"), r(92, ry, 146, ry + 24), p.accent, DT_CENTER);
        let ok_rc = r(324, ry, w - 20, ry + 24);
        g(Act::RemApply, ok_rc, mix(card_bg, p.accent, 0.2), mix(card_bg, p.accent, 0.34), sc(5));
        SelectObject(dc, f_tiny);
        text(dc, t!("ОК", "OK", zh: "确定", tw: "確定", ja: "確定"), ok_rc, p.accent, DT_CENTER);
    }

    // ---- Visible To-Do Rows ----
    let ly = cm.todo_list_y;
    let pomo_snap = crate::pomodoro::snapshot();
    let pomo_col = if pomo_snap.mode == crate::pomodoro::PomoMode::Break { GOOD } else { POMO_CORAL };

    if todos.is_empty() {
        fill(dc, r(20, ly + 1, w - 20, ly + TODO_ROW_H - 1), p.bg, sc(6));
        SelectObject(dc, f_small);
        text(dc, t!("Нет задач на выбранную дату", "No tasks yet — add one above", zh: "暂无待办事项，在上方输入一条开始", tw: "尚無待辦事項，在上方輸入一則開始", ja: "タスクはまだありません"), r(28, ly + 1, w - 28, ly + TODO_ROW_H - 1), p.dim, DT_CENTER);
    } else {
        let vis = cm.todo_vis_rows;
        let start = cal_todo_input::scroll().min(todos.len().saturating_sub(vis));
        if todos.len() > vis {
            scroll_mark(dc, w - 13, ly + 2, cm.todo_list_h - 4, vis, start, todos.len());
        }
        for (i, item) in todos.iter().skip(start).take(vis).enumerate() {
            let row_y = ly + TODO_ROW_H * i as i32;
            let linked = pomo_snap.linked_todo == Some(item.id);
            let row_bg = if linked { mix(p.bg, pomo_col, 0.14) } else { p.bg };
            fill(dc, r(20, row_y + 1, w - 20, row_y + TODO_ROW_H - 1), row_bg, sc(6));

            // Checkbox
            let chk_box = r(26, row_y + 7, 40, row_y + 21);
            if item.done {
                fill(dc, chk_box, p.accent, sc(4));
                SelectObject(dc, f_tiny);
                text(dc, "✓", chk_box, on_accent(), DT_CENTER);
            } else {
                fill(dc, chk_box, p.dim, sc(4));
                fill(dc, inset(chk_box, 1), row_bg, sc(3));
            }

            // Reminder pill right-aligned before action icons
            let mut text_right = w - 98;
            if let Some((h, m)) = item.reminder {
                let badge_rc = r(w - 148, row_y + 6, w - 98, row_y + 22);
                text_right = w - 152;
                if item.done {
                    SelectObject(dc, f_tiny);
                    text(dc, &format!("{h:02}:{m:02}"), badge_rc, mix(p.dim, row_bg, 0.4), DT_CENTER);
                } else if item.reminded {
                    fill(dc, badge_rc, mix(row_bg, POMO_CORAL, 0.18), sc(4));
                    SelectObject(dc, f_tiny);
                    text(dc, t!("!", "Due", zh: "已提醒", tw: "已提醒", ja: "通知済"), badge_rc, POMO_CORAL, DT_CENTER);
                } else {
                    fill(dc, badge_rc, mix(row_bg, p.accent, 0.16), sc(4));
                    SelectObject(dc, f_tiny);
                    text(dc, &format!("{h:02}:{m:02}"), badge_rc, p.accent, DT_CENTER);
                }
            }

            SelectObject(dc, f_small);
            let ink = if item.done { mix(p.dim, row_bg, 0.35) } else { p.text };
            let text_rc = r(46, row_y + 1, text_right, row_y + TODO_ROW_H - 1);
            text(dc, &item.text, text_rc, ink, DT_LEFT);
            if item.done {
                let (tw, _) = winrust_common::dwrite::measure_text(dc, &item.text, 0, DT_SINGLELINE | DT_NOPREFIX);
                let line_r = (sc(46) + tw).min(sc(text_right));
                fill(dc, RECT { left: sc(46), top: sc(row_y + 14), right: line_r, bottom: sc(row_y + 15) }, ink, 0);
            }

            // Bell / Target / Delete buttons
            let bell_rc = r(w - 94, row_y + 2, w - 72, row_y + 26);
            let link_rc = r(w - 68, row_y + 2, w - 46, row_y + 26);
            let del_rc = r(w - 42, row_y + 2, w - 20, row_y + 26);
            g(Act::TodoRemind(item.id), bell_rc, row_bg, mix(row_bg, p.text, 0.1), sc(5));
            g(Act::TodoLinkPomo(item.id), link_rc, row_bg, mix(row_bg, p.text, 0.1), sc(5));
            g(Act::TodoDelete(item.id), del_rc, row_bg, mix(row_bg, p.text, 0.1), sc(5));
            SelectObject(dc, f_tiny);
            text(dc, "\u{23F0}", bell_rc, if item.reminder.is_some() && !item.done { p.accent } else { p.dim }, DT_CENTER);
            text(dc, "◎", link_rc, if linked { pomo_col } else { p.dim }, DT_CENTER);
            text(dc, "×", del_rc, p.dim, DT_CENTER);
        }
    }

    // ---- Divider + Simplified 2-Line Pomodoro Strip ----
    let py = cm.pomo_y;
    fill(dc, r(20, py - 3, w - 20, py - 2), p.line, 0);

    // Line 1: Progress ring + MM:SS + linked task + Start/Pause + Reset
    draw_ring(dc, r(20, py + 3, 52, py + 35), pomo_snap.progress(), p.line, pomo_col);
    SelectObject(dc, f_semi);
    text(dc, &pomo_snap.mmss(), r(60, py + 1, 160, py + 21), p.text, DT_LEFT);
    let sub = if pomo_snap.count_error {
        t!("Ошибка счётчика", "Cannot sync focus count", zh: "无法读写专注次数，将重试", tw: "無法讀寫專注次數，將重試", ja: "集中回数を同期できません").to_string()
    } else if pomo_snap.mode == crate::pomodoro::PomoMode::Break {
        t!("Короткий перерыв 5 мин", "Break · Rest your eyes", zh: "短休息 5 分钟 · 放松眼睛", tw: "短休息 5 分鐘 · 放鬆眼睛", ja: "休憩 5 分").to_string()
    } else if let Some(tid) = pomo_snap.linked_todo {
        match crate::todo::get_text(tid) {
            Some(name) => format!("{} · {name}", t!("Фокус", "Focus", zh: "专注", tw: "專注", ja: "集中")),
            None => t!("Фокус 25 мин", "Focus · 25 min", zh: "专注 25 分钟", tw: "專注 25 分鐘", ja: "集中 25 分").to_string(),
        }
    } else {
        t!("Нажмите ◎ у задачи для привязки", "Click ◎ on a task to link", zh: "点击待办右侧 ◎ 绑定目标", tw: "點擊待辦右側 ◎ 綁定目標", ja: "タスクの ◎ で連携").to_string()
    };
    SelectObject(dc, f_tiny);
    text(dc, &sub, r(60, py + 20, w - 126, py + 36), p.dim, DT_LEFT);

    let tog_rc = r(w - 120, py + 5, w - 58, py + 33);
    filled_button(dc, g, Act::PomoToggle, tog_rc, pomo_col);
    SelectObject(dc, f_tiny);
    let tog_lbl = if pomo_snap.running {
        t!("❚❚ Пауза", "❚❚ Pause", zh: "❚❚ 暂停", tw: "❚❚ 暫停", ja: "❚❚ 停止")
    } else {
        t!("▶ Старт", "▶ Start", zh: "▶ 开始", tw: "▶ 開始", ja: "▶ 開始")
    };
    text(dc, tog_lbl, tog_rc, POMO_INK, DT_CENTER);

    let rst_rc = r(w - 52, py + 5, w - 20, py + 33);
    fill(dc, rst_rc, edge(card_bg), sc(7));
    fill(dc, inset(rst_rc, 1), card_bg, sc(6));
    g(Act::PomoReset, inset(rst_rc, 1), card_bg, mix(card_bg, p.text, 0.08), sc(6));
    SelectObject(dc, f_txt);
    text(dc, "↺", rst_rc, p.dim, DT_CENTER);

    // Line 2: 2 minimal mode pills + today counter
    let m0 = r(20, py + 39, 90, py + 60);
    let m1 = r(96, py + 39, 162, py + 60);
    let is_focus = pomo_snap.mode == crate::pomodoro::PomoMode::Focus;
    let m0_bg = if is_focus { mix(card_bg, POMO_CORAL, 0.18) } else { card_bg };
    let m1_bg = if !is_focus { mix(card_bg, GOOD, 0.18) } else { card_bg };
    fill(dc, m0, m0_bg, sc(6));
    fill(dc, m1, m1_bg, sc(6));
    SelectObject(dc, f_tiny);
    text(dc, t!("Фокус 25м", "Focus 25m", zh: "专注 25m", tw: "專注 25m", ja: "集中 25m"), m0, if is_focus { POMO_CORAL } else { p.dim }, DT_CENTER);
    text(dc, t!("Отдых 5м", "Break 5m", zh: "休息 5m", tw: "休息 5m", ja: "休憩 5m"), m1, if !is_focus { GOOD } else { p.dim }, DT_CENTER);

    let today_lbl = tf!(
        "Сегодня: {}",
        "Today: {}",
        zh: "今日完成 {} 轮",
        tw: "今日完成 {} 輪",
        ja: "今日 {} 回",
        pomo_snap.completed_today
    );
    text(dc, &today_lbl, r(230, py + 39, w - 20, py + 60), p.dim, DT_RIGHT);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pomodoro_button_has_a_visible_fill_before_hover() {
        unsafe {
            let mut canvas = crate::surface::Surface::default();
            assert!(canvas.resize(null_mut(), 62, 28, true));
            let rc = RECT { left: 0, top: 0, right: 62, bottom: 28 };
            for bg in [POMO_CORAL, GOOD] {
                fill(canvas.dc, rc, rgb(255, 255, 255), 0);
                let idle = |_, _, base, hover, _| {
                    assert!(winrust_ui::contrast_ratio(POMO_INK, base) >= 4.5);
                    assert!(winrust_ui::contrast_ratio(POMO_INK, hover) >= 4.5);
                };
                filled_button(canvas.dc, &idle, Act::PomoToggle, rc, bg);
                assert_eq!(GetPixel(canvas.dc, 31, 14), bg);
            }
        }
    }
}
