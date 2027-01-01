//! Browsing a panel should not initialize a text service in the bar.
//! Only disassociate our own newly created, non-editing top-level windows.
//! Once editing starts, keep the default context through the window lifetime.
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::{Acquire, Release}};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{Input::Ime::{IACE_DEFAULT, ImmAssociateContextEx}, WindowsAndMessaging::*},
};

pub(crate) const PREPARE: u32 = WM_APP + 26;
static KEYBOARD_READY: AtomicBool = AtomicBool::new(false);
static START_PENDING: AtomicIsize = AtomicIsize::new(0);

pub(crate) fn keyboard_ready(ready: bool) { KEYBOARD_READY.store(ready, Release); }

/// Studio and the active flyout can coexist. Store the marker on each window,
/// so a replacement or fading panel cannot inherit the previous edit state.
pub(crate) unsafe fn defer(hw: HWND, type_to_search: bool) {
    if hw.is_null() { return; }
    // Standalone Start and a failed hook keep normal input from the outset.
    if type_to_search {
        if !KEYBOARD_READY.load(Acquire) { return; }
        START_PENDING.store(hw as isize, Release);
        if GetQueueStatus(QS_KEY) >> 16 != 0 {
            forget(hw);
            return;
        }
    }
    SetWindowLongPtrW(hw, GWLP_USERDATA, 1);
    if ImmAssociateContextEx(hw, null_mut(), 0) == 0 {
        SetWindowLongPtrW(hw, GWLP_USERDATA, 0);
        forget(hw);
    }
}

pub(crate) fn forget(hw: HWND) {
    let _ = START_PENDING.compare_exchange(hw as isize, 0, Release, Acquire);
}

pub(crate) unsafe fn editing(hw: HWND) {
    if GetWindowLongPtrW(hw, GWLP_USERDATA) != 1 { return; }
    SetWindowLongPtrW(hw, GWLP_USERDATA, 0);
    if ImmAssociateContextEx(hw, null_mut(), IACE_DEFAULT) != 0 {
        forget(hw);
    } else {
        SetWindowLongPtrW(hw, GWLP_USERDATA, 1);
    }
}

/// The existing low-level hook runs before keyboard input is queued. Post a
/// payload-free notification ahead of it. Never consume, copy or replay a key,
/// wait for the UI, or call the input method from the hook.
pub(crate) unsafe fn before_key() {
    let hw = START_PENDING.load(Acquire) as HWND;
    if !hw.is_null() { PostMessageW(hw, PREPARE, 0, 0); }
}

#[test]
fn editing_reassociates_only_the_requested_window() {
    use windows_sys::Win32::UI::Input::Ime::{ImmGetContext, ImmReleaseContext};
    unsafe fn context(h: HWND) -> isize {
        let imc = ImmGetContext(h);
        if !imc.is_null() { ImmReleaseContext(h, imc); }
        imc as isize
    }
    unsafe {
        let make = || CreateWindowExW(0, windows_sys::core::w!("STATIC"), null_mut(), WS_POPUP,
            0, 0, 1, 1, null_mut(), null_mut(), null_mut(), null_mut());
        let (a, b) = (make(), make());
        assert!(!a.is_null() && !b.is_null());
        let initial = context(a);
        defer(a, false);
        defer(b, false);
        assert_eq!(context(a), 0);
        editing(a);
        editing(a);
        assert_eq!(context(a), initial);
        assert_eq!(context(b), 0);
        DestroyWindow(a);
        DestroyWindow(b);
    }
}
