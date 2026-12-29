//! Owner-drawn To-Do input box, Chinese IME composition, and Calendar flyout UI state.

use super::*;
use windows_sys::Win32::UI::Input::Ime::*;

thread_local! {
    static TODO_FOCUS: Cell<bool> = const { Cell::new(false) };
    static TODO_DRAFT: RefCell<String> = const { RefCell::new(String::new()) };
    static CAL_PREEDIT: RefCell<String> = const { RefCell::new(String::new()) };
    static TODO_DRAFT_REM: Cell<Option<(u8, u8)>> = const { Cell::new(None) };
    static TODO_REM_OPEN: Cell<bool> = const { Cell::new(false) };
    static TODO_EDIT_REM: Cell<Option<(u64, u8, u8)>> = const { Cell::new(None) };
    static TODO_SHOW_ALL: Cell<bool> = const { Cell::new(false) };
    static TODO_SCROLL: Cell<usize> = const { Cell::new(0) };
    static NOTIF_COLLAPSED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn reset_on_open() {
    TODO_FOCUS.set(false);
    TODO_DRAFT.set(String::new());
    CAL_PREEDIT.set(String::new());
    TODO_DRAFT_REM.set(None);
    TODO_REM_OPEN.set(false);
    TODO_EDIT_REM.set(None);
    TODO_SCROLL.set(0);
}

pub(super) fn focused() -> bool { TODO_FOCUS.get() }
pub(super) fn set_focused(on: bool) {
    if TODO_FOCUS.replace(on) != on && !on {
        CAL_PREEDIT.set(String::new());
    }
}

pub(super) fn draft() -> String { TODO_DRAFT.with_borrow(Clone::clone) }
pub(super) fn preedit() -> String { CAL_PREEDIT.with_borrow(Clone::clone) }
pub(super) fn draft_rem() -> Option<(u8, u8)> { TODO_DRAFT_REM.get() }
pub(super) fn rem_open() -> bool { TODO_REM_OPEN.get() || TODO_EDIT_REM.get().is_some() }
pub(super) fn edit_rem() -> Option<(u64, u8, u8)> { TODO_EDIT_REM.get() }
pub(super) fn show_all() -> bool { TODO_SHOW_ALL.get() }
pub(super) fn scroll() -> usize { TODO_SCROLL.get() }
pub(super) fn set_scroll(v: usize) { TODO_SCROLL.set(v); }
pub(super) fn notif_collapsed() -> bool { NOTIF_COLLAPSED.get() }

pub(super) fn toggle_notif_collapsed() {
    NOTIF_COLLAPSED.set(!NOTIF_COLLAPSED.get());
}

pub(super) fn toggle_show_all() {
    TODO_SHOW_ALL.set(!TODO_SHOW_ALL.get());
    TODO_SCROLL.set(0);
}

pub(super) fn toggle_draft_rem() {
    TODO_EDIT_REM.set(None);
    let open = !TODO_REM_OPEN.get();
    TODO_REM_OPEN.set(open);
    if open && TODO_DRAFT_REM.get().is_none() {
        let now = unsafe { crate::display_now() };
        TODO_DRAFT_REM.set(Some(crate::todo::step_hm(now.wHour as u8, now.wMinute as u8, 15)));
    }
}

pub(super) fn toggle_edit_rem(id: u64, existing: Option<(u8, u8)>) {
    TODO_REM_OPEN.set(false);
    if TODO_EDIT_REM.get().is_some_and(|(cur, _, _)| cur == id) {
        TODO_EDIT_REM.set(None);
        return;
    }
    let (h, m) = existing.unwrap_or_else(|| {
        let now = unsafe { crate::display_now() };
        crate::todo::step_hm(now.wHour as u8, now.wMinute as u8, 15)
    });
    TODO_EDIT_REM.set(Some((id, h, m)));
}

pub(super) fn step_active_rem(delta_mins: i16) {
    let next_hm = |h: u8, m: u8| {
        if delta_mins == i16::MAX {
            let now = unsafe { crate::display_now() };
            crate::todo::step_hm(now.wHour as u8, now.wMinute as u8, 15)
        } else {
            crate::todo::step_hm(h, m, delta_mins as i32)
        }
    };
    if let Some((id, h, m)) = TODO_EDIT_REM.get() {
        let (nh, nm) = next_hm(h, m);
        TODO_EDIT_REM.set(Some((id, nh, nm)));
    } else if TODO_REM_OPEN.get() {
        let (h, m) = TODO_DRAFT_REM.get().unwrap_or_else(|| {
            let now = unsafe { crate::display_now() };
            (now.wHour as u8, now.wMinute as u8)
        });
        TODO_DRAFT_REM.set(Some(next_hm(h, m)));
    }
}

pub(super) fn active_rem_hm() -> (u8, u8) {
    if let Some((_, h, m)) = TODO_EDIT_REM.get() {
        return (h, m);
    }
    TODO_DRAFT_REM.get().unwrap_or_else(|| {
        let now = unsafe { crate::display_now() };
        crate::todo::step_hm(now.wHour as u8, now.wMinute as u8, 15)
    })
}

pub(super) fn clear_active_rem() {
    if let Some((id, _, _)) = TODO_EDIT_REM.take() {
        crate::todo::set_reminder(id, None);
    } else {
        TODO_DRAFT_REM.set(None);
        TODO_REM_OPEN.set(false);
    }
}

pub(super) fn apply_active_rem() {
    if let Some((id, h, m)) = TODO_EDIT_REM.take() {
        crate::todo::set_reminder(id, Some((h, m)));
    } else {
        TODO_REM_OPEN.set(false);
    }
}

pub(super) fn close_rem_picker() -> bool {
    let had = rem_open();
    TODO_REM_OPEN.set(false);
    TODO_EDIT_REM.set(None);
    had
}

pub(super) fn submit() -> bool {
    let text = TODO_DRAFT.with_borrow(|s| s.clone());
    let rem = TODO_DRAFT_REM.get();
    if crate::todo::add(pick_day(), &text, rem).is_some() {
        TODO_DRAFT.set(String::new());
        CAL_PREEDIT.set(String::new());
        TODO_DRAFT_REM.set(None);
        TODO_REM_OPEN.set(false);
        TODO_SCROLL.set(0);
        true
    } else {
        false
    }
}

pub(super) fn handle_escape() -> bool {
    if close_rem_picker() {
        return true;
    }
    if TODO_FOCUS.get() {
        if !TODO_DRAFT.with_borrow(|s| s.is_empty()) {
            TODO_DRAFT.set(String::new());
            CAL_PREEDIT.set(String::new());
        } else {
            set_focused(false);
        }
        return true;
    }
    false
}

unsafe fn append_text(s: &str) {
    TODO_DRAFT.with_borrow_mut(|d| {
        let left = 80usize.saturating_sub(d.chars().count());
        d.extend(s.chars().filter(|ch| !ch.is_control()).take(left));
    });
}

pub(super) unsafe fn handle_char(hw: HWND, c: u32) -> bool {
    if !TODO_FOCUS.get() {
        return false;
    }
    match c {
        13 => {
            submit();
        }
        8 => {
            TODO_DRAFT.with_borrow_mut(|d| { let _ = d.pop(); });
        }
        127 => {
            TODO_DRAFT.with_borrow_mut(|d| {
                let end = d.trim_end().rfind(' ').map_or(0, |i| i + 1);
                d.truncate(end);
            });
        }
        22 => {
            if let Some(clip) = crate::shared::get_clip_text_capped(hw, 80) {
                let cleaned = clip.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ");
                append_text(&cleaned);
            }
        }
        c if c >= 32 => {
            if let Some(ch) = char::from_u32(c) {
                append_text(ch.encode_utf8(&mut [0; 4]));
            }
        }
        _ => return false,
    }
    true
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

pub(super) unsafe fn ime_message(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_IME_SETCONTEXT => return Some(DefWindowProcW(hw, msg, wp, lp & !(ISC_SHOWUICOMPOSITIONWINDOW as isize))),
        WM_IME_STARTCOMPOSITION => {
            CAL_PREEDIT.set(String::new());
            let cm = active_cal_metrics();
            let ctx = ImmGetContext(hw);
            if !ctx.is_null() {
                let pt = POINT { x: sc(32), y: sc(cm.todo_input_y + 24) };
                let area = RECT { left: pt.x, top: sc(cm.todo_input_y), right: pt.x + 1, bottom: sc(cm.todo_input_y + 30) };
                ImmSetCompositionWindow(ctx, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: pt, rcArea: area });
                ImmSetCandidateWindow(ctx, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: pt, rcArea: area });
                ImmReleaseContext(hw, ctx);
            }
        }
        WM_IME_COMPOSITION => {
            let ctx = ImmGetContext(hw);
            if ctx.is_null() { return None; }
            let flags = lp as u32;
            let result = (flags & GCS_RESULTSTR != 0).then(|| read_ime(ctx, GCS_RESULTSTR)).flatten();
            let pre = if flags & (GCS_COMPSTR | GCS_CURSORPOS) != 0 {
                read_ime(ctx, GCS_COMPSTR).unwrap_or_default()
            } else {
                String::new()
            };
            ImmReleaseContext(hw, ctx);
            CAL_PREEDIT.set(pre);
            if let Some(res) = result.filter(|s| !s.is_empty()) {
                append_text(&res);
            }
        }
        WM_IME_ENDCOMPOSITION => CAL_PREEDIT.set(String::new()),
        _ => return None,
    }
    refresh_calendar();
    InvalidateRect(hw, null(), 0);
    Some(0)
}
