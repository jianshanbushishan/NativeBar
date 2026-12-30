//! Inline custom-countdown composer state (Calendar-linked target date + Chinese IME) for the Calendar flyout.

use super::*;
use windows_sys::Win32::UI::Input::Ime::*;

type Day = (i32, i32, i32);

thread_local! {
    static CD_OPEN: Cell<bool> = const { Cell::new(false) };
    static CD_FOCUS: Cell<bool> = const { Cell::new(false) };
    static CD_DRAFT: RefCell<String> = const { RefCell::new(String::new()) };
    static CD_PREEDIT: RefCell<String> = const { RefCell::new(String::new()) };
    static CD_DATE: Cell<Day> = const { Cell::new((0, 0, 0)) };
}

fn serial(d: Day) -> i32 {
    crate::lunar::days_from_civil(d.0, d.1 as u32, d.2 as u32)
}

fn clamp_future(day: Day, today: Day) -> Day {
    if serial(day) >= serial(today) { day } else { today }
}

fn initial_target(today: Day, picked: Day) -> Day {
    if serial(picked) >= serial(today) {
        picked
    } else {
        crate::lunar::civil_from_days(serial(today) + 7)
    }
}

pub(super) fn reset_on_open() {
    CD_OPEN.set(false);
    CD_FOCUS.set(false);
    CD_DRAFT.set(String::new());
    CD_PREEDIT.set(String::new());
    CD_DATE.set((0, 0, 0));
}

pub(super) fn open() -> bool { CD_OPEN.get() }
pub(super) fn focused() -> bool { CD_OPEN.get() && CD_FOCUS.get() }
pub(super) fn draft() -> String { CD_DRAFT.with_borrow(Clone::clone) }
pub(super) fn preedit() -> String { CD_PREEDIT.with_borrow(Clone::clone) }

pub(super) fn target_date() -> Day {
    let cur = CD_DATE.get();
    if cur.0 != 0 { return cur; }
    initial_target(local_ymd(), pick_day())
}

pub(super) fn days_until_target() -> i32 {
    (serial(target_date()) - serial(local_ymd())).max(0)
}

pub(super) fn set_focused(on: bool) {
    if CD_FOCUS.replace(on) != on && !on {
        CD_PREEDIT.set(String::new());
    }
}

/// Opens the countdown composer bound to `day` (clamped to `>= today`), syncing the calendar view and focusing input.
pub(super) fn open_for_day(day: Day) {
    let target = clamp_future(day, local_ymd());
    CD_OPEN.set(true);
    CD_DATE.set(target);
    CAL.set((target.0, target.1));
    SELDAY.set(target);
    CD_FOCUS.set(true);
    CD_PREEDIT.set(String::new());
}

/// Toggles the composer from the Countdown card's `+ Custom` button, syncing calendar highlight to the target date.
pub(super) fn toggle_open() {
    let next = !CD_OPEN.get();
    CD_OPEN.set(next);
    if next {
        let target = initial_target(local_ymd(), pick_day());
        CD_DATE.set(target);
        CAL.set((target.0, target.1));
        SELDAY.set(target);
        CD_FOCUS.set(true);
        CD_PREEDIT.set(String::new());
    } else {
        CD_FOCUS.set(false);
        CD_PREEDIT.set(String::new());
        CD_DATE.set((0, 0, 0));
    }
}

/// Syncs `CD_DATE` when the user clicks a day on the calendar grid while the composer is open.
/// Past dates are ignored so `CD_DATE` stays on a valid today-or-future target; valid picks keep input focused.
pub(super) fn sync_picked_date(day: Day) {
    if !CD_OPEN.get() { return; }
    let today = local_ymd();
    if serial(day) >= serial(today) {
        CD_DATE.set(day);
        CD_FOCUS.set(true);
    }
}

/// Snaps the calendar month and selected day back to the composer's active target date.
pub(super) fn jump_calendar_to_target() {
    let d = target_date();
    CAL.set((d.0, d.1));
    SELDAY.set(d);
    if CD_OPEN.get() {
        CD_FOCUS.set(true);
    }
}

/// Jumps the calendar to a countdown tile's date (and binds it as the active target if the composer is open).
pub(super) fn jump_calendar_to(day: Day) {
    CAL.set((day.0, day.1));
    SELDAY.set(day);
    sync_picked_date(day);
}

pub(super) fn submit() -> bool {
    let name = draft();
    if name.trim().is_empty() { return false; }
    let date = target_date();
    if crate::countdown::add(&name, date).is_some() {
        CD_DRAFT.set(String::new());
        CD_PREEDIT.set(String::new());
        CD_OPEN.set(false);
        CD_FOCUS.set(false);
        CD_DATE.set((0, 0, 0));
        true
    } else {
        false
    }
}

pub(super) fn handle_escape() -> bool {
    if !CD_OPEN.get() { return false; }
    CD_OPEN.set(false);
    CD_FOCUS.set(false);
    CD_PREEDIT.set(String::new());
    CD_DATE.set((0, 0, 0));
    true
}

fn append_text(s: &str) {
    CD_DRAFT.with_borrow_mut(|d| {
        let left = 24usize.saturating_sub(d.chars().count());
        d.extend(s.chars().filter(|ch| !ch.is_control()).take(left));
    });
}

pub(super) unsafe fn handle_char(hw: HWND, c: u32) -> bool {
    if !focused() { return false; }
    match c {
        13 => { submit(); }
        8 => { CD_DRAFT.with_borrow_mut(|d| { let _ = d.pop(); }); }
        127 => {
            CD_DRAFT.with_borrow_mut(|d| {
                let end = d.trim_end().rfind(' ').map_or(0, |i| i + 1);
                d.truncate(end);
            });
        }
        22 => {
            if let Some(clip) = crate::shared::get_clip_text_capped(hw, 24) {
                append_text(&clip.replace(['\r', '\n', '\t'], " "));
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
            CD_PREEDIT.set(String::new());
            let cm = active_cal_metrics();
            let (_, in_rc, _) = cd_form_rects(CAL_W, cm);
            let ctx = ImmGetContext(hw);
            if !ctx.is_null() {
                let pt = POINT { x: in_rc.left + sc(8), y: in_rc.bottom - sc(4) };
                ImmSetCompositionWindow(ctx, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: pt, rcArea: in_rc });
                ImmSetCandidateWindow(ctx, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: pt, rcArea: in_rc });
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
            CD_PREEDIT.set(pre);
            if let Some(res) = result.filter(|s| !s.is_empty()) {
                append_text(&res);
            }
        }
        WM_IME_ENDCOMPOSITION => CD_PREEDIT.set(String::new()),
        _ => return None,
    }
    refresh_calendar();
    InvalidateRect(hw, null(), 0);
    Some(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_linked_composer_binds_syncs_clamps_and_jumps() {
        let prev_cal = CAL.get();
        let prev_sel = SELDAY.get();
        reset_on_open();

        let today = local_ymd();
        let today_s = serial(today);
        let past = crate::lunar::civil_from_days(today_s - 5);
        let future = crate::lunar::civil_from_days(today_s + 12);
        let future2 = crate::lunar::civil_from_days(today_s + 40);
        let week_ahead = crate::lunar::civil_from_days(today_s + 7);

        // open_for_day clamps past dates to today and focuses input
        open_for_day(past);
        assert!(open() && focused());
        assert_eq!(target_date(), today);
        assert_eq!(days_until_target(), 0);
        assert_eq!(CAL.get(), (today.0, today.1));
        assert_eq!(SELDAY.get(), today);

        // open_for_day with a future date binds directly to it
        open_for_day(future);
        assert!(open() && focused());
        assert_eq!(target_date(), future);
        assert_eq!(days_until_target(), 12);
        assert_eq!(CAL.get(), (future.0, future.1));
        assert_eq!(SELDAY.get(), future);

        // sync_picked_date ignores past days and restores focus on valid future picks
        set_focused(false);
        sync_picked_date(past);
        assert_eq!(target_date(), future);
        sync_picked_date(future2);
        assert_eq!(target_date(), future2);
        assert_eq!(days_until_target(), 40);
        assert!(focused());

        // jump_calendar_to_target snaps calendar back from another month and keeps focus
        CAL.set((past.0, past.1));
        SELDAY.set(past);
        set_focused(false);
        jump_calendar_to_target();
        assert_eq!(CAL.get(), (future2.0, future2.1));
        assert_eq!(SELDAY.get(), future2);
        assert!(focused());

        // Escape closes composer and clears focus
        assert!(handle_escape());
        assert!(!open() && !focused());

        // toggle_open with past SELDAY falls back to today + 7 and syncs calendar
        SELDAY.set(past);
        CAL.set((past.0, past.1));
        toggle_open();
        assert!(open() && focused());
        assert_eq!(target_date(), week_ahead);
        assert_eq!(days_until_target(), 7);
        assert_eq!(CAL.get(), (week_ahead.0, week_ahead.1));
        assert_eq!(SELDAY.get(), week_ahead);

        // jump_calendar_to updates calendar and syncs target while open
        jump_calendar_to(future);
        assert_eq!(CAL.get(), (future.0, future.1));
        assert_eq!(SELDAY.get(), future);
        assert_eq!(target_date(), future);

        // toggle_open closes composer cleanly
        toggle_open();
        assert!(!open() && !focused());

        // toggle_open with future SELDAY binds directly to it and syncs calendar
        SELDAY.set(future2);
        CAL.set((past.0, past.1));
        toggle_open();
        assert!(open() && focused());
        assert_eq!(target_date(), future2);
        assert_eq!(CAL.get(), (future2.0, future2.1));
        assert_eq!(SELDAY.get(), future2);
        toggle_open();
        assert!(!open() && !focused());

        reset_on_open();
        CAL.set(prev_cal);
        SELDAY.set(prev_sel);
    }
}
