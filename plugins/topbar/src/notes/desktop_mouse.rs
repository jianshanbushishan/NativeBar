//! Mouse button, hover, drag-selection, context menu, and popover handling for desktop Sticky Notes.
#![allow(unsafe_op_in_unsafe_fn)]

use super::{
    DragKind, Focus, Hit, PALETTE_H, TIMER_COPIED, WINS,
    clamp_to_workarea, desktop_input::{
        adjust_scroll_to_caret, body_layout, body_rect, copy_smart, cut_active, drag_crossed,
        foot_help_rect, help_card_for, hit_test, paste_active, popover_for, save_body, title_rect,
    },
    set_palette_open, toggle_fold,
};
use crate::notes::{
    rich_view::{BodyHit, CtxAct, EditorCtxMenu, PopAct, hit_selection_popover, line_editor_hit},
    store,
};
use std::{mem::zeroed, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::InvalidateRect,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

pub(super) unsafe fn on_mouse_move(hw: HWND, id: u64, x: i32, y: i32, cr: RECT) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hw,
        dwHoverTime: 0,
    };
    TrackMouseEvent(&mut tme);

    if WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.help_open)) {
        let hit_kind = WINS.with_borrow(|m| {
            let w = m.get(&id)?;
            let hrc = foot_help_rect(w, cr.right, cr.bottom);
            if x >= hrc.left && x < hrc.right && y >= hrc.top && y < hrc.bottom {
                return Some(true); // close via toggle
            }
            let card = help_card_for(w, cr.right, cr.bottom).frame;
            if x >= card.left && x < card.right && y >= card.top && y < card.bottom {
                return Some(false); // absorb inside card
            }
            None
        });
        if hit_kind != Some(false) {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.help_open = false; });
            InvalidateRect(hw, null(), 0);
        }
        return;
    }

    if WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.ctx_menu.is_some())) {
        let (hov, changed) = WINS.with_borrow_mut(|m| {
            let Some(w) = m.get_mut(&id) else { return (None, false) };
            let h = w.ctx_menu.as_ref().and_then(|cm| cm.hit(x, y));
            let ch = w.ctx_hover != h;
            w.ctx_hover = h;
            (h, ch)
        });
        SetCursor(LoadCursorW(null_mut(), if hov.is_some() { IDC_HAND } else { IDC_ARROW }));
        if changed { InvalidateRect(hw, null(), 0); }
        return;
    }

    let drag = WINS.with_borrow(|m| m.get(&id).map(|w| w.drag)).unwrap_or(DragKind::None);
    match drag {
        DragKind::Header { start_cur, start_win, mut moved, allow_title_focus } => {
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            let s = WINS.with_borrow(|m| m.get(&id).map_or(1.0, |w| w.scale));
            if !moved && drag_crossed(start_cur, (pt.x, pt.y), (4.0 * s).round() as i32) {
                moved = true;
                WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                    w.drag = DragKind::Header { start_cur, start_win, moved: true, allow_title_focus };
                });
            }
            if moved {
                let mut wr: RECT = zeroed();
                GetWindowRect(hw, &mut wr);
                let (nx, ny) = clamp_to_workarea(start_win.0 + pt.x - start_cur.0, start_win.1 + pt.y - start_cur.1, wr.right - wr.left, wr.bottom - wr.top);
                SetWindowPos(hw, null_mut(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        DragKind::Resize { start_cur, start_size } => {
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            let s = WINS.with_borrow(|m| m.get(&id).map(|w| w.scale)).unwrap_or(1.0);
            let nw = (start_size.0 + (((pt.x - start_cur.0) as f32) / s.max(0.5)).round() as i32).clamp(super::MIN_W, super::MAX_W);
            let nh = (start_size.1 + (((pt.y - start_cur.1) as f32) / s.max(0.5)).round() as i32).clamp(super::MIN_H, super::MAX_H);
            let open_pal = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
            let pw = ((nw as f32) * s).round() as i32;
            let ph = (((nh + if open_pal { PALETTE_H } else { 0 }) as f32) * s).round() as i32;
            let mut wr: RECT = zeroed();
            GetWindowRect(hw, &mut wr);
            SetWindowPos(hw, null_mut(), wr.left, wr.top, pw, ph, SWP_NOZORDER | SWP_NOACTIVATE);
            super::apply_frame(hw, store::get(id).map_or(0, |n| n.color));
            InvalidateRect(hw, null(), 0);
        }
        DragKind::SelectTitle => if let Some(note) = store::get(id) {
            let changed = WINS.with_borrow_mut(|m| {
                let Some(w) = m.get_mut(&id) else { return false };
                let tr = title_rect(w, cr.right);
                let prev = w.title_ed.cursor;
                let ch = line_editor_hit(&w.title_ed, &note.title, w.sc(12), 600, tr, w.focus == Focus::Title, w.scale, x);
                w.title_ed.drag_to(&note.title, ch);
                w.title_ed.cursor != prev
            });
            SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
            if changed { InvalidateRect(hw, null(), 0); }
        },
        DragKind::SelectBody => if let Some(note) = store::get(id) && !note.folded {
            let changed = WINS.with_borrow_mut(|m| {
                let Some(w) = m.get_mut(&id) else { return false };
                w.body_ed.sync_from_note(note.id, &note.content);
                let brc = body_rect(w, cr.right, cr.bottom);
                let rl = body_layout(w, brc.right - brc.left);
                let prev_sy = w.scroll_y;
                if y < brc.top + w.sc(6) || y > brc.bottom - w.sc(6) {
                    let d = if y < brc.top + w.sc(6) { -10 } else { 10 };
                    let max_s = rl.max_scroll((brc.bottom - brc.top).max(1));
                    w.scroll_y = (w.scroll_y + d).clamp(0, max_s);
                }
                let prev_cur = w.body_ed.cursor;
                let flat = match rl.hit_test((x - brc.left).max(0), (y - brc.top + w.sc(w.scroll_y)).max(0)) {
                    BodyHit::Char(f) => f,
                    BodyHit::Checkbox(bi) => rl.blocks.get(bi).map_or(0, |b| b.flat_start),
                };
                w.body_ed.drag_to(flat);
                w.body_ed.cursor != prev_cur || w.scroll_y != prev_sy
            });
            SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
            if changed { InvalidateRect(hw, null(), 0); }
        },
        DragKind::None => if let Some(note) = store::get(id) {
            let (pop_hov, changed_pop, hit, changed, cur_chk) = WINS.with_borrow_mut(|m| {
                let Some(w) = m.get_mut(&id) else { return (None, false, Hit::None, false, false) };
                let h = hit_test(w, &note, cr.right, cr.bottom, x, y);
                let need_pop = !note.folded && w.focus == Focus::Body && !w.body_ed.dragging && w.body_ed.has_sel() && w.ctx_menu.is_none();
                let need_chk = !note.folded && h == Hit::Body;
                let rl = (need_pop || need_chk).then(|| {
                    let brc = body_rect(w, cr.right, cr.bottom);
                    (brc, body_layout(w, brc.right - brc.left))
                });
                let hov = rl.as_ref().filter(|_| need_pop).and_then(|(_, l)| popover_for(w, l, cr.right, cr.bottom)).and_then(|p| hit_selection_popover(&p, x, y));
                let ch_pop = w.pop_hover != hov;
                w.pop_hover = hov;
                if hov.is_some() {
                    return (hov, ch_pop, h, false, false);
                }
                let is_chk = rl.as_ref().filter(|_| need_chk).is_some_and(|(brc, l)| {
                    matches!(l.hit_test(x - brc.left, y - brc.top + w.sc(w.scroll_y)), BodyHit::Checkbox(_))
                });
                let ch = w.hover != h;
                w.hover = h;
                (None, ch_pop, h, ch, is_chk)
            });
            if changed_pop || changed { InvalidateRect(hw, null(), 0); }
            let cur = if pop_hov.is_some() {
                IDC_HAND
            } else {
                match hit {
                    Hit::Resize => IDC_SIZENWSE,
                    Hit::Body if cur_chk => IDC_HAND,
                    Hit::Body => IDC_IBEAM,
                    Hit::Title | Hit::HeaderDrag => IDC_SIZEALL,
                    _ => IDC_HAND,
                }
            };
            SetCursor(LoadCursorW(null_mut(), cur));
        },
    }
}

pub(super) unsafe fn on_rbutton_up(hw: HWND, id: u64, x: i32, y: i32, cr: RECT) {
    let Some(note) = store::get(id) else { return };
    if note.folded { return; }
    let opened = WINS.with_borrow_mut(|m| {
        let Some(w) = m.get_mut(&id) else { return false };
        let brc = body_rect(w, cr.right, cr.bottom);
        let trc = title_rect(w, cr.right);
        let target = if y >= brc.top && y < brc.bottom && x >= brc.left && x < brc.right {
            Focus::Body
        } else if y >= trc.top && y < trc.bottom && x >= trc.left && x < trc.right {
            Focus::Title
        } else {
            return false;
        };
        w.body_ed.sync_from_note(note.id, &note.content);
        w.focus = target;
        let (has_sel, sel_len) = match target {
            Focus::Title => {
                let (lo, hi) = w.title_ed.sel_range(&note.title);
                (lo < hi, hi - lo)
            }
            Focus::Body => (w.body_ed.has_sel(), w.body_ed.selected_len()),
            Focus::None => (false, 0),
        };
        w.ctx_menu = Some(EditorCtxMenu::open((x, y), cr, has_sel, sel_len, target == Focus::Body, w.scale));
        w.ctx_hover = None;
        w.ctx_for_focus = target;
        true
    });
    if opened {
        SetForegroundWindow(hw);
        SetFocus(hw);
        InvalidateRect(hw, null(), 0);
    }
}

pub(super) unsafe fn on_lbutton_dblclk(hw: HWND, id: u64, x: i32, y: i32, cr: RECT) {
    let Some(note) = store::get(id) else { return };
    let hit = WINS.with_borrow(|m| m.get(&id).map_or(Hit::None, |w| hit_test(w, &note, cr.right, cr.bottom, x, y)));
    if hit == Hit::Title && WINS.with_borrow_mut(|m| {
        let Some(w) = m.get_mut(&id) else { return false };
        if w.focus != Focus::Title { return false; }
        let tr = title_rect(w, cr.right);
        let ch = line_editor_hit(&w.title_ed, &note.title, w.sc(12), 600, tr, true, w.scale, x);
        w.title_ed.on_click(&note.title, ch, crate::now_ms(), (x, y), GetDoubleClickTime());
        true
    }) {
        InvalidateRect(hw, null(), 0);
    } else if matches!(hit, Hit::HeaderDrag | Hit::Title) {
        toggle_fold(&note);
    } else if hit == Hit::Body && !note.folded {
        WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
            w.body_ed.sync_from_note(note.id, &note.content);
            let brc = body_rect(w, cr.right, cr.bottom);
            let rl = body_layout(w, brc.right - brc.left);
            if let BodyHit::Char(flat) = rl.hit_test(x - brc.left, y - brc.top + w.sc(w.scroll_y)) {
                w.focus = Focus::Body;
                w.body_ed.on_click(flat, crate::now_ms(), (x, y), GetDoubleClickTime());
            }
        });
        InvalidateRect(hw, null(), 0);
    }
}

pub(super) unsafe fn on_lbutton_down(hw: HWND, id: u64, x: i32, y: i32, cr: RECT) {
    SetForegroundWindow(hw);
    SetFocus(hw);
    let Some(note) = store::get(id) else { return };

    if WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.help_open)) {
        let hit_kind = WINS.with_borrow(|m| {
            let w = m.get(&id)?;
            let hrc = foot_help_rect(w, cr.right, cr.bottom);
            if x >= hrc.left && x < hrc.right && y >= hrc.top && y < hrc.bottom {
                return Some(true); // close via toggle
            }
            let card = help_card_for(w, cr.right, cr.bottom).frame;
            if x >= card.left && x < card.right && y >= card.top && y < card.bottom {
                return Some(false); // absorb inside card
            }
            None
        });
        if hit_kind != Some(false) {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.help_open = false; });
            InvalidateRect(hw, null(), 0);
        }
        return;
    }

    if WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.ctx_menu.is_some())) {
        let act = WINS.with_borrow_mut(|m| {
            let w = m.get_mut(&id)?;
            let a = w.ctx_menu.as_ref().and_then(|cm| cm.hit(x, y));
            let f = w.ctx_for_focus;
            w.ctx_menu = None;
            w.ctx_hover = None;
            a.map(|act| (act, f))
        });
        if let Some((a, f)) = act {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.focus = f; });
            match a {
                CtxAct::Cut => cut_active(hw, id, f),
                CtxAct::Copy => if copy_smart(hw, id, f) {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.copied = true; });
                    SetTimer(hw, TIMER_COPIED, 1500, None);
                },
                CtxAct::Paste => paste_active(hw, id, f),
                CtxAct::SelectAll => WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                    match f {
                        Focus::Title => w.title_ed.select_all(&note.title),
                        Focus::Body => w.body_ed.select_all(),
                        Focus::None => {}
                    }
                }),
                CtxAct::ClearFmt => {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.clear_formatting(); });
                    save_body(id, true);
                }
            }
            adjust_scroll_to_caret(hw, id);
        }
        InvalidateRect(hw, null(), 0);
        return;
    }

    let pop_act = WINS.with_borrow(|m| {
        let w = m.get(&id)?;
        if note.folded || w.focus != Focus::Body || w.body_ed.dragging || !w.body_ed.has_sel() || w.ctx_menu.is_some() {
            return None;
        }
        let brc = body_rect(w, cr.right, cr.bottom);
        let rl = body_layout(w, brc.right - brc.left);
        popover_for(w, &rl, cr.right, cr.bottom).and_then(|p| hit_selection_popover(&p, x, y))
    });
    if let Some(act) = pop_act {
        match act {
            PopAct::Mark(bit) => {
                let changed = WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.body_ed.toggle_mark(bit)));
                if changed { save_body(id, true); }
            }
            PopAct::ClearFmt => {
                let changed = WINS.with_borrow_mut(|m| m.get_mut(&id).is_some_and(|w| w.body_ed.clear_formatting()));
                if changed { save_body(id, true); }
            }
        }
        InvalidateRect(hw, null(), 0);
        return;
    }

    let hit = WINS.with_borrow(|m| m.get(&id).map_or(Hit::None, |w| hit_test(w, &note, cr.right, cr.bottom, x, y)));
    match hit {
        Hit::New => if store::create(true).is_some() { crate::fly::notes_changed(); },
        Hit::Title | Hit::HeaderDrag => {
            let title_sel = hit == Hit::Title && WINS.with_borrow_mut(|m| {
                let Some(w) = m.get_mut(&id) else { return false };
                if w.focus != Focus::Title { return false; }
                let tr = title_rect(w, cr.right);
                let ch = line_editor_hit(&w.title_ed, &note.title, w.sc(12), 600, tr, true, w.scale, x);
                w.title_ed.on_click(&note.title, ch, crate::now_ms(), (x, y), GetDoubleClickTime());
                w.drag = if w.title_ed.dragging { DragKind::SelectTitle } else { DragKind::None };
                true
            });
            if title_sel {
                if WINS.with_borrow(|m| m.get(&id).is_some_and(|w| matches!(w.drag, DragKind::SelectTitle))) {
                    SetCapture(hw);
                }
                InvalidateRect(hw, null(), 0);
            } else {
                let (mut pt, mut wr): (POINT, RECT) = (zeroed(), zeroed());
                GetCursorPos(&mut pt);
                GetWindowRect(hw, &mut wr);
                let allow_title_focus = hit == Hit::Title;
                WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                    w.drag = DragKind::Header { start_cur: (pt.x, pt.y), start_win: (wr.left, wr.top), moved: false, allow_title_focus };
                });
                SetCapture(hw);
            }
        }
        Hit::ColorBtn => {
            let cur = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
            set_palette_open(hw, id, !cur);
        }
        Hit::ColorSwatch(c) => {
            store::set_color(id, c);
            set_palette_open(hw, id, false);
            crate::fly::notes_changed();
        }
        Hit::PinTop => { store::set_always_on_top(id, !note.always_on_top); }
        Hit::Fold => toggle_fold(&note),
        Hit::Tuck => {
            store::set_pinned(id, false);
            crate::fly::notes_changed();
            crate::notes_bar_repaint();
        }
        Hit::Body => {
            let (toggled, started_drag) = WINS.with_borrow_mut(|m| {
                let Some(w) = m.get_mut(&id) else { return (false, false) };
                w.body_ed.sync_from_note(note.id, &note.content);
                let brc = body_rect(w, cr.right, cr.bottom);
                let rl = body_layout(w, brc.right - brc.left);
                match rl.hit_test(x - brc.left, y - brc.top + w.sc(w.scroll_y)) {
                    BodyHit::Checkbox(bi) => (w.body_ed.toggle_check(bi), false),
                    BodyHit::Char(flat) => {
                        w.set_focus(Focus::Body);
                        w.body_ed.on_click(flat, crate::now_ms(), (x, y), GetDoubleClickTime());
                        w.drag = if w.body_ed.dragging { DragKind::SelectBody } else { DragKind::None };
                        (false, w.body_ed.dragging)
                    }
                }
            });
            if toggled {
                save_body(id, true);
            } else if started_drag {
                SetCapture(hw);
            }
            InvalidateRect(hw, null(), 0);
        }
        Hit::Help => {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                w.help_open = !w.help_open;
                w.ctx_menu = None;
            });
            InvalidateRect(hw, null(), 0);
        }
        Hit::Copy => {
            let f = WINS.with_borrow(|m| m.get(&id).map_or(Focus::Body, |w| w.focus));
            if copy_smart(hw, id, f) {
                WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.copied = true; });
                SetTimer(hw, TIMER_COPIED, 1500, None);
                InvalidateRect(hw, null(), 0);
            }
        }
        Hit::Delete => {
            let _ = store::delete(id);
            crate::fly::notes_changed();
            crate::notes_bar_repaint();
        }
        Hit::Resize => {
            let mut pt: POINT = zeroed();
            GetCursorPos(&mut pt);
            let mut wr: RECT = zeroed();
            GetWindowRect(hw, &mut wr);
            let s = WINS.with_borrow(|m| m.get(&id).map(|w| w.scale)).unwrap_or(1.0);
            let open_pal = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
            let lw = (((wr.right - wr.left) as f32) / s.max(0.5)).round() as i32;
            let lh = (((wr.bottom - wr.top) as f32) / s.max(0.5)).round() as i32 - if open_pal { PALETTE_H } else { 0 };
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.drag = DragKind::Resize { start_cur: (pt.x, pt.y), start_size: (lw, lh) }; });
            SetCapture(hw);
        }
        Hit::None => {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                w.set_focus(Focus::None);
            });
            InvalidateRect(hw, null(), 0);
        }
    }
}

pub(super) unsafe fn on_lbutton_up(hw: HWND, id: u64, msg: u32, lp: LPARAM) {
    let drag = WINS.with_borrow_mut(|m| m.get_mut(&id).map(|w| {
        w.body_ed.end_drag();
        w.title_ed.end_drag();
        std::mem::replace(&mut w.drag, DragKind::None)
    })).unwrap_or(DragKind::None);
    match drag {
        DragKind::Header { moved: false, allow_title_focus: true, .. } if msg == WM_LBUTTONUP => {
            ReleaseCapture();
            if let Some(note) = store::get(id) {
                let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
                let mut cr: RECT = zeroed();
                GetClientRect(hw, &mut cr);
                WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                    w.set_focus(Focus::Title);
                    let tr = title_rect(w, cr.right);
                    let ch = line_editor_hit(&w.title_ed, &note.title, w.sc(12), 600, tr, true, w.scale, x);
                    w.title_ed.on_click(&note.title, ch, crate::now_ms(), (x, y), GetDoubleClickTime());
                    w.title_ed.end_drag();
                });
            }
            InvalidateRect(hw, null(), 0);
        }
        DragKind::Header { moved: false, .. } | DragKind::SelectTitle | DragKind::SelectBody => {
            if msg == WM_LBUTTONUP { ReleaseCapture(); }
            InvalidateRect(hw, null(), 0);
        }
        DragKind::Header { moved: true, .. } | DragKind::Resize { .. } => {
            if msg == WM_LBUTTONUP { ReleaseCapture(); }
            let mut wr: RECT = zeroed();
            GetWindowRect(hw, &mut wr);
            let s = WINS.with_borrow(|m| m.get(&id).map(|w| w.scale)).unwrap_or(1.0);
            let open_pal = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
            let lw = (((wr.right - wr.left) as f32) / s.max(0.5)).round() as i32;
            let prev_h = store::get(id).map_or(store::DEFAULT_H, |n| n.h);
            let folded = store::get(id).is_some_and(|n| n.folded);
            let lh = if folded { prev_h } else {
                (((wr.bottom - wr.top) as f32) / s.max(0.5)).round() as i32 - if open_pal { PALETTE_H } else { 0 }
            };
            store::set_bounds_quiet(id, wr.left, wr.top, lw.clamp(super::MIN_W, super::MAX_W), lh.clamp(super::MIN_H, super::MAX_H));
        }
        DragKind::None => {}
    }
}
