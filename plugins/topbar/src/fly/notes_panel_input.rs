//! Taskbar Quick Notes flyout (`fly::Kind::Notes`) mouse, keyboard, clipboard, and IME handlers.
//! Keeps `notes_panel.rs` cohesive and well within ADR-0002 deep-module thresholds.
#![allow(unsafe_op_in_unsafe_fn)]

use super::{
    NotesEditLayout, NotesFocus, STATE, body_layout, compute_edit_layout,
    current_popover, focus, is_editing, pt_in, run_act, scroll_y, search_bar_rect,
    search_query, to_phys,
};
use crate::fly::{*, draw::inset};
use crate::notes::{
    self, StickyNote,
    doc::mark,
    full_copy_text,
    rich_view::{BodyHit, CtxAct, EditorCtxMenu, MdHelpCard, PopAct, hit_selection_popover, line_editor_hit},
};
use windows_sys::Win32::UI::Input::Ime::*;
use winrust_common::{dwrite::single_line_x, style::ui_face};

pub(super) fn set_toast(msg: String) {
    STATE.with_borrow_mut(|s| s.toast = Some((msg, unsafe { now_ms() })));
}

pub(super) fn save_text(id: u64, title: &str, content: &str) -> bool {
    let ok = notes::update_text(id, title, content);
    STATE.with_borrow_mut(|s| s.too_long = !ok);
    ok
}

pub(super) fn commit_body(id: u64, push_undo: bool) -> bool {
    let Some(note) = notes::get(id) else { return false };
    let serialized = STATE.with_borrow_mut(|s| s.body_ed.commit_and_serialize(push_undo));
    if !save_text(id, &note.title, &serialized) {
        STATE.with_borrow_mut(|s| {
            s.body_ed.source.clone_from(&note.content);
            s.body_ed.revert_to_source();
        });
        return false;
    }
    true
}

pub(super) unsafe fn copy_smart(hw: HWND, id: u64) {
    let Some(note) = notes::get(id) else { return };
    let (sel_txt, count) = STATE.with_borrow(|s| match s.focus {
        NotesFocus::Title => s.title_ed.copy_selected(&note.title).map(|t| (t.clone(), t.chars().count())).unzip(),
        NotesFocus::Search => s.search_ed.copy_selected(&s.search_query).map(|t| (t.clone(), t.chars().count())).unzip(),
        NotesFocus::Body => s.body_ed.copy_selection().map(|t| (t.clone(), t.chars().count())).unzip(),
        NotesFocus::None => (None, None),
    });
    if let (Some(txt), Some(n)) = (sel_txt, count) {
        if crate::shared::set_clip_text(hw, &txt) {
            STATE.with_borrow_mut(|s| s.copied = Some((id, now_ms())));
            set_toast(tf!("Скопировано: {n}", "Copied {n} chars", zh: "已复制选中（{n} 字）"));
        }
    } else if crate::shared::set_clip_text(hw, &full_copy_text(&note)) {
        STATE.with_borrow_mut(|s| s.copied = Some((id, now_ms())));
        set_toast(t!("Заметка скопирована", "Copied note", zh: "已复制全文").to_string());
    }
}

unsafe fn cut_active(hw: HWND, id: Option<u64>) {
    match focus() {
        NotesFocus::Title => if let Some(id) = id && let Some(note) = notes::get(id) {
            let mut t = note.title;
            let cut = STATE.with_borrow_mut(|s| s.title_ed.cut_selected(&mut t));
            if let Some(txt) = cut && crate::shared::set_clip_text(hw, &txt) {
                save_text(id, &t, &note.content);
                let n = txt.chars().count();
                set_toast(tf!("Вырезано: {n}", "Cut {n}", zh: "已剪切 {n} 字"));
            }
        },
        NotesFocus::Search => {
            let cut = STATE.with_borrow_mut(|s| {
                let mut q = s.search_query.clone();
                let out = s.search_ed.cut_selected(&mut q);
                s.search_query = q;
                out
            });
            if let Some(txt) = cut {
                let _ = crate::shared::set_clip_text(hw, &txt);
            }
        }
        NotesFocus::Body => if let Some(id) = id {
            let cut = STATE.with_borrow_mut(|s| s.body_ed.cut_selection());
            if let Some(txt) = cut && crate::shared::set_clip_text(hw, &txt) {
                commit_body(id, true);
                let n = txt.chars().count();
                set_toast(tf!("Вырезано: {n}", "Cut {n}", zh: "已剪切 {n} 字"));
            }
        },
        NotesFocus::None => {}
    }
}

unsafe fn paste_active(hw: HWND, id: Option<u64>) {
    match notes::read_paste(hw) {
        Some(notes::Paste::Text(text)) => match focus() {
            NotesFocus::Search => {
                STATE.with_borrow_mut(|s| {
                    let mut q = s.search_query.clone();
                    s.search_ed.insert(&mut q, &text, 60);
                    s.search_query = q;
                    s.scroll_y = 0;
                });
            }
            NotesFocus::Title => if let Some(id) = id && let Some(n) = notes::get(id) {
                let mut t = n.title;
                if STATE.with_borrow_mut(|s| s.title_ed.insert(&mut t, &text, 80)) {
                    save_text(id, &t, &n.content);
                }
            },
            NotesFocus::Body => if let Some(id) = id {
                STATE.with_borrow_mut(|s| s.body_ed.paste_text(&text));
                commit_body(id, true);
            },
            NotesFocus::None => {}
        },
        Some(notes::Paste::TooLong) => STATE.with_borrow_mut(|s| s.too_long = true),
        None => {}
    }
}

pub(super) fn adjust_scroll_to_caret(note: &StickyNote, el: &NotesEditLayout) {
    let rl = body_layout(note, el.body_rc);
    let view = to_phys(el.body_rc);
    let view_h = (view.bottom - view.top).max(1);
    let max_s = rl.max_scroll(view_h);
    let caret = STATE.with_borrow(|s| s.body_ed.cursor);
    let (cy0, cy1) = rl.caret_y_span(caret);
    STATE.with_borrow_mut(|s| {
        let sy_px = sc(s.scroll_y);
        let mut next_px = sy_px;
        if cy0 < sy_px {
            next_px = cy0;
        } else if cy1 > sy_px + view_h {
            next_px = cy1 - view_h;
        }
        let next_log = ((next_px as f32) / SCALE.get().max(0.5)).ceil() as i32;
        s.scroll_y = next_log.clamp(0, max_s);
    });
}

pub(in crate::fly) fn on_capture_changed() {
    STATE.with_borrow_mut(|s| {
        s.body_ed.end_drag();
        s.title_ed.end_drag();
        s.search_ed.end_drag();
    });
}

pub(in crate::fly) unsafe fn on_kill_focus(hw: HWND) {
    STATE.with_borrow_mut(|s| {
        s.focus = NotesFocus::None;
        s.body_ed.preedit.clear();
        s.title_ed.preedit.clear();
        s.search_ed.preedit.clear();
        s.body_ed.end_drag();
        s.title_ed.end_drag();
        s.search_ed.end_drag();
        s.help_open = false;
        s.ctx_menu = None;
        s.ctx_hover = None;
        s.pop_hover = None;
    });
    InvalidateRect(hw, null(), 0);
}

pub(in crate::fly) unsafe fn on_mouse(hw: HWND, msg: u32, _wp: WPARAM, x: i32, y: i32) -> bool {
    let Some(id) = is_editing() else {
        if msg == WM_LBUTTONDOWN || msg == WM_LBUTTONDBLCLK {
            if let Some(sb) = search_bar_rect() {
                let sbr = to_phys(sb);
                if pt_in(sbr, x, y) {
                    let text = search_query();
                    let disp = inset(sbr, sc(8));
                    let dragging = STATE.with_borrow_mut(|s| {
                        let was_f = s.focus == NotesFocus::Search;
                        let ch = line_editor_hit(&s.search_ed, &text, sc(12), 400, disp, was_f, SCALE.get(), x);
                        s.focus = NotesFocus::Search;
                        s.search_ed.on_click(&text, ch, now_ms(), (x, y), GetDoubleClickTime());
                        s.search_ed.dragging
                    });
                    if dragging { SetCapture(hw); }
                    InvalidateRect(hw, null(), 0);
                    return true;
                }
            }
        } else if msg == WM_MOUSEMOVE && STATE.with_borrow(|s| s.search_ed.dragging) {
            if let Some(sb) = search_bar_rect() {
                let disp = inset(to_phys(sb), sc(8));
                let text = search_query();
                let changed = STATE.with_borrow_mut(|s| {
                    let prev = s.search_ed.cursor;
                    let ch = line_editor_hit(&s.search_ed, &text, sc(12), 400, disp, true, SCALE.get(), x);
                    s.search_ed.drag_to(&text, ch);
                    s.search_ed.cursor != prev
                });
                if changed { InvalidateRect(hw, null(), 0); }
                return true;
            }
        } else if msg == WM_LBUTTONUP && STATE.with_borrow(|s| s.search_ed.dragging) {
            STATE.with_borrow_mut(|s| s.search_ed.end_drag());
            ReleaseCapture();
            return true;
        }
        return false;
    };
    let Some(note) = notes::get(id) else { return false };
    let el = compute_edit_layout(&note);
    let trc = to_phys(el.title_rc);
    let brc = to_phys(el.body_rc);

    if msg == WM_LBUTTONDOWN && STATE.with_borrow(|s| s.help_open) {
        let hbtn = to_phys(el.help_btn);
        if pt_in(hbtn, x, y) {
            return false;
        }
        let card = MdHelpCard::compute(
            (hbtn.left + (hbtn.right - hbtn.left) / 2, hbtn.bottom + sc(4)),
            r(0, 46, el.w, el.footer_top),
            false,
            SCALE.get(),
        );
        if pt_in(card.frame, x, y) {
            return true;
        }
        STATE.with_borrow_mut(|s| s.help_open = false);
        InvalidateRect(hw, null(), 0);
        return true;
    }

    if STATE.with_borrow(|s| s.ctx_menu.is_some()) {
        match msg {
            WM_MOUSEMOVE => {
                let (hov, changed) = STATE.with_borrow_mut(|s| {
                    let h = s.ctx_menu.as_ref().and_then(|m| m.hit(x, y));
                    let ch = s.ctx_hover != h;
                    s.ctx_hover = h;
                    (h, ch)
                });
                SetCursor(LoadCursorW(null_mut(), if hov.is_some() { IDC_HAND } else { IDC_ARROW }));
                if changed { InvalidateRect(hw, null(), 0); }
                return true;
            }
            WM_LBUTTONDOWN => {
                let act = STATE.with_borrow_mut(|s| {
                    let act = s.ctx_menu.as_ref().and_then(|m| m.hit(x, y));
                    let f = s.ctx_for_focus;
                    s.help_open = false;
        s.ctx_menu = None;
                    s.ctx_hover = None;
                    act.map(|a| (a, f))
                });
                if let Some((a, f)) = act {
                    STATE.with_borrow_mut(|s| s.focus = f);
                    match a {
                        CtxAct::Cut => cut_active(hw, Some(id)),
                        CtxAct::Copy => copy_smart(hw, id),
                        CtxAct::Paste => paste_active(hw, Some(id)),
                        CtxAct::SelectAll => {
                            STATE.with_borrow_mut(|s| match s.focus {
                                NotesFocus::Title => s.title_ed.select_all(&note.title),
                                NotesFocus::Body => s.body_ed.select_all(),
                                NotesFocus::Search => s.search_ed.select_all(&s.search_query),
                                NotesFocus::None => {}
                            });
                        }
                        CtxAct::ClearFmt => {
                            let changed = STATE.with_borrow_mut(|s| s.body_ed.clear_formatting());
                            if changed { commit_body(id, true); }
                        }
                    }
                    adjust_scroll_to_caret(&note, &el);
                }
                InvalidateRect(hw, null(), 0);
                return true;
            }
            _ => return true,
        }
    }

    let need_pop = STATE.with_borrow(|s| s.focus == NotesFocus::Body && !s.body_ed.dragging && s.body_ed.has_sel());
    let rl_opt = if need_pop || pt_in(brc, x, y) || STATE.with_borrow(|s| s.body_ed.dragging) {
        Some(body_layout(&note, el.body_rc))
    } else {
        None
    };
    let pop = rl_opt.as_ref().filter(|_| need_pop).and_then(|rl| current_popover(&note, &el, rl));
    if msg == WM_LBUTTONDOWN && let Some(ref p) = pop && let Some(act) = hit_selection_popover(p, x, y) {
        match act {
            PopAct::Mark(bit) => {
                let changed = STATE.with_borrow_mut(|s| s.body_ed.toggle_mark(bit));
                if changed { commit_body(id, true); }
            }
            PopAct::ClearFmt => {
                let changed = STATE.with_borrow_mut(|s| s.body_ed.clear_formatting());
                if changed { commit_body(id, true); }
            }
        }
        InvalidateRect(hw, null(), 0);
        return true;
    }

    match msg {
        WM_RBUTTONUP => {
            let target_focus = if pt_in(brc, x, y) { NotesFocus::Body } else if pt_in(trc, x, y) { NotesFocus::Title } else { return false };
            STATE.with_borrow_mut(|s| s.focus = target_focus);
            let (has_sel, sel_len) = STATE.with_borrow(|s| match target_focus {
                NotesFocus::Title => {
                    let (lo, hi) = s.title_ed.sel_range(&note.title);
                    (lo < hi, hi - lo)
                }
                NotesFocus::Body => (s.body_ed.has_sel(), s.body_ed.selected_len()),
                _ => (false, 0),
            });
            let menu = EditorCtxMenu::open((x, y), r(0, 0, el.w, el.h), has_sel, sel_len, target_focus == NotesFocus::Body, SCALE.get());
            STATE.with_borrow_mut(|s| {
                s.ctx_menu = Some(menu);
                s.ctx_hover = None;
                s.ctx_for_focus = target_focus;
            });
            InvalidateRect(hw, null(), 0);
            true
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if pt_in(trc, x, y) {
                notes::retry();
                let dragging = STATE.with_borrow_mut(|s| {
                    let was_f = s.focus == NotesFocus::Title;
                    let ch = line_editor_hit(&s.title_ed, &note.title, sc(14), 600, trc, was_f, SCALE.get(), x);
                    s.focus = NotesFocus::Title;
                    s.body_ed.preedit.clear();
                    s.title_ed.on_click(&note.title, ch, now_ms(), (x, y), GetDoubleClickTime());
                    s.title_ed.dragging
                });
                if dragging { SetCapture(hw); }
                InvalidateRect(hw, null(), 0);
                return true;
            }
            if pt_in(brc, x, y) && let Some(ref rl) = rl_opt {
                notes::retry();
                let sy = sc(scroll_y());
                match rl.hit_test(x - brc.left, y - brc.top + sy) {
                    BodyHit::Checkbox(bi) => {
                        let toggled = STATE.with_borrow_mut(|s| s.body_ed.toggle_check(bi));
                        if toggled {
                            commit_body(id, true);
                            repaint_bar();
                        }
                        InvalidateRect(hw, null(), 0);
                        return true;
                    }
                    BodyHit::Char(flat) => {
                        let dragging = STATE.with_borrow_mut(|s| {
                            s.focus = NotesFocus::Body;
                            s.title_ed.preedit.clear();
                            s.body_ed.preedit.clear();
                            s.body_ed.on_click(flat, now_ms(), (x, y), GetDoubleClickTime());
                            s.body_ed.dragging
                        });
                        if dragging { SetCapture(hw); }
                        InvalidateRect(hw, null(), 0);
                        return true;
                    }
                }
            }
            false
        }
        WM_MOUSEMOVE => {
            if STATE.with_borrow(|s| s.title_ed.dragging) {
                let changed = STATE.with_borrow_mut(|s| {
                    let prev = s.title_ed.cursor;
                    let ch = line_editor_hit(&s.title_ed, &note.title, sc(14), 600, trc, true, SCALE.get(), x);
                    s.title_ed.drag_to(&note.title, ch);
                    s.title_ed.cursor != prev
                });
                if changed { InvalidateRect(hw, null(), 0); }
                return true;
            }
            if STATE.with_borrow(|s| s.body_ed.dragging) && let Some(ref rl) = rl_opt {
                let prev_sy = scroll_y();
                if y < brc.top + sc(8) || y > brc.bottom - sc(8) {
                    let delta = if y < brc.top + sc(8) { -10 } else { 10 };
                    let max_s = rl.max_scroll((brc.bottom - brc.top).max(1));
                    STATE.with_borrow_mut(|s| s.scroll_y = (s.scroll_y + delta).clamp(0, max_s));
                }
                let sy = sc(scroll_y());
                let flat = match rl.hit_test((x - brc.left).max(0), (y - brc.top + sy).max(0)) {
                    BodyHit::Char(f) => f,
                    BodyHit::Checkbox(bi) => rl.blocks.get(bi).map_or(0, |b| b.flat_start),
                };
                let changed = STATE.with_borrow_mut(|s| {
                    let prev = s.body_ed.cursor;
                    s.body_ed.drag_to(flat);
                    s.body_ed.cursor != prev || s.scroll_y != prev_sy
                });
                SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
                if changed { InvalidateRect(hw, null(), 0); }
                return true;
            }
            let pop_hov = pop.as_ref().and_then(|p| hit_selection_popover(p, x, y));
            let old_hov = STATE.with_borrow_mut(|s| std::mem::replace(&mut s.pop_hover, pop_hov));
            if old_hov != pop_hov { InvalidateRect(hw, null(), 0); }
            if pop_hov.is_some() {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                return true;
            }
            if pt_in(trc, x, y) {
                SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
            } else if pt_in(brc, x, y) && let Some(ref rl) = rl_opt {
                let sy = sc(scroll_y());
                let cur = match rl.hit_test(x - brc.left, y - brc.top + sy) {
                    BodyHit::Checkbox(_) => IDC_HAND,
                    BodyHit::Char(_) => IDC_IBEAM,
                };
                SetCursor(LoadCursorW(null_mut(), cur));
            }
            false
        }
        WM_LBUTTONUP => {
            let was_drag = STATE.with_borrow_mut(|s| {
                let d = s.title_ed.dragging || s.body_ed.dragging;
                s.title_ed.end_drag();
                s.body_ed.end_drag();
                d
            });
            if was_drag || GetCapture() == hw {
                ReleaseCapture();
                if was_drag {
                    InvalidateRect(hw, null(), 0);
                    return true;
                }
            }
            false
        }
        _ => false,
    }
}

pub(in crate::fly) unsafe fn on_key_esc(hw: HWND) -> bool {
    let handled = STATE.with_borrow_mut(|s| {
        if s.help_open { s.help_open = false; true }
        else if s.ctx_menu.is_some() { s.ctx_menu = None; s.ctx_hover = None; true }
        else if s.body_ed.has_sel() { s.body_ed.set_caret(s.body_ed.cursor, false); true }
        else if s.focus != NotesFocus::None { s.focus = NotesFocus::None; s.body_ed.preedit.clear(); s.title_ed.preedit.clear(); s.search_ed.preedit.clear(); true }
        else if s.editing_id.is_some() { s.editing_id = None; s.scroll_y = 0; true }
        else if s.search_open { s.search_open = false; s.search_query.clear(); s.filter_color = None; true }
        else { false }
    });
    if handled { InvalidateRect(hw, null(), 0); }
    handled
}

pub(in crate::fly) unsafe fn on_key_down(hw: HWND, wp: usize) -> bool {
    let vk = wp as u16;
    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
    let shift = GetKeyState(VK_SHIFT as i32) < 0;
    let f = focus();
    let id_opt = is_editing();

    if ctrl {
        match vk as u8 {
            b'B' if f == NotesFocus::Body => { run_act(hw, Act::NotesFormat(mark::BOLD)); return true; }
            b'I' if f == NotesFocus::Body => { run_act(hw, Act::NotesFormat(mark::ITALIC)); return true; }
            b'U' if f == NotesFocus::Body => { run_act(hw, Act::NotesFormat(mark::UNDERLINE)); return true; }
            b'S' if shift && f == NotesFocus::Body => { run_act(hw, Act::NotesFormat(mark::STRIKE)); return true; }
            b'H' if shift && f == NotesFocus::Body => { run_act(hw, Act::NotesFormat(mark::HIGHLIGHT)); return true; }
            b'E' if f == NotesFocus::Body => { run_act(hw, Act::NotesFormat(mark::CODE)); return true; }
            b'Y' if f == NotesFocus::Body => { run_act(hw, Act::NotesRedoText); return true; }
            b'Z' if shift && f == NotesFocus::Body => { run_act(hw, Act::NotesRedoText); return true; }
            b'Z' if f == NotesFocus::Body => { run_act(hw, Act::NotesUndoText); return true; }
            b'A' if f != NotesFocus::None => {
                if let Some(id) = id_opt && let Some(n) = notes::get(id) {
                    STATE.with_borrow_mut(|s| match f {
                        NotesFocus::Title => s.title_ed.select_all(&n.title),
                        NotesFocus::Body => s.body_ed.select_all(),
                        NotesFocus::Search => s.search_ed.select_all(&s.search_query),
                        NotesFocus::None => {}
                    });
                } else if f == NotesFocus::Search {
                    STATE.with_borrow_mut(|s| s.search_ed.select_all(&s.search_query));
                }
                InvalidateRect(hw, null(), 0);
                return true;
            }
            _ => {}
        }
    }

    match vk {
        VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
            if f == NotesFocus::None { return false; }
            let delta = if vk == VK_LEFT { -1 } else { 1 };
            if f == NotesFocus::Search {
                STATE.with_borrow_mut(|s| match vk {
                    VK_LEFT | VK_RIGHT => s.search_ed.move_cursor(&s.search_query, delta, ctrl, shift),
                    VK_HOME => s.search_ed.move_edge(&s.search_query, false, shift),
                    _ => s.search_ed.move_edge(&s.search_query, true, shift),
                });
            } else if let Some(id) = id_opt && let Some(n) = notes::get(id) {
                if f == NotesFocus::Title {
                    STATE.with_borrow_mut(|s| match vk {
                        VK_LEFT | VK_RIGHT => s.title_ed.move_cursor(&n.title, delta, ctrl, shift),
                        VK_HOME => s.title_ed.move_edge(&n.title, false, shift),
                        _ => s.title_ed.move_edge(&n.title, true, shift),
                    });
                } else {
                    STATE.with_borrow_mut(|s| match vk {
                        VK_LEFT | VK_RIGHT => s.body_ed.move_horizontal(delta, ctrl, shift),
                        VK_HOME => s.body_ed.move_line_edge(false, shift),
                        _ => s.body_ed.move_line_edge(true, shift),
                    });
                    adjust_scroll_to_caret(&n, &compute_edit_layout(&n));
                }
            }
            InvalidateRect(hw, null(), 0);
            true
        }
        VK_UP | VK_DOWN if f == NotesFocus::Body => {
            if let Some(id) = id_opt && let Some(n) = notes::get(id) {
                let el = compute_edit_layout(&n);
                let rl = body_layout(&n, el.body_rc);
                let dir = if vk == VK_UP { -1 } else { 1 };
                STATE.with_borrow_mut(|s| {
                    let mut pref = s.body_ed.preferred_x;
                    let next = rl.move_vertical(s.body_ed.cursor, dir, &mut pref);
                    s.body_ed.set_caret(next, shift);
                    s.body_ed.preferred_x = pref;
                });
                adjust_scroll_to_caret(&n, &el);
                InvalidateRect(hw, null(), 0);
            }
            true
        }
        VK_DELETE => {
            if f == NotesFocus::Search {
                STATE.with_borrow_mut(|s| {
                    let mut q = s.search_query.clone();
                    s.search_ed.delete_forward(&mut q, ctrl);
                    s.search_query = q;
                });
            } else if let Some(id) = id_opt && let Some(n) = notes::get(id) {
                if f == NotesFocus::Title {
                    let mut t = n.title;
                    if STATE.with_borrow_mut(|s| s.title_ed.delete_forward(&mut t, ctrl)) {
                        save_text(id, &t, &n.content);
                    }
                } else if f == NotesFocus::Body {
                    STATE.with_borrow_mut(|s| s.body_ed.delete_forward(ctrl));
                    commit_body(id, true);
                    if let Some(nn) = notes::get(id) { adjust_scroll_to_caret(&nn, &compute_edit_layout(&nn)); }
                }
            } else {
                return false;
            }
            InvalidateRect(hw, null(), 0);
            true
        }
        _ => false,
    }
}

pub(in crate::fly) unsafe fn on_char(hw: HWND, c: u32) {
    let id_opt = is_editing();
    let f = focus();
    let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
    if matches!(c, 1 | 2 | 5 | 9 | 21 | 25) { return; }
    if c == 3 {
        if let Some(id) = id_opt { copy_smart(hw, id); }
        else if f == NotesFocus::Search {
            let txt = STATE.with_borrow(|s| s.search_ed.copy_selected(&s.search_query));
            if let Some(txt) = txt { let _ = crate::shared::set_clip_text(hw, &txt); }
        }
        InvalidateRect(hw, null(), 0);
        return;
    }
    if c == 24 {
        cut_active(hw, id_opt);
        InvalidateRect(hw, null(), 0);
        return;
    }
    if c == 14 { run_act(hw, Act::NotesNew); return; }
    if c == 26 {
        if f != NotesFocus::Body || id_opt.is_none() {
            run_act(hw, Act::NotesUndo);
        }
        return;
    }
    if c == 22 {
        if f == NotesFocus::None { return; }
        paste_active(hw, id_opt);
        if let Some(id) = id_opt && let Some(n) = notes::get(id) && f == NotesFocus::Body {
            adjust_scroll_to_caret(&n, &compute_edit_layout(&n));
        }
        InvalidateRect(hw, null(), 0);
        return;
    }

    match f {
        NotesFocus::Search => STATE.with_borrow_mut(|s| {
            let mut q = s.search_query.clone();
            match c {
                8 if !ctrl => { s.search_ed.backspace(&mut q, false); }
                127 => { s.search_ed.backspace(&mut q, true); }
                v if v >= 32 => if let Some(ch) = char::from_u32(v) { s.search_ed.insert(&mut q, &ch.to_string(), 60); },
                _ => return,
            }
            s.search_query = q;
            s.scroll_y = 0;
        }),
        NotesFocus::Title => if let Some(id) = id_opt && let Some(n) = notes::get(id) {
            let mut t = n.title;
            let changed = match c {
                8 if !ctrl => STATE.with_borrow_mut(|s| s.title_ed.backspace(&mut t, false)),
                127 => STATE.with_borrow_mut(|s| s.title_ed.backspace(&mut t, true)),
                13 if !ctrl => {
                    STATE.with_borrow_mut(|s| s.focus = NotesFocus::Body);
                    if let Some(nn) = notes::get(id) { adjust_scroll_to_caret(&nn, &compute_edit_layout(&nn)); }
                    InvalidateRect(hw, null(), 0);
                    return;
                }
                v if v >= 32 => char::from_u32(v).is_some_and(|ch| STATE.with_borrow_mut(|s| s.title_ed.insert(&mut t, &ch.to_string(), 80))),
                _ => return,
            };
            if changed { save_text(id, &t, &n.content); }
        },
        NotesFocus::Body => if let Some(id) = id_opt {
            match c {
                8 if !ctrl => STATE.with_borrow_mut(|s| s.body_ed.backspace(false)),
                127 => STATE.with_borrow_mut(|s| s.body_ed.backspace(true)),
                13 if !ctrl => STATE.with_borrow_mut(|s| s.body_ed.enter()),
                v if v >= 32 => if let Some(ch) = char::from_u32(v) {
                    STATE.with_borrow_mut(|s| s.body_ed.insert_text(&ch.to_string()));
                },
                _ => return,
            }
            commit_body(id, true);
            if let Some(n) = notes::get(id) { adjust_scroll_to_caret(&n, &compute_edit_layout(&n)); }
        },
        NotesFocus::None => return,
    }
    InvalidateRect(hw, null(), 0);
}

pub(in crate::fly) unsafe fn read_ime(ctx: HIMC, kind: IME_COMPOSITION_STRING) -> Option<String> {
    let bytes = ImmGetCompositionStringW(ctx, kind, null_mut(), 0);
    if bytes < 0 || bytes % 2 != 0 { return None; }
    if bytes == 0 { return Some(String::new()); }
    let mut buf = vec![0u16; bytes as usize / 2];
    let n = ImmGetCompositionStringW(ctx, kind, buf.as_mut_ptr().cast(), bytes as u32);
    if n < 0 || n > bytes || n % 2 != 0 { return None; }
    Some(String::from_utf16_lossy(&buf[..n as usize / 2]))
}

fn ime_anchor_point() -> POINT {
    let (id_opt, f, sy) = STATE.with_borrow(|s| (s.editing_id, s.focus, s.scroll_y));
    match f {
        NotesFocus::Search => POINT { x: sc(24), y: sc(82) },
        NotesFocus::Title => {
            if let Some(note) = id_opt.and_then(notes::get) {
                let trc = to_phys(compute_edit_layout(&note).title_rc);
                let cx = STATE.with_borrow(|s| {
                    let (disp, ch) = s.title_ed.display_with_preedit(&note.title);
                    single_line_x(&disp, ui_face(), sc(14), 600, ch)
                });
                POINT { x: (trc.left + cx).min(trc.right), y: trc.bottom }
            } else {
                POINT { x: sc(18), y: sc(84) }
            }
        }
        NotesFocus::Body => {
            let Some(note) = id_opt.and_then(notes::get) else { return POINT::default() };
            let el = compute_edit_layout(&note);
            let rl = body_layout(&note, el.body_rc);
            let brc = to_phys(el.body_rc);
            let origin = (brc.left, brc.top - sc(sy));
            let caret = STATE.with_borrow(|s| s.body_ed.cursor);
            if let Some(cr) = rl.caret_rect(caret, origin, brc, sc(2).max(1)) {
                POINT { x: cr.left, y: cr.bottom }
            } else {
                POINT { x: brc.left, y: brc.top }
            }
        }
        NotesFocus::None => POINT { x: sc(24), y: sc(80) },
    }
}

pub(in crate::fly) unsafe fn ime_message(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_IME_SETCONTEXT => return Some(DefWindowProcW(hw, msg, wp, lp & !(ISC_SHOWUICOMPOSITIONWINDOW as isize))),
        WM_IME_STARTCOMPOSITION => {
            STATE.with_borrow_mut(|s| {
                s.body_ed.preedit.clear();
                s.title_ed.preedit.clear();
                s.search_ed.preedit.clear();
            });
            let ctx = ImmGetContext(hw);
            if !ctx.is_null() {
                let pt = ime_anchor_point();
                ImmSetCompositionWindow(ctx, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: pt, rcArea: RECT::default() });
                ImmReleaseContext(hw, ctx);
            }
        }
        WM_IME_COMPOSITION => {
            let ctx = ImmGetContext(hw);
            if ctx.is_null() { return None; }
            let flags = lp as u32;
            let result = (flags & GCS_RESULTSTR != 0).then(|| read_ime(ctx, GCS_RESULTSTR)).flatten();
            let pre = if flags & (GCS_COMPSTR | GCS_CURSORPOS) != 0 { read_ime(ctx, GCS_COMPSTR).unwrap_or_default() } else { String::new() };
            ImmReleaseContext(hw, ctx);
            let f = focus();
            STATE.with_borrow_mut(|s| match f {
                NotesFocus::Title => s.title_ed.preedit = pre,
                NotesFocus::Search => s.search_ed.preedit = pre,
                NotesFocus::Body => s.body_ed.preedit = pre,
                NotesFocus::None => {}
            });
            if let Some(res) = result.filter(|s| !s.is_empty()) {
                match f {
                    NotesFocus::Search => STATE.with_borrow_mut(|s| {
                        let mut q = s.search_query.clone();
                        s.search_ed.insert(&mut q, &res, 60);
                        s.search_query = q;
                    }),
                    NotesFocus::Title => if let Some(id) = is_editing() && let Some(n) = notes::get(id) {
                        let mut t = n.title;
                        if STATE.with_borrow_mut(|s| s.title_ed.insert(&mut t, &res, 80)) {
                            save_text(id, &t, &n.content);
                        }
                    },
                    NotesFocus::Body => if let Some(id) = is_editing() {
                        STATE.with_borrow_mut(|s| s.body_ed.insert_text(&res));
                        commit_body(id, true);
                    },
                    NotesFocus::None => {}
                }
            }
            if f == NotesFocus::Body && let Some(id) = is_editing() && let Some(n) = notes::get(id) {
                adjust_scroll_to_caret(&n, &compute_edit_layout(&n));
            }
        }
        WM_IME_ENDCOMPOSITION => {
            STATE.with_borrow_mut(|s| {
                s.body_ed.preedit.clear();
                s.title_ed.preedit.clear();
                s.search_ed.preedit.clear();
            });
        }
        _ => return None,
    }
    InvalidateRect(hw, null(), 0);
    Some(0)
}
