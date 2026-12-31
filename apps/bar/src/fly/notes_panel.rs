//! Taskbar Quick Notes flyout (`fly::Kind::Notes`) geometry, state, and action dispatch.
//! Shares exact logical layout rects between hit-testing and `draw/pages/notes.rs`.
#![allow(unsafe_op_in_unsafe_fn)]

#[path = "notes_panel_input.rs"]
mod input;

pub(in crate::fly) use input::read_ime;
pub(super) use input::{ime_message, on_capture_changed, on_char, on_key_down, on_key_esc, on_kill_focus, on_mouse};
use input::{adjust_scroll_to_caret, commit_body, copy_smart, set_toast};

use super::*;
use crate::notes::{
    self, StickyNote,
    editor::{LineEditor, RichEditor},
    rich_view::{CtxAct, EditorCtxMenu, PopAct, RichLayout, RichLayoutCache, SelectionPopover, compute_selection_popover},
};
use std::rc::Rc;
use nativebar_common::{shortcuts::Action as ScAction, style::COLOR_PRESETS};

pub(super) const UNDO_TIMER: usize = 0x539;
pub(super) const NOTES_W: i32 = 368;
pub(super) const NOTES_H: i32 = 492;
pub(super) const CARD_H: i32 = 72;
pub(super) const CARD_GAP: i32 = 8;
const EXPORT_W: i32 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NotesFocus {
    None,
    Search,
    Title,
    Body,
}

pub(super) struct NotesPanelState {
    pub(super) editing_id: Option<u64>,
    pub(super) focus: NotesFocus,
    pub(super) body_ed: RichEditor,
    pub(super) layout_cache: RichLayoutCache,
    pub(super) title_ed: LineEditor,
    pub(super) search_ed: LineEditor,
    pub(super) help_open: bool,
    pub(super) search_open: bool,
    pub(super) search_query: String,
    pub(super) filter_color: Option<u8>,
    pub(super) scroll_y: i32,
    pub(super) copied: Option<(u64, u64)>,
    pub(super) toast: Option<(String, u64)>,
    pub(super) too_long: bool,
    pub(super) ctx_menu: Option<EditorCtxMenu>,
    pub(super) ctx_hover: Option<CtxAct>,
    pub(super) ctx_for_focus: NotesFocus,
    pub(super) pop_hover: Option<PopAct>,
    painted: Vec<(RECT, Act)>,
}

impl NotesPanelState {
    fn new() -> Self {
        Self {
            editing_id: None,
            focus: NotesFocus::None,
            body_ed: RichEditor::new(),
            layout_cache: RichLayoutCache::default(),
            title_ed: LineEditor::default(),
            search_ed: LineEditor::default(),
            help_open: false,
            search_open: false,
            search_query: String::new(),
            filter_color: None,
            scroll_y: 0,
            copied: None,
            toast: None,
            too_long: false,
            ctx_menu: None,
            ctx_hover: None,
            ctx_for_focus: NotesFocus::None,
            pop_hover: None,
            painted: Vec::new(),
        }
    }
}

thread_local! {
    pub(super) static STATE: RefCell<NotesPanelState> = RefCell::new(NotesPanelState::new());
    static PENDING_NEW: Cell<bool> = const { Cell::new(false) };
    static WHEEL_REM: Cell<i32> = const { Cell::new(0) };
}

pub(crate) fn request_open_new() { PENDING_NEW.set(true); }

pub(super) fn reset_on_open() {
    WHEEL_REM.set(0);
    STATE.with_borrow_mut(|s| {
        s.painted.clear();
        s.focus = NotesFocus::None;
        s.title_ed.clear();
        s.search_ed.clear();
        s.body_ed.preedit.clear();
        s.body_ed.end_drag();
        s.layout_cache.clear();
        s.help_open = false;
        s.ctx_menu = None;
        s.ctx_hover = None;
        s.pop_hover = None;
        s.scroll_y = 0;
        s.too_long = false;
        s.toast = None;
        if PENDING_NEW.replace(false) && let Some(n) = notes::create(false) {
            s.editing_id = Some(n.id);
            s.body_ed.sync_from_note(n.id, &n.content);
            s.focus = NotesFocus::Title;
        } else if s.editing_id.is_some_and(|id| notes::get(id).is_none()) {
            s.editing_id = None;
        } else if let Some(id) = s.editing_id && let Some(n) = notes::get(id) {
            s.body_ed.sync_from_note(id, &n.content);
        }
    });
}

pub(super) fn panel_size() -> (i32, i32) {
    let room_px = match BAR_ROOM.get() { 0 => unsafe { pop_room() }, other => other };
    let room = ((room_px as f32) / SCALE.get().max(0.5)).floor() as i32;
    (NOTES_W, NOTES_H.min(room.max(280)))
}

pub(super) fn has_text_input() -> bool { STATE.with_borrow(|s| s.focus != NotesFocus::None) }
pub(super) fn is_editing() -> Option<u64> { STATE.with_borrow(|s| s.editing_id) }
pub(super) fn focus() -> NotesFocus { STATE.with_borrow(|s| s.focus) }
pub(super) fn search_open() -> bool { STATE.with_borrow(|s| s.search_open) }
pub(super) fn search_query() -> String { STATE.with_borrow(|s| s.search_query.clone()) }
pub(super) fn filter_color() -> Option<u8> { STATE.with_borrow(|s| s.filter_color) }
pub(super) fn scroll_y() -> i32 { STATE.with_borrow(|s| s.scroll_y) }
pub(super) fn help_open() -> bool { STATE.with_borrow(|s| s.help_open) }
pub(super) fn too_long() -> bool { STATE.with_borrow(|s| s.too_long) }

pub(super) fn recently_copied(id: u64) -> bool {
    STATE.with_borrow(|s| s.copied.is_some_and(|(cid, at)| cid == id && unsafe { now_ms() }.saturating_sub(at) < 1600))
}

pub(super) fn active_toast() -> Option<String> {
    STATE.with_borrow(|s| {
        let (msg, at) = s.toast.as_ref()?;
        (unsafe { now_ms() }.saturating_sub(*at) < 1600).then(|| msg.clone())
    })
}

pub(super) fn with_state<R>(f: impl FnOnce(&NotesPanelState) -> R) -> R { STATE.with_borrow(f) }

pub(super) fn sync_body_from_note(note: &StickyNote) {
    STATE.with_borrow_mut(|s| s.body_ed.sync_from_note(note.id, &note.content));
}

pub(super) fn on_close() {
    STATE.with_borrow_mut(|s| {
        s.layout_cache.clear();
        s.help_open = false;
        s.ctx_menu = None;
        s.ctx_hover = None;
        s.pop_hover = None;
        s.body_ed.end_drag();
        s.title_ed.end_drag();
        s.search_ed.end_drag();
    });
}

pub(super) fn clear_focus() {
    STATE.with_borrow_mut(|s| {
        s.focus = NotesFocus::None;
        s.help_open = false;
        s.body_ed.preedit.clear();
        s.title_ed.preedit.clear();
        s.search_ed.preedit.clear();
        s.ctx_menu = None;
        s.ctx_hover = None;
        s.pop_hover = None;
    });
}

pub(super) fn search_bar_rect() -> Option<RECT> {
    search_open().then(|| lrect(12, 52, panel_size().0 - 12 - EXPORT_W - 6, 82))
}

pub(super) fn body_layout(note: &StickyNote, body_rc: RECT) -> Rc<RichLayout> {
    sync_body_from_note(note);
    let view = to_phys(body_rc);
    STATE.with_borrow(|s| {
        let ime = (s.focus == NotesFocus::Body && !s.body_ed.preedit.is_empty())
            .then_some((s.body_ed.cursor, s.body_ed.preedit.as_str()));
        s.layout_cache.get_or_build(&s.body_ed, ime, view.right - view.left, sc(13), SCALE.get())
    })
}

pub(super) fn current_popover(_note: &StickyNote, el: &NotesEditLayout, rl: &RichLayout) -> Option<SelectionPopover> {
    STATE.with_borrow(|s| {
        if s.focus != NotesFocus::Body || s.body_ed.dragging || !s.body_ed.has_sel() || s.ctx_menu.is_some() {
            return None;
        }
        let (lo, hi) = s.body_ed.sel_range();
        let brc = to_phys(el.body_rc);
        let origin = (brc.left, brc.top - sc(s.scroll_y));
        let anchor = rl.selection_anchor_top(lo, hi, origin, brc)?;
        let bounds = r(0, 44, el.w, el.footer_top);
        Some(compute_selection_popover(anchor, bounds, SCALE.get()))
    })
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

pub(super) fn pt_in(rc: RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

pub(super) struct NotesListLayout {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) retry_btn: Option<RECT>,
    pub(super) search_btn: RECT,
    pub(super) export_btn: RECT,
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
    pub(super) cards: Vec<(u64, RECT, RECT, RECT, RECT)>,
    pub(super) scroll_max: i32,
}

pub(super) struct NotesEditLayout {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) back_btn: RECT,
    pub(super) help_btn: RECT,
    pub(super) undo_btn: RECT,
    pub(super) redo_btn: RECT,
    pub(super) pin_btn: RECT,
    pub(super) copy_btn: RECT,
    pub(super) del_btn: RECT,
    pub(super) paper: RECT,
    pub(super) title_rc: RECT,
    pub(super) meta_rc: RECT,
    pub(super) body_rc: RECT,
    pub(super) footer_top: i32,
    pub(super) swatches: Vec<(RECT, u8)>,
    pub(super) theme_lbl_rc: RECT,
}

pub(super) fn compute_list_layout(items: &[StickyNote], undo: bool) -> NotesListLayout {
    let (w, h) = panel_size();
    let header_h = 46;
    let footer_h = 40;
    let footer_top = h - footer_h;
    let new_btn = lrect(w - 72, 9, w - 12, 37);
    let search_bar = search_bar_rect();
    let (export_btn, search_right) = if let Some(sb) = search_bar {
        (lrect(sb.right + 6, sb.top, w - 12, sb.bottom), new_btn.left - 6)
    } else {
        let right = new_btn.left - 6;
        (lrect(right - EXPORT_W, 9, right, 37), right - EXPORT_W - 6)
    };
    let search_btn = lrect(search_right - 30, 9, search_right, 37);
    let retry_btn = notes::failed().then(|| lrect(10, 9, search_btn.left - 6, 37));
    let (filter_all, filter_dots, list_top) = if let Some(sb) = search_bar {
        let fa = lrect(12, sb.bottom + 8, 52, sb.bottom + 28);
        let mut dots = Vec::with_capacity(COLOR_PRESETS.len());
        let gap = 4;
        let area_l = fa.right + 8;
        let cell_w = ((w - 12 - area_l - gap * 11) / 12).max(14);
        for i in 0..COLOR_PRESETS.len() {
            let x = area_l + i as i32 * (cell_w + gap);
            dots.push((lrect(x, sb.bottom + 8, x + cell_w, sb.bottom + 28), i as u8));
        }
        (Some(fa), dots, sb.bottom + 36)
    } else {
        (None, Vec::new(), header_h + 8)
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
        w, h, retry_btn, search_btn, export_btn, new_btn, search_bar, filter_all, filter_dots,
        list_top, list_bot, undo_bar, undo_btn, footer_top, toggle_all_btn, cards, scroll_max,
    }
}

pub(super) fn compute_edit_layout(_note: &StickyNote) -> NotesEditLayout {
    let (w, h) = panel_size();
    let head_h = 46;
    let foot_h = 62;
    let footer_top = h - foot_h;
    let back_btn = lrect(10, 9, 64, 37);
    let del_btn = lrect(w - 36, 9, w - 10, 37);
    let copy_btn = lrect(w - 64, 9, w - 38, 37);
    let pin_btn = lrect(w - 146, 9, w - 68, 37);
    let redo_btn = lrect(pin_btn.left - 30, 9, pin_btn.left - 4, 37);
    let undo_btn = lrect(redo_btn.left - 28, 9, redo_btn.left - 2, 37);
    let help_btn = lrect(undo_btn.left - 28, 9, undo_btn.left - 2, 37);

    let paper = lrect(0, head_h, w, footer_top);
    let title_rc = lrect(14, head_h + 9, w - 14, head_h + 35);
    let meta_rc = lrect(14, head_h + 35, w - 14, head_h + 52);
    let body_top = head_h + 60;
    let body_rc = lrect(14, body_top, w - 14, footer_top - 8);

    let mut swatches = Vec::with_capacity(COLOR_PRESETS.len());
    let gap = 6;
    let sw = 18;
    for i in 0..COLOR_PRESETS.len() {
        let x = 14 + (i % 6) as i32 * (sw + gap);
        let y = footer_top + 10 + (i / 6) as i32 * (sw + 6);
        swatches.push((lrect(x, y, x + sw, y + sw), i as u8));
    }
    let theme_lbl_rc = lrect(164, footer_top + 10, w - 14, h - 10);
    NotesEditLayout {
        w, h, back_btn, help_btn, undo_btn, redo_btn, pin_btn, copy_btn, del_btn,
        paper, title_rc, meta_rc, body_rc, footer_top, swatches, theme_lbl_rc,
    }
}

fn remember_frame(hits: Vec<(RECT, Act)>, undo: Option<std::time::Duration>) {
    STATE.with_borrow_mut(|s| s.painted = hits);
    let hw = FH.get();
    if hw.is_null() { return; }
    unsafe {
        if let Some(left) = undo { SetTimer(hw, UNDO_TIMER, left.as_millis() as u32 + 1, None); }
        else { KillTimer(hw, UNDO_TIMER); }
    }
}

pub(super) fn remember_editor(id: u64, el: &NotesEditLayout) {
    let mut v = vec![
        (to_phys(el.back_btn), Act::NotesBack),
        (to_phys(el.help_btn), Act::NotesHelpToggle),
        (to_phys(el.undo_btn), Act::NotesUndoText),
        (to_phys(el.redo_btn), Act::NotesRedoText),
        (to_phys(el.pin_btn), Act::NotesPin(id)),
        (to_phys(el.copy_btn), Act::NotesCopy(id)),
        (to_phys(el.del_btn), Act::NotesDelete(id)),
        (to_phys(el.title_rc), Act::NotesTitleInput),
        (to_phys(el.body_rc), Act::NotesBodyInput),
    ];
    for &(sr, idx) in &el.swatches { v.push((to_phys(sr), Act::NotesSetColor(idx))); }
    remember_frame(v, None);
}

pub(super) fn card_hot(over: Option<Act>, id: u64) -> bool {
    matches!(over, Some(Act::NotesOpen(i) | Act::NotesPin(i) | Act::NotesCopy(i) | Act::NotesDelete(i)) if i == id)
}

pub(super) fn remember_list(ll: &NotesListLayout, over: Option<Act>, can_edit: bool, can_export: bool, undo: Option<std::time::Duration>) {
    let mut v = Vec::new();
    v.push((to_phys(ll.search_btn), Act::NotesSearchToggle));
    if can_export { v.push((to_phys(ll.export_btn), Act::NotesExport)); }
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

pub(super) fn hits() -> Vec<(RECT, Act)> { STATE.with_borrow(|s| s.painted.clone()) }

pub(super) fn hit_at(x: i32, y: i32) -> Option<(RECT, Act)> {
    STATE.with_borrow(|s| s.painted.iter().rev().copied()
        .find(|(rc, _)| x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom))
}

pub(super) fn shortcut_hint() -> String {
    nativebar_common::shortcuts::cached(ScAction::BarNotes).display()
}

pub(super) unsafe fn run_act(hw: HWND, a: Act) {
    match a {
        Act::NotesRetry => notes::retry(),
        Act::NotesExport => {
            if let Err(message) = notes::export_all() {
                set_toast(message.to_string());
            }
        }
        Act::NotesNew => {
            let Some(n) = notes::create(false) else { return };
            STATE.with_borrow_mut(|s| {
                s.too_long = false;
                s.editing_id = Some(n.id);
                s.body_ed.sync_from_note(n.id, &n.content);
                s.title_ed.clear();
                s.focus = NotesFocus::Title;
                s.help_open = false;
                s.ctx_menu = None;
                s.scroll_y = 0;
            });
            repaint_bar();
        }
        Act::NotesSearchToggle => STATE.with_borrow_mut(|s| {
            s.search_open = !s.search_open;
            s.search_ed.clear();
            if s.search_open { s.focus = NotesFocus::Search; }
            else { s.search_query.clear(); s.filter_color = None; s.focus = NotesFocus::None; }
            s.scroll_y = 0;
        }),
        Act::NotesSearchInput => STATE.with_borrow_mut(|s| { s.focus = NotesFocus::Search; s.search_ed.preedit.clear(); }),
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
                s.body_ed.sync_from_note(id, &n.content);
                s.title_ed.clear();
                s.focus = NotesFocus::Body;
                s.help_open = false;
                s.ctx_menu = None;
                s.scroll_y = 0;
            });
        }
        Act::NotesPin(id) => if let Some(n) = notes::get(id) {
            notes::set_pinned(id, !n.pinned);
            repaint_bar();
        },
        Act::NotesCopy(id) => copy_smart(hw, id),
        Act::NotesDelete(id) => if notes::delete(id) {
            STATE.with_borrow_mut(|s| {
                if s.editing_id == Some(id) {
                    s.editing_id = None; s.focus = NotesFocus::None; s.help_open = false; s.ctx_menu = None; s.scroll_y = 0; s.layout_cache.clear();
                }
            });
            repaint_bar();
        },
        Act::NotesUndo => { let _ = notes::undo_delete(); repaint_bar(); }
        Act::NotesToggleAllDesktop => { notes::toggle_desktop_visible(); repaint_bar(); }
        Act::NotesBack => STATE.with_borrow_mut(|s| {
            s.editing_id = None; s.focus = NotesFocus::None; s.help_open = false; s.ctx_menu = None; s.scroll_y = 0; s.layout_cache.clear();
        }),
        Act::NotesTitleInput => {
            notes::retry();
            STATE.with_borrow_mut(|s| { s.focus = NotesFocus::Title; s.body_ed.preedit.clear(); });
        }
        Act::NotesBodyInput => {
            notes::retry();
            STATE.with_borrow_mut(|s| { s.focus = NotesFocus::Body; s.title_ed.preedit.clear(); });
        }
        Act::NotesUndoText => if let Some(id) = is_editing() && STATE.with_borrow_mut(|s| s.body_ed.undo()) {
            commit_body(id, false);
            if let Some(n) = notes::get(id) { adjust_scroll_to_caret(&n, &compute_edit_layout(&n)); }
            set_toast(t!("Undone", "已撤销").to_string());
        },
        Act::NotesRedoText => if let Some(id) = is_editing() && STATE.with_borrow_mut(|s| s.body_ed.redo()) {
            commit_body(id, false);
            if let Some(n) = notes::get(id) { adjust_scroll_to_caret(&n, &compute_edit_layout(&n)); }
            set_toast(t!("Redone", "已重做").to_string());
        },
        Act::NotesHelpToggle => STATE.with_borrow_mut(|s| {
            s.help_open = !s.help_open;
            s.ctx_menu = None;
        }),
        Act::NotesFormat(bit) => if let Some(id) = is_editing() {
            let changed = STATE.with_borrow_mut(|s| { s.focus = NotesFocus::Body; s.body_ed.toggle_mark(bit) });
            if changed { commit_body(id, true); }
        },
        Act::NotesSetColor(c) => if let Some(id) = is_editing() { notes::set_color(id, c); },
        _ => {}
    }
    InvalidateRect(hw, null(), 0);
}

pub(super) unsafe fn on_wheel(hw: HWND, delta: i16) {
    let mut rem = WHEEL_REM.get();
    let dy = wheel::wheel_scroll_px(&mut rem, delta, 48);
    WHEEL_REM.set(rem);
    if dy == 0 { return; }
    let max_s = if let Some(id) = is_editing() {
        notes::get(id).map_or(0, |n| {
            let el = compute_edit_layout(&n);
            let rl = body_layout(&n, el.body_rc);
            let view = to_phys(el.body_rc);
            rl.max_scroll((view.bottom - view.top).max(1))
        })
    } else {
        compute_list_layout(&filtered_notes(), notes::undo_remaining().is_some()).scroll_max
    };
    STATE.with_borrow_mut(|s| { s.scroll_y = (s.scroll_y - dy).clamp(0, max_s); });
    InvalidateRect(hw, null(), 0);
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
        let hit = || hit_at(336, 428).map(|(_, act)| act);
        let before = compute_list_layout(&items, true);
        remember_list(&before, Some(Act::NotesUndo), true, true, Some(std::time::Duration::from_millis(1)));
        let after = compute_list_layout(&items, false);
        assert_eq!(hit(), Some(Act::NotesUndo));
        remember_list(&after, None, true, true, None);
        assert_eq!(hit(), Some(Act::NotesOpen(5)));
        remember_list(&after, Some(Act::NotesOpen(5)), true, true, None);
        assert_eq!(hit(), Some(Act::NotesDelete(5)));
        STATE.with_borrow_mut(|s| *s = NotesPanelState::new());
    }

    #[test]
    fn export_stays_next_to_search_even_when_filters_hide_every_note() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            SCALE.set(scale);
            BAR_ROOM.set(sc(650));
            for expanded in [false, true] {
                STATE.with_borrow_mut(|s| s.search_open = expanded);
                let ll = compute_list_layout(&[], false);
                let search = ll.search_bar.unwrap_or(ll.search_btn);
                assert!(search.right < ll.export_btn.left);
                assert_eq!(search.top, ll.export_btn.top);
                assert_eq!(search.bottom, ll.export_btn.bottom);
                assert!(ll.export_btn.right <= ll.w - 12);
                if !expanded { assert!(ll.export_btn.right < ll.new_btn.left); }
                let hit = |rc: RECT| hit_at(sc(rc.left + 4), sc(rc.top + 4)).map(|(_, a)| a);
                remember_list(&ll, None, true, true, None);
                assert_eq!(hit(ll.export_btn), Some(Act::NotesExport));
                assert_eq!(hit(search), Some(if expanded { Act::NotesSearchInput } else { Act::NotesSearchToggle }));
                remember_list(&ll, None, true, false, None);
                assert_eq!(hit(ll.export_btn), None);
            }
        }
        STATE.with_borrow_mut(|s| *s = NotesPanelState::new());
    }

    #[test]
    fn list_and_editor_layouts_fit_inside_panel_without_md_block_buttons() {
        for scale in [1.0, 1.25, 1.5] {
            SCALE.set(scale);
            BAR_ROOM.set(sc(650));
            STATE.with_borrow_mut(|s| { s.search_open = true; s.editing_id = None; });
            let ll = compute_list_layout(&[], false);
            assert!(ll.new_btn.right <= ll.w);
            assert!(ll.search_btn.right < ll.new_btn.left);
            assert_eq!(ll.filter_dots.len(), COLOR_PRESETS.len());
            assert!(ll.list_bot <= ll.footer_top);
            assert!(ll.toggle_all_btn.right <= ll.w);

            let n = notes::sample_note("## Title\n- [ ] Task\n`code`");
            let el = compute_edit_layout(&n);
            assert!(el.back_btn.right < el.help_btn.left);
            assert!(el.help_btn.right < el.undo_btn.left);
            assert!(el.undo_btn.right < el.redo_btn.left);
            assert!(el.redo_btn.right < el.pin_btn.left);
            assert!(el.pin_btn.right < el.copy_btn.left);
            assert!(el.copy_btn.right < el.del_btn.left);
            assert!(el.meta_rc.bottom < el.body_rc.top);
            assert_eq!(el.swatches.len(), COLOR_PRESETS.len());
            assert!(el.swatches.iter().all(|(rc, _)| rc.right < el.theme_lbl_rc.left));
            remember_editor(n.id, &el);
            assert_eq!(hits().iter().filter(|(_, a)| *a == Act::NotesCopy(n.id)).count(), 1);
            assert!(hit_at(sc(el.w - 60), sc(el.footer_top + 23)).is_none());
            assert!(el.body_rc.bottom <= el.footer_top);
        }
        STATE.with_borrow_mut(|s| { *s = NotesPanelState::new(); });
    }
}
