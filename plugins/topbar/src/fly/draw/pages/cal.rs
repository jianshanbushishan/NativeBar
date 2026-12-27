#![allow(unsafe_op_in_unsafe_fn)]

use super::*;

mod weeks;

/// The scroll mark at the right edge of a list from `top`, `height` tall, that shows `rows` of `total` from the one at `first`.
unsafe fn scroll_mark(dc: HDC, w: i32, top: i32, height: i32, rows: usize, first: usize, total: usize) {
    let thumb = (height * rows as i32 / total as i32).max(12);
    let y = top + (height - thumb) * first as i32 / (total - rows) as i32;
    fill(dc, r(w - 10, y, w - 7, y + thumb), pal().dim, sc(2));
}

#[allow(clippy::too_many_arguments)]
pub(in crate::fly::draw) unsafe fn paint_cal(dc: HDC, w: i32, f_txt: HFONT, f_small: HFONT, f_glyph: HFONT, f_title: HFONT, f_big: HFONT, f_semi: HFONT, f_gs: HFONT, f_label: HFONT, _f_tiny: HFONT) {
    let card = card();
    let over = OVER.get();
    let hot = |a: Act| over == Some(a);
    let g = |a: Act, rc: RECT, from: u32, to: u32, rad: i32| glow(dc, rc.top * 4096 + rc.left + 1_000_000, hot(a), rc, from, to, rad);
    let cm = cal_metrics();
    let cy = cm.clock_h;
    if cm.show_clock {
        let now = display_now();
        SelectObject(dc, f_big);
        text(dc, &cal_clock_time(&now), r(18, 10, w - 18, 48), pal().text, DT_LEFT);
        SelectObject(dc, f_small);
        text(dc, &cal_clock_date(&now), r(18, 48, w - 18, 68), pal().accent, DT_LEFT);
        fill(dc, r(16, CAL_CLOCK_H - 2, w - 16, CAL_CLOCK_H - 1), pal().line, 0);
    }
    let (y, m) = CAL.get();
    SelectObject(dc, f_title);
    text(dc, &month_title(y, m), r(16, cy + 10, CAL_W - 100, cy + 42), pal().text, DT_LEFT);
    SelectObject(dc, f_glyph);
    text(dc, "\u{E70E}", r(CAL_W - 84, cy + 10, CAL_W - 52, cy + 42), icon_ink(), DT_CENTER);
    text(dc, "\u{E70D}", r(CAL_W - 48, cy + 10, CAL_W - 16, cy + 42), icon_ink(), DT_CENTER);
    SelectObject(dc, f_small);
    let today = local_ymd();
    let picked = pick_day();
    if (picked.0, picked.1) == (y, m) {
        if let Some(label) = day_distance(today, picked) {
            text(dc, &label, r(18, cy + 37, CAL_W - 18, cy + 55), pal().accent, DT_LEFT);
        }
    }
    for (i, d) in weekday_initials().iter().enumerate() {
        text(dc, d, r(18 + 42 * i as i32, cy + 54, 60 + 42 * i as i32, cy + 78), pal().dim, DT_CENTER);
    }
    SelectObject(dc, f_txt);
    weeks::paint(dc, cy, &g, picked, f_txt);
    let page = calendar_page();
    if !cm.show_notifs {
        return;
    }
    // notifications
    let ny = cm.note_y;
    fill(dc, r(16, ny - 2, w - 16, ny - 1), pal().line, 0);
    SelectObject(dc, f_semi);
    text(dc, t!("Уведомления", "Notifications", ar: "الإشعارات", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림", uk: "Сповіщення", fr: "Notifications", ar: "الإشعارات", de: "Benachrichtigungen", tr: "Bildirimler", pl: "Powiadomienia"), r(20, ny + 6, w - 120, ny + 34), pal().text, DT_LEFT);
    let list = &page.notes;
    match list.as_deref() {
        Some(notes @ [_, ..]) => {
            let clear = r(w - 110, ny + 6, w - 16, ny + 34);
            g(Act::NoteClear, clear, pal().bg, pal().hover, sc(8));
            SelectObject(dc, f_small);
            text(dc, t!("Очистить", "Clear all", ar: "مسح الكل", ja: "すべて消去", pt: "Limpar tudo", zh: "全部清除", es: "Borrar todo", de: "Alle löschen", fr: "Tout effacer", tr: "Hepsini temizle", tw: "全部清除", uk: "Очистити", pl: "Wyczyść wszystko"), clear, pal().dim, DT_CENTER);
            if READING.get().is_none() && page.total > crate::notif::ROWS {
                scroll_mark(dc, w, ny + 40, NOTES_H - 48, crate::notif::ROWS, page.first, page.total);
            }
            for (n, rect, x) in note_cards(notes, w) {
                g(Act::NoteOpen(n.id), rect, card, mix(card, pal().text, 0.06), sc(10));
                SelectObject(dc, f_label);
                let title = RECT { left: sc(24), top: rect.top + sc(6), right: sc(w - 56), bottom: rect.top + sc(24) };
                text(dc, &n.app, title, pal().text, DT_LEFT);
                SelectObject(dc, f_small);
                let area = RECT { left: title.left, top: rect.top + sc(26), right: title.right, bottom: rect.bottom - sc(6) };
                if READING.get() == Some(n.id) {
                    let flags = DT_WORDBREAK | DT_NOPREFIX;
                    let (_, h) = winrust_common::dwrite::measure_text(dc, &n.text, area.right - area.left, flags);
                    let offset = NOTE_SCROLL.get().min((h - (area.bottom - area.top)).max(0));
                    NOTE_SCROLL.set(offset);
                    let height = area.bottom - area.top;
                    if h > height {
                        let thumb = (height * height / h).max(sc(12));
                        let y = area.top + (height - thumb) * offset / (h - height);
                        fill(dc, RECT { left: sc(w - 10), top: y, right: sc(w - 7), bottom: y + thumb }, pal().dim, sc(2));
                    }
                    let body = RECT { top: area.top - offset, bottom: area.top + h - offset, ..area };
                    winrust_common::dwrite::draw_text_clipped(dc, &n.text, body, area, pal().dim, flags);
                } else {
                    text(dc, &n.text, area, pal().dim, DT_LEFT);
                }
                g(Act::Note(n.id), x, card, mix(card, pal().text, 0.12), sc(14));
                SelectObject(dc, f_gs);
                text(dc, "\u{E711}", x, pal().dim, DT_CENTER);
            }
        }
        other => {
            SelectObject(dc, f_small);
            let msg = if other.is_some() { t!("Новых уведомлений нет", "No new notifications", ar: "لا توجد إشعارات جديدة", ja: "新しい通知はありません", pt: "Nenhuma notificação nova", zh: "没有新通知", es: "No hay notificaciones nuevas", de: "Keine neuen Benachrichtigungen", fr: "Aucune nouvelle notification", tr: "Yeni bildirim yok", tw: "沒有新通知", uk: "Нових сповіщень немає", pl: "Brak nowych powiadomień") } else { t!("Windows не отдаёт уведомления", "Windows does not share notifications", ar: "لا يشارك Windows الإشعارات", ja: "Windows が通知を共有していません", pt: "O Windows não compartilha as notificações", zh: "Windows 未提供通知", es: "Windows no comparte las notificaciones", de: "Windows gibt keine Benachrichtigungen weiter", fr: "Windows ne partage pas les notifications", tr: "Windows bildirimleri paylaşmıyor", tw: "Windows 未提供通知", uk: "Windows не передає сповіщення", pl: "Windows nie udostępnia powiadomień") };
            text(dc, msg, r(16, ny + 72, w - 16, ny + 100), pal().dim, DT_CENTER);
        }
    }
}
