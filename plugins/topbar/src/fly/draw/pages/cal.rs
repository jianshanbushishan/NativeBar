#![allow(unsafe_op_in_unsafe_fn)]
//! Redesigned Calendar flyout painter:
//! 1) TOP: Notifications card (compact on opening empty, adapts rows to monitor height)
//! 2) MIDDLE: 方案 C Calendar Badge + 24h Live Clock + Lunar Month Grid + Selected-Day Detail Strip
//! 3) BOTTOM: Stacked To-Do (with scheduled reminders) + Simplified 2-line Pomodoro

use super::*;

mod bottom;
mod weeks;

/// The scroll mark at the right edge of a list from `top`, `height` tall, that shows `rows` of `total` from `first`.
pub(super) unsafe fn scroll_mark(dc: HDC, right_x: i32, top: i32, height: i32, rows: usize, first: usize, total: usize) {
    if total <= rows || rows == 0 { return; }
    let thumb = (height * rows as i32 / total as i32).max(12);
    let y = top + (height - thumb) * first as i32 / (total - rows) as i32;
    fill(dc, r(right_x - 3, y, right_x, y + thumb), pal().dim, sc(2));
}

#[allow(clippy::too_many_arguments)]
pub(in crate::fly::draw) unsafe fn paint_cal(
    dc: HDC,
    w: i32,
    f_txt: HFONT,
    f_small: HFONT,
    f_glyph: HFONT,
    f_title: HFONT,
    f_big: HFONT,
    f_semi: HFONT,
    f_gs: HFONT,
    f_label: HFONT,
    f_tiny: HFONT,
) {
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| {
        glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
    };
    let cm = active_cal_metrics();
    let card_bg = card();

    if cm.show_notifs {
        paint_notifs_card(dc, w, cm, card_bg, &g, f_small, f_glyph, f_semi, f_gs, f_label, f_tiny);
    }

    paint_calendar_card(dc, w, cm, card_bg, &g, f_txt, f_small, f_glyph, f_title, f_big, f_semi, f_label, f_tiny);
    bottom::paint(dc, w, cm, card_bg, &g, f_txt, f_small, f_semi, f_label, f_tiny);
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_notifs_card(
    dc: HDC,
    w: i32,
    cm: CalMetrics,
    card_bg: u32,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_small: HFONT,
    f_glyph: HFONT,
    f_semi: HFONT,
    f_gs: HFONT,
    f_label: HFONT,
    f_tiny: HFONT,
) {
    let p = pal();
    let ny = cm.notif_y;
    surface(dc, r(CARD_L, ny, CARD_R, ny + cm.notif_h), card_bg, sc(11));

    let page = calendar_page();
    let count = page.total;
    let dnd = crate::quiet::on();

    // Header: Bell + title + unread count pill + chevron
    let coll_rc = r(16, ny + 4, 174, ny + 32);
    g(Act::NoteCollapse, coll_rc, card_bg, mix(card_bg, p.text, 0.05), sc(7));
    SelectObject(dc, f_glyph);
    text(dc, "\u{EA8F}", r(20, ny + 4, 40, ny + 32), p.accent, DT_CENTER);
    SelectObject(dc, f_semi);
    let title = t!("Уведомления", "Notifications", ar: "الإشعارات", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림", uk: "Сповіщення", fr: "Notifications", pl: "Powiadomienia");
    text(dc, title, r(44, ny + 4, 118, ny + 32), p.text, DT_LEFT);
    if count > 0 {
        let (tw, _) = winrust_common::dwrite::measure_text(dc, title, 0, DT_SINGLELINE | DT_NOPREFIX);
        let scale = SCALE.get().clamp(0.5, 4.0);
        let bx = (44 + (tw as f32 / scale).round() as i32 + 6).min(126);
        let badge_r = if bx + 20 <= 150 { bx + 20 } else { 108 };
        let badge_l = badge_r - 20;
        let badge_rc = r(badge_l, ny + 10, badge_r, ny + 26);
        fill(dc, badge_rc, p.accent, sc(8));
        SelectObject(dc, f_tiny);
        text(dc, &count.to_string(), badge_rc, on_accent(), DT_CENTER);
        SelectObject(dc, f_gs);
        text(dc, if cm.notif_collapsed { "\u{E76C}" } else { "\u{E70D}" }, r(badge_r + 4, ny + 4, badge_r + 20, ny + 32), p.dim, DT_CENTER);
    } else {
        SelectObject(dc, f_gs);
        text(dc, if cm.notif_collapsed { "\u{E76C}" } else { "\u{E70D}" }, r(90, ny + 4, 108, ny + 32), p.dim, DT_CENTER);
    }

    // DND toggle pill
    let dnd_rc = r(w - 152, ny + 4, w - 88, ny + 32);
    let dnd_bg = if dnd { mix(card_bg, p.accent, 0.18) } else { card_bg };
    fill(dc, dnd_rc, if dnd { p.accent } else { edge(card_bg) }, sc(7));
    fill(dc, inset(dnd_rc, 1), dnd_bg, sc(6));
    g(Act::NoteDnd, inset(dnd_rc, 1), dnd_bg, mix(dnd_bg, p.text, 0.06), sc(6));
    SelectObject(dc, f_tiny);
    let dnd_lbl = if dnd {
        t!("Тишина", "DND on", zh: "勿扰中", tw: "勿擾中", ja: "集中中")
    } else {
        t!("Тишина", "DND", zh: "勿扰", tw: "勿擾", ja: "勿擾")
    };
    text(dc, dnd_lbl, dnd_rc, if dnd { p.accent } else { p.dim }, DT_CENTER);

    if cm.notif_collapsed {
        return;
    }

    match page.notes.as_deref() {
        Some(notes @ [_, ..]) => {
            let clear = r(w - 84, ny + 4, w - 16, ny + 32);
            g(Act::NoteClear, clear, card_bg, mix(card_bg, p.text, 0.06), sc(7));
            SelectObject(dc, f_tiny);
            text(dc, t!("Очистить", "Clear all", ar: "مسح الكل", ja: "すべて消去", pt: "Limpar tudo", zh: "全部清除", es: "Borrar todo", de: "Alle löschen", fr: "Tout effacer", tr: "Hepsini temizle", tw: "全部清除", uk: "Очистити", pl: "Wyczyść"), clear, p.dim, DT_CENTER);

            if READING.get().is_none() && page.total > cm.notif_rows {
                scroll_mark(dc, w - 12, ny + 36, cm.notif_h - 42, cm.notif_rows, page.first, page.total);
            }
            // IMPORTANT: `rect` and `x` from `note_cards()` are already DPI-scaled physical RECTs!
            // Never pass their fields into `r(...)` again.
            for (n, rect, x) in note_cards(notes, w, cm) {
                let row_bg = p.bg;
                let row_full = RECT { left: rect.left, top: rect.top, right: x.right + sc(2), bottom: rect.bottom };
                fill(dc, row_full, row_bg, sc(8));
                g(Act::NoteOpen(n.id), rect, row_bg, mix(row_bg, p.text, 0.05), sc(8));
                SelectObject(dc, f_label);
                let title_rc = RECT { left: rect.left + sc(10), top: rect.top + sc(4), right: rect.right - sc(6), bottom: rect.top + sc(20) };
                text(dc, &n.app, title_rc, p.text, DT_LEFT);
                SelectObject(dc, f_small);
                let area = RECT { left: rect.left + sc(10), top: rect.top + sc(20), right: rect.right - sc(6), bottom: rect.bottom - sc(4) };
                if READING.get() == Some(n.id) {
                    let flags = DT_WORDBREAK | DT_NOPREFIX;
                    let (_, h) = winrust_common::dwrite::measure_text(dc, &n.text, area.right - area.left, flags);
                    let offset = NOTE_SCROLL.get().min((h - (area.bottom - area.top)).max(0));
                    NOTE_SCROLL.set(offset);
                    let height = area.bottom - area.top;
                    if h > height {
                        let thumb = (height * height / h).max(sc(12));
                        let y = area.top + (height - thumb) * offset / (h - height);
                        fill(dc, RECT { left: sc(w - 16), top: y, right: sc(w - 13), bottom: y + thumb }, p.dim, sc(2));
                    }
                    let body = RECT { top: area.top - offset, bottom: area.top + h - offset, ..area };
                    winrust_common::dwrite::draw_text_clipped(dc, &n.text, body, area, p.dim, flags);
                } else {
                    text(dc, &n.text, area, p.dim, DT_LEFT);
                }
                g(Act::Note(n.id), x, row_bg, mix(row_bg, p.text, 0.12), sc(13));
                SelectObject(dc, f_gs);
                text(dc, "\u{E711}", x, p.dim, DT_CENTER);
            }
        }
        other => {
            let top = ny + 33 + (cm.notif_h - 62) / 2;
            let strip = r(18, top, w - 18, top + 22);
            fill(dc, strip, p.bg, sc(7));
            SelectObject(dc, f_small);
            let msg = if page.loading() {
                t!("Загрузка уведомлений…", "Loading notifications…", zh: "正在加载通知…", tw: "正在載入通知…", ja: "通知を読み込み中…")
            } else if other.is_some() {
                if dnd {
                    t!("Режим «Не беспокоить», новых уведомлений нет", "DND on · No new notifications", zh: "已开启勿扰，没有新通知", tw: "已開啟勿擾，沒有新通知", ja: "集中モード · 新しい通知なし")
                } else {
                    t!("Новых уведомлений нет", "No new notifications", ar: "لا توجد إشعارات جديدة", ja: "新しい通知はありません", pt: "Nenhuma notificação nova", zh: "没有新通知", es: "No hay notificaciones nuevas", de: "Keine neuen Benachrichtigungen", fr: "Aucune nouvelle notification", tr: "Yeni bildirim yok", tw: "沒有新通知", uk: "Нових сповіщень немає", pl: "Brak nowych powiadomień")
                }
            } else {
                t!("Windows не отдаёт уведомления", "Windows does not share notifications", zh: "Windows 未提供通知（仍可显示本地提醒）", tw: "Windows 未提供通知（仍可顯示本地提醒）", ja: "Windows 通知は無効です")
            };
            text(dc, msg, r(28, top, w - 28, top + 22), p.dim, DT_LEFT);
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_calendar_card(
    dc: HDC,
    w: i32,
    cm: CalMetrics,
    card_bg: u32,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_txt: HFONT,
    f_small: HFONT,
    f_glyph: HFONT,
    f_title: HFONT,
    f_big: HFONT,
    f_semi: HFONT,
    f_label: HFONT,
    f_tiny: HFONT,
) {
    let p = pal();
    let cy = cm.cal_y;
    surface(dc, r(CARD_L, cy, CARD_R, cy + cm.cal_h), card_bg, sc(11));

    // ---- 方案 C Header: Tear-off Calendar Badge + Tight 24h Clock + Weekday Pill ----
    let now = display_now();
    let (ty, tm, td) = (now.wYear as i32, now.wMonth as i32, now.wDay as i32);
    let badge_rc = r(22, cy + 8, 64, cy + 50);
    fill(dc, badge_rc, edge(card_bg), sc(9));
    fill(dc, inset(badge_rc, 1), p.bg, sc(8));
    let strip_rc = r(23, cy + 9, 63, cy + 23);
    fill(dc, strip_rc, mix(p.bg, p.accent, 0.16), sc(7));
    fill(dc, r(23, cy + 17, 63, cy + 23), mix(p.bg, p.accent, 0.16), 0);
    SelectObject(dc, f_tiny);
    let badge_m = match winrust_common::lang!() {
        winrust_common::Lang::Zh | winrust_common::Lang::ZhTw | winrust_common::Lang::Ja => format!("{tm}月"),
        _ => format!("{tm:02}"),
    };
    text(dc, &badge_m, strip_rc, p.accent, DT_CENTER);
    SelectObject(dc, f_title);
    text(dc, &td.to_string(), r(23, cy + 23, 63, cy + 49), p.text, DT_CENTER);

    // Live 24h clock: tight HH:MM + muted :SS
    let (hm, sec) = cal_clock_hm_sec(&now);
    SelectObject(dc, f_big);
    let (hm_w, _) = winrust_common::dwrite::measure_text(dc, &hm, 0, DT_SINGLELINE | DT_NOPREFIX);
    let hm_rc = r(76, cy + 4, 210, cy + 36);
    text(dc, &hm, hm_rc, p.text, DT_LEFT);
    SelectObject(dc, f_semi);
    let sec_left = hm_rc.left + hm_w + sc(2);
    winrust_common::dwrite::draw_text(
        dc,
        &sec,
        RECT { left: sec_left, top: sc(cy + 12), right: sc(250), bottom: sc(cy + 34) },
        p.dim,
        DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
    );

    // Subtle weekday pill at top-right of the header
    let wd_pill = r(w - 70, cy + 10, w - 22, cy + 30);
    fill(dc, wd_pill, edge(card_bg), sc(6));
    fill(dc, inset(wd_pill, 1), p.bg, sc(5));
    SelectObject(dc, f_tiny);
    text(dc, crate::lunar::weekday_short(ty, tm, td), wd_pill, p.dim, DT_CENTER);

    // Lunar line under clock: "2026年 · 丙午马年 十一月二十" + optional festival/term pill
    if let Some(lunar) = crate::lunar::from_solar(ty, tm, td) {
        let line = format!("{ty}年 · {} {}", lunar.ganzhi_zodiac, lunar.month_day());
        SelectObject(dc, f_small);
        text(dc, &line, r(76, cy + 34, w - 76, cy + 52), p.dim, DT_LEFT);
        if let Some(tag) = lunar.badge_tag() {
            let tag_rc = r(w - 72, cy + 34, w - 22, cy + 52);
            fill(dc, tag_rc, mix(card_bg, p.accent, 0.16), sc(5));
            SelectObject(dc, f_tiny);
            text(dc, tag, tag_rc, p.accent, DT_CENTER);
        }
    } else {
        SelectObject(dc, f_small);
        text(dc, &format!("{ty}-{tm:02}-{td:02}"), r(76, cy + 34, w - 22, cy + 52), p.dim, DT_LEFT);
    }

    // Header divider
    fill(dc, r(22, cy + CAL_HDR_H, w - 22, cy + CAL_HDR_H + 1), p.line, 0);

    // ---- Month Navigation Row ----
    let (y, m) = CAL.get();
    let (_, dim) = cal_grid(y, m);
    SelectObject(dc, f_label);
    let mtitle = month_title(y, m);
    let (mt_w, _) = winrust_common::dwrite::measure_text(dc, &mtitle, 0, DT_SINGLELINE | DT_NOPREFIX);
    let m_rc = r(22, cy + 62, 160, cy + 88);
    text(dc, &mtitle, m_rc, p.text, DT_LEFT);
    let span = crate::lunar::month_span(y, m, dim);
    if !span.is_empty() {
        SelectObject(dc, f_tiny);
        winrust_common::dwrite::draw_text(
            dc,
            &span,
            RECT { left: m_rc.left + mt_w + sc(8), top: sc(cy + 63), right: sc(w - 142), bottom: sc(cy + 88) },
            p.dim,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
    }

    // Understated '今天' pill only when browsing another month/day
    if browsing_away() {
        let tj = r(w - 138, cy + 63, w - 88, cy + 87);
        let tj_bg = mix(card_bg, p.accent, 0.14);
        fill(dc, tj, p.accent, sc(6));
        fill(dc, inset(tj, 1), tj_bg, sc(5));
        g(Act::CalToday, inset(tj, 1), tj_bg, mix(card_bg, p.accent, 0.24), sc(5));
        SelectObject(dc, f_tiny);
        text(dc, t!("Сегодня", "Today", zh: "今天", tw: "今天", ja: "今日"), tj, p.accent, DT_CENTER);
    }

    let prev_rc = r(w - 82, cy + 62, w - 54, cy + 88);
    let next_rc = r(w - 50, cy + 62, w - 22, cy + 88);
    g(Act::CalPrev, prev_rc, card_bg, mix(card_bg, p.text, 0.08), sc(7));
    g(Act::CalNext, next_rc, card_bg, mix(card_bg, p.text, 0.08), sc(7));
    SelectObject(dc, f_glyph);
    text(dc, "\u{E70E}", prev_rc, icon_ink(), DT_CENTER);
    text(dc, "\u{E70D}", next_rc, icon_ink(), DT_CENTER);

    // ---- Weekday Row ----
    SelectObject(dc, f_tiny);
    for (i, d) in weekday_initials().iter().enumerate() {
        let l = CAL_GRID_LEFT + CAL_COL_W * i as i32;
        let col = if i >= 5 { mix(p.accent, p.dim, 0.25) } else { p.dim };
        text(dc, d, r(l, cy + 90, l + CAL_COL_W, cy + 110), col, DT_CENTER);
    }

    // ---- 6×7 Lunar Grid ----
    let picked = pick_day();
    weeks::paint(dc, cm, &g, picked, f_txt, f_tiny);

    // ---- Selected Day Detail Strip (carries day distance when away from today) ----
    if cm.cal_sel_h > 0 {
        let today = local_ymd();
        fill(dc, r(22, cm.cal_sel_y, w - 22, cm.cal_sel_y + 1), p.line, 0);
        let date_prefix = if picked.0 == today.0 {
            format!("{}/{}", picked.1, picked.2)
        } else {
            format!("{}/{}/{}", picked.0, picked.1, picked.2)
        };
        let mut parts = vec![date_prefix];
        if let Some(l) = crate::lunar::from_solar(picked.0, picked.1, picked.2) {
            parts.push(l.month_day());
            if let Some(tag) = l.badge_tag() {
                parts.push(tag.to_string());
            }
        }
        if let Some(dist) = day_distance(today, picked) {
            parts.push(dist);
        }
        let detail = parts.join(" · ");
        SelectObject(dc, f_tiny);
        text(dc, &detail, r(22, cm.cal_sel_y + 2, w - 102, cm.cal_sel_y + cm.cal_sel_h), p.dim, DT_LEFT);
        let cnt = crate::todo::count_on(picked);
        let cnt_str = if cnt > 0 {
            tf!("{cnt}", "{cnt} To-Do", zh: "{cnt} 项待办", tw: "{cnt} 項待辦", ja: "{cnt} 件")
        } else {
            t!("—", "No tasks", zh: "无待办", tw: "無待辦", ja: "なし").to_string()
        };
        text(dc, &cnt_str, r(w - 100, cm.cal_sel_y + 2, w - 22, cm.cal_sel_y + cm.cal_sel_h), if cnt > 0 { p.accent } else { p.dim }, DT_RIGHT);
    }
}
