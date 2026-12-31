//! Clock right-click menu and shared string/plural helpers for `appmenu`.

use super::*;

pub(crate) fn wstr_of(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

/// "1 window", "2 windows"; "3 个窗口" (no plural in Chinese).
pub(crate) fn window_count(n: usize) -> String {
    let w = match lang!() {
        i18n::Lang::Zh => "个窗口",
        i18n::Lang::En => if n == 1 { "window" } else { "windows" },
    };
    format!("{n} {w}")
}

/// Right-click menu of the clock: the date and time and the notification settings (#126), opening at screen x `cx`.
pub(crate) unsafe fn clock_menu(cx: i32) {
    let items = vec![
        fly::MItem::new(t!("Adjust date and time", "调整日期和时间")),
        fly::MItem::new(t!("Notification settings", "通知设置")),
        fly::MItem::new(t!("Show seconds", "显示秒数")).on(settings::clock_format::seconds()),
    ];
    fly::menu(cx, None, items, |i| {
        if i == 0 {
            // the classic applet opens at once with or without Explorer; the Settings page needs Explorer started first
            let _ = Command::new(nativebar_common::launch::system_program("control.exe")).arg("timedate.cpl").creation_flags(NO_WINDOW).spawn();
        } else if i == 2 {
            toggle_seconds();
        } else {
            open(&wide("ms-settings:notifications"));
        }
    });
}
