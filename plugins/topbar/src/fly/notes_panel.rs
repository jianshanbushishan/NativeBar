//! Taskbar Quick Notes flyout (`fly::Kind::Notes`) geometry, state, input, and IME handling.
//! Shares exact logical layout rects between hit-testing and `draw/pages/notes.rs`.
#![allow(unsafe_op_in_unsafe_fn)]

use super::*;
use crate::notes::{self, StickyNote, full_copy_text, is_checklist, parse_checklist, serialize_checklist};
use windows_sys::Win32::UI::Input::Ime::*;
use winrust_common::{shortcuts::Action as ScAction, style::COLOR_PRESETS};

pub(super) const UNDO_TIMER: usize = 0x539;
pub(super) const NOTES_W: i32 = 352;
pub(super) const NOTES_H: i32 = 448;
pub(super) const CARD_H: i32 = 72;
pub(super) const CARD_GAP: i32 = 8;
pub(super) const CHECK_ROW_H: i32 = 28;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NotesFocus {
    None,
    Search,
    Title,
    Body,
    CheckItem(usize),
}

struct NotesPanelState {
    editing_id: Option<u64>,
    focus: NotesFocus,
    preedit: String,
    search_open: bool,
    search_query: String,
    filter_color: Option<u8>,
    scroll_y: i32,
    copied: Option<(u64, u64)>,
    too_long: bool,
    painted: Vec<(RECT, Act)>,
}

impl NotesPanelState {
    const fn new() -> Self {
        Self {
            editing_id: None, focus: NotesFocus::None, preedit: String::new(),
            search_open: false, search_query: String::new(), filter_color: None,
            scroll_y: 0, copied: None, too_long: false, painted: Vec::new(),
        }
    }
}

thread_local! {
    static STATE: RefCell<NotesPanelState> = const { RefCell::new(NotesPanelState::new()) };
    static PENDING_NEW: Cell<bool> = const { Cell::new(false) };
    static WHEEL_REM: Cell<i32> = const { Cell::new(0) };
}

pub(crate) fn request_open_new() {
    PENDING_NEW.set(true);
}

pub(super) fn reset_on_open() {
    WHEEL_REM.set(0);
    STATE.with_borrow_mut(|s| {
        s.painted.clear();
        s.focus = NotesFocus::None;
        s.preedit.clear();
        s.scroll_y = 0;
        s.too_long = false;
        if PENDING_NEW.replace(false) && let Some(n) = notes::create(false) {
            s.editing_id = Some(n.id);
            s.focus = NotesFocus::Title;
        } else if s.editing_id.is_some_and(|id| notes::get(id).is_none()) {
            s.editing_id = None;
        }
    });
}

pub(super) fn panel_size() -> (i32, i32) {
    let room_px = match BAR_ROOM.get() { 0 => unsafe { pop_room() }, other => other };
    let room = ((room_px as f32) / SCALE.get().max(0.5)).floor() as i32;
    (NOTES_W, NOTES_H.min(room.max(260)))
}

pub(super) fn has_text_input() -> bool {
    STATE.with_borrow(|s| s.focus != NotesFocus::None)
}

pub(super) fn is_editing() -> Option<u64> { STATE.with_borrow(|s| s.editing_id) }
pub(super) fn focus() -> NotesFocus { STATE.with_borrow(|s| s.focus) }
pub(super) fn preedit() -> String { STATE.with_borrow(|s| s.preedit.clone()) }
pub(super) fn search_open() -> bool { STATE.with_borrow(|s| s.search_open) }
pub(super) fn search_query() -> String { STATE.with_borrow(|s| s.search_query.clone()) }
pub(super) fn filter_color() -> Option<u8> { STATE.with_borrow(|s| s.filter_color) }
pub(super) fn scroll_y() -> i32 { STATE.with_borrow(|s| s.scroll_y) }

pub(super) fn too_long() -> bool { STATE.with_borrow(|s| s.too_long) }

pub(super) fn recently_copied(id: u64) -> bool {
    STATE.with_borrow(|s| s.copied.is_some_and(|(cid, at)| cid == id && unsafe { now_ms() }.saturating_sub(at) < 1600))
}

pub(super) fn filtered_notes() -> Vec<StickyNote> {
    let (q, fc) = STATE.with_borrow(|s| (s.search_query.trim().to_lowercase(), s.filter_color));
    notes::list().into_iter().filter(|n| {
        if let Some(c) = fc && n.color != c { return false; }
        if q.is_empty() { return true; }
        n.title.to_lowercase().contains(&q) || n.content.to_lowercase().contains(&q)
    }).collect()
}

fn lrect(l: i32, t: i32, r: i32, b: i32) -> RECT { RECT { left: l, top: t, right: r, bottom: b } }
pub(super) fn to_phys(rc: RECT) -> RECT { r(rc.left, rc.top, rc.right, rc.bottom) }

pub(super) struct NotesListLayout {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) retry_btn: Option<RECT>,
    pub(super) search_btn: RECT,
    pub(super) new_btn: RECT,
    pub(super) search_bar: Option<RECT>,
    pub(super) filter_all: Option<RECT>,
    pub(super) filter_dots: Vec<(RECT, u8)>,
    pub(super) list_top: i32,
    pub(super) list_bot: i32,
    pub(super) undo_bar: Option<RECT>,
    pub(super) undo_btn: Option<RECT>,
    pub(super) footer_top: i32,
    pub(super) toggle_all_btn: RECT,
    pub(super) cards: Vec<(u64, RECT, RECT, RECT, RECT)>, // (id, card, pin, copy, del)
    pub(super) scroll_max: i32,
}

pub(super) struct NotesEditLayout {
    pub(super) w: i32,
    pub(super) back_btn: RECT,
    pub(super) pin_btn: RECT,
    pub(super) copy_btn: RECT,
    pub(super) del_btn: RECT,
    pub(super) paper: RECT,
    pub(super) title_rc: RECT,
    pub(super) body_rc: RECT,
    pub(super) check_rows: Vec<(usize, RECT, RECT)>, // (idx, box, text)
    pub(super) footer_top: i32,
    pub(super) swatches: Vec<(RECT, u8)>,
    pub(super) mode_btn: RECT,
}

pub(super) fn compute_list_layout(items: &[StickyNote], undo: bool) -> NotesListLayout {
    let (w, h) = panel_size();
    let header_h = 46;
    let footer_h = 40;
    let footer_top = h - footer_h;
    let search_btn = lrect(w - 108, 9, w - 78, 37);
    let retry_btn = notes::failed().then(|| lrect(10, 9, search_btn.left - 6, 37));
    let new_btn = lrect(w - 72, 9, w - 12, 37);
    let search_on = search_open();
    let (search_bar, filter_all, filter_dots, list_top) = if search_on {
        let sb = lrect(12, header_h + 6, w - 12, header_h + 36);
        let fa = lrect(12, sb.bottom + 8, 52, sb.bottom + 28);
        let mut dots = Vec::with_capacity(COLOR_PRESETS.len());
        let gap = 4;
        let area_l = fa.right + 8;
        let cell_w = ((w - 12 - area_l - gap * 11) / 12).max(14);
        for i in 0..COLOR_PRESETS.len() {
            let x = area_l + i as i32 * (cell_w + gap);
            dots.push((lrect(x, sb.bottom + 8, x + cell_w, sb.bottom + 28), i as u8));
        }
        (Some(sb), Some(fa), dots, sb.bottom + 36)
    } else {
        (None, None, Vec::new(), header_h + 8)
    };
    let (undo_bar, undo_btn, list_bot) = if undo {
        let bar = lrect(12, footer_top - 36, w - 12, footer_top - 6);
        let btn = lrect(bar.right - 56, bar.top + 4, bar.right - 6, bar.bottom - 4);
        (Some(bar), Some(btn), bar.top - 6)
    } else {
        (None, None, footer_top - 4)
    };
    let content_h = (items.len() as i32 * (CARD_H + CARD_GAP)).saturating_sub(CARD_GAP).max(0) + 12;
    let view_h = (list_bot - list_top).max(1);
    let scroll_max = (content_h - view_h).max(0);
    let sy = scroll_y().clamp(0, scroll_max);
    if sy != scroll_y() { STATE.with_borrow_mut(|s| s.scroll_y = sy); }
    let mut cards = Vec::with_capacity(items.len());
    for (i, n) in items.iter().enumerate() {
        let top = list_top + 4 + i as i32 * (CARD_H + CARD_GAP) - sy;
        let card = lrect(12, top, w - 12, top + CARD_H);
        let del = lrect(card.right - 30, card.bottom - 28, card.right - 8, card.bottom - 6);
        let copy = lrect(card.right - 54, card.bottom - 28, card.right - 32, card.bottom - 6);
        let pin = lrect(card.right - 78, card.bottom - 28, card.right - 56, card.bottom - 6);
        cards.push((n.id, card, pin, copy, del));
    }
    let toggle_all_btn = lrect(w - 134, footer_top + 6, w - 12, h - 6);
    NotesListLayout {
        w, h, retry_btn, search_btn, new_btn, search_bar, filter_all, filter_dots,
        list_top, list_bot, undo_bar, undo_btn, footer_top, toggle_all_btn, cards, scroll_max,
    }
}

pub(super) fn compute_edit_layout(note: &StickyNote) -> NotesEditLayout {
    let (w, h) = panel_size();
    let head_h = 46;
    let foot_h = 62;
    let footer_top = h - foot_h;
    let back_btn = lrect(10, 9, 68, 37);
    let del_btn = lrect(w - 38, 9, w - 10, 37);
    let copy_btn = lrect(w - 70, 9, w - 42, 37);
    let pin_btn = lrect(w - 166, 9, w - 74, 37);
    let paper = lrect(0, head_h, w, footer_top);
    let title_rc = lrect(14, head_h + 10, w - 14, head_h + 38);
    let body_rc = lrect(14, head_h + 44, w - 14, footer_top - 10);
    let sy = scroll_y();
    let check_rows = if is_checklist(&note.content) {
        parse_checklist(&note.content).into_iter().enumerate().map(|(i, _)| {
            let t = body_rc.top + i as i32 * CHECK_ROW_H - sy;
            (i, lrect(14, t + 5, 32, t + 23), lrect(38, t, w - 14, t + CHECK_ROW_H))
        }).collect()
    } else {
        Vec::new()
    };
    let mut swatches = Vec::with_capacity(COLOR_PRESETS.len());
    let gap = 6;
    let sw = 18;
    let start_x = 14;
    for i in 0..COLOR_PRESETS.len() {
        let col = (i % 6) as i32;
        let row = (i / 6) as i32;
        let x = start_x + col * (sw + gap);
        let y = footer_top + 10 + row * (sw + 6);
        swatches.push((lrect(x, y, x + sw, y + sw), i as u8));
    }
    let mode_btn = lrect(w - 92, footer_top + 16, w - 14, footer_top + 44);
    NotesEditLayout {
        w, back_btn, pin_btn, copy_btn, del_btn,
        paper, title_rc, body_rc, check_rows, footer_top, swatches, mode_btn,
    }
}

// Undo expiry can put the last card's Delete button directly under Undo.
// Keep the previous hit targets until we paint their replacements.
fn remember_frame(hits: Vec<(RECT, Act)>, undo: Option<std::time::Duration>) {
    STATE.with_borrow_mut(|s| s.painted = hits);
    let hw = FH.get();
    if hw.is_null() { return; }
    unsafe {
        if let Some(left) = undo {
            SetTimer(hw, UNDO_TIMER, left.as_millis() as u32 + 1, None);
        } else {
            KillTimer(hw, UNDO_TIMER);
        }
    }
}

pub(super) fn remember_editor(id: u64, el: &NotesEditLayout) {
    let mut v = vec![
        (to_phys(el.back_btn), Act::NotesBack),
        (to_phys(el.pin_btn), Act::NotesPin(id)),
        (to_phys(el.copy_btn), Act::NotesCopy(id)),
        (to_phys(el.del_btn), Act::NotesDelete(id)),
        (to_phys(el.title_rc), Act::NotesTitleInput),
        (to_phys(el.body_rc), Act::NotesBodyInput),
    ];
    for &(idx, br, tr) in &el.check_rows {
        if tr.bottom <= el.body_rc.top || tr.top >= el.body_rc.bottom { continue; }
        for (rc, action) in [(br, Act::NotesCheckToggle(idx)), (tr, Act::NotesCheckEdit(idx))] {
            let top = rc.top.max(el.body_rc.top);
            let bottom = rc.bottom.min(el.body_rc.bottom);
            if top < bottom { v.push((to_phys(RECT { top, bottom, ..rc }), action)); }
        }
    }
    for &(sr, idx) in &el.swatches {
        v.push((to_phys(sr), Act::NotesSetColor(idx)));
    }
    v.push((to_phys(el.mode_btn), Act::NotesModeToggle));
    remember_frame(v, None);
}

pub(super) fn card_hot(over: Option<Act>, id: u64) -> bool {
    matches!(over, Some(Act::NotesOpen(i) | Act::NotesPin(i) | Act::NotesCopy(i) | Act::NotesDelete(i)) if i == id)
}

pub(super) fn remember_list(ll: &NotesListLayout, over: Option<Act>, can_edit: bool, undo: Option<std::time::Duration>) {
    let mut v = Vec::new();
    v.push((to_phys(ll.search_btn), Act::NotesSearchToggle));
    if let Some(rc) = ll.retry_btn { v.push((to_phys(rc), Act::NotesRetry)); }
    if can_edit { v.push((to_phys(ll.new_btn), Act::NotesNew)); }
    if let Some(sb) = ll.search_bar { v.push((to_phys(sb), Act::NotesSearchInput)); }
    if let Some(fa) = ll.filter_all { v.push((to_phys(fa), Act::NotesFilterAll)); }
    for &(dr, c) in &ll.filter_dots { v.push((to_phys(dr), Act::NotesFilterColor(c))); }
    for &(id, card, pin, copy, del) in &ll.cards {
        if card.bottom <= ll.list_top || card.top >= ll.list_bot { continue; }
        let clipped = RECT { top: card.top.max(ll.list_top), bottom: card.bottom.min(ll.list_bot), ..card };
        v.push((to_phys(clipped), Act::NotesOpen(id)));
        if card_hot(over, id) && pin.top >= ll.list_top && pin.bottom <= ll.list_bot {
            v.push((to_phys(pin), Act::NotesPin(id)));
            v.push((to_phys(copy), Act::NotesCopy(id)));
            v.push((to_phys(del), Act::NotesDelete(id)));
        }
    }
    if let Some(ub) = ll.undo_btn { v.push((to_phys(ub), Act::NotesUndo)); }
    if can_edit { v.push((to_phys(ll.toggle_all_btn), Act::NotesToggleAllDesktop)); }
    remember_frame(v, undo);
}

pub(super) fn hits() -> Vec<(RECT, Act)> {
    STATE.with_borrow(|s| s.painted.clone())
}

pub(super) fn hit_at(x: i32, y: i32) -> Option<(RECT, Act)> {
    STATE.with_borrow(|s| s.painted.iter().rev().copied()
        .find(|(rc, _)| x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom))
}

pub(super) fn shortcut_hint() -> String {
    winrust_common::shortcuts::cached(ScAction::BarNotes).display()
}

pub(super) unsafe fn run_act(hw: HWND, a: Act) {
    match a {
        Act::NotesRetry => notes::retry(),
        Act::NotesNew => {
            let Some(n) = notes::create(false) else { return };
            STATE.with_borrow_mut(|s| {
                s.too_long = false;
                s.editing_id = Some(n.id);
                s.focus = NotesFocus::Title;
                s.preedit.clear();
                s.scroll_y = 0;
            });
            repaint_bar();
        }
        Act::NotesSearchToggle => {
            STATE.with_borrow_mut(|s| {
                s.search_open = !s.search_open;
                if s.search_open { s.focus = NotesFocus::Search; }
                else { s.search_query.clear(); s.filter_color = None; s.focus = NotesFocus::None; }
                s.scroll_y = 0;
            });
        }
        Act::NotesSearchInput => STATE.with_borrow_mut(|s| { s.focus = NotesFocus::Search; s.preedit.clear(); }),
        Act::NotesFilterAll => STATE.with_borrow_mut(|s| { s.filter_color = None; s.scroll_y = 0; }),
        Act::NotesFilterColor(c) => STATE.with_borrow_mut(|s| {
            s.filter_color = if s.filter_color == Some(c) { None } else { Some(c) };
            s.scroll_y = 0;
        }),
        Act::NotesOpen(id) => {
            let Some(n) = notes::get(id) else { return };
            STATE.with_borrow_mut(|s| {
                s.editing_id = Some(id);
                s.too_long = false;
                s.focus = if is_checklist(&n.content) { NotesFocus::CheckItem(0) } else { NotesFocus::Body };
                s.preedit.clear();
                s.scroll_y = 0;
            });
        }
        Act::NotesPin(id) => {
            if let Some(n) = notes::get(id) {
                notes::set_pinned(id, !n.pinned);
                repaint_bar();
            }
        }
        Act::NotesCopy(id) => {
            if let Some(n) = notes::get(id) && crate::shared::set_clip_text(hw, &full_copy_text(&n)) {
                STATE.with_borrow_mut(|s| s.copied = Some((id, now_ms())));
            }
        }
        Act::NotesDelete(id) => {
            if notes::delete(id) {
                STATE.with_borrow_mut(|s| {
                    if s.editing_id == Some(id) { s.editing_id = None; s.focus = NotesFocus::None; s.scroll_y = 0; }
                });
                repaint_bar();
            }
        }
        Act::NotesUndo => {
            let _ = notes::undo_delete();
            repaint_bar();
        }
        Act::NotesToggleAllDesktop => {
            notes::toggle_desktop_visible();
            repaint_bar();
        }
        Act::NotesBack => STATE.with_borrow_mut(|s| {
            s.editing_id = None;
            s.focus = NotesFocus::None;
            s.preedit.clear();
            s.scroll_y = 0;
        }),
        Act::NotesTitleInput => {
            notes::retry();
            STATE.with_borrow_mut(|s| { s.focus = NotesFocus::Title; s.preedit.clear(); });
        }
        Act::NotesBodyInput => {
            notes::retry();
            let next = is_editing().and_then(notes::get).map_or(NotesFocus::Body, |n| {
                if is_checklist(&n.content) {
                    NotesFocus::CheckItem(parse_checklist(&n.content).len().saturating_sub(1))
                } else {
                    NotesFocus::Body
                }
            });
            STATE.with_borrow_mut(|s| { s.focus = next; s.preedit.clear(); });
        }
        Act::NotesCheckToggle(idx) => {
            if let Some(id) = is_editing() {
                let ok = notes::toggle_check_item(id, idx);
                STATE.with_borrow_mut(|s| s.too_long = !ok);
            }
        }
        Act::NotesCheckEdit(idx) => STATE.with_borrow_mut(|s| { s.focus = NotesFocus::CheckItem(idx); s.preedit.clear(); }),
        Act::NotesSetColor(c) => {
            if let Some(id) = is_editing() { notes::set_color(id, c); }
        }
        Act::NotesModeToggle => {
            if let Some(id) = is_editing() {
                if !notes::toggle_checklist(id) {
                    STATE.with_borrow_mut(|s| s.too_long = true);
                    InvalidateRect(hw, null(), 0);
                    return;
                }
                let next = notes::get(id).map_or(NotesFocus::Body, |n| {
                    if is_checklist(&n.content) { NotesFocus::CheckItem(0) } else { NotesFocus::Body }
                });
                STATE.with_borrow_mut(|s| { s.too_long = false; s.preedit.clear(); s.scroll_y = 0; s.focus = next; });
            }
        }
        _ => {}
    }
    InvalidateRect(hw, null(), 0);
}

pub(super) fn plain_text(note: &StickyNote) -> String {
    let mut shown = note.content.clone();
    STATE.with_borrow(|s| if s.focus == NotesFocus::Body { shown.push_str(&s.preedit); });
    shown
}

fn editor_max_scroll(note: &StickyNote, body: RECT) -> i32 {
    if is_checklist(&note.content) {
        let rows = note.content.split('\n').count() as i32;
        (rows * CHECK_ROW_H + 8 - (body.bottom - body.top)).max(0)
    } else {
        let view = to_phys(body);
        let metrics = notes::PlainMetrics::measure(&plain_text(note), view.right - view.left, sc(13));
        metrics.max_scroll(view.bottom - view.top, SCALE.get())
    }
}

fn adjust_scroll(follow: bool) {
    let Some(note) = is_editing().and_then(notes::get) else { return };
    let body = compute_edit_layout(&note).body_rc;
    let max = editor_max_scroll(&note, body);
    STATE.with_borrow_mut(|s| {
        if follow {
            match s.focus {
                NotesFocus::Body => s.scroll_y = max,
                NotesFocus::CheckItem(i) => {
                    let top = i as i32 * CHECK_ROW_H;
                    s.scroll_y = s.scroll_y.min(top).max(top + CHECK_ROW_H - (body.bottom - body.top));
                }
                _ => {}
            }
        }
        s.scroll_y = s.scroll_y.clamp(0, max);
    });
}

pub(super) unsafe fn on_wheel(hw: HWND, delta: i16) {
    let mut rem = WHEEL_REM.get();
    let dy = wheel::wheel_scroll_px(&mut rem, delta, 48);
    WHEEL_REM.set(rem);
    if dy == 0 { return; }
    let max_s = if let Some(id) = is_editing() {
        notes::get(id).map_or(0, |n| editor_max_scroll(&n, compute_edit_layout(&n).body_rc))
    } else {
        compute_list_layout(&filtered_notes(), notes::undo_remaining().is_some()).scroll_max
    };
    STATE.with_borrow_mut(|s| { s.scroll_y = (s.scroll_y - dy).clamp(0, max_s); });
    InvalidateRect(hw, null(), 0);
}

pub(super) unsafe fn step_check_focus(hw: HWND, delta: isize) -> bool {
    let changed = STATE.with_borrow_mut(|s| {
        let NotesFocus::CheckItem(idx) = s.focus else { return false };
        let Some(id) = s.editing_id else { return false };
        let Some(note) = notes::get(id) else { return false };
        let count = parse_checklist(&note.content).len();
        if count == 0 { return false; }
        let next = if delta < 0 { idx.saturating_sub(1) } else { (idx + 1).min(count - 1) };
        if next == idx { return false; }
        s.focus = NotesFocus::CheckItem(next);
        s.preedit.clear();
        true
    });
    if changed { adjust_scroll(true); InvalidateRect(hw, null(), 0); }
    changed
}

pub(super) unsafe fn on_key_esc(hw: HWND) -> bool {
    let handled = STATE.with_borrow_mut(|s| {
        if s.focus != NotesFocus::None { s.focus = NotesFocus::None; s.preedit.clear(); true }
        else if s.editing_id.is_some() { s.editing_id = None; s.scroll_y = 0; true }
        else if s.search_open { s.search_open = false; s.search_query.clear(); s.filter_color = None; true }
        else { false }
    });
    if handled { InvalidateRect(hw, null(), 0); }
    handled
}

fn save_text(id: u64, title: &str, content: &str) -> bool {
    let ok = notes::update_text(id, title, content);
    STATE.with_borrow_mut(|s| s.too_long = !ok);
    ok
}

unsafe fn append_text(text: &str) {
    let (id_opt, f) = STATE.with_borrow(|s| (s.editing_id, s.focus));
    match f {
        NotesFocus::Search => STATE.with_borrow_mut(|s| {
            s.search_query.extend(text.chars().filter(|c| !c.is_control()).take(60));
            s.scroll_y = 0;
        }),
        NotesFocus::Title => if let Some(id) = id_opt && let Some(n) = notes::get(id) {
            let mut t = n.title;
            t.extend(text.chars().filter(|c| !c.is_control()));
            save_text(id, &t, &n.content);
        },
        NotesFocus::Body => if let Some(id) = id_opt && let Some(n) = notes::get(id) {
            let mut c = n.content;
            c.push_str(text);
            save_text(id, &n.title, &c);
        },
        NotesFocus::CheckItem(idx) => if let Some(id) = id_opt && let Some(n) = notes::get(id) {
            let mut items = parse_checklist(&n.content);
            if is_checklist(&n.content) && let Some(it) = items.get_mut(idx) {
                it.1.extend(text.chars().filter(|c| !c.is_control()));
                save_text(id, &n.title, &serialize_checklist(&items));
            }
        },
        NotesFocus::None => {}
    }
}

pub(super) unsafe fn on_char(hw: HWND, c: u32) {
    if c == 3 { // Ctrl+C
        if let Some(id) = is_editing() && let Some(n) = notes::get(id)
            && crate::shared::set_clip_text(hw, &full_copy_text(&n))
        {
            STATE.with_borrow_mut(|s| s.copied = Some((id, now_ms())));
            InvalidateRect(hw, null(), 0);
        }
        return;
    }
    if c == 14 { // Ctrl+N
        run_act(hw, Act::NotesNew);
        return;
    }
    if c == 26 { // Ctrl+Z
        run_act(hw, Act::NotesUndo);
        return;
    }
    if c == 22 { // Ctrl+V
        if focus() == NotesFocus::None { return; }
        match notes::read_paste(hw) {
            Some(notes::Paste::Text(text)) => {
                append_text(&text);
                adjust_scroll(true);
            }
            Some(notes::Paste::TooLong) => STATE.with_borrow_mut(|s| s.too_long = true),
            None => return,
        }
        InvalidateRect(hw, null(), 0);
        return;
    }
    let (id_opt, f) = STATE.with_borrow(|s| (s.editing_id, s.focus));
    match f {
        NotesFocus::Search => {
            STATE.with_borrow_mut(|s| match c {
                8 => { s.search_query.pop(); }
                127 => s.search_query.truncate(s.search_query.trim_end().rfind(' ').map_or(0, |i| i + 1)),
                v if v >= 32 => if let Some(ch) = char::from_u32(v) { s.search_query.push(ch); },
                _ => {}
            });
        }
        NotesFocus::Title => if let Some(id) = id_opt && let Some(n) = notes::get(id) {
            let mut t = n.title;
            match c {
                8 => { t.pop(); }
                127 => t.truncate(t.trim_end().rfind(' ').map_or(0, |i| i + 1)),
                13 => {
                    let next = if is_checklist(&n.content) {
                        NotesFocus::CheckItem(parse_checklist(&n.content).len().saturating_sub(1))
                    } else {
                        NotesFocus::Body
                    };
                    STATE.with_borrow_mut(|s| s.focus = next);
                    adjust_scroll(true);
                    InvalidateRect(hw, null(), 0);
                    return;
                }
                v if v >= 32 => if let Some(ch) = char::from_u32(v) { t.push(ch); },
                _ => return,
            }
            save_text(id, &t, &n.content);
        },
        NotesFocus::Body => if let Some(id) = id_opt && let Some(n) = notes::get(id) {
            let mut body = n.content;
            match c {
                8 => { body.pop(); }
                127 => body.truncate(body.trim_end().rfind([' ', '\n']).map_or(0, |i| i + 1)),
                13 => body.push('\n'),
                v if v >= 32 => if let Some(ch) = char::from_u32(v) { body.push(ch); },
                _ => return,
            }
            save_text(id, &n.title, &body);
        },
        NotesFocus::CheckItem(idx) => if let Some(id) = id_opt && let Some(n) = notes::get(id) {
            let mut items = parse_checklist(&n.content);
            if !is_checklist(&n.content) || idx >= items.len() { return; }
            let mut next = idx;
            match c {
                8 => {
                    if items[idx].1.is_empty() && items.len() > 1 {
                        items.remove(idx);
                        next = idx.saturating_sub(1);
                    } else { items[idx].1.pop(); }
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
                v if v >= 32 => if let Some(ch) = char::from_u32(v) { items[idx].1.push(ch); },
                _ => return,
            }
            if save_text(id, &n.title, &serialize_checklist(&items)) {
                STATE.with_borrow_mut(|s| s.focus = NotesFocus::CheckItem(next));
            }
        },
        NotesFocus::None => return,
    }
    adjust_scroll(true);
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
        NotesFocus::Search => POINT { x: sc(20), y: sc(82) },
        NotesFocus::Title => POINT { x: sc(18), y: sc(84) },
        NotesFocus::CheckItem(idx) => {
            let y = 90 + (idx as i32 + 1) * CHECK_ROW_H - sy;
            POINT { x: sc(38), y: sc(y.clamp(90, panel_size().1 - 66)) }
        }
        NotesFocus::Body => {
            let Some(note) = id_opt.and_then(notes::get) else { return POINT::default() };
            let view = to_phys(compute_edit_layout(&note).body_rc);
            let metrics = notes::PlainMetrics::measure(&plain_text(&note), view.right - view.left, sc(13));
            POINT { x: view.left + metrics.x, y: (view.top + metrics.height - sc(sy)).clamp(view.top, view.bottom) }
        }
        NotesFocus::None => POINT { x: sc(24), y: sc(80) },
    }
}

pub(super) unsafe fn ime_message(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_IME_SETCONTEXT => return Some(DefWindowProcW(hw, msg, wp, lp & !(ISC_SHOWUICOMPOSITIONWINDOW as isize))),
        WM_IME_STARTCOMPOSITION => {
            STATE.with_borrow_mut(|s| s.preedit.clear());
            adjust_scroll(true);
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
            STATE.with_borrow_mut(|s| s.preedit = pre);
            if let Some(res) = result.filter(|s| !s.is_empty()) { append_text(&res); }
            adjust_scroll(true);
        }
        WM_IME_ENDCOMPOSITION => {
            STATE.with_borrow_mut(|s| s.preedit.clear());
            adjust_scroll(false);
        }
        _ => return None,
    }
    InvalidateRect(hw, null(), 0);
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_undo_cannot_click_through_to_delete() {
        SCALE.set(1.0);
        BAR_ROOM.set(600);
        STATE.with_borrow_mut(|s| { *s = NotesPanelState::new(); s.scroll_y = 999; });
        let items: Vec<_> = (1..=5).map(|id| StickyNote { id, ..notes::sample_note("abc") }).collect();
        let hit = || hit_at(320, 384).map(|(_, act)| act);
        let before = compute_list_layout(&items, true);
        remember_list(&before, Some(Act::NotesUndo), true, Some(std::time::Duration::from_millis(1)));
        let after = compute_list_layout(&items, false);
        assert_eq!(hit(), Some(Act::NotesUndo));
        remember_list(&after, None, true, None);
        assert_eq!(hit(), Some(Act::NotesOpen(5)));
        remember_list(&after, Some(Act::NotesOpen(5)), true, None);
        assert_eq!(hit(), Some(Act::NotesDelete(5)));
        STATE.with_borrow_mut(|s| *s = NotesPanelState::new());
    }

    #[test]
    fn list_and_editor_layouts_fit_inside_panel_across_scales() {
        for scale in [1.0, 1.25, 1.5] {
            SCALE.set(scale);
            BAR_ROOM.set(sc(600));
            STATE.with_borrow_mut(|s| { s.search_open = true; s.editing_id = None; });
            let ll = compute_list_layout(&[], false);
            assert!(ll.new_btn.right <= ll.w);
            assert!(ll.search_btn.right < ll.new_btn.left);
            assert_eq!(ll.filter_dots.len(), COLOR_PRESETS.len());
            assert!(ll.list_bot <= ll.footer_top);
            assert!(ll.toggle_all_btn.right <= ll.w);

            let n = notes::sample_note("hello");
            let el = compute_edit_layout(&n);
            assert!(el.back_btn.right < el.pin_btn.left);
            assert!(el.pin_btn.right < el.copy_btn.left);
            assert!(el.copy_btn.right < el.del_btn.left);
            assert_eq!(el.swatches.len(), COLOR_PRESETS.len());
            assert!(el.mode_btn.right <= el.w);
            assert_eq!(editor_max_scroll(&n, el.body_rc), 0);
            let long = notes::sample_note(&"paragraph without line breaks 中文 ".repeat(90));
            let max = editor_max_scroll(&long, el.body_rc);
            assert!(max > 0);
            let clip = to_phys(el.body_rc);
            let metrics = notes::PlainMetrics::measure(&long.content, clip.right - clip.left, sc(13));
            assert!(metrics.caret(clip, clip, 1).is_none());
            let end = RECT { top: clip.top - sc(max), ..clip };
            let caret = metrics.caret(end, clip, 1).unwrap();
            assert!(caret.bottom <= clip.bottom && caret.top >= clip.top);
            assert!(caret.left > clip.left && caret.left < clip.right);
        }
        STATE.with_borrow_mut(|s| { *s = NotesPanelState::new(); });
    }
}
