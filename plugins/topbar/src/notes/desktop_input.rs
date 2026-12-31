//! Hit-testing, scroll bounds, IME anchoring, and text/checklist input helpers for desktop Sticky Notes.
#![allow(unsafe_op_in_unsafe_fn)]

use super::{
    ACCENT_H, CHECK_ROW_H, FOOT_H, Focus, HEAD_H, Hit, PALETTE_H, WINS, WinState, adjust_scroll,
};
use crate::notes::{PlainMetrics, StickyNote, full_copy_text, is_checklist, parse_checklist, serialize_checklist, store};
use std::{mem::zeroed, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::InvalidateRect,
    UI::{Input::Ime::*, WindowsAndMessaging::*},
};
use winrust_common::style::COLOR_PRESETS;

pub(super) fn drag_crossed(start: (i32, i32), cur: (i32, i32), threshold: i32) -> bool {
    (cur.0 - start.0).abs().max((cur.1 - start.1).abs()) > threshold
}

pub(super) fn body_focus_for_note(note: &StickyNote) -> Focus {
    if note.folded { return Focus::None; }
    if is_checklist(&note.content) {
        Focus::Check(parse_checklist(&note.content).len().saturating_sub(1))
    } else {
        Focus::Body
    }
}

pub(super) fn mode_toggle_focus(note: &StickyNote) -> Focus {
    if is_checklist(&note.content) {
        Focus::Check(0)
    } else {
        Focus::Body
    }
}

impl WinState {
    pub(super) fn set_focus(&mut self, next: Focus) {
        self.focus = next;
        self.preedit.clear();
        self.composing = None;
        self.first_surr = None;
    }

    pub(super) fn change_fold(&mut self) {
        self.color_open = false;
        self.set_focus(Focus::None);
        self.too_long = false;
    }

    pub(super) fn input_focus(&self, note: &StickyNote) -> Focus {
        if note.folded && self.focus != Focus::Title { Focus::None } else { self.focus }
    }

    pub(super) fn plain_text(&self, note: &StickyNote) -> String {
        let mut shown = note.content.clone();
        if self.focus == Focus::Body { shown.push_str(&self.preedit); }
        shown
    }

    pub(super) fn plain_metrics(&self, text: &str, w: i32) -> PlainMetrics {
        PlainMetrics::measure(text, w - 2 * self.sc(12), self.sc(12))
    }

    pub(super) fn adjust_scroll(&mut self, note: &StickyNote, w: i32, h: i32, follow: bool) {
        if note.folded { return; }
        let view = (h - body_top(self) - self.sc(FOOT_H)).max(1);
        let max = max_scroll_for_note(self, note, w, view);
        if follow {
            match self.focus {
                Focus::Body => self.scroll_y = max,
                Focus::Check(i) => {
                    let top = 6 + i as i32 * CHECK_ROW_H;
                    let visible = (view as f32 / self.scale.max(0.5)).floor() as i32;
                    self.scroll_y = self.scroll_y.min(top).max(top + CHECK_ROW_H - visible);
                }
                _ => {}
            }
        }
        self.scroll_y = self.scroll_y.clamp(0, max);
    }
}

pub(super) fn max_scroll_for_note(s: &WinState, note: &StickyNote, w: i32, view: i32) -> i32 {
    if is_checklist(&note.content) {
        let content = 6 + note.content.split('\n').count() as i32 * CHECK_ROW_H + 8;
        (content - (view as f32 / s.scale.max(0.5)).floor() as i32).max(0)
    } else {
        s.plain_metrics(&s.plain_text(note), w).max_scroll(view - s.sc(8) - s.sc(6), s.scale)
    }
}

pub(super) fn ime_anchor(s: &WinState, note: &StickyNote, w: i32, h: i32) -> POINT {
    let bt = body_top(s);
    let foot_top = h - s.sc(FOOT_H);
    match s.input_focus(note) {
        Focus::Title => POINT { x: s.sc(36).min(w), y: s.sc(ACCENT_H + HEAD_H).min(h) },
        Focus::Check(idx) => {
            let y = bt + s.sc(6 + (idx as i32 + 1) * CHECK_ROW_H - s.scroll_y);
            POINT { x: s.sc(36).min(w), y: y.clamp(bt, foot_top.max(bt)) }
        }
        Focus::Body => {
            let metrics = s.plain_metrics(&s.plain_text(note), w);
            let y = bt + s.sc(8) - s.sc(s.scroll_y) + metrics.height;
            POINT { x: s.sc(12) + metrics.x, y: y.clamp(bt, foot_top.max(bt)) }
        }
        Focus::None => POINT { x: s.sc(16).min(w), y: bt.min(h) },
    }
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

pub(super) fn body_top(s: &WinState) -> i32 {
    s.sc(ACCENT_H + HEAD_H + if s.color_open { PALETTE_H } else { 0 })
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
        let title_r = col_l - s.sc(4);
        if x >= s.sc(32) && x < title_r && y >= s.sc(ACCENT_H + 6) && y <= head_bot - s.sc(6) {
            return Hit::Title;
        }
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
        if x >= w - s.sc(42) && x < w - s.sc(18) { return Hit::Delete; }
        if x >= s.sc(8) && x < s.sc(58) { return Hit::ModeToggle; }
        if x >= s.sc(62) && x < s.sc(118) { return Hit::Copy; }
        return Hit::None;
    }
    if is_checklist(&note.content) {
        let items = parse_checklist(&note.content);
        for (i, _) in items.iter().enumerate() {
            let offset = 6 + i as i32 * CHECK_ROW_H - s.scroll_y;
            let t = body_top(s) + s.sc(offset);
            let b = body_top(s) + s.sc(offset + CHECK_ROW_H);
            if y >= t && y < b {
                if x < s.sc(32) { return Hit::CheckToggle(i); }
                return Hit::CheckText(i);
            }
        }
    }
    Hit::Body
}

fn pt_in(rc: RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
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
                w.preedit.clear();
                w.composing = Some(focus);
                w.adjust_scroll(&note, cr.right, cr.bottom, true);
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
                    if w.composing != Some(w.input_focus(&note)) { return None; }
                    w.preedit = pre;
                    Some(w.focus)
                }) else { return 0 };
                if let Some(txt) = res.filter(|s| !s.is_empty()) {
                    append_text(id, focus, &txt);
                }
                adjust_scroll(hw, id, true);
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        WM_IME_ENDCOMPOSITION => {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.preedit.clear(); w.composing = None; });
            adjust_scroll(hw, id, false);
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

fn save_text(id: u64, title: &str, content: &str) -> bool {
    let ok = store::update_text(id, title, content);
    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.too_long = !ok; });
    ok
}

unsafe fn append_text(id: u64, focus: Focus, text: &str) {
    let Some(note) = store::get(id) else { return };
    if focus == Focus::None || (note.folded && focus != Focus::Title) { return; }
    match focus {
        Focus::Title => {
            let mut t = note.title;
            t.extend(text.chars().filter(|c| !c.is_control()));
            save_text(id, &t, &note.content);
        }
        Focus::Body => {
            let mut c = note.content;
            c.push_str(text);
            save_text(id, &note.title, &c);
        }
        Focus::Check(idx) => {
            let mut items = parse_checklist(&note.content);
            if is_checklist(&note.content) && let Some(it) = items.get_mut(idx) {
                it.1.extend(text.chars().filter(|c| !c.is_control()));
                save_text(id, &note.title, &serialize_checklist(&items));
            }
        }
        Focus::None => {}
    }
    crate::fly::notes_changed();
}

pub(super) unsafe fn handle_char(hw: HWND, id: u64, focus: Focus, c: u32) {
    if c == 27 { return; }
    if c == 3 {
        if let Some(note) = store::get(id) {
            let _ = crate::shared::set_clip_text(hw, &full_copy_text(&note));
        }
        return;
    }
    if c == 26 {
        if store::undo_delete().is_some() { crate::fly::notes_changed(); }
        return;
    }
    let Some(note) = store::get(id) else { return };
    if focus == Focus::None || (note.folded && focus != Focus::Title) { return; }
    if c == 22 {
        match crate::notes::read_paste(hw) {
            Some(crate::notes::Paste::Text(text)) => append_text(id, focus, &text),
            Some(crate::notes::Paste::TooLong) => WINS.with_borrow_mut(|m| {
                if let Some(w) = m.get_mut(&id) { w.too_long = true; }
            }),
            None => {}
        }
        return;
    }
    match focus {
        Focus::Title => {
            let next_body = body_focus_for_note(&note);
            let mut t = note.title;
            match c {
                8 => { t.pop(); }
                127 => t.truncate(t.trim_end().rfind(' ').map_or(0, |i| i + 1)),
                13 => {
                    if note.folded { return; }
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.set_focus(next_body); });
                    return;
                }
                v if v >= 32 => { if let Some(ch) = char::from_u32(v) { t.push(ch); } }
                _ => return,
            }
            save_text(id, &t, &note.content);
        }
        Focus::Body => {
            let mut body = note.content;
            match c {
                8 => { body.pop(); }
                127 => body.truncate(body.trim_end().rfind([' ', '\n']).map_or(0, |i| i + 1)),
                13 => body.push('\n'),
                v if v >= 32 => { if let Some(ch) = char::from_u32(v) { body.push(ch); } }
                _ => return,
            }
            save_text(id, &note.title, &body);
        }
        Focus::Check(idx) => {
            let mut items = parse_checklist(&note.content);
            if idx >= items.len() || !is_checklist(&note.content) { return; }
            let mut next = idx;
            match c {
                8 => {
                    if items[idx].1.is_empty() && items.len() > 1 {
                        items.remove(idx);
                        next = idx.saturating_sub(1);
                    } else {
                        items[idx].1.pop();
                    }
                }
                127 => {
                    let item = &mut items[idx].1;
                    let cut = item.trim_end().rfind(' ').map_or(0, |i| i + 1);
                    item.truncate(cut);
                }
                13 => {
                    items.insert(idx + 1, (false, String::new()));
                    next = idx + 1;
                }
                v if v >= 32 => { if let Some(ch) = char::from_u32(v) { items[idx].1.push(ch); } }
                _ => return,
            }
            if save_text(id, &note.title, &serialize_checklist(&items)) && next != idx {
                WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.set_focus(Focus::Check(next)); });
            }
        }
        Focus::None => return,
    }
    crate::fly::notes_changed();
}
