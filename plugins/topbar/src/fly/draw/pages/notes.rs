#![allow(unsafe_op_in_unsafe_fn)]
//! Painter for the Taskbar Quick Notes flyout (`fly::Kind::Notes`).
//! Renders the 12 WinRust `COLOR_PRESETS` themes, minimalist inline-format toolbar (B/I/U/S/HL/Tx + MD hint),
//! DirectWrite rich-text body, floating selection popover, and in-window context menu.

use super::*;
use crate::fly::notes_panel::{
    self, NotesFocus, compute_edit_layout, compute_list_layout, filtered_notes, to_phys,
};
use crate::notes::{
    self, doc::mark, note_palette, note_summary,
    rich_view::{paint_line_editor, paint_rich_body, paint_rich_caret, paint_selection_popover},
};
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
    if let Some(msg) = notes_panel::active_toast() {
        winrust_common::dwrite::flush_text_frame();
        let (w, h) = notes_panel::panel_size();
        let rc = r(w / 2 - 86, h - 94, w / 2 + 86, h - 68);
        draw_bordered_pill(dc, rc, gt.card_bg, gt.pill_accent_border, sc(14));
        SelectObject(dc, f_tiny);
        text(dc, &msg, rc, gt.ink, DT_CENTER);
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
        let q = notes_panel::search_query();
        let disp = inset(sbr, sc(8));
        notes_panel::with_state(|st| {
            paint_line_editor(
                dc, &st.search_ed, &q,
                t!("Поиск по заметкам…", "Search notes…", zh: "搜索标题或内容…"),
                disp, f_small, sc(12), 400, gt.ink, gt.sec, gt.accent, focused, SCALE.get(),
            );
        });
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
                let chip = r(mx, card.top + 48, mx + 48, card.bottom - 6);
                fill(dc, chip, mix(gt.card_bg, np.accent, 0.16), sc(8));
                text(dc, &format!("☑ {done}/{all}"), chip, np.accent, DT_CENTER);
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

    if let (Some(ub), Some(btn)) = (ll.undo_bar, ll.undo_btn) {
        draw_bordered_pill(dc, to_phys(ub), gt.card_bg, gt.pill_accent_border, sc(16));
        SelectObject(dc, f_tiny);
        text(dc, t!("Заметка удалена", "Note deleted", zh: "已删除便笺"), r(ub.left + 12, ub.top, btn.left - 8, ub.bottom), gt.ink, DT_LEFT);
        let br = to_phys(btn);
        fill(dc, br, gt.accent, br.bottom - br.top);
        text(dc, t!("Отмена", "Undo", zh: "撤销"), br, gt.on_accent, DT_CENTER);
    }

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
    _f_small: HFONT,
    f_glyph: HFONT,
    f_semi: HFONT,
    f_tiny: HFONT,
) {
    let el = compute_edit_layout(note);
    notes_panel::remember_editor(note.id, &el);
    let np = note_palette(note.color);
    let copied = notes_panel::recently_copied(note.id);
    let focused = notes_panel::focus();
    let rl = notes_panel::body_layout(note, el.body_rc);
    let (active_marks, can_undo, can_redo, sel_len, scroll_y) = notes_panel::with_state(|s| {
        (s.body_ed.active_marks(), s.body_ed.can_undo(), s.body_ed.can_redo(), s.body_ed.selected_len(), s.scroll_y)
    });

    // Accent strip + Header
    fill(dc, r(0, 0, el.w, 3), np.accent, 0);
    let bk = to_phys(el.back_btn);
    draw_bordered_pill(dc, bk, if over == Some(Act::NotesBack) { gt.hover_shell } else { gt.pill_bg }, gt.card_border, sc(14));
    SelectObject(dc, f_tiny);
    text(dc, t!("‹ Все", "‹ All", zh: "‹ 全部"), bk, gt.ink, DT_CENTER);

    SelectObject(dc, f_glyph);
    let urc = to_phys(el.undo_btn);
    if can_undo && over == Some(Act::NotesUndoText) { fill(dc, urc, gt.hover_shell, sc(10)); }
    text(dc, "\u{E7A7}", urc, if can_undo { gt.ink } else { mix(gt.sec, gt.shell_top, 0.5) }, DT_CENTER);
    let rrc = to_phys(el.redo_btn);
    if can_redo && over == Some(Act::NotesRedoText) { fill(dc, rrc, gt.hover_shell, sc(10)); }
    text(dc, "\u{E7A6}", rrc, if can_redo { gt.ink } else { mix(gt.sec, gt.shell_top, 0.5) }, DT_CENTER);

    SelectObject(dc, f_tiny);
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

    // Paper surface
    fill_gradient_round(dc, to_phys(el.paper), np.bg_top, np.bg_bot, 90.0, 0);

    // Title (with selection & caret)
    let trc = to_phys(el.title_rc);
    notes_panel::with_state(|s| {
        paint_line_editor(
            dc, &s.title_ed, &note.title,
            t!("Без заголовка", "Untitled note", zh: "无标题便笺"),
            trc, f_semi, sc(14), 600, np.ink, np.sec, np.accent, focused == NotesFocus::Title, SCALE.get(),
        );
    });

    // Meta row (timestamp + word/todo stats)
    let (_, chk) = note_summary(note);
    let chars = notes_panel::with_state(|s| s.body_ed.doc.visible_char_count());
    let stats = match chk {
        Some((d, t)) => format!("{chars} {} · ☑ {d}/{t}", t!("зн.", "chars", zh: "字")),
        None => format!("{chars} {}", t!("зн.", "chars", zh: "字")),
    };
    SelectObject(dc, f_tiny);
    let mrc = to_phys(el.meta_rc);
    let meta_col = mix(np.sec, np.bg_top, 0.22);
    text(dc, &note.updated_at, mrc, meta_col, DT_LEFT);
    text(dc, &stats, mrc, meta_col, DT_RIGHT);

    // Minimalist single-row format toolbar: B / I / U / S / Highlight / Tx + MD toggle
    let bar_rc = to_phys(el.fmt_bar);
    let bar_bg = if np.dark { mix(np.bg_top, rgb(255, 255, 255), 0.04) } else { mix(np.bg_top, rgb(255, 255, 255), 0.55) };
    draw_bordered_pill(dc, bar_rc, bar_bg, np.border, sc(14));
    let face = winrust_common::style::ui_face();
    let f_bold = CreateFontW(-sc(12), 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    let f_ital = CreateFontW(-sc(12), 0, 0, 0, 600, 1, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    for &(rc, act, lbl) in &el.fmt_btns {
        let prc = to_phys(rc);
        let is_on = matches!(act, Act::NotesFormat(b) if focused == NotesFocus::Body && active_marks & b != 0);
        let is_hov = over == Some(act);
        if is_on {
            fill(dc, prc, mix(bar_bg, np.accent, 0.2), sc(6));
        } else if is_hov {
            fill(dc, prc, mix(bar_bg, np.ink, 0.08), sc(6));
        }
        let is_hl = act == Act::NotesFormat(mark::HIGHLIGHT);
        let fg = if is_on { np.accent } else if is_hl { rgb(180, 130, 12) } else { np.ink };
        SelectObject(dc, if act == Act::NotesFormat(mark::ITALIC) { f_ital } else { f_bold });
        winrust_common::dwrite::draw_text(dc, lbl, prc, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        if act == Act::NotesFormat(mark::UNDERLINE) {
            let y = prc.bottom - sc(6);
            fill(dc, RECT { left: prc.left + sc(8), top: y, right: prc.right - sc(8), bottom: y + 1 }, fg, 0);
        } else if act == Act::NotesFormat(mark::STRIKE) {
            let y = (prc.top + prc.bottom) / 2;
            fill(dc, RECT { left: prc.left + sc(7), top: y, right: prc.right - sc(7), bottom: y + 1 }, fg, 0);
        } else if is_hl {
            let bar = RECT { left: prc.left + sc(6), top: prc.bottom - sc(6), right: prc.right - sc(6), bottom: prc.bottom - sc(3) };
            fill(dc, bar, if np.dark { rgb(245, 200, 75) } else { rgb(255, 224, 92) }, 2);
        }
    }
    winrust_common::dwrite::flush_text_frame();
    DeleteObject(f_bold);
    DeleteObject(f_ital);

    let md_on = notes_panel::md_hint_open();
    let md_rc = to_phys(el.md_hint_btn);
    if md_on || over == Some(Act::NotesMdHintToggle) {
        fill(dc, md_rc, if md_on { mix(bar_bg, np.accent, 0.2) } else { mix(bar_bg, np.ink, 0.08) }, sc(6));
    }
    SelectObject(dc, f_tiny);
    text(dc, "MD", md_rc, if md_on { np.accent } else { np.sec }, DT_CENTER);

    if let Some(sheet) = el.md_sheet_rc {
        let src = to_phys(sheet);
        draw_bordered_pill(dc, src, bar_bg, np.border, sc(12));
        SelectObject(dc, f_tiny);
        text(dc, "# 标题 · [] 待办 · [x] 已办 · - 列表 · 1. 编号 · > 引用 · `代码`", inset(src, sc(4)), np.sec, DT_CENTER);
    }

    // Rich-text body
    winrust_common::dwrite::flush_text_frame();
    let brc = to_phys(el.body_rc);
    let sel = notes_panel::with_state(|s| (focused == NotesFocus::Body && s.body_ed.has_sel()).then(|| s.body_ed.sel_range()));
    paint_rich_body(
        dc, &rl, brc, scroll_y, sel, focused == NotesFocus::Body, &np,
        t!("Записать мысль…", "Jot down a note…", zh: "随手记下灵感… 输入 # / [] / - / 1. / > / `代码` 自动渲染"),
        f_txt, f_tiny,
    );
    if focused == NotesFocus::Body && sel.is_none() {
        let caret = notes_panel::with_state(|s| s.body_ed.cursor);
        paint_rich_caret(dc, &rl, caret, brc, scroll_y, &np);
    }

    // Footer: 12 WinRust COLOR_PRESETS swatches + selection-aware copy button
    fill(dc, r(0, el.footer_top, el.w, el.footer_top + 1), gt.divider, 0);
    for (sr, idx) in &el.swatches {
        let active = note.color == *idx;
        draw_swatch_dot(dc, to_phys(*sr), COLOR_PRESETS[*idx as usize].accent, active.then_some(gt.ink), sc(7).max(5));
    }
    let cs_rc = to_phys(el.copy_sel_btn);
    draw_bordered_pill(dc, cs_rc, if over == Some(Act::NotesCopy(note.id)) { gt.hover_card } else { gt.pill_bg }, gt.card_border, sc(12));
    SelectObject(dc, f_tiny);
    let copy_lbl = if sel_len > 0 {
        tf!("Коп. ({sel_len})", "Copy ({sel_len})", zh: "复制选中 ({sel_len})")
    } else if notes_panel::too_long() {
        notes::length_error().to_string()
    } else {
        t!("Копировать", "Copy All", zh: "复制全文").to_string()
    };
    text(dc, &copy_lbl, cs_rc, gt.ink, DT_CENTER);
    text(dc, COLOR_PRESETS[note.color as usize % COLOR_PRESETS.len()].title(), to_phys(el.theme_lbl_rc), gt.sec, DT_CENTER);

    // Floating selection popover (above selected text, minimal B/I/U/S/H | Copy)
    if let Some(pop) = notes_panel::current_popover(note, &el, &rl) {
        winrust_common::dwrite::flush_text_frame();
        let hov = notes_panel::with_state(|s| s.pop_hover);
        paint_selection_popover(dc, &pop, &np, active_marks, hov, SCALE.get());
    }
    // In-window right-click context menu
    notes_panel::with_state(|s| {
        if let Some(ref menu) = s.ctx_menu {
            winrust_common::dwrite::flush_text_frame();
            menu.paint(dc, &np, s.ctx_hover, SCALE.get());
        }
    });
}
