#![allow(unsafe_op_in_unsafe_fn)]
//! Redesigned Calendar flyout painter:
//! 1) TOP: Notifications card (compact on opening empty, adapts rows to monitor height)
//! 2) MIDDLE: 方案 C Calendar Badge + 24h Live Clock + Lunar Month Grid + Selected-Day Detail Strip
//! 3) BOTTOM: Calendar-linked Countdowns card (1-row target-bound composer + clickable 2-column grid)

use super::*;
use crate::notif::Note;

mod bottom;
mod weeks;

/// A long conversation title can hide the entire message in several rows.
/// Only elide it when another visible notification would look the same.
fn note_preview<'a>(note: &'a Note, visible: &[Note], fits: impl FnOnce(&str) -> bool) -> std::borrow::Cow<'a, str> {
    let text = note.text.as_str();
    let shared = visible.iter()
        .filter(|n| n.id != note.id && n.aumid == note.aumid && n.app == note.app)
        .map(|n| text.chars().zip(n.text.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8()).sum::<usize>())
        .filter(|&len| len < text.len())
        .max().unwrap_or(0);
    if shared == 0 || fits(&text[..shared]) {
        return text.into();
    }

    // Keep a few characters of context when the difference is mid-sentence.
    let prefix = &text[..shared];
    let start = if prefix.ends_with(char::is_whitespace) {
        shared
    } else {
        prefix.char_indices().rev().nth(5).map_or(0, |(i, _)| i)
    };
    format!("…{}", &text[start..]).into()
}

fn schedule_line(h: crate::cn_holidays::Holiday, compact: bool) -> String {
    let crate::cn_holidays::Holiday { name, start: (m, d), end: (em, ed), work, index, total } = h;
    if work {
        return tf!("{name} · рабочий день", "{name} · make-up workday", zh: "{name}调休上班");
    }
    if total == 1 {
        return tf!("{name} · 1 день", "{name} · 1 day off", zh: "{name}放假 1 天");
    }
    if compact {
        return tf!("{name} · {index}/{total}", "{name} · {index}/{total}", zh: "{name} {index}/{total}");
    }
    tf!("{name} · {index}/{total} · {d}.{m}–{ed}.{em}", "{name} · {index}/{total} · {m}/{d}–{em}/{ed}",
        zh: "{name}假期 · 第 {index} 天　{m}月{d}日–{em}月{ed}日，共 {total} 天")
}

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
    let gt = glass_tokens();

    if cm.show_notifs {
        paint_notifs_card(dc, w, cm, &gt, &g, f_small, f_glyph, f_semi, f_gs, f_label, f_tiny);
    }

    paint_calendar_card(dc, w, cm, &gt, &g, f_txt, f_small, f_glyph, f_gs, f_title, f_big, f_semi, f_label, f_tiny);
    bottom::paint(dc, w, cm, &gt, &g, f_glyph, f_gs, f_small, f_semi, f_label, f_tiny);
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_notifs_card(
    dc: HDC,
    w: i32,
    cm: CalMetrics,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_small: HFONT,
    f_glyph: HFONT,
    f_semi: HFONT,
    f_gs: HFONT,
    f_label: HFONT,
    f_tiny: HFONT,
) {
    let ny = cm.notif_y;
    draw_glass_card(dc, r(CARD_L, ny, CARD_R, ny + cm.notif_h), gt.card_bg, gt.card_bg, 90.0, gt.card_border, sc(32), gt);

    let page = calendar_page();
    let count = page.total;
    let dnd = crate::quiet::on();

    // Header: Bell + title + unread count pill + chevron (sized dynamically so localized titles never clip)
    let coll_rc = r(18, ny + 5, 198, ny + 31);
    g(Act::NoteCollapse, coll_rc, gt.card_bg, gt.hover_card, sc(14));
    SelectObject(dc, f_glyph);
    text(dc, "\u{EA8F}", r(20, ny + 5, 40, ny + 31), gt.accent, DT_CENTER);
    SelectObject(dc, f_semi);
    let title = t!("Уведомления", "Notifications", ar: "الإشعارات", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림", uk: "Сповіщення", fr: "Notifications", pl: "Powiadomienia");
    let (tw, _) = winrust_common::dwrite::measure_text(dc, title, 0, DT_SINGLELINE | DT_NOPREFIX);
    let scale = SCALE.get().clamp(0.5, 4.0);
    let tw_log = ((tw as f32) / scale).ceil() as i32;
    let title_r = (44 + tw_log + 2).min(if count > 0 { 150 } else { 174 });
    text(dc, title, r(44, ny + 5, title_r, ny + 31), gt.ink, DT_LEFT);
    if count > 0 {
        let bx = (title_r + 6).min(154);
        let badge_r = bx + 20;
        let badge_rc = r(bx, ny + 10, badge_r, ny + 26);
        fill(dc, badge_rc, gt.accent, badge_rc.bottom - badge_rc.top);
        SelectObject(dc, f_tiny);
        text(dc, &count.to_string(), badge_rc, gt.on_accent, DT_CENTER);
        SelectObject(dc, f_gs);
        text(dc, if cm.notif_collapsed { "\u{E76C}" } else { "\u{E70D}" }, r(badge_r + 4, ny + 5, badge_r + 20, ny + 31), gt.sec, DT_CENTER);
    } else {
        SelectObject(dc, f_gs);
        let chev_l = (title_r + 4).min(176);
        text(dc, if cm.notif_collapsed { "\u{E76C}" } else { "\u{E70D}" }, r(chev_l, ny + 5, chev_l + 18, ny + 31), gt.sec, DT_CENTER);
    }

    // DND toggle pill (.t-pill when off, .t-pill-accent when on)
    let (dnd_rc, clear) = note_buttons(w, cm, count);
    let dnd_bg = if dnd { gt.pill_accent_bg } else { gt.pill_bg };
    let dnd_border = if dnd { gt.pill_accent_border } else { gt.card_border };
    let dnd_pill = inset(dnd_rc, sc(2));
    draw_bordered_pill(dc, dnd_pill, dnd_bg, dnd_border, dnd_pill.bottom - dnd_pill.top);
    g(Act::NoteDnd, inset(dnd_pill, 1), dnd_bg, gt.hover_card, (dnd_pill.bottom - dnd_pill.top - 2).max(2));
    SelectObject(dc, f_tiny);
    let dnd_lbl = if dnd {
        t!("Тишина", "DND on", zh: "勿扰中", tw: "勿擾中", ja: "集中中")
    } else {
        t!("Тишина", "DND", zh: "勿扰", tw: "勿擾", ja: "勿擾")
    };
    text(dc, dnd_lbl, dnd_pill, if dnd { gt.accent } else { gt.sec }, DT_CENTER);

    if cm.notif_collapsed {
        return;
    }

    match (clear, page.notes.as_deref()) {
        (Some(clear), Some(notes)) => {
            g(Act::NoteClear, clear, gt.card_bg, gt.hover_card, sc(14));
            SelectObject(dc, f_tiny);
            text(dc, t!("Очистить", "Clear all", ar: "مسح الكل", ja: "すべて消去", pt: "Limpar tudo", zh: "清除", es: "Borrar todo", de: "Alle löschen", fr: "Tout effacer", tr: "Hepsini temizle", tw: "清除", uk: "Очистити", pl: "Wyczyść"), clear, gt.sec, DT_CENTER);

            if READING.get().is_none() && page.total > cm.notif_rows {
                scroll_mark(dc, w - 14, ny + 36, cm.notif_h - 42, cm.notif_rows, page.first, page.total);
            }
            for (n, rect, x) in note_cards(notes, w, cm) {
                let row_bg = gt.hover_card;
                let row_full = RECT { left: rect.left, top: rect.top, right: x.right + sc(2), bottom: rect.bottom };
                fill(dc, row_full, row_bg, sc(20));
                g(Act::NoteOpen(n.id), rect, row_bg, mix(row_bg, gt.ink, 0.05), sc(20));
                SelectObject(dc, f_label);
                let title_rc = RECT { left: rect.left + sc(10), top: rect.top + sc(4), right: rect.right - sc(6), bottom: rect.top + sc(20) };
                text(dc, &n.app, title_rc, gt.ink, DT_LEFT);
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
                        fill(dc, RECT { left: sc(w - 18), top: y, right: sc(w - 15), bottom: y + thumb }, gt.sec, sc(4));
                    }
                    let body = RECT { top: area.top - offset, bottom: area.top + h - offset, ..area };
                    winrust_common::dwrite::draw_text_clipped(dc, &n.text, body, area, gt.sec, flags);
                } else {
                    let preview = note_preview(n, notes, |prefix| {
                        let (width, _) = winrust_common::dwrite::measure_text(dc, prefix, 0, DT_SINGLELINE | DT_NOPREFIX);
                        width + sc(24) <= area.right - area.left // room for a differing character and ellipsis
                    });
                    text(dc, &preview, area, gt.sec, DT_LEFT);
                }
                g(Act::Note(n.id), x, row_bg, mix(row_bg, gt.ink, 0.10), sc(14));
                SelectObject(dc, f_gs);
                text(dc, "\u{E711}", x, gt.sec, DT_CENTER);
            }
        }
        (_, other) => {
            let top = ny + 33 + (cm.notif_h - 62) / 2;
            let strip = r(20, top, w - 20, top + 22);
            fill(dc, strip, gt.hover_card, sc(14));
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
            text(dc, msg, r(28, top, w - 28, top + 22), gt.sec, DT_LEFT);
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_calendar_card(
    dc: HDC,
    w: i32,
    cm: CalMetrics,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_txt: HFONT,
    f_small: HFONT,
    f_glyph: HFONT,
    f_gs: HFONT,
    f_title: HFONT,
    f_big: HFONT,
    f_semi: HFONT,
    f_label: HFONT,
    f_tiny: HFONT,
) {
    let cy = cm.cal_y;
    draw_glass_card(dc, r(CARD_L, cy, CARD_R, cy + cm.cal_h), gt.card_bg, gt.card_bg, 90.0, gt.card_border, sc(32), gt);

    // ---- Tear-off Calendar Badge + Tight 24h Clock + Accent Lunar Subtitle ----
    let now = display_now();
    let (ty, tm, td) = (now.wYear as i32, now.wMonth as i32, now.wDay as i32);
    let badge_rc = r(24, cy + 9, 66, cy + 51);
    draw_bordered_pill(dc, badge_rc, gt.pill_bg, gt.card_border, sc(20));
    let strip_rc = r(25, cy + 10, 65, cy + 24);
    fill(dc, strip_rc, gt.pill_accent_bg, sc(16));
    fill(dc, r(25, cy + 18, 65, cy + 24), gt.pill_accent_bg, 0);
    SelectObject(dc, f_tiny);
    let badge_m = match winrust_common::lang!() {
        winrust_common::Lang::Zh | winrust_common::Lang::ZhTw | winrust_common::Lang::Ja => format!("{tm}月"),
        _ => format!("{tm:02}"),
    };
    text(dc, &badge_m, strip_rc, gt.accent, DT_CENTER);
    SelectObject(dc, f_title);
    text(dc, &td.to_string(), r(25, cy + 24, 65, cy + 50), gt.ink, DT_CENTER);

    // Live 24h clock: tight HH:MM + muted :SS
    let (hm, sec) = cal_clock_hm_sec(&now);
    SelectObject(dc, f_big);
    let (hm_w, _) = winrust_common::dwrite::measure_text(dc, &hm, 0, DT_SINGLELINE | DT_NOPREFIX);
    let hm_rc = r(78, cy + 5, 212, cy + 36);
    text(dc, &hm, hm_rc, gt.ink, DT_LEFT);
    SelectObject(dc, f_semi);
    let sec_left = hm_rc.left + hm_w + sc(2);
    winrust_common::dwrite::draw_text(
        dc,
        &sec,
        RECT { left: sec_left, top: sc(cy + 13), right: sc(252), bottom: sc(cy + 34) },
        gt.sec,
        DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
    );

    // Subtle weekday pill at top-right of the header
    let wd_pill = r(w - 72, cy + 11, w - 24, cy + 31);
    draw_bordered_pill(dc, wd_pill, gt.pill_bg, gt.card_border, sc(12));
    SelectObject(dc, f_tiny);
    text(dc, crate::lunar::weekday_short(ty, tm, td), wd_pill, gt.sec, DT_CENTER);

    // Accent lunar subtitle under clock (exact V2 `#cal-lunar-sub`!)
    if let Some(lunar) = crate::lunar::from_solar(ty, tm, td) {
        let line = format!("农历 · {}", lunar.month_day());
        SelectObject(dc, f_small);
        text(dc, &line, r(78, cy + 35, w - 78, cy + 53), gt.accent, DT_LEFT);
        if let Some(tag) = lunar.badge_tag() {
            let tag_rc = r(w - 74, cy + 35, w - 24, cy + 53);
            draw_bordered_pill(dc, tag_rc, gt.pill_accent_bg, gt.pill_accent_border, sc(10));
            SelectObject(dc, f_tiny);
            text(dc, tag, tag_rc, gt.accent, DT_CENTER);
        }
    } else {
        SelectObject(dc, f_small);
        text(dc, &format!("{ty}-{tm:02}-{td:02}"), r(78, cy + 35, w - 24, cy + 53), gt.sec, DT_LEFT);
    }

    // Header divider
    fill(dc, r(24, cy + CAL_HDR_H, w - 24, cy + CAL_HDR_H + 1), gt.divider, 0);

    // ---- Month Navigation Row ----
    let (y, m) = CAL.get();
    let (_, dim) = cal_grid(y, m);
    SelectObject(dc, f_label);
    let mtitle = month_title(y, m);
    let (mt_w, _) = winrust_common::dwrite::measure_text(dc, &mtitle, 0, DT_SINGLELINE | DT_NOPREFIX);
    let m_rc = r(24, cy + 62, 160, cy + 88);
    text(dc, &mtitle, m_rc, gt.ink, DT_LEFT);
    let span = crate::lunar::month_span(y, m, dim);
    if !span.is_empty() {
        SelectObject(dc, f_tiny);
        winrust_common::dwrite::draw_text(
            dc,
            &span,
            RECT { left: m_rc.left + mt_w + sc(8), top: sc(cy + 63), right: sc(w - 142), bottom: sc(cy + 88) },
            gt.sec,
            DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
    }

    if browsing_away() {
        let tj = r(w - 138, cy + 63, w - 88, cy + 87);
        draw_bordered_pill(dc, tj, gt.pill_accent_bg, gt.pill_accent_border, sc(14));
        g(Act::CalToday, inset(tj, 1), gt.pill_accent_bg, mix(gt.pill_accent_bg, gt.accent, 0.16), sc(12));
        SelectObject(dc, f_tiny);
        text(dc, t!("Сегодня", "Today", zh: "今", tw: "今", ja: "今日"), tj, gt.accent, DT_CENTER);
    }

    let prev_rc = r(w - 82, cy + 62, w - 54, cy + 88);
    let next_rc = r(w - 50, cy + 62, w - 22, cy + 88);
    g(Act::CalPrev, prev_rc, gt.card_bg, gt.hover_card, sc(14));
    g(Act::CalNext, next_rc, gt.card_bg, gt.hover_card, sc(14));
    SelectObject(dc, f_glyph);
    text(dc, "\u{E70E}", prev_rc, gt.sec, DT_CENTER);
    text(dc, "\u{E70D}", next_rc, gt.sec, DT_CENTER);

    // ---- Weekday Row ----
    SelectObject(dc, f_tiny);
    let schedule = t!(None, None, zh: Some(weeks::Marks::new("休", "班")));
    for (i, d) in weekday_initials().iter().enumerate() {
        let l = CAL_GRID_LEFT + CAL_COL_W * i as i32;
        let col = if i < 5 { gt.sec } else if schedule.is_some() { gt.seal_ink } else { gt.accent };
        text(dc, d, r(l, cy + 90, l + CAL_COL_W, cy + 110), col, DT_CENTER);
    }

    // ---- 6×7 Lunar Grid ----
    let picked = pick_day();
    weeks::paint(dc, cm, gt, &g, picked, f_txt, f_tiny, schedule.as_ref());

    // ---- Selected Day Detail Strip / Target-Date Picker Banner ----
    if cm.cal_sel_h > 0 {
        let today = local_ymd();
        fill(dc, r(24, cm.cal_sel_y, w - 24, cm.cal_sel_y + 1), gt.divider, 0);
        if cal_cd_input::open() {
            let strip = r(22, cm.cal_sel_y + 3, w - 22, cm.cal_sel_y + cm.cal_sel_h);
            draw_bordered_pill(dc, strip, gt.pill_accent_bg, gt.pill_accent_border, sc(12));
            SelectObject(dc, f_gs);
            text(dc, "\u{E787}", r(27, cm.cal_sel_y + 3, 42, cm.cal_sel_y + cm.cal_sel_h), gt.accent, DT_CENTER);
            SelectObject(dc, f_tiny);
            let hint = t!(
                "Нажмите будущую дату выше",
                "Click any future date above to pick target",
                zh: "点击上方日历任意未来日期切换目标日",
                tw: "點擊上方日曆任意未來日期切換目標日",
                ja: "上のカレンダーから目標日を選択"
            );
            text(dc, hint, r(42, cm.cal_sel_y + 3, w - 92, cm.cal_sel_y + cm.cal_sel_h), gt.accent, DT_LEFT);
            let days = cal_cd_input::days_until_target();
            let live = if days == 0 {
                t!("Сегодня", "Today", zh: "今日", tw: "今日", ja: "今日").to_string()
            } else {
                tf!("Через {days} д.", "In {days}d", zh: "还有 {days} 天", tw: "還有 {days} 天", ja: "あと{days}日")
            };
            let badge_rc = r(w - 88, cm.cal_sel_y + 5, w - 26, cm.cal_sel_y + cm.cal_sel_h - 2);
            fill(dc, badge_rc, gt.accent, badge_rc.bottom - badge_rc.top);
            text(dc, &live, badge_rc, gt.on_accent, DT_CENTER);
        } else {
            let delta = days_from_civil(picked.0, picked.1 as u32, picked.2 as u32)
                - days_from_civil(today.0, today.1 as u32, today.2 as u32);
            let date_prefix = if picked.0 == today.0 {
                format!("{}月{}日 {}", picked.1, picked.2, crate::lunar::weekday_short(picked.0, picked.1, picked.2))
            } else {
                format!("{}/{}/{}", picked.0, picked.1, picked.2)
            };
            let mut parts = vec![date_prefix];
            if let Some(l) = crate::lunar::from_solar(picked.0, picked.1, picked.2) {
                parts.push(format!("农历{}", l.month_day()));
                if let Some(tag) = l.badge_tag() {
                    parts.push(tag.to_string());
                }
            }
            let holiday = schedule.as_ref().and_then(|s| s.schedule.lookup(picked));
            SelectObject(dc, f_tiny);
            let mut detail = parts.join(" · ");
            let mut detail_bottom = cm.cal_sel_y + cm.cal_sel_h;
            if let Some(h) = holiday {
                if cm.cal_sel_h >= 40 {
                    detail_bottom = cm.cal_sel_y + 21;
                    let ink = if h.work { gt.sec } else { gt.seal_ink };
                    let right = if delta >= 0 { w - 98 } else { w - 24 };
                    text(dc, &schedule_line(h, false), r(24, detail_bottom, right, cm.cal_sel_y + cm.cal_sel_h), ink, DT_LEFT);
                } else {
                    let date = if picked.0 == today.0 { format!("{}/{}", picked.1, picked.2) } else { parts[0].clone() };
                    let lunar = parts.get(1).map_or("", |s| s.trim_start_matches("农历"));
                    detail = format!("{date} {lunar} · {}", schedule_line(h, true));
                }
            }
            let line = |left, right| r(left, cm.cal_sel_y + 2, right, detail_bottom);
            if delta >= 0 {
                let pick_rc = cal_pick_cd_rect(w, cm);
                draw_bordered_pill(dc, pick_rc, gt.pill_accent_bg, gt.pill_accent_border, pick_rc.bottom - pick_rc.top);
                g(Act::CdPickSelected, inset(pick_rc, 1), gt.pill_accent_bg, mix(gt.pill_accent_bg, gt.accent, 0.16), (pick_rc.bottom - pick_rc.top - 2).max(2));
                text(dc, t!("+ Отсчёт", "+ Count", zh: "+ 倒计时", tw: "+ 倒數", ja: "+ 予定"), pick_rc, gt.accent, DT_CENTER);
                if delta > 0 {
                    let dist = tf!("+{delta} д.", "+{delta}d", zh: "{delta}天后", tw: "{delta}天後", ja: "あと{delta}日");
                    text(dc, &dist, line(w - 152, w - 96), gt.accent, DT_RIGHT);
                    text(dc, &detail, line(24, w - 156), gt.sec, DT_LEFT);
                } else {
                    text(dc, &detail, line(24, w - 98), gt.sec, DT_LEFT);
                }
            } else {
                text(dc, &detail, line(24, w - 122), gt.sec, DT_LEFT);
                if let Some(badge) = day_distance(today, picked) {
                    text(dc, &badge, line(w - 120, w - 24), gt.sec, DT_RIGHT);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Note, note_preview};

    fn note(id: u32, text: &str) -> Note {
        Note { id, aumid: "Chat!App".into(), app: "Chat".into(), text: text.into() }
    }

    #[test]
    fn clipped_conversation_titles_leave_room_for_each_reply() {
        let title = "经常遇到在任务栏看不到图标的问题 ";
        let notes = [note(3, &format!("{title}已修复")), note(2, "其他消息"), note(1, &format!("{title}正在检查"))];
        let fits = |s: &str| s.chars().count() <= 12;
        assert_eq!(note_preview(&notes[0], &notes, fits), "…已修复");
        assert_eq!(note_preview(&notes[2], &notes, fits), "…正在检查");
        assert_eq!(note_preview(&notes[1], &notes, fits), "其他消息");
        assert_eq!(note_preview(&notes[0], &notes, |_| true), notes[0].text);
        assert_eq!(note_preview(&notes[0], &notes[..1], fits), notes[0].text);
    }

    #[test]
    fn longest_shared_prefix_keeps_unicode_context_and_respects_app_identity() {
        let mut notes = [note(1, "同一个话题🔔任务进度百分之五十"), note(2, "同一个话题🔔任务进度百分之六十"), note(3, "同一个话题 已完成")];
        assert_eq!(note_preview(&notes[0], &notes, |_| false), "…务进度百分之五十");
        notes[1].aumid = "Other!App".into();
        assert_eq!(note_preview(&notes[0], &notes[..2], |_| false), notes[0].text);
        notes[1] = note(2, &notes[0].text);
        assert_eq!(note_preview(&notes[0], &notes[..2], |_| false), notes[0].text);
    }
}
