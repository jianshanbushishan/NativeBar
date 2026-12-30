#![allow(unsafe_op_in_unsafe_fn)]
//! Floating overlay painters for the Start Menu (rendered above cards & footer with zero layout shift):
//! - Floating hover tooltip above each bottom-right Power button
//! - Floating Poetry Appreciation popover when hovering the "赏" button
//! - Redesigned Floating Date & Time To-Do Reminder popover
//! - Floating Custom City Search & Picker popover

use super::*;
use crate::fly::start_bento::{BentoLayout, to_phys};

/// Floating frosted-glass tooltip positioned directly above the hovered bottom-right Power button.
pub(super) unsafe fn paint_power_tooltip(
    dc: HDC,
    w: i32,
    h: i32,
    gt: &GlassTokens,
    over: Option<Act>,
    f_tiny: HFONT,
) {
    if asks_power() { return; }
    let Some(Act::Power(pw)) = over else { return };
    let Some((prc, _)) = power_rects(w, h).into_iter().find(|(_, a)| *a == Act::Power(pw)) else { return };

    winrust_common::dwrite::flush_text_frame();
    let label = power_face(pw).1;
    SelectObject(dc, f_tiny);
    let (tw_px, _) = winrust_common::dwrite::measure_text(dc, label, 0, DT_SINGLELINE | DT_NOPREFIX);
    let pad_x = sc(10);
    let tip_w = (tw_px + pad_x * 2).max(sc(42));
    let tip_h = sc(26);
    let margin = sc(10);
    let cx = (prc.left + prc.right) / 2;
    let tip_l = (cx - tip_w / 2).clamp(margin, (sc(w) - margin - tip_w).max(margin));
    let tip_b = prc.top - sc(7);
    let tip_rc = RECT { left: tip_l, top: tip_b - tip_h, right: tip_l + tip_w, bottom: tip_b };

    draw_soft_shadow(dc, tip_rc, sc(16), gt.dark, true);
    draw_glass_card(dc, tip_rc, gt.shell_top, gt.shell_bot, 90.0, gt.card_border, sc(16), gt);
    text(dc, label, tip_rc, gt.ink, DT_CENTER);
}

/// Floating frosted-glass tooltip positioned directly above a hovered To-Do row action icon.
pub(super) unsafe fn paint_todo_action_tooltip(
    dc: HDC,
    w: i32,
    gt: &GlassTokens,
    over: Option<Act>,
    f_tiny: HFONT,
) {
    let Some(act @ (Act::TodoRemind(_) | Act::TodoLinkPomo(_) | Act::TodoDelete(_) | Act::PomoUnlink(_))) = over else { return };
    let Some((brc, _)) = crate::fly::start_bento::bento_hits().into_iter().find(|(_, a)| *a == act) else { return };
    let label = match act {
        Act::TodoRemind(id) => {
            let has_rem = crate::todo::list_for(local_ymd(), cal_todo_input::show_all())
                .into_iter()
                .find(|it| it.id == id)
                .is_some_and(|it| it.reminder.is_some());
            if has_rem {
                t!("Изменить напоминание", "Edit reminder", zh: "修改提醒", tw: "修改提醒")
            } else {
                t!("Напоминание", "Set reminder", zh: "设置提醒", tw: "設定提醒")
            }
        }
        Act::TodoLinkPomo(id) => {
            if crate::pomodoro::snapshot().linked_todo == Some(id) {
                t!("Отвязать фокус", "Unlink Pomodoro", zh: "取消关联专注", tw: "取消關聯專注")
            } else {
                t!("Связать с Помодоро", "Link to Pomodoro", zh: "关联番茄专注", tw: "關聯番茄專注")
            }
        }
        Act::PomoUnlink(_) => t!("Отвязать фокус", "Unlink Pomodoro", zh: "取消关联专注", tw: "取消關聯專注"),
        Act::TodoDelete(_) => t!("Удалить задачу", "Delete task", zh: "删除待办", tw: "刪除待辦"),
        _ => return,
    };

    winrust_common::dwrite::flush_text_frame();
    SelectObject(dc, f_tiny);
    let (tw_px, _) = winrust_common::dwrite::measure_text(dc, label, 0, DT_SINGLELINE | DT_NOPREFIX);
    let pad_x = sc(10);
    let tip_w = (tw_px + pad_x * 2).max(sc(54));
    let tip_h = sc(25);
    let margin = sc(10);
    let cx = (brc.left + brc.right) / 2;
    let tip_l = (cx - tip_w / 2).clamp(margin, (sc(w) - margin - tip_w).max(margin));
    let tip_b = brc.top - sc(6);
    let tip_rc = RECT { left: tip_l, top: tip_b - tip_h, right: tip_l + tip_w, bottom: tip_b };

    draw_soft_shadow(dc, tip_rc, sc(16), gt.dark, true);
    draw_glass_card(dc, tip_rc, gt.shell_top, gt.shell_bot, 90.0, gt.card_border, sc(16), gt);
    text(dc, label, tip_rc, gt.ink, DT_CENTER);
}

/// Floating frosted-glass Poetry Appreciation card shown while hovering the "赏" button (zero layout shift).
pub(super) unsafe fn paint_poetry_note_popover(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    over: Option<Act>,
    f_semi: HFONT,
    f_small: HFONT,
    f_tiny: HFONT,
) {
    if over != Some(Act::StartPoemNote) { return; }
    let Some(pc) = b.poetry else { return };
    winrust_common::dwrite::flush_text_frame();

    let poem = crate::poetry::current();
    let s = SCALE.get().max(0.5);
    let pop_w = (pc.right - pc.left).clamp(240, 286);
    let text_w_px = sc(pop_w - 28).max(sc(140));
    SelectObject(dc, f_small);
    let (_, note_h_px) = winrust_common::dwrite::measure_text(dc, poem.note, text_w_px, DT_WORDBREAK | DT_NOPREFIX);
    let note_h_log = ((note_h_px as f32) / s).ceil() as i32;
    let pop_h = (36 + note_h_log.max(20) + 16).clamp(68, 176);

    let pop_l = pc.left.clamp(12, (b.w - pop_w - 12).max(12));
    let above_t = b.poem_note.top - pop_h - 8;
    let pop_t = if above_t >= 12 {
        above_t
    } else {
        (b.poem_note.bottom + 8).min((b.footer_y - pop_h - 8).max(12))
    };
    let pop = RECT { left: pop_l, top: pop_t, right: pop_l + pop_w, bottom: pop_t + pop_h };
    let prc = to_phys(pop);

    draw_soft_shadow(dc, prc, sc(24), gt.dark, true);
    draw_glass_card(dc, prc, gt.poem_from, gt.poem_to, 75.0, gt.card_border, sc(24), gt);

    // Header: Cinnabar seal tag + "诗词赏析" + Author
    let badge_rc = r(pop.left + 14, pop.top + 10, pop.left + 44, pop.top + 27);
    draw_bordered_pill(dc, badge_rc, gt.seal_bg, gt.seal_border, sc(10));
    SelectObject(dc, f_tiny);
    text(dc, poem.seal, badge_rc, gt.seal_ink, DT_CENTER);

    SelectObject(dc, f_semi);
    let hdr = t!("Разбор", "Appreciation", zh: "诗词赏析", tw: "詩詞賞析");
    text(dc, hdr, r(pop.left + 50, pop.top + 9, pop.left + 132, pop.top + 28), gt.ink, DT_LEFT);
    SelectObject(dc, f_tiny);
    text(dc, poem.author, r(pop.left + 126, pop.top + 10, pop.right - 14, pop.top + 27), gt.sec, DT_RIGHT);

    fill(dc, r(pop.left + 14, pop.top + 33, pop.right - 14, pop.top + 34), gt.divider, 0);

    // Full wrapped appreciation text
    let body_rc = r(pop.left + 14, pop.top + 39, pop.right - 14, pop.bottom - 10);
    SelectObject(dc, f_small);
    winrust_common::dwrite::draw_text(dc, poem.note, body_rc, gt.ink, DT_LEFT | DT_TOP | DT_WORDBREAK | DT_NOPREFIX);
}

/// Redesigned Floating Date & Time Picker popover for Today's To-Do reminders.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_rem_popover(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    over: Option<Act>,
    f_semi: HFONT,
    f_label: HFONT,
    f_small: HFONT,
    f_tiny: HFONT,
    f_glyph: HFONT,
) {
    let Some(pop) = &b.rem_pop else { return };
    winrust_common::dwrite::flush_text_frame();
    let prc = to_phys(pop.card);
    draw_soft_shadow(dc, prc, sc(28), gt.dark, true);
    draw_glass_card(dc, prc, gt.shell_top, gt.shell_bot, 90.0, gt.card_border, sc(28), gt);

    let today = local_ymd();
    let (day, (hh, mm)) = cal_todo_input::active_rem_moment();
    let day_diff = calendar::days_from_civil(day.0, day.1 as u32, day.2 as u32)
        - calendar::days_from_civil(today.0, today.1 as u32, today.2 as u32);
    let active_preset = match day_diff {
        0 => Some(0usize),
        1 => Some(1),
        2 => Some(2),
        7 => Some(3),
        _ => None,
    };

    let hot = |a: Act| over == Some(a);
    let pill_btn = |rc: RECT, act: Act, lbl: &str, active: bool| {
        let pr = to_phys(rc);
        let bg = if active { gt.pill_accent_bg } else if hot(act) { gt.hover_card } else { gt.pill_bg };
        let bd = if active { gt.pill_accent_border } else { gt.card_border };
        draw_bordered_pill(dc, pr, bg, bd, sc(14));
        text(dc, lbl, pr, if active { gt.accent } else { gt.ink }, DT_CENTER);
    };

    // Header: Bell glyph + "设置提醒" + live summary pill (sized dynamically so no locale truncates) + Close ×
    SelectObject(dc, f_glyph);
    text(dc, "\u{EA8F}", r(pop.card.left + 14, pop.card.top + 10, pop.card.left + 32, pop.card.top + 32), gt.accent, DT_CENTER);
    let summary = format!("{} · {:02}:{:02}", cal_todo_input::format_rem_day_short(day, today), hh, mm);
    SelectObject(dc, f_tiny);
    let (sum_w_px, _) = winrust_common::dwrite::measure_text(dc, &summary, 0, DT_SINGLELINE | DT_NOPREFIX);
    let s = SCALE.get().max(0.5);
    let sum_w_log = (((sum_w_px as f32) / s).ceil() as i32 + 16).clamp(76, 128);
    let sum_r_log = pop.close_btn.left - 8;
    let sum_l_log = (sum_r_log - sum_w_log).max(pop.card.left + 124);
    SelectObject(dc, f_semi);
    text(dc, t!("Напоминание", "Set Reminder", zh: "设置提醒", tw: "設定提醒"), r(pop.card.left + 34, pop.card.top + 10, sum_l_log - 6, pop.card.top + 32), gt.ink, DT_LEFT);

    let sum_rc = r(sum_l_log, pop.card.top + 12, sum_r_log, pop.card.top + 30);
    draw_bordered_pill(dc, sum_rc, gt.pill_accent_bg, gt.pill_accent_border, sum_rc.bottom - sum_rc.top);
    SelectObject(dc, f_tiny);
    text(dc, &summary, sum_rc, gt.accent, DT_CENTER);

    let x_rc = to_phys(pop.close_btn);
    if hot(Act::RemCancel) {
        fill(dc, x_rc, gt.hover_card, sc(12));
    }
    SelectObject(dc, f_small);
    text(dc, "×", x_rc, gt.sec, DT_CENTER);

    // Date quick presets
    let preset_lbls = [
        t!("Сегодня", "Today", zh: "今天", tw: "今天"),
        t!("Завтра", "Tomorrow", zh: "明天", tw: "明天"),
        t!("+2 дня", "+2 Days", zh: "后天", tw: "後天"),
        t!("+7 дн.", "Next Wk", zh: "下周", tw: "下週"),
    ];
    SelectObject(dc, f_tiny);
    for (i, (&rc, lbl)) in pop.date_presets.iter().zip(preset_lbls).enumerate() {
        pill_btn(rc, Act::RemDatePreset(i as u8), lbl, active_preset == Some(i));
    }

    // Date stepper bar (‹ 12月31日 周四 ›)
    let db_rc = to_phys(pop.date_bar);
    draw_bordered_pill(dc, db_rc, gt.card_bg, gt.card_border, sc(14));
    let dp_rc = to_phys(pop.date_prev);
    let dn_rc = to_phys(pop.date_next);
    if hot(Act::RemDateStep(-1)) && day_diff > 0 { fill(dc, dp_rc, gt.hover_card, sc(10)); }
    if hot(Act::RemDateStep(1)) { fill(dc, dn_rc, gt.hover_card, sc(10)); }
    SelectObject(dc, f_semi);
    text(dc, "‹", dp_rc, if day_diff > 0 { gt.ink } else { mix(gt.sec, gt.card_bg, 0.5) }, DT_CENTER);
    text(dc, "›", dn_rc, gt.ink, DT_CENTER);
    SelectObject(dc, f_label);
    let full_date = cal_todo_input::format_rem_date_full(day, today);
    text(dc, &full_date, RECT { left: dp_rc.right + sc(4), right: dn_rc.left - sc(4), ..db_rc }, gt.ink, DT_CENTER);

    // Quick time chips
    let quick_lbls = ["+15m", "+1h", "09:00", "14:00", "18:00", "21:00"];
    let quick_hm = [None, None, Some((9, 0)), Some((14, 0)), Some((18, 0)), Some((21, 0))];
    SelectObject(dc, f_tiny);
    for (i, (&rc, lbl)) in pop.time_quicks.iter().zip(quick_lbls).enumerate() {
        let active = quick_hm[i] == Some((hh, mm));
        pill_btn(rc, Act::RemTimeQuick(i as u8), lbl, active);
    }

    // Dual-column Hour : Minute tactile dials (click or mouse wheel!)
    let hb_rc = to_phys(pop.hour_box);
    let mb_rc = to_phys(pop.min_box);
    let h_hot = matches!(over, Some(Act::RemHourBox | Act::RemHourStep(_)));
    let m_hot = matches!(over, Some(Act::RemMinBox | Act::RemMinStep(_)));
    draw_bordered_pill(dc, hb_rc, gt.card_bg, if h_hot { gt.accent } else { gt.card_border }, sc(16));
    draw_bordered_pill(dc, mb_rc, gt.card_bg, if m_hot { gt.accent } else { gt.card_border }, sc(16));

    // Stepper micro-buttons inside Hour well
    for (rc, act, lbl) in [(pop.hour_dec, Act::RemHourStep(-1), "−"), (pop.hour_inc, Act::RemHourStep(1), "+")] {
        let pr = to_phys(rc);
        let bg = if hot(act) { gt.pill_accent_bg } else { gt.hover_card };
        fill(dc, pr, bg, sc(12));
        SelectObject(dc, f_semi);
        text(dc, lbl, pr, if hot(act) { gt.accent } else { gt.sec }, DT_CENTER);
    }
    SelectObject(dc, f_semi);
    text(dc, &format!("{hh:02}"), RECT { left: to_phys(pop.hour_dec).right, right: to_phys(pop.hour_inc).left, ..hb_rc }, gt.ink, DT_CENTER);

    // Colon separator between Hour and Minute wells
    SelectObject(dc, f_semi);
    text(dc, ":", RECT { left: hb_rc.right, top: hb_rc.top, right: mb_rc.left, bottom: hb_rc.bottom }, gt.sec, DT_CENTER);

    // Stepper micro-buttons inside Minute well (-5, -1, MM, +1, +5)
    for (rc, act, lbl) in [
        (pop.min_dec5, Act::RemMinStep(-5), "-5"),
        (pop.min_dec1, Act::RemMinStep(-1), "−"),
        (pop.min_inc1, Act::RemMinStep(1), "+"),
        (pop.min_inc5, Act::RemMinStep(5), "+5"),
    ] {
        let pr = to_phys(rc);
        let bg = if hot(act) { gt.pill_accent_bg } else { gt.hover_card };
        fill(dc, pr, bg, sc(10));
        SelectObject(dc, f_tiny);
        text(dc, lbl, pr, if hot(act) { gt.accent } else { gt.sec }, DT_CENTER);
    }
    SelectObject(dc, f_semi);
    text(dc, &format!("{mm:02}"), RECT { left: to_phys(pop.min_dec1).right, right: to_phys(pop.min_inc1).left, ..mb_rc }, gt.ink, DT_CENTER);

    // Subtle wheel hint above footer
    SelectObject(dc, f_tiny);
    let hint = t!("Колесо мыши меняет дату, час и минуты", "Scroll wheel adjusts date, hour, or minute", zh: "支持滚轮微调日期、小时与分钟", tw: "支援滾輪微調日期、小時與分鐘");
    text(dc, hint, r(pop.card.left + 14, pop.hour_box.bottom + 4, pop.card.right - 14, pop.cancel_btn.top - 4), gt.sec, DT_CENTER);

    // Footer actions: Clear (optional), Cancel, Apply
    if let Some(clr) = pop.clear_btn {
        let pr = to_phys(clr);
        let bg = if hot(Act::RemClear) { mix(gt.card_bg, BAD, 0.16) } else { gt.pill_bg };
        draw_bordered_pill(dc, pr, bg, if hot(Act::RemClear) { BAD } else { gt.card_border }, sc(14));
        text(dc, t!("Убрать", "Clear", zh: "清除提醒", tw: "清除提醒"), pr, if hot(Act::RemClear) { BAD } else { gt.sec }, DT_CENTER);
    }
    let c_rc = to_phys(pop.cancel_btn);
    draw_bordered_pill(dc, c_rc, if hot(Act::RemCancel) { gt.hover_card } else { gt.pill_bg }, gt.card_border, sc(14));
    text(dc, t!("Отмена", "Cancel", zh: "取消", tw: "取消"), c_rc, gt.sec, DT_CENTER);

    let a_rc = to_phys(pop.apply_btn);
    fill(dc, a_rc, if hot(Act::RemApply) { gt.hot } else { gt.accent }, sc(14));
    text(dc, t!("ОК", "Save", zh: "确定", tw: "確定"), a_rc, gt.on_accent, DT_CENTER);
}

/// Floating Custom City Search & Picker popover anchored below the Weather card city label.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_city_popover(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    over: Option<Act>,
    f_small: HFONT,
    f_semi: HFONT,
    f_tiny: HFONT,
) {
    let Some(pop) = &b.city_pop else { return };
    winrust_common::dwrite::flush_text_frame();
    let prc = to_phys(pop.card);
    draw_soft_shadow(dc, prc, sc(28), gt.dark, true);
    draw_glass_card(dc, prc, gt.shell_top, gt.shell_bot, 90.0, gt.card_border, sc(28), gt);

    let focused = crate::fly::start_popovers::city_focused();
    let in_rc = to_phys(pop.input);
    draw_bordered_pill(dc, in_rc, gt.pill_bg, if focused { gt.accent } else { gt.card_border }, sc(14));

    let query = crate::fly::start_popovers::city_query();
    let pre = crate::fly::start_popovers::city_preedit();
    SelectObject(dc, f_small);
    let disp = RECT { left: in_rc.left + sc(9), right: in_rc.right - sc(6), ..in_rc };
    if query.is_empty() && pre.is_empty() {
        let ph = t!("Город (Enter)…", "Type any city (Enter)…", zh: "输入任意城市名…", tw: "輸入任意城市名…");
        text(dc, ph, disp, gt.sec, DT_LEFT);
        if focused {
            fill(dc, RECT { left: disp.left, top: in_rc.top + sc(6), right: disp.left + sc(1).max(1), bottom: in_rc.bottom - sc(6) }, gt.accent, 0);
        }
    } else {
        let shown = if pre.is_empty() { query.clone() } else { format!("{query}{pre}") };
        text(dc, &shown, disp, gt.ink, DT_LEFT);
        if focused {
            let (tw, _) = winrust_common::dwrite::measure_text(dc, &shown, 0, DT_SINGLELINE | DT_NOPREFIX);
            let cx = (disp.left + tw + sc(1)).min(disp.right);
            fill(dc, RECT { left: cx, top: in_rc.top + sc(6), right: cx + sc(1).max(1), bottom: in_rc.bottom - sc(6) }, gt.accent, 0);
        }
    }

    let s_rc = to_phys(pop.search_btn);
    let s_hot = over == Some(Act::StartCitySearch);
    fill(dc, s_rc, if s_hot { gt.hot } else { gt.accent }, sc(14));
    SelectObject(dc, f_tiny);
    text(dc, t!("Поиск", "Find", zh: "搜索", tw: "搜尋"), s_rc, gt.on_accent, DT_CENTER);

    let list = crate::fly::start_popovers::city_candidates();
    let (_, _, _, cur_preset) = crate::weather::current_location();
    let q_trim = query.trim();

    if pop.items.is_empty() {
        let (searching, _, err) = crate::weather::geocode_results_for(q_trim);
        let msg = if searching {
            t!("Поиск города…", "Searching online…", zh: "正在联网查找城市…", tw: "正在聯網搜尋城市…")
        } else if let Some(e) = err {
            e
        } else {
            t!("Нажмите Enter для поиска онлайн", "Press Enter to search online", zh: "按 Enter 或点「搜索」联网查找", tw: "按 Enter 或點「搜尋」聯網查找")
        };
        SelectObject(dc, f_tiny);
        text(dc, msg, r(pop.card.left + 12, pop.card.top + 52, pop.card.right - 12, pop.card.bottom - 10), gt.sec, DT_CENTER);
        return;
    }

    for &(irc, idx) in &pop.items {
        let Some(cand) = list.get(idx) else { continue };
        let rc = to_phys(irc);
        let hovered = over == Some(Act::StartCityPick(idx));
        let selected = pop.is_grid && cur_preset.is_some() && cur_preset == cand.preset_idx;
        let bg = if selected { gt.pill_accent_bg } else if hovered { gt.hover_card } else { gt.card_bg };
        let bd = if selected { gt.pill_accent_border } else { gt.card_border };
        draw_bordered_pill(dc, rc, bg, bd, sc(14));
        if pop.is_grid {
            SelectObject(dc, f_tiny);
            let lbl = if selected { format!("✓ {}", cand.name) } else { cand.name.clone() };
            text(dc, &lbl, rc, if selected { gt.accent } else { gt.ink }, DT_CENTER);
        } else {
            SelectObject(dc, f_semi);
            text(dc, &cand.name, RECT { left: rc.left + sc(10), right: rc.right - sc(74), ..rc }, gt.ink, DT_LEFT);
            SelectObject(dc, f_tiny);
            text(dc, &cand.sub, RECT { left: rc.right - sc(72), right: rc.right - sc(10), ..rc }, gt.sec, DT_RIGHT);
        }
    }
}
