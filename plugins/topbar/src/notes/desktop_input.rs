//! Hit-testing, scroll bounds, IME anchoring, clipboard, and rich-text/Markdown input helpers
//! for floating desktop Sticky Notes (`desktop.rs`).
#![allow(unsafe_op_in_unsafe_fn)]

use super::{ACCENT_H, FOOT_H, Focus, HEAD_H, Hit, PALETTE_H, WINS, WinState};
use crate::notes::{
    self, StickyNote,
    doc::mark,
    full_copy_text,
    rich_view::{RichLayout, SelectionPopover, compute_selection_popover},
    store,
};
use std::{
    mem::zeroed,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::InvalidateRect,
    UI::{Input::{Ime::*, KeyboardAndMouse::*}, WindowsAndMessaging::*},
};
use winrust_common::{dwrite::single_line_x, style::{COLOR_PRESETS, ui_face}};

pub(super) const FOOT_MARKS: [u8; 5] = [
    mark::BOLD,
    mark::ITALIC,
    mark::UNDERLINE,
    mark::STRIKE,
    mark::HIGHLIGHT,
];

pub(super) fn drag_crossed(start: (i32, i32), cur: (i32, i32), threshold: i32) -> bool {
    (cur.0 - start.0).abs().max((cur.1 - start.1).abs()) > threshold
}

impl WinState {
    pub(super) fn set_focus(&mut self, next: Focus) {
        self.focus = next;
        self.title_ed.preedit.clear();
        self.body_ed.preedit.clear();
        self.composing = None;
        self.first_surr = None;
    }

    pub(super) fn change_fold(&mut self) {
        self.color_open = false;
        self.ctx_menu = None;
        self.ctx_hover = None;
        self.set_focus(Focus::None);
        self.too_long = false;
    }

    pub(super) fn input_focus(&self, note: &StickyNote) -> Focus {
        if note.folded && self.focus != Focus::Title { Focus::None } else { self.focus }
    }
}

pub(super) fn body_top(s: &WinState) -> i32 {
    s.sc(ACCENT_H + HEAD_H + if s.color_open { PALETTE_H } else { 0 })
}

pub(super) fn title_rect(s: &WinState, w: i32) -> RECT {
    let tuck_l = w - s.sc(28);
    let fold_l = tuck_l - s.sc(24);
    let pin_l = fold_l - s.sc(24);
    let col_l = pin_l - s.sc(24);
    RECT {
        left: s.sc(34),
        top: s.sc(ACCENT_H + 4),
        right: (col_l - s.sc(6)).max(s.sc(40)),
        bottom: s.sc(ACCENT_H + HEAD_H - 4),
    }
}

pub(super) fn body_rect(s: &WinState, w: i32, h: i32) -> RECT {
    let bt = body_top(s);
    let foot_top = h - s.sc(FOOT_H);
    RECT {
        left: s.sc(12),
        top: bt + s.sc(7),
        right: (w - s.sc(12)).max(s.sc(20)),
        bottom: (foot_top - s.sc(6)).max(bt + s.sc(10)),
    }
}

pub(super) fn foot_fmt_rect(s: &WinState, h: i32, idx: usize) -> RECT {
    let foot_top = h - s.sc(FOOT_H);
    let bw = s.sc(22);
    let gap = s.sc(2);
    let x = s.sc(6) + idx as i32 * (bw + gap);
    RECT { left: x, top: foot_top + s.sc(4), right: x + bw, bottom: h - s.sc(4) }
}

pub(super) fn foot_copy_rect(s: &WinState, w: i32, h: i32) -> RECT {
    let foot_top = h - s.sc(FOOT_H);
    RECT { left: w - s.sc(84), top: foot_top + s.sc(4), right: w - s.sc(42), bottom: h - s.sc(4) }
}

pub(super) fn foot_del_rect(s: &WinState, w: i32, h: i32) -> RECT {
    let foot_top = h - s.sc(FOOT_H);
    RECT { left: w - s.sc(40), top: foot_top + s.sc(4), right: w - s.sc(18), bottom: h - s.sc(4) }
}

pub(super) fn swatch_rect(s: &WinState, w: i32, idx: usize) -> RECT {
    let col = (idx % 6) as i32;
    let row = (idx / 6) as i32;
    let pad = s.sc(12);
    let gap = s.sc(6);
    let cell_w = ((w - pad * 2 - gap * 5) / 6).max(s.sc(18));
    let cell_h = s.sc(20);
    let x = pad + col * (cell_w + gap);
    let y = s.sc(ACCENT_H + HEAD_H + 4) + row * (cell_h + s.sc(2));
    RECT { left: x, top: y, right: x + cell_w, bottom: y + cell_h }
}

pub(super) fn body_layout(s: &WinState, width_px: i32) -> RichLayout {
    let ime = (s.focus == Focus::Body && !s.body_ed.preedit.is_empty())
        .then_some((s.body_ed.cursor, s.body_ed.preedit.as_str()));
    RichLayout::build(&s.body_ed.doc, ime, width_px, s.sc(12), s.scale)
}

pub(super) fn popover_for(s: &WinState, w: i32, h: i32) -> Option<SelectionPopover> {
    if s.focus != Focus::Body || s.body_ed.dragging || !s.body_ed.has_sel() || s.ctx_menu.is_some() {
        return None;
    }
    let brc = body_rect(s, w, h);
    let rl = body_layout(s, brc.right - brc.left);
    let (lo, hi) = s.body_ed.sel_range();
    let origin = (brc.left, brc.top - s.sc(s.scroll_y));
    let anchor = rl.selection_anchor_top(lo, hi, origin, brc)?;
    let bounds = RECT { left: 0, top: body_top(s), right: w, bottom: h - s.sc(FOOT_H) };
    Some(compute_selection_popover(anchor, bounds, s.scale))
}

pub(super) fn hit_test(s: &WinState, note: &StickyNote, w: i32, h: i32, x: i32, y: i32) -> Hit {
    let head_bot = s.sc(ACCENT_H + HEAD_H);
    if y < head_bot {
        let new_rc = RECT { left: s.sc(6), top: s.sc(ACCENT_H + 5), right: s.sc(30), bottom: s.sc(ACCENT_H + 29) };
        if pt_in(new_rc, x, y) { return Hit::New; }
        let tuck_l = w - s.sc(28);
        let fold_l = tuck_l - s.sc(24);
        let pin_l = fold_l - s.sc(24);
        let col_l = pin_l - s.sc(24);
        if x >= tuck_l && x < w - s.sc(4) { return Hit::Tuck; }
        if x >= fold_l && x < tuck_l { return Hit::Fold; }
        if x >= pin_l && x < fold_l { return Hit::PinTop; }
        if !note.folded && x >= col_l && x < pin_l { return Hit::ColorBtn; }
        let tr = title_rect(s, w);
        if pt_in(tr, x, y) { return Hit::Title; }
        return Hit::HeaderDrag;
    }
    if note.folded { return Hit::HeaderDrag; }
    if s.color_open && y < body_top(s) {
        for idx in 0..COLOR_PRESETS.len() {
            if pt_in(swatch_rect(s, w, idx), x, y) { return Hit::ColorSwatch(idx as u8); }
        }
        return Hit::None;
    }
    let foot_top = h - s.sc(FOOT_H);
    if y >= foot_top {
        if x >= w - s.sc(18) && y >= h - s.sc(18) { return Hit::Resize; }
        if pt_in(foot_del_rect(s, w, h), x, y) { return Hit::Delete; }
        if pt_in(foot_copy_rect(s, w, h), x, y) { return Hit::Copy; }
        for (i, &bit) in FOOT_MARKS.iter().enumerate() {
            if pt_in(foot_fmt_rect(s, h, i), x, y) {
                return Hit::FormatBtn(bit);
            }
        }
        return Hit::None;
    }
    Hit::Body
}

fn pt_in(rc: RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

pub(super) unsafe fn adjust_scroll_to_caret(hw: HWND, id: u64) {
    let Some(note) = store::get(id) else { return };
    if note.folded { return; }
    let mut cr: RECT = zeroed();
    GetClientRect(hw, &mut cr);
    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
        w.body_ed.sync_from_note(note.id, &note.content);
        let brc = body_rect(w, cr.right, cr.bottom);
        let view_h = (brc.bottom - brc.top).max(1);
        let rl = body_layout(w, brc.right - brc.left);
        let max_s = rl.max_scroll(view_h);
        let (cy0, cy1) = rl.caret_y_span(w.body_ed.cursor);
        let mut sy_px = w.sc(w.scroll_y);
        if cy0 < sy_px { sy_px = cy0; }
        else if cy1 > sy_px + view_h { sy_px = cy1 - view_h; }
        w.scroll_y = ((sy_px as f32) / w.scale.max(0.5)).ceil() as i32;
        w.scroll_y = w.scroll_y.clamp(0, max_s);
    });
}

fn ime_anchor(s: &WinState, note: &StickyNote, w: i32, h: i32) -> POINT {
    match s.input_focus(note) {
        Focus::Title => {
            let tr = title_rect(s, w);
            let (disp, ch) = s.title_ed.display_with_preedit(&note.title);
            let cx = single_line_x(&disp, ui_face(), s.sc(12), 600, ch);
            POINT { x: (tr.left + cx).min(tr.right), y: tr.bottom }
        }
        Focus::Body => {
            let brc = body_rect(s, w, h);
            let rl = body_layout(s, brc.right - brc.left);
            let origin = (brc.left, brc.top - s.sc(s.scroll_y));
            if let Some(cr) = rl.caret_rect(s.body_ed.cursor, origin, brc, s.sc(2).max(1)) {
                POINT { x: cr.left, y: cr.bottom }
            } else {
                POINT { x: brc.left, y: brc.top }
            }
        }
        Focus::None => POINT { x: s.sc(16).min(w), y: body_top(s).min(h) },
    }
}

pub(super) unsafe fn ime_message(hw: HWND, id: u64, msg: u32, lp: LPARAM) -> LRESULT {
    match msg {
        WM_IME_STARTCOMPOSITION => {
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            let Some(note) = store::get(id) else { return 0 };
            let Some(pt) = WINS.with_borrow_mut(|m| {
                let w = m.get_mut(&id)?;
                let focus = w.input_focus(&note);
                if focus == Focus::None { return None; }
                w.body_ed.sync_from_note(note.id, &note.content);
                w.title_ed.preedit.clear();
                w.body_ed.preedit.clear();
                w.composing = Some(focus);
                Some(ime_anchor(w, &note, cr.right, cr.bottom))
            }) else { return 0 };
            let ctx = ImmGetContext(hw);
            if !ctx.is_null() {
                ImmSetCompositionWindow(ctx, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: pt, rcArea: RECT::default() });
                ImmReleaseContext(hw, ctx);
            }
            0
        }
        WM_IME_COMPOSITION => {
            let ctx = ImmGetContext(hw);
            if !ctx.is_null() {
                let flags = lp as u32;
                let res = (flags & GCS_RESULTSTR != 0).then(|| read_ime(ctx, GCS_RESULTSTR)).flatten();
                let pre = if flags & (GCS_COMPSTR | GCS_CURSORPOS) != 0 { read_ime(ctx, GCS_COMPSTR).unwrap_or_default() } else { String::new() };
                ImmReleaseContext(hw, ctx);
                let Some(note) = store::get(id) else { return 0 };
                let Some(focus) = WINS.with_borrow_mut(|m| {
                    let w = m.get_mut(&id)?;
                    let cur_f = w.input_focus(&note);
                    if w.composing != Some(cur_f) { return None; }
                    match cur_f {
                        Focus::Title => w.title_ed.preedit = pre,
                        Focus::Body => w.body_ed.preedit = pre,
                        Focus::None => return None,
                    }
                    Some(cur_f)
                }) else { return 0 };
                if let Some(txt) = res.filter(|s| !s.is_empty()) {
                    match focus {
                        Focus::Title => {
                            let mut t = note.title;
                            if WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.title_ed.insert(&mut t, &txt, 80))) {
                                save_text(id, &t, &note.content);
                            }
                        }
                        Focus::Body => {
                            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.insert_text(&txt); });
                            save_body(id, true);
                        }
                        Focus::None => {}
                    }
                    unsafe { crate::fly::notes_changed(); }
                }
                adjust_scroll_to_caret(hw, id);
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        WM_IME_ENDCOMPOSITION => {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                w.title_ed.preedit.clear();
                w.body_ed.preedit.clear();
                w.composing = None;
            });
            InvalidateRect(hw, null(), 0);
            0
        }
        _ => 0,
    }
}

unsafe fn read_ime(ctx: HIMC, kind: IME_COMPOSITION_STRING) -> Option<String> {
    let bytes = ImmGetCompositionStringW(ctx, kind, null_mut(), 0);
    if bytes < 0 || bytes % 2 != 0 { return None; }
    if bytes == 0 { return Some(String::new()); }
    let mut buf = vec![0u16; bytes as usize / 2];
    let n = ImmGetCompositionStringW(ctx, kind, buf.as_mut_ptr().cast(), bytes as u32);
    if n < 0 || n > bytes || n % 2 != 0 { return None; }
    Some(String::from_utf16_lossy(&buf[..n as usize / 2]))
}

pub(super) fn save_text(id: u64, title: &str, content: &str) -> bool {
    let ok = store::update_text(id, title, content);
    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.too_long = !ok; });
    ok
}

pub(super) fn save_body(id: u64, push_undo: bool) -> bool {
    let Some(note) = store::get(id) else { return false };
    let Some(ser) = WINS.with_borrow_mut(|m| m.get_mut(&id).map(|w| w.body_ed.commit_and_serialize(push_undo))) else {
        return false;
    };
    if !save_text(id, &note.title, &ser) {
        WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
            w.body_ed.source.clone_from(&note.content);
            w.body_ed.revert_to_source();
        });
        return false;
    }
    unsafe { crate::fly::notes_changed(); }
    true
}

pub(super) unsafe fn copy_smart(hw: HWND, id: u64, focus: Focus) -> bool {
    let Some(note) = store::get(id) else { return false };
    let sel = WINS.with_borrow(|m| {
        let w = m.get(&id)?;
        match focus {
            Focus::Title => w.title_ed.copy_selected(&note.title),
            Focus::Body => w.body_ed.copy_selection(),
            Focus::None => None,
        }
    });
    let text = sel.unwrap_or_else(|| full_copy_text(&note));
    crate::shared::set_clip_text(hw, &text)
}

pub(super) unsafe fn cut_active(hw: HWND, id: u64, focus: Focus) {
    let Some(note) = store::get(id) else { return };
    match focus {
        Focus::Title => {
            let mut t = note.title;
            let cut = WINS.with_borrow_mut(|m| m.get_mut(&id).and_then(|w| w.title_ed.cut_selected(&mut t)));
            if let Some(txt) = cut && crate::shared::set_clip_text(hw, &txt) {
                save_text(id, &t, &note.content);
                unsafe { crate::fly::notes_changed(); }
            }
        }
        Focus::Body => {
            let cut = WINS.with_borrow_mut(|m| m.get_mut(&id).and_then(|w| w.body_ed.cut_selection()));
            if let Some(txt) = cut && crate::shared::set_clip_text(hw, &txt) {
                save_body(id, true);
            }
        }
        Focus::None => {}
    }
}

pub(super) unsafe fn paste_active(hw: HWND, id: u64, focus: Focus) {
    let Some(note) = store::get(id) else { return };
    if focus == Focus::None || (note.folded && focus != Focus::Title) { return; }
    match notes::read_paste(hw) {
        Some(notes::Paste::Text(text)) => match focus {
            Focus::Title => {
                let mut t = note.title;
                if WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.title_ed.insert(&mut t, &text, 80))) {
                    save_text(id, &t, &note.content);
                    unsafe { crate::fly::notes_changed(); }
                }
            }
            Focus::Body => {
                WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.paste_text(&text); });
                save_body(id, true);
            }
            Focus::None => {}
        },
        Some(notes::Paste::TooLong) => WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.too_long = true; }),
        None => {}
    }
}

pub(super) unsafe fn handle_key_down(hw: HWND, id: u64, wp: usize) -> bool {
    let vk = wp as u16;
    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
    let shift = GetKeyState(VK_SHIFT as i32) < 0;
    let Some(note) = store::get(id) else { return false };
    let focus = WINS.with_borrow(|m| m.get(&id).map_or(Focus::None, |w| w.input_focus(&note)));
    if focus == Focus::None { return false; }

    if ctrl {
        let mut fmt_bit = None;
        match vk as u8 {
            b'B' if focus == Focus::Body => fmt_bit = Some(mark::BOLD),
            b'I' if focus == Focus::Body => fmt_bit = Some(mark::ITALIC),
            b'U' if focus == Focus::Body => fmt_bit = Some(mark::UNDERLINE),
            b'S' if shift && focus == Focus::Body => fmt_bit = Some(mark::STRIKE),
            b'H' if shift && focus == Focus::Body => fmt_bit = Some(mark::HIGHLIGHT),
            b'E' if focus == Focus::Body => fmt_bit = Some(mark::CODE),
            b'Y' if focus == Focus::Body => {
                if WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.body_ed.redo())) {
                    save_body(id, false);
                    adjust_scroll_to_caret(hw, id);
                    InvalidateRect(hw, null(), 0);
                }
                return true;
            }
            b'Z' if shift && focus == Focus::Body => {
                if WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.body_ed.redo())) {
                    save_body(id, false);
                    adjust_scroll_to_caret(hw, id);
                    InvalidateRect(hw, null(), 0);
                }
                return true;
            }
            b'Z' if focus == Focus::Body => {
                if WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.body_ed.undo())) {
                    save_body(id, false);
                    adjust_scroll_to_caret(hw, id);
                    InvalidateRect(hw, null(), 0);
                }
                return true;
            }
            b'A' => {
                WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                    match focus {
                        Focus::Title => w.title_ed.select_all(&note.title),
                        Focus::Body => w.body_ed.select_all(),
                        Focus::None => {}
                    }
                });
                InvalidateRect(hw, null(), 0);
                return true;
            }
            _ => {}
        }
        if let Some(bit) = fmt_bit {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.toggle_mark(bit); });
            save_body(id, true);
            InvalidateRect(hw, null(), 0);
            return true;
        }
    }

    match vk {
        VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
            let delta = if vk == VK_LEFT { -1 } else { 1 };
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                match focus {
                    Focus::Title => match vk {
                        VK_LEFT | VK_RIGHT => w.title_ed.move_cursor(&note.title, delta, ctrl, shift),
                        VK_HOME => w.title_ed.move_edge(&note.title, false, shift),
                        _ => w.title_ed.move_edge(&note.title, true, shift),
                    },
                    Focus::Body => match vk {
                        VK_LEFT | VK_RIGHT => w.body_ed.move_horizontal(delta, ctrl, shift),
                        VK_HOME => w.body_ed.move_line_edge(false, shift),
                        _ => w.body_ed.move_line_edge(true, shift),
                    },
                    Focus::None => {}
                }
            });
            if focus == Focus::Body { adjust_scroll_to_caret(hw, id); }
            InvalidateRect(hw, null(), 0);
            true
        }
        VK_UP | VK_DOWN if focus == Focus::Body => {
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            let dir = if vk == VK_UP { -1 } else { 1 };
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                let brc = body_rect(w, cr.right, cr.bottom);
                let rl = body_layout(w, brc.right - brc.left);
                let mut pref = w.body_ed.preferred_x;
                let next = rl.move_vertical(w.body_ed.cursor, dir, &mut pref);
                w.body_ed.set_caret(next, shift);
                w.body_ed.preferred_x = pref;
            });
            adjust_scroll_to_caret(hw, id);
            InvalidateRect(hw, null(), 0);
            true
        }
        VK_DELETE => {
            match focus {
                Focus::Title => {
                    let mut t = note.title;
                    if WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.title_ed.delete_forward(&mut t, ctrl))) {
                        save_text(id, &t, &note.content);
                        unsafe { crate::fly::notes_changed(); }
                    }
                }
                Focus::Body => {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.delete_forward(ctrl); });
                    save_body(id, true);
                    adjust_scroll_to_caret(hw, id);
                }
                Focus::None => return false,
            }
            InvalidateRect(hw, null(), 0);
            true
        }
        _ => false,
    }
}

pub(super) unsafe fn handle_char(hw: HWND, id: u64, focus: Focus, c: u32) {
    if matches!(c, 1 | 2 | 5 | 9 | 21 | 25 | 27) { return; }
    if c == 3 {
        let _ = copy_smart(hw, id, focus);
        return;
    }
    if c == 24 {
        cut_active(hw, id, focus);
        return;
    }
    if c == 26 {
        if focus == Focus::Body {
            if WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.body_ed.undo())) {
                save_body(id, false);
                adjust_scroll_to_caret(hw, id);
            }
        } else if store::undo_delete().is_some() {
            unsafe { crate::fly::notes_changed(); }
        }
        return;
    }
    if c == 22 {
        paste_active(hw, id, focus);
        if focus == Focus::Body { adjust_scroll_to_caret(hw, id); }
        return;
    }
    let Some(note) = store::get(id) else { return };
    if focus == Focus::None || (note.folded && focus != Focus::Title) { return; }
    match focus {
        Focus::Title => {
            let mut t = note.title;
            let changed = match c {
                8 => WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.title_ed.backspace(&mut t, false))),
                127 => WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.title_ed.backspace(&mut t, true))),
                13 => {
                    if !note.folded {
                        WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.set_focus(Focus::Body); });
                        adjust_scroll_to_caret(hw, id);
                    }
                    return;
                }
                v if v >= 32 => char::from_u32(v).is_some_and(|ch| WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.title_ed.insert(&mut t, &ch.to_string(), 80)))),
                _ => return,
            };
            if changed {
                save_text(id, &t, &note.content);
                unsafe { crate::fly::notes_changed(); }
            }
        }
        Focus::Body => {
            match c {
                8 => WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.backspace(false); }),
                127 => WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.backspace(true); }),
                13 => WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.enter(); }),
                v if v >= 32 => if let Some(ch) = char::from_u32(v) {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.insert_text(&ch.to_string()); });
                },
                _ => return,
            }
            save_body(id, true);
            adjust_scroll_to_caret(hw, id);
        }
        Focus::None => {}
    }
}
