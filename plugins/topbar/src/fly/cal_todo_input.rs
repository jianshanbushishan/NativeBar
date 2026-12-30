//! Owner-drawn To-Do input box, Chinese IME composition, and floating Date+Time reminder state.

use super::*;
use windows_sys::Win32::UI::Input::Ime::*;

pub(super) type Day = (i32, i32, i32);
pub(super) type Moment = (Day, (u8, u8));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RemTarget {
    Draft,
    Item(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PendingRem {
    pub(super) target: RemTarget,
    pub(super) at: Moment,
    pub(super) has_existing: bool,
    pub(super) anchor_y: i32,
}

fn shift(((y, m, d), (h, min)): Moment, delta: i32) -> Moment {
    let serial = calendar::days_from_civil(y, m as u32, d as u32);
    let days = (i32::from(h) * 60 + i32::from(min) + delta).div_euclid(24 * 60);
    (cal_wheel::glide::day_date(serial + days), crate::todo::step_hm(h, min, delta))
}

pub(super) fn shift_day(day: Day, delta_days: i32) -> Day {
    let serial = calendar::days_from_civil(day.0, day.1 as u32, day.2 as u32);
    cal_wheel::glide::day_date(serial + delta_days)
}

fn now_moment() -> Moment {
    let now = unsafe { crate::display_now() };
    ((now.wYear as i32, now.wMonth as i32, now.wDay as i32), (now.wHour as u8, now.wMinute as u8))
}

fn in_minutes_from_now(mins: i32, fixed_day: Option<Day>) -> Moment {
    let (today, hm) = now_moment();
    let target = shift((today, hm), mins);
    match fixed_day {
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
    reminder: Option<Moment>,
    failed_day: Option<Day>,
}

thread_local! {
    static TODO_FOCUS: Cell<bool> = const { Cell::new(false) };
    static TODO_ADD_OPEN: Cell<bool> = const { Cell::new(false) };
    static TODO_DRAFT: RefCell<Draft> = RefCell::default();
    static CAL_PREEDIT: RefCell<String> = const { RefCell::new(String::new()) };
    static PENDING_REM: Cell<Option<PendingRem>> = const { Cell::new(None) };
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
    PENDING_REM.set(None);
    TODO_SCROLL.set(0);
}

pub(super) fn add_open() -> bool {
    TODO_ADD_OPEN.get()
        || TODO_FOCUS.get()
        || PENDING_REM.get().is_some_and(|p| p.target == RemTarget::Draft)
        || !TODO_DRAFT.with_borrow(|d| d.text.is_empty())
}

pub(super) fn toggle_add_open() {
    if add_open() {
        TODO_ADD_OPEN.set(false);
        set_focused(false);
        if PENDING_REM.get().is_some_and(|p| p.target == RemTarget::Draft) {
            PENDING_REM.set(None);
        }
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
pub(super) fn draft_rem_moment() -> Option<Moment> { TODO_DRAFT.with_borrow(|d| d.reminder) }
pub(super) fn draft_rem() -> Option<(u8, u8)> { TODO_DRAFT.with_borrow(|d| d.reminder.map(|(_, hm)| hm)) }
fn set_draft_rem_moment(reminder: Option<Moment>) { TODO_DRAFT.with_borrow_mut(|d| d.reminder = reminder); }

pub(super) fn pending_rem() -> Option<PendingRem> { PENDING_REM.get() }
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

pub(super) fn toggle_draft_rem(anchor_y: i32) {
    if PENDING_REM.get().is_some_and(|p| p.target == RemTarget::Draft) {
        PENDING_REM.set(None);
        return;
    }
    let existing = draft_rem_moment();
    let at = existing.unwrap_or_else(|| in_minutes_from_now(15, None));
    PENDING_REM.set(Some(PendingRem {
        target: RemTarget::Draft,
        at,
        has_existing: existing.is_some(),
        anchor_y,
    }));
}

pub(super) fn toggle_edit_rem(item: &crate::todo::TodoItem, anchor_y: i32) {
    if PENDING_REM.get().is_some_and(|p| p.target == RemTarget::Item(item.id)) {
        PENDING_REM.set(None);
        return;
    }
    let at = item.reminder.map_or_else(|| in_minutes_from_now(15, Some(item.date)), |hm| (item.date, hm));
    PENDING_REM.set(Some(PendingRem {
        target: RemTarget::Item(item.id),
        at,
        has_existing: item.reminder.is_some(),
        anchor_y,
    }));
}

fn mutate_pending(f: impl FnOnce(&mut Moment)) {
    if let Some(mut p) = PENDING_REM.get() {
        f(&mut p.at);
        PENDING_REM.set(Some(p));
    }
}

/// 0 = today, 1 = tomorrow, 2 = +2d, 3 = +7d
pub(super) fn set_rem_date_preset(preset: u8) {
    let today = local_ymd();
    let delta = match preset {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 7,
    };
    let day = shift_day(today, delta);
    mutate_pending(|at| at.0 = day);
}

pub(super) fn step_rem_date(delta_days: i16) {
    let today = local_ymd();
    let t_ser = calendar::days_from_civil(today.0, today.1 as u32, today.2 as u32);
    mutate_pending(|at| {
        let c_ser = calendar::days_from_civil(at.0.0, at.0.1 as u32, at.0.2 as u32);
        let next = (c_ser + i32::from(delta_days)).max(t_ser);
        at.0 = cal_wheel::glide::day_date(next);
    });
}

/// Quick time shortcuts: 0 => +15m, 1 => +1h, 2 => 09:00, 3 => 14:00, 4 => 18:00, 5 => 21:00
pub(super) fn apply_rem_time_quick(idx: u8) {
    mutate_pending(|at| match idx {
        0 => *at = in_minutes_from_now(15, None),
        1 => *at = in_minutes_from_now(60, None),
        2 => at.1 = (9, 0),
        3 => at.1 = (14, 0),
        4 => at.1 = (18, 0),
        _ => at.1 = (21, 0),
    });
}

pub(super) fn step_rem_hour(delta: i8) {
    mutate_pending(|at| {
        let next = (i32::from(at.1.0) + i32::from(delta)).rem_euclid(24) as u8;
        at.1.0 = next;
    });
}

pub(super) fn step_rem_min(delta: i8) {
    mutate_pending(|at| {
        let next = (i32::from(at.1.1) + i32::from(delta)).rem_euclid(60) as u8;
        at.1.1 = next;
    });
}

pub(super) fn active_rem_moment() -> Moment {
    PENDING_REM.get().map_or_else(|| in_minutes_from_now(15, None), |p| p.at)
}

pub(super) fn clear_active_rem() {
    let Some(p) = PENDING_REM.get() else { return };
    match p.target {
        RemTarget::Item(id) => {
            if crate::todo::set_reminder(id, None) {
                PENDING_REM.set(None);
            }
        }
        RemTarget::Draft => {
            set_draft_rem_moment(None);
            PENDING_REM.set(None);
        }
    }
}

pub(super) fn apply_active_rem() {
    let Some(p) = PENDING_REM.get() else { return };
    match p.target {
        RemTarget::Item(id) => {
            if crate::todo::set_reminder(id, Some(p.at)) {
                PENDING_REM.set(None);
            }
        }
        RemTarget::Draft => {
            set_draft_rem_moment(Some(p.at));
            PENDING_REM.set(None);
        }
    }
}

pub(super) fn close_rem_picker() -> bool {
    PENDING_REM.replace(None).is_some()
}

/// Short human-friendly date tag for the reminder summary badge & row chip.
pub(super) fn format_rem_day_short(day: Day, today: Day) -> String {
    let diff = calendar::days_from_civil(day.0, day.1 as u32, day.2 as u32)
        - calendar::days_from_civil(today.0, today.1 as u32, today.2 as u32);
    match diff {
        0 => t!("Сегодня", "Today", zh: "今天", tw: "今天").to_string(),
        1 => t!("Завтра", "Tomorrow", zh: "明天", tw: "明天").to_string(),
        2 => t!("Послезавтра", "In 2d", zh: "后天", tw: "後天").to_string(),
        _ => format!("{}/{}", day.1, day.2),
    }
}

/// Full date label inside the date stepper row (e.g. "2026-12-31 周四").
pub(super) fn format_rem_date_full(day: Day, today: Day) -> String {
    let wk = crate::lunar::weekday_short(day.0, day.1, day.2);
    if day.0 == today.0 {
        format!("{:02}月{:02}日 {wk}", day.1, day.2)
    } else {
        format!("{:04}-{:02}-{:02} {wk}", day.0, day.1, day.2)
    }
}

pub(super) fn submit() -> bool {
    let day = draft_rem_moment().map_or_else(pick_day, |(d, _)| d);
    submit_with(day, crate::todo::add)
}

fn submit_with(day: Day, save: impl FnOnce(Day, &str, Option<(u8, u8)>) -> Option<u64>) -> bool {
    let text = draft();
    if text.trim().is_empty() { return false; }
    if save(day, &text, draft_rem()).is_some() {
        TODO_DRAFT.set(Draft::default());
        CAL_PREEDIT.set(String::new());
        PENDING_REM.set(None);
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
    fn floating_reminder_hour_and_minute_wrap_independently_and_cancel_leaves_draft_intact() {
        reset_on_open();
        let today = local_ymd();
        set_draft_rem_moment(Some((today, (10, 30))));
        toggle_draft_rem(300);
        assert!(pending_rem().is_some());
        step_rem_hour(-11);
        assert_eq!(active_rem_moment().1, (23, 30));
        step_rem_min(-35);
        assert_eq!(active_rem_moment().1, (23, 55));
        set_rem_date_preset(1);
        assert_eq!(active_rem_moment().0, shift_day(today, 1));
        assert!(close_rem_picker());
        assert_eq!(draft_rem_moment(), Some((today, (10, 30))), "canceling must not mutate draft");
        toggle_draft_rem(300);
        apply_rem_time_quick(3);
        assert_eq!(active_rem_moment().1, (14, 0));
        apply_active_rem();
        assert_eq!(draft_rem(), Some((14, 0)));
        reset_on_open();
    }

    #[test]
    fn failed_add_keeps_text_date_and_reminder_until_success() {
        let date = (2026, 12, 31);
        TODO_DRAFT.set(Draft { text: "保留".into(), ..Draft::default() });
        set_draft_rem_moment(Some((date, (23, 51))));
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
