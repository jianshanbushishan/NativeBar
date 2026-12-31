#![allow(unsafe_op_in_unsafe_fn)]
//! Painter for the Taskbar Quick Notes flyout (`fly::Kind::Notes`).
//! Renders the 12 NativeBar `COLOR_PRESETS` themes, minimalist inline-format toolbar (B/I/U/S/HL/Tx + MD hint),
//! DirectWrite rich-text body, floating selection popover, and in-window context menu.

use super::*;
use crate::fly::notes_panel::{
    self, NotesFocus, compute_edit_layout, compute_list_layout, filtered_notes, to_phys,
};
use crate::notes::{
    self, note_palette, note_summary,
    rich_view::{MdHelpCard, draw_help_icon, paint_line_editor, paint_rich_body, paint_rich_caret, paint_selection_popover},
};
use nativebar_common::style::COLOR_PRESETS;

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
        nativebar_common::dwrite::flush_text_frame();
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
    let total = notes::count();
    let pinned_n = notes::pinned_count();

    let status = notes::status();
    let can_edit = notes::can_edit();
    let can_export = can_edit && total > 0;
    notes_panel::remember_list(&ll, over, can_edit, can_export, undo);
    if let (Some(button), Some(message)) = (ll.retry_btn, status) {
        let rc = to_phys(button);
        let bg = if over == Some(Act::NotesRetry) { gt.hover_shell } else { gt.pill_bg };
        draw_bordered_pill(dc, rc, bg, gt.card_border, sc(14));
        SelectObject(dc, f_small);
        text(dc, message, rc, gt.ink, DT_CENTER);
    } else {
        SelectObject(dc, f_title);
        let title = status.unwrap_or_else(|| t!("Notes", "便笺"));
        let (tw_px, _) = nativebar_common::dwrite::measure_text(dc, title, 0, DT_SINGLELINE | DT_NOPREFIX);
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

    let export_rc = to_phys(ll.export_btn);
    let export_bg = if can_export && over == Some(Act::NotesExport) { gt.hover_shell } else { gt.pill_bg };
    draw_bordered_pill(dc, export_rc, export_bg, gt.card_border, sc(14));
    SelectObject(dc, f_tiny);
    text(dc, t!("Export", "导出"), export_rc, if can_export { gt.ink } else { gt.sec }, DT_CENTER);

    let n_rc = to_phys(ll.new_btn);
    let n_bg = if !can_edit { gt.pill_bg } else if over == Some(Act::NotesNew) { gt.hot } else { gt.accent };
    fill(dc, n_rc, n_bg, n_rc.bottom - n_rc.top);
    text(dc, t!("+ New", "+ 新建"), n_rc, if can_edit { gt.on_accent } else { gt.sec }, DT_CENTER);

    fill(dc, r(0, 45, ll.w, 46), gt.divider, 0);

    // Search + 12-preset color filter strip
    if let Some(sb) = ll.search_bar {
        let sbr = to_phys(sb);
        let win_focused = PREVIEW.load(Relaxed) || GetForegroundWindow() == FH.get();
        let focused = win_focused && notes_panel::focus() == NotesFocus::Search;
        draw_bordered_pill(dc, sbr, gt.card_bg, if focused { gt.accent } else { gt.card_border }, sc(14));
        let q = notes_panel::search_query();
        let disp = inset(sbr, sc(8));
        notes_panel::with_state(|st| {
            paint_line_editor(
                dc, &st.search_ed, &q,
                t!("Search notes…", "搜索标题或内容…"),
                disp, f_small, sc(12), 400, gt.ink, gt.sec, gt.accent, gt.card_bg, !nativebar_common::style::style().light(), focused, SCALE.get(),
            );
        });
        if let Some(fa) = ll.filter_all {
            let far = to_phys(fa);
            let sel = notes_panel::filter_color().is_none();
            draw_bordered_pill(dc, far, if sel { gt.pill_accent_bg } else { gt.card_bg }, if sel { gt.accent } else { gt.card_border }, far.bottom - far.top);
            SelectObject(dc, f_tiny);
            text(dc, t!("All", "全部"), far, if sel { gt.accent } else { gt.sec }, DT_CENTER);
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
            t!("No notes yet — click + New", "还没有便笺，点击右上角「+ 新建」")
        } else {
            t!("No matching notes", "没有匹配的便笺")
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
            let t_str = if note.title.trim().is_empty() { t!("Untitled note", "无标题便笺") } else { &note.title };
            let title_r = if note.pinned { card.right - 66 } else { card.right - 12 };
            text(dc, t_str, r(card.left + 14, card.top + 6, title_r, card.top + 26), gt.ink, DT_LEFT);

            if note.pinned {
                let badge = r(card.right - 60, card.top + 8, card.right - 10, card.top + 24);
                draw_bordered_pill(dc, badge, gt.pill_accent_bg, gt.pill_accent_border, badge.bottom - badge.top);
                SelectObject(dc, f_tiny);
                text(dc, t!("Desk", "桌面"), badge, gt.accent, DT_CENTER);
            }

            let (preview, chk) = note_summary(note);
            SelectObject(dc, f_small);
            let prev_shown = if preview.is_empty() { t!("Empty note…", "空便笺…") } else { &preview };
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
        text(dc, t!("Note deleted", "已删除便笺"), r(ub.left + 12, ub.top, btn.left - 8, ub.bottom), gt.ink, DT_LEFT);
        let br = to_phys(btn);
        fill(dc, br, gt.accent, br.bottom - br.top);
        text(dc, t!("Undo", "撤销"), br, gt.on_accent, DT_CENTER);
    }

    fill(dc, r(0, ll.footer_top, ll.w, ll.footer_top + 1), gt.divider, 0);
    SelectObject(dc, f_tiny);
    let hint = notes_panel::shortcut_hint();
    text(dc, &hint, r(14, ll.footer_top + 4, ll.toggle_all_btn.left - 8, ll.h - 4), gt.sec, DT_LEFT);
    let t_rc = to_phys(ll.toggle_all_btn);
    draw_bordered_pill(dc, t_rc, if over == Some(Act::NotesToggleAllDesktop) { gt.hover_card } else { gt.pill_bg }, gt.card_border, sc(14));
    let tog_lbl = if pinned_n > 0 && notes::desktop_visible() {
        tf!("Hide ({pinned_n})", "收起桌面 ({pinned_n})")
    } else {
        t!("Show Desktop", "显示桌面便笺").to_string()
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
    let win_focused = PREVIEW.load(Relaxed) || GetForegroundWindow() == FH.get();
    let title_focused = win_focused && focused == NotesFocus::Title;
    let body_focused = win_focused && focused == NotesFocus::Body;
    let rl = notes_panel::body_layout(note, el.body_rc);
    let (active_marks, can_undo, can_redo, sel_len, scroll_y) = notes_panel::with_state(|s| {
        (s.body_ed.active_marks(), s.body_ed.can_undo(), s.body_ed.can_redo(), s.body_ed.selected_len(), s.scroll_y)
    });

    // Accent strip + Header
    fill(dc, r(0, 0, el.w, 3), np.accent, 0);
    let bk = to_phys(el.back_btn);
    draw_bordered_pill(dc, bk, if over == Some(Act::NotesBack) { gt.hover_shell } else { gt.pill_bg }, gt.card_border, sc(14));
    SelectObject(dc, f_tiny);
    text(dc, t!("‹ All", "‹ 全部"), bk, gt.ink, DT_CENTER);

    let help_on = notes_panel::help_open();
    let hrc = to_phys(el.help_btn);
    if help_on { fill(dc, hrc, gt.pill_accent_bg, sc(8)); }
    else if over == Some(Act::NotesHelpToggle) { fill(dc, hrc, gt.hover_shell, sc(8)); }
    draw_help_icon(dc, hrc, if help_on { gt.accent } else { gt.sec }, help_on, SCALE.get());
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
    text(dc, if note.pinned { t!("On Desktop", "已在桌面") } else { t!("Pin to Desk", "贴到桌面") }, pin_rc, if note.pinned { gt.accent } else { gt.ink }, DT_CENTER);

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
            t!("Untitled note", "无标题便笺"),
            trc, f_semi, sc(14), 600, np.ink, np.sec, np.accent, np.bg_top, np.dark, title_focused, SCALE.get(),
        );
    });

    // Meta row (timestamp + word/todo stats)
    let (chk, chars) = notes_panel::with_state(|s| {
        let (_, chk) = s.body_ed.doc.summary();
        (chk, s.body_ed.doc.visible_char_count())
    });
    let stats = match chk {
        _ if body_focused && sel_len > 0 => tf!("{sel_len} selected", "已选中 {sel_len} 字"),
        Some((d, t)) => format!("{chars} {} · ☑ {d}/{t}", t!("chars", "字")),
        None => format!("{chars} {}", t!("chars", "字")),
    };
    SelectObject(dc, f_tiny);
    let mrc = to_phys(el.meta_rc);
    let meta_col = mix(np.sec, np.bg_top, 0.22);
    text(dc, &note.updated_at, mrc, meta_col, DT_LEFT);
    text(dc, &stats, mrc, meta_col, DT_RIGHT);

    // Subtle divider between meta row and rich-text body
    fill(dc, r(14, 46 + 55, el.w - 14, 46 + 56), np.border, 0);

    // Rich-text body
    nativebar_common::dwrite::flush_text_frame();
    let brc = to_phys(el.body_rc);
    let sel = notes_panel::with_state(|s| (body_focused && s.body_ed.has_sel()).then(|| s.body_ed.sel_range()));
    paint_rich_body(
        dc, &rl, brc, scroll_y, sel, body_focused, &np,
        t!("Jot down a note…", "随手记下灵感… 输入 # / [] / - / 1. / > / `代码` 自动渲染"),
        f_txt, f_tiny,
    );
    if body_focused && sel.is_none() {
        let caret = notes_panel::with_state(|s| s.body_ed.cursor);
        paint_rich_caret(dc, &rl, caret, brc, scroll_y, &np);
    }

    // Footer: paper colors and the current theme name.
    fill(dc, r(0, el.footer_top, el.w, el.footer_top + 1), gt.divider, 0);
    for (sr, idx) in &el.swatches {
        let active = note.color == *idx;
        draw_swatch_dot(dc, to_phys(*sr), COLOR_PRESETS[*idx as usize].accent, active.then_some(gt.ink), sc(7).max(5));
    }
    SelectObject(dc, f_tiny);
    let label = to_phys(el.theme_lbl_rc);
    if notes_panel::too_long() {
        text(dc, notes::length_error(), label, BAD, DT_RIGHT);
    } else {
        text(dc, notes::preset(note.color).title(), label, gt.sec, DT_RIGHT);
    }

    // Floating selection popover (above selected text, minimal B/I/U/S/H | Copy)
    if body_focused && let Some(pop) = notes_panel::current_popover(note, &el, &rl) {
        nativebar_common::dwrite::flush_text_frame();
        let hov = notes_panel::with_state(|s| s.pop_hover);
        paint_selection_popover(dc, &pop, &np, active_marks, hov, SCALE.get());
    }
    // In-window right-click context menu
    notes_panel::with_state(|s| {
        if let Some(ref menu) = s.ctx_menu {
            nativebar_common::dwrite::flush_text_frame();
            menu.paint(dc, &np, s.ctx_hover, SCALE.get());
        }
    });
    // Floating Markdown rules card
    if notes_panel::help_open() {
        nativebar_common::dwrite::flush_text_frame();
        let hbtn = to_phys(el.help_btn);
        let card = MdHelpCard::compute(
            (hbtn.left + (hbtn.right - hbtn.left) / 2, hbtn.bottom + sc(4)),
            r(0, 46, el.w, el.footer_top),
            false,
            SCALE.get(),
        );
        card.paint(dc, &np, SCALE.get());
    }
}
