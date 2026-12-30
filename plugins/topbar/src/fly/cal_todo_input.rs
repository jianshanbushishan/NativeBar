//! Owner-drawn To-Do input box, Chinese IME composition, and Calendar flyout UI state.

use super::*;
use windows_sys::Win32::UI::Input::Ime::*;

type Day = (i32, i32, i32);
pub(super) type Moment = (Day, (u8, u8));

fn shift(((y, m, d), (h, min)): Moment, delta: i32) -> Moment {
    let serial = calendar::days_from_civil(y, m as u32, d as u32);
    let days = (i32::from(h) * 60 + i32::from(min) + delta).div_euclid(24 * 60);
    (cal_wheel::glide::day_date(serial + days), crate::todo::step_hm(h, min, delta))
}

fn in_fifteen_minutes(day: Option<Day>) -> Moment {
    let now = unsafe { crate::display_now() };
    let today = (now.wYear as i32, now.wMonth as i32, now.wDay as i32);
    let hm = (now.wHour as u8, now.wMinute as u8);
    // Opening the picker on another day respects that choice. The +15m shortcut
    // always means fifteen minutes from now, even across New Year.
    let target = shift((today, hm), 15);
    match day {
        Some(picked) if picked != today => (picked, target.1),
        _ => target,
    }
}

fn select(day: Day) {
    CAL.set((day.0, day.1));
    SELDAY.set(day);
}

#[derive(Default)]
struct Draft {
    text: String,
    reminder: Option<(u8, u8)>,
    failed_day: Option<Day>,
}

thread_local! {
    static TODO_FOCUS: Cell<bool> = const { Cell::new(false) };
    static TODO_ADD_OPEN: Cell<bool> = const { Cell::new(false) };
    static TODO_DRAFT: RefCell<Draft> = RefCell::default();
    static CAL_PREEDIT: RefCell<String> = const { RefCell::new(String::new()) };
    static TODO_REM_OPEN: Cell<bool> = const { Cell::new(false) };
    static TODO_EDIT_REM: Cell<Option<(u64, Moment)>> = const { Cell::new(None) };
    static TODO_SHOW_ALL: Cell<bool> = const { Cell::new(false) };
    static TODO_SCROLL: Cell<usize> = const { Cell::new(0) };
    static NOTIF_COLLAPSED: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn reset_on_open() {
    TODO_FOCUS.set(false);
    if let Some(day) = TODO_DRAFT.with_borrow(|d| d.failed_day) {
        select(day);
        TODO_ADD_OPEN.set(true);
    } else {
        TODO_DRAFT.set(Draft::default());
        TODO_ADD_OPEN.set(false);
    }
    CAL_PREEDIT.set(String::new());
    TODO_REM_OPEN.set(false);
    TODO_EDIT_REM.set(None);
    TODO_SCROLL.set(0);
}

pub(super) fn add_open() -> bool {
    TODO_ADD_OPEN.get() || TODO_FOCUS.get() || TODO_REM_OPEN.get() || !TODO_DRAFT.with_borrow(|d| d.text.is_empty())
}

pub(super) fn toggle_add_open() {
    if add_open() {
        TODO_ADD_OPEN.set(false);
        set_focused(false);
        TODO_REM_OPEN.set(false);
    } else {
        TODO_ADD_OPEN.set(true);
        set_focused(true);
    }
}

pub(super) fn focused() -> bool { TODO_FOCUS.get() }
pub(super) fn set_focused(on: bool) {
    if TODO_FOCUS.replace(on) != on && !on {
        CAL_PREEDIT.set(String::new());
    }
}

pub(super) fn draft() -> String { TODO_DRAFT.with_borrow(|d| d.text.clone()) }
pub(super) fn preedit() -> String { CAL_PREEDIT.with_borrow(Clone::clone) }
pub(super) fn draft_rem() -> Option<(u8, u8)> { TODO_DRAFT.with_borrow(|d| d.reminder) }
fn set_draft_rem(reminder: Option<(u8, u8)>) { TODO_DRAFT.with_borrow_mut(|d| d.reminder = reminder); }
pub(super) fn rem_open() -> bool { TODO_REM_OPEN.get() || TODO_EDIT_REM.get().is_some() }
pub(super) fn edit_rem() -> Option<(u64, Moment)> { TODO_EDIT_REM.get() }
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
    if open && draft_rem().is_none() {
        let (day, hm) = in_fifteen_minutes(Some(pick_day()));
        select(day);
        set_draft_rem(Some(hm));
    }
}

pub(super) fn toggle_edit_rem(item: &crate::todo::TodoItem) {
    TODO_REM_OPEN.set(false);
    if TODO_EDIT_REM.get().is_some_and(|(cur, _)| cur == item.id) {
        TODO_EDIT_REM.set(None);
        return;
    }
    let at = item.reminder.map_or_else(|| in_fifteen_minutes(Some(item.date)), |hm| (item.date, hm));
    TODO_EDIT_REM.set(Some((item.id, at)));
}

pub(super) fn step_active_rem(delta_mins: i16) {
    let step = |at| {
        if delta_mins == i16::MAX { in_fifteen_minutes(None) } else { shift(at, i32::from(delta_mins)) }
    };
    if let Some((id, at)) = TODO_EDIT_REM.get() {
        TODO_EDIT_REM.set(Some((id, step(at))));
    } else if TODO_REM_OPEN.get() && let Some(hm) = draft_rem() {
        let (day, next) = step((pick_day(), hm));
        select(day);
        set_draft_rem(Some(next));
    }
}

pub(super) fn active_rem_hm() -> (u8, u8) {
    edit_rem().map(|(_, (_, hm))| hm).or_else(draft_rem).unwrap_or_default()
}

pub(super) fn clear_active_rem() {
    if let Some((id, _)) = TODO_EDIT_REM.get() {
        if crate::todo::set_reminder(id, None) {
            TODO_EDIT_REM.set(None);
        }
    } else {
        set_draft_rem(None);
        TODO_REM_OPEN.set(false);
    }
}

pub(super) fn apply_active_rem() {
    if let Some((id, at)) = TODO_EDIT_REM.get() {
        if crate::todo::set_reminder(id, Some(at)) {
            if !show_all() { select(at.0); }
            TODO_EDIT_REM.set(None);
        }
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
    submit_with(pick_day(), crate::todo::add)
}

fn submit_with(day: Day, save: impl FnOnce(Day, &str, Option<(u8, u8)>) -> Option<u64>) -> bool {
    let text = draft();
    if text.trim().is_empty() { return false; }
    if save(day, &text, draft_rem()).is_some() {
        TODO_DRAFT.set(Draft::default());
        CAL_PREEDIT.set(String::new());
        TODO_REM_OPEN.set(false);
        TODO_ADD_OPEN.set(false);
        set_focused(false);
        TODO_SCROLL.set(0);
        true
    } else {
        TODO_DRAFT.with_borrow_mut(|d| d.failed_day = Some(day));
        set_focused(true);
        false
    }
}

pub(super) fn handle_escape() -> bool {
    if close_rem_picker() {
        return true;
    }
    if TODO_FOCUS.get() || TODO_ADD_OPEN.get() {
        if !TODO_DRAFT.with_borrow(|d| d.text.is_empty()) {
            TODO_DRAFT.set(Draft::default());
            CAL_PREEDIT.set(String::new());
        } else {
            set_focused(false);
            TODO_ADD_OPEN.set(false);
        }
        return true;
    }
    false
}

unsafe fn append_text(s: &str) {
    TODO_DRAFT.with_borrow_mut(|d| {
        let left = 80usize.saturating_sub(d.text.chars().count());
        d.text.extend(s.chars().filter(|ch| !ch.is_control()).take(left));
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
            TODO_DRAFT.with_borrow_mut(|d| { let _ = d.text.pop(); });
        }
        127 => {
            TODO_DRAFT.with_borrow_mut(|d| {
                let end = d.text.trim_end().rfind(' ').map_or(0, |i| i + 1);
                d.text.truncate(end);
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
            let b = start_bento::bento_compute();
            let ctx = ImmGetContext(hw);
            if !ctx.is_null() {
                let pt = POINT { x: sc(b.todo_input.left + 8), y: sc(b.todo_input.bottom - 2) };
                let area = start_bento::to_phys(b.todo_input);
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
    InvalidateRect(hw, null(), 0);
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reminder_steps_move_the_date_in_both_directions() {
        assert_eq!(shift(((2026, 12, 31), (23, 55)), 15), ((2027, 1, 1), (0, 10)));
        assert_eq!(shift(((2028, 3, 1), (0, 0)), -5), ((2028, 2, 29), (23, 55)));
    }

    #[test]
    fn failed_add_keeps_text_date_and_reminder_until_success() {
        let date = (2026, 12, 31);
        TODO_DRAFT.set(Draft { text: "保留".into(), ..Draft::default() });
        set_draft_rem(Some((23, 51)));
        assert!(!submit_with(date, |_, _, _| None));
        assert!(focused());
        reset_on_open();
        assert_eq!(pick_day(), date);
        assert!(submit_with(date, |_, text, rem| {
            assert_eq!(text, "保留");
            assert_eq!(rem, Some((23, 51)));
            Some(1)
        }));
        assert!(draft().is_empty());
        assert!(draft_rem().is_none());
    }
}
