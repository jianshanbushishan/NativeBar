#![allow(unsafe_op_in_unsafe_fn)]
//! Painter for the Taskbar Quick Notes flyout (`fly::Kind::Notes`).
//! Mirrors the WinRust V2 frosted-glass shell and renders all 12 topbar `COLOR_PRESETS` swatches.

use super::*;
use crate::fly::notes_panel::{
    self, NotesFocus, compute_edit_layout, compute_list_layout, filtered_notes, to_phys,
};
use crate::notes::{self, is_checklist, note_palette, note_summary, parse_checklist};
use winrust_common::style::COLOR_PRESETS;

unsafe fn draw_swatch_dot(dc: HDC, rc: RECT, color: u32, ring: Option<u32>, rad: i32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        fill(dc, rc, color, rad * 2);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let cx = (rc.left + rc.right) as f32 * 0.5;
    let cy = (rc.top + rc.bottom) as f32 * 0.5;
    let rf = rad as f32;
    if let Some(ring_c) = ring {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(ring_c, 255), (1.7 * SCALE.get().max(0.5)).max(1.4), UnitPixel, &mut pen) == 0 && !pen.is_null() {
            windows_sys::Win32::Graphics::GdiPlus::GdipDrawEllipse(g, pen, cx - rf - 2.0, cy - rf - 2.0, (rf + 2.0) * 2.0, (rf + 2.0) * 2.0);
            GdipDeletePen(pen);
        }
    }
    let mut br: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(argb(color, 255), &mut br) == 0 && !br.is_null() {
        GdipFillEllipse(g, br as *mut GpBrush, cx - rf, cy - rf, rf * 2.0, rf * 2.0);
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
}

#[allow(clippy::too_many_arguments)]
pub(in crate::fly::draw) unsafe fn paint_notes(
    dc: HDC,
    f_txt: HFONT,
    f_small: HFONT,
    f_glyph: HFONT,
    f_title: HFONT,
    f_semi: HFONT,
    f_tiny: HFONT,
) {
    let gt = glass_tokens();
    let over = OVER.get();
    if let Some(id) = notes_panel::is_editing() && let Some(note) = notes::get(id) {
        paint_editor(dc, &gt, over, &note, f_txt, f_small, f_glyph, f_semi, f_tiny);
    } else {
        paint_list(dc, &gt, over, f_txt, f_small, f_glyph, f_title, f_semi, f_tiny);
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_list(
    dc: HDC,
    gt: &GlassTokens,
    over: Option<Act>,
    _f_txt: HFONT,
    f_small: HFONT,
    f_glyph: HFONT,
    f_title: HFONT,
    f_semi: HFONT,
    f_tiny: HFONT,
) {
    let items = filtered_notes();
    let undo = notes::undo_remaining();
    let ll = compute_list_layout(&items, undo.is_some());
    let total = notes::list().len();
    let pinned_n = notes::pinned_count();

    // Header
    let status = notes::status();
    let can_edit = notes::can_edit();
    notes_panel::remember_list(&ll, over, can_edit, undo);
    if let (Some(button), Some(message)) = (ll.retry_btn, status) {
        let rc = to_phys(button);
        let bg = if over == Some(Act::NotesRetry) { gt.hover_shell } else { gt.pill_bg };
        draw_bordered_pill(dc, rc, bg, gt.card_border, sc(14));
        SelectObject(dc, f_small);
        text(dc, message, rc, gt.ink, DT_CENTER);
    } else {
        SelectObject(dc, f_title);
        let title = status.unwrap_or_else(|| t!("Заметки", "Notes", zh: "便笺", tw: "便籤"));
        let (tw_px, _) = winrust_common::dwrite::measure_text(dc, title, 0, DT_SINGLELINE | DT_NOPREFIX);
        let tw_log = ((tw_px as f32) / SCALE.get().max(0.5)).ceil() as i32;
        let cnt_l = (14 + tw_log + 8).min(ll.search_btn.left - 34);
        text(dc, title, r(14, 10, (cnt_l - 4).max(40), 36), gt.ink, DT_LEFT);
        let cnt_rc = r(cnt_l, 14, cnt_l + 28, 32);
        draw_bordered_pill(dc, cnt_rc, gt.pill_accent_bg, gt.pill_accent_border, cnt_rc.bottom - cnt_rc.top);
        SelectObject(dc, f_tiny);
        text(dc, &total.to_string(), cnt_rc, gt.accent, DT_CENTER);
    }

    let s_rc = to_phys(ll.search_btn);
    let s_on = notes_panel::search_open();
    if s_on || over == Some(Act::NotesSearchToggle) {
        fill(dc, s_rc, if s_on { gt.pill_accent_bg } else { gt.hover_shell }, sc(14));
    }
    SelectObject(dc, f_glyph);
    text(dc, "\u{E721}", s_rc, if s_on { gt.accent } else { gt.sec }, DT_CENTER);

    let n_rc = to_phys(ll.new_btn);
    let n_bg = if !can_edit { gt.pill_bg } else if over == Some(Act::NotesNew) { gt.hot } else { gt.accent };
    fill(dc, n_rc, n_bg, n_rc.bottom - n_rc.top);
    SelectObject(dc, f_tiny);
    text(dc, t!("+ Новая", "+ New", zh: "+ 新建", tw: "+ 新增"), n_rc, if can_edit { gt.on_accent } else { gt.sec }, DT_CENTER);

    fill(dc, r(0, 45, ll.w, 46), gt.divider, 0);

    // Search + 12-preset color filter strip
    if let Some(sb) = ll.search_bar {
        let sbr = to_phys(sb);
        let focused = notes_panel::focus() == NotesFocus::Search;
        draw_bordered_pill(dc, sbr, gt.card_bg, if focused { gt.accent } else { gt.card_border }, sc(14));
        SelectObject(dc, f_small);
        let q = notes_panel::search_query();
        let pre = if focused { notes_panel::preedit() } else { String::new() };
        let disp = inset(sbr, sc(8));
        if q.is_empty() && pre.is_empty() {
            text(dc, t!("Поиск по заметкам…", "Search notes…", zh: "搜索标题或内容…"), disp, gt.sec, DT_LEFT);
        } else {
            text(dc, &format!("{q}{pre}"), disp, gt.ink, DT_LEFT);
        }
        if let Some(fa) = ll.filter_all {
            let far = to_phys(fa);
            let sel = notes_panel::filter_color().is_none();
            draw_bordered_pill(dc, far, if sel { gt.pill_accent_bg } else { gt.card_bg }, if sel { gt.accent } else { gt.card_border }, far.bottom - far.top);
            SelectObject(dc, f_tiny);
            text(dc, t!("Все", "All", zh: "全部"), far, if sel { gt.accent } else { gt.sec }, DT_CENTER);
        }
        let fc = notes_panel::filter_color();
        for (dr, cidx) in &ll.filter_dots {
            let ring = (fc == Some(*cidx)).then_some(gt.ink);
            draw_swatch_dot(dc, to_phys(*dr), COLOR_PRESETS[*cidx as usize].accent, ring, sc(5).max(4));
        }
    }

    // Scrollable card list
    let clip = SaveDC(dc);
    IntersectClipRect(dc, 0, sc(ll.list_top), sc(ll.w), sc(ll.list_bot));
    if items.is_empty() && can_edit {
        SelectObject(dc, f_small);
        let empty_msg = if total == 0 {
            t!("Нет заметок — нажмите «+ Новая»", "No notes yet — click + New", zh: "还没有便笺，点击右上角「+ 新建」")
        } else {
            t!("Совпадений не найдено", "No matching notes", zh: "没有匹配的便笺")
        };
        text(dc, empty_msg, r(16, ll.list_top + 48, ll.w - 16, ll.list_top + 92), gt.sec, DT_CENTER);
    } else {
        for (note, (_, card, pin, copy, del)) in items.iter().zip(ll.cards.iter()) {
            if card.bottom <= ll.list_top || card.top >= ll.list_bot { continue; }
            let np = note_palette(note.color);
            let hot = notes_panel::card_hot(over, note.id);
            let crc = to_phys(*card);
            draw_glass_card(dc, crc, if hot { gt.hover_card } else { gt.card_bg }, if hot { gt.hover_card } else { gt.card_bg }, 90.0, if hot { gt.pill_accent_border } else { gt.card_border }, sc(20), gt);
            // Left vertical accent stripe matching the note's topbar theme preset
            fill(dc, r(card.left + 1, card.top + 8, card.left + 5, card.bottom - 8), np.accent, sc(4));

            SelectObject(dc, f_semi);
            let t_str = if note.title.trim().is_empty() { t!("Без заголовка", "Untitled note", zh: "无标题便笺") } else { &note.title };
            let title_r = if note.pinned { card.right - 66 } else { card.right - 12 };
            text(dc, t_str, r(card.left + 14, card.top + 6, title_r, card.top + 26), gt.ink, DT_LEFT);

            if note.pinned {
                let badge = r(card.right - 60, card.top + 8, card.right - 10, card.top + 24);
                draw_bordered_pill(dc, badge, gt.pill_accent_bg, gt.pill_accent_border, badge.bottom - badge.top);
                SelectObject(dc, f_tiny);
                text(dc, t!("Экран", "Desk", zh: "桌面"), badge, gt.accent, DT_CENTER);
            }

            let (preview, chk) = note_summary(note);
            SelectObject(dc, f_small);
            let prev_shown = if preview.is_empty() { t!("Пустая заметка…", "Empty note…", zh: "空便笺…") } else { &preview };
            text(dc, prev_shown, r(card.left + 14, card.top + 26, card.right - 12, card.top + 46), gt.sec, DT_LEFT);

            SelectObject(dc, f_tiny);
            let meta_end = if hot { pin.left - 4 } else { card.right - 12 };
            let mut mx = card.left + 14;
            text(dc, &note.updated_at, r(mx, card.top + 48, mx + 74, card.bottom - 4), gt.sec, DT_LEFT);
            mx += 76;
            if let Some((done, all)) = chk && mx + 44 < meta_end {
                let chip = r(mx, card.top + 48, mx + 46, card.bottom - 6);
                fill(dc, chip, mix(gt.card_bg, np.accent, 0.16), sc(8));
                text(dc, &format!("{done}/{all}"), chip, np.accent, DT_CENTER);
            }

            if hot {
                let copied = notes_panel::recently_copied(note.id);
                SelectObject(dc, f_glyph);
                for (rc, act, glyph, col) in [
                    (*pin, Act::NotesPin(note.id), "\u{E718}", if note.pinned { gt.accent } else { gt.sec }),
                    (*copy, Act::NotesCopy(note.id), if copied { "\u{E73E}" } else { "\u{E8C8}" }, if copied { GOOD } else { gt.sec }),
                    (*del, Act::NotesDelete(note.id), "\u{E74D}", gt.sec),
                ] {
                    let prc = to_phys(rc);
                    if over == Some(act) { fill(dc, prc, gt.pill_accent_bg, sc(8)); }
                    text(dc, glyph, prc, col, DT_CENTER);
                }
            }
        }
    }
    RestoreDC(dc, clip);

    // Undo toast bar
    if let (Some(ub), Some(btn)) = (ll.undo_bar, ll.undo_btn) {
        draw_bordered_pill(dc, to_phys(ub), gt.card_bg, gt.pill_accent_border, sc(16));
        SelectObject(dc, f_tiny);
        let msg = t!("Заметка удалена", "Note deleted", zh: "已删除便笺");
        text(dc, msg, r(ub.left + 12, ub.top, btn.left - 8, ub.bottom), gt.ink, DT_LEFT);
        let br = to_phys(btn);
        fill(dc, br, gt.accent, br.bottom - br.top);
        text(dc, t!("Отмена", "Undo", zh: "撤销"), br, gt.on_accent, DT_CENTER);
    }

    // Footer
    fill(dc, r(0, ll.footer_top, ll.w, ll.footer_top + 1), gt.divider, 0);
    SelectObject(dc, f_tiny);
    let hint = notes_panel::shortcut_hint();
    text(dc, &hint, r(14, ll.footer_top + 4, ll.toggle_all_btn.left - 8, ll.h - 4), gt.sec, DT_LEFT);
    let t_rc = to_phys(ll.toggle_all_btn);
    draw_bordered_pill(dc, t_rc, if over == Some(Act::NotesToggleAllDesktop) { gt.hover_card } else { gt.pill_bg }, gt.card_border, sc(14));
    let tog_lbl = if pinned_n > 0 && notes::desktop_visible() {
        tf!("Скрыть ({pinned_n})", "Hide ({pinned_n})", zh: "收起桌面 ({pinned_n})")
    } else {
        t!("Показать все", "Show Desktop", zh: "显示桌面便笺").to_string()
    };
    text(dc, &tog_lbl, t_rc, if can_edit { gt.ink } else { gt.sec }, DT_CENTER);
}

#[allow(clippy::too_many_arguments)]
unsafe fn paint_editor(
    dc: HDC,
    gt: &GlassTokens,
    over: Option<Act>,
    note: &notes::StickyNote,
    f_txt: HFONT,
    f_small: HFONT,
    f_glyph: HFONT,
    f_semi: HFONT,
    f_tiny: HFONT,
) {
    let el = compute_edit_layout(note);
    notes_panel::remember_editor(note.id, &el);
    let np = note_palette(note.color);
    let copied = notes_panel::recently_copied(note.id);
    let focused = notes_panel::focus();
    let pre = notes_panel::preedit();

    // Accent strip + Header
    fill(dc, r(0, 0, el.w, 3), np.accent, 0);
    let bk = to_phys(el.back_btn);
    draw_bordered_pill(dc, bk, if over == Some(Act::NotesBack) { gt.hover_shell } else { gt.pill_bg }, gt.card_border, sc(14));
    SelectObject(dc, f_tiny);
    text(dc, t!("‹ Все", "‹ All", zh: "‹ 全部"), bk, gt.ink, DT_CENTER);

    let pin_rc = to_phys(el.pin_btn);
    draw_bordered_pill(dc, pin_rc, if note.pinned { gt.pill_accent_bg } else { gt.pill_bg }, if note.pinned { gt.accent } else { gt.card_border }, sc(14));
    text(dc, if note.pinned { t!("На экране", "On Desktop", zh: "已在桌面") } else { t!("На экран", "Pin to Desk", zh: "贴到桌面") }, pin_rc, if note.pinned { gt.accent } else { gt.ink }, DT_CENTER);

    SelectObject(dc, f_glyph);
    let cp_rc = to_phys(el.copy_btn);
    if over == Some(Act::NotesCopy(note.id)) { fill(dc, cp_rc, gt.hover_shell, sc(12)); }
    text(dc, if copied { "\u{E73E}" } else { "\u{E8C8}" }, cp_rc, if copied { GOOD } else { gt.sec }, DT_CENTER);
    let dl_rc = to_phys(el.del_btn);
    if over == Some(Act::NotesDelete(note.id)) { fill(dc, dl_rc, mix(gt.shell_top, BAD, 0.2), sc(12)); }
    text(dc, "\u{E74D}", dl_rc, gt.sec, DT_CENTER);

    // Paper editor surface tinted with the chosen topbar theme preset
    fill_gradient_round(dc, to_phys(el.paper), np.bg_top, np.bg_bot, 90.0, 0);
    SelectObject(dc, f_semi);
    let title_shown = if focused == NotesFocus::Title && !pre.is_empty() {
        format!("{}{pre}", note.title)
    } else if note.title.is_empty() {
        t!("Без заголовка", "Untitled note", zh: "无标题便笺").to_string()
    } else {
        note.title.clone()
    };
    let trc = to_phys(el.title_rc);
    text(dc, &title_shown, trc, if note.title.is_empty() && pre.is_empty() { np.sec } else { np.ink }, DT_LEFT);
    if focused == NotesFocus::Title {
        let (tw, _) = winrust_common::dwrite::measure_text(dc, if note.title.is_empty() { &pre } else { &title_shown }, 0, DT_SINGLELINE | DT_NOPREFIX);
        let cx = (trc.left + tw + sc(1)).min(trc.right);
        fill(dc, RECT { left: cx, top: trc.top + sc(5), right: cx + sc(1).max(1), bottom: trc.bottom - sc(5) }, np.accent, 0);
    }

    let clip = SaveDC(dc);
    let brc = to_phys(el.body_rc);
    IntersectClipRect(dc, brc.left, brc.top, brc.right, brc.bottom);
    if is_checklist(&note.content) {
        let items = parse_checklist(&note.content);
        for (i, br, tr) in &el.check_rows {
            let Some((done, txt)) = items.get(*i) else { continue };
            let box_p = to_phys(*br);
            if *done {
                fill(dc, box_p, np.accent, box_p.bottom - box_p.top);
                SelectObject(dc, f_tiny);
                text(dc, "✓", box_p, np.on_accent, DT_CENTER);
            } else {
                fill_outline_alpha(dc, box_p, 0, argb(np.sec, 255), 1.4, box_p.bottom - box_p.top);
            }
            SelectObject(dc, f_small);
            let item_focus = focused == NotesFocus::CheckItem(*i);
            let shown = if item_focus && !pre.is_empty() { format!("{txt}{pre}") } else { txt.clone() };
            let fg = if *done { mix(np.sec, np.bg_top, 0.35) } else { np.ink };
            let tp = to_phys(*tr);
            text(dc, &shown, tp, fg, DT_LEFT);
            if *done && !txt.is_empty() {
                let (tw, _) = winrust_common::dwrite::measure_text(dc, txt, 0, DT_SINGLELINE | DT_NOPREFIX);
                let my = (tp.top + tp.bottom) / 2;
                fill(dc, RECT { left: tp.left, top: my, right: (tp.left + tw).min(tp.right), bottom: my + 1 }, fg, 0);
            }
            if item_focus {
                let (tw, _) = winrust_common::dwrite::measure_text(dc, &shown, 0, DT_SINGLELINE | DT_NOPREFIX);
                let cx = (tp.left + tw + sc(1)).min(tp.right);
                fill(dc, RECT { left: cx, top: tp.top + sc(6), right: cx + sc(1).max(1), bottom: tp.bottom - sc(6) }, np.accent, 0);
            }
        }
    } else {
        SelectObject(dc, f_txt);
        let shown = notes_panel::plain_text(note);
        let metrics = notes::PlainMetrics::measure(&shown, brc.right - brc.left, sc(13));
        let max = metrics.max_scroll(brc.bottom - brc.top, SCALE.get());
        let top = brc.top - sc(notes_panel::scroll_y().min(max));
        let pad = RECT { top, bottom: brc.bottom.max(top + metrics.height), ..brc };
        let (text, color) = if shown.is_empty() {
            (t!("Записать мысль…", "Jot down a note…", zh: "随手记下灵感、清单或临时片段…"), np.sec)
        } else {
            (shown.as_str(), np.ink)
        };
        winrust_common::dwrite::draw_text_clipped(dc, text, pad, brc, color, notes::BODY_FLAGS);
        if focused == NotesFocus::Body && let Some(caret) = metrics.caret(pad, brc, sc(1).max(1)) {
            fill(dc, caret, np.accent, 0);
        }
    }
    RestoreDC(dc, clip);

    // Footer: all 12 topbar COLOR_PRESETS swatches (2x6) + checklist toggle
    fill(dc, r(0, el.footer_top, el.w, el.footer_top + 1), gt.divider, 0);
    for (sr, idx) in &el.swatches {
        let active = note.color == *idx;
        draw_swatch_dot(dc, to_phys(*sr), COLOR_PRESETS[*idx as usize].accent, active.then_some(gt.ink), sc(7).max(5));
    }
    let mrc = to_phys(el.mode_btn);
    let is_cl = is_checklist(&note.content);
    draw_bordered_pill(dc, mrc, if is_cl { gt.pill_accent_bg } else { gt.pill_bg }, if is_cl { gt.accent } else { gt.card_border }, sc(14));
    SelectObject(dc, f_tiny);
    if notes_panel::too_long() {
        let rc = r(156, el.mode_btn.top, el.mode_btn.left - 4, el.mode_btn.bottom);
        text(dc, notes::length_error(), rc, gt.ink, DT_CENTER);
    }
    text(dc, if is_cl { t!("Текст", "Text", zh: "转文本") } else { t!("Список", "List", zh: "清单") }, mrc, if is_cl { gt.accent } else { gt.ink }, DT_CENTER);
}
