//! Inline custom-countdown input state (with Chinese IME) for the Calendar flyout.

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
    let today = local_ymd();
    let picked = pick_day();
    let t_s = crate::lunar::days_from_civil(today.0, today.1 as u32, today.2 as u32);
    let p_s = crate::lunar::days_from_civil(picked.0, picked.1 as u32, picked.2 as u32);
    if p_s > t_s {
        picked
    } else {
        crate::lunar::civil_from_days(t_s + 7)
    }
}

pub(super) fn set_focused(on: bool) {
    if CD_FOCUS.replace(on) != on && !on {
        CD_PREEDIT.set(String::new());
    }
}

pub(super) fn toggle_open() {
    let next = !CD_OPEN.get();
    CD_OPEN.set(next);
    if next {
        CD_DATE.set(target_date());
        CD_FOCUS.set(true);
    } else {
        CD_FOCUS.set(false);
        CD_PREEDIT.set(String::new());
    }
}

pub(super) fn sync_picked_date(day: Day) {
    if !CD_OPEN.get() { return; }
    let today = local_ymd();
    let t_s = crate::lunar::days_from_civil(today.0, today.1 as u32, today.2 as u32);
    let d_s = crate::lunar::days_from_civil(day.0, day.1 as u32, day.2 as u32);
    if d_s >= t_s {
        CD_DATE.set(day);
    }
}

pub(super) fn step_date(delta_days: i16) {
    let cur = target_date();
    let today = local_ymd();
    let t_s = crate::lunar::days_from_civil(today.0, today.1 as u32, today.2 as u32);
    let c_s = crate::lunar::days_from_civil(cur.0, cur.1 as u32, cur.2 as u32);
    let next = (c_s + i32::from(delta_days)).max(t_s);
    CD_DATE.set(crate::lunar::civil_from_days(next));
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
            let ctx = ImmGetContext(hw);
            if !ctx.is_null() {
                let pt = POINT { x: sc(28), y: sc(cm.cd_form_y + 24) };
                let area = RECT { left: pt.x, top: sc(cm.cd_form_y), right: pt.x + 1, bottom: sc(cm.cd_form_y + 28) };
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
