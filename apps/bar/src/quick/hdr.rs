//! The HDR shortcut (#2480): switches on a thread of its own, then the bar says above the taskbar how it went.

use super::*;
use crate::BAR;
use windows_sys::Win32::Foundation::HWND;
use nativebar_common::hdr::{Toggled, toggle};

/// From the keyboard hook. Displays go dark for a moment while they switch: presses in between are dropped.
pub(crate) fn hdr_key() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    crate::shared::spawn_one(&BUSY, || {
        let done = match toggle() {
            Toggled::Off => 0,
            Toggled::On => 1,
            Toggled::NoDisplay => 2,
            Toggled::Refused => 3,
        };
        unsafe { PostMessageW(BAR.load(Relaxed) as HWND, crate::HDR_DONE, done, 0) };
    });
}

fn hdr_text(done: usize) -> &'static str {
    match done {
        0 => t!("HDR is off", "HDR 已关闭"),
        1 => t!("HDR is on", "HDR 已打开"),
        2 => t!("No display supports HDR", "没有支持 HDR 的显示器"),
        _ => t!("Windows did not switch HDR", "Windows 未能切换 HDR"),
    }
}

pub(crate) unsafe fn hdr_notice(bar: HWND, done: usize) {
    crate::popups::say(bar, hdr_text(done).to_string());
}

#[cfg(test)]
mod tests {
    use super::hdr_text;

    #[test]
    fn every_outcome_says_something_else() {
        let texts: std::collections::HashSet<&str> = (0..4).map(hdr_text).collect();
        assert_eq!(texts.len(), 4);
    }
}
