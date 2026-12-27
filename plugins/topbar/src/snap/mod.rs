//! topbar: window move/size drag watch, visible frame helper, Win+1..9 switcher, and search pill text.

use super::*;

/// Watches window drag start/end for drag-cancel and monitor-move hooks (`appmenu/drag_hook.rs`).
pub(super) unsafe extern "system" fn snap_proc(_: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK, ev: u32, w: HWND, id: i32, _: i32, _: u32, _: u32) {
    if id != 0 || w.is_null() {
        return;
    }
    drag_watch(ev == 0x000A);
}

/// The window's visible frame (without the invisible resize borders Windows 10/11 add around it).
pub(super) unsafe fn frame(w: HWND) -> RECT {
    let mut r: RECT = zeroed();
    if DwmGetWindowAttribute(w, 9, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32) != 0 {
        GetWindowRect(w, &mut r);
    }
    r
}

/// Win+1..9: opens the n-th app button's pin, or brings its window up (a second press on the only window minimizes it,
/// with several windows each press moves on to the next one).
pub(super) unsafe fn win_num(n: usize) {
    let Some((wins, pin)) = BTNS.with_borrow(|b| b.get(n + 1).map(|b| (b.wins.clone(), b.pin))) else { return };
    if wins.is_empty() {
        if let Some(l) = pin.and_then(|p| PINS.with_borrow(|p2| p2.get(p).map(|x| x.lnk.clone()))) {
            open(&l);
        }
        return;
    }
    let fg = GetForegroundWindow();
    let Some(w) = buttons::next_in_group(&wins, fg) else { return };
    if wins.len() == 1 && w == fg {
        minimize(w);
    } else {
        bring(w);
    }
}

/// The end of what was typed (the pill is narrow), with a caret.
pub(super) fn pill_text(q: &str) -> String {
    let skip = q.chars().count().saturating_sub(16);
    format!("{}|", q.chars().skip(skip).collect::<String>())
}
