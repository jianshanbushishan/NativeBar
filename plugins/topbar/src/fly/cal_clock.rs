//! Calendar flyout live clock formatting and visibility/layout rules (#2709).
//! Pure layout helpers live here so `calendar.rs`, `layout.rs`, `tiles.rs`,
//! and `draw/pages/cal.rs` stay in sync and testable.

use super::*;

pub(super) const CAL_CLOCK_H: i32 = 76;

/// Height of the live digital clock header above the calendar month grid (logical px).
pub(super) fn cal_clock_height(show_clock: bool) -> i32 {
    if show_clock { CAL_CLOCK_H } else { 0 }
}

/// Whether the Notifications section is shown in the calendar flyout.
pub(super) fn cal_show_notifs(hide_opt: bool) -> bool {
    !hide_opt
}

/// Vertical layout of the calendar flyout sections in logical px.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CalMetrics {
    pub(super) clock_h: i32,
    pub(super) note_y: i32,
    pub(super) total_h: i32,
    pub(super) show_clock: bool,
    pub(super) show_notifs: bool,
}

pub(super) fn cal_metrics_for(show_clock_opt: bool, hide_notifs: bool) -> CalMetrics {
    let clock_h = cal_clock_height(show_clock_opt);
    let show_notifs = cal_show_notifs(hide_notifs);
    let note_y = clock_h + CAL_H;
    let total_h = note_y + if show_notifs { NOTES_H } else { 0 };
    CalMetrics { clock_h, note_y, total_h, show_clock: clock_h > 0, show_notifs }
}

pub(super) fn cal_metrics() -> CalMetrics {
    cal_metrics_for(
        crate::opt(Opt::CalClock) != 0,
        crate::opt(Opt::CalNoNotifs) != 0,
    )
}

pub(super) fn cal_clock_on() -> bool { cal_metrics().show_clock }
pub(super) fn cal_notifs_on() -> bool { cal_metrics().show_notifs }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClockMode {
    System,
    H12,
    H24,
}

/// Picks 12h/24h/system formatting for the calendar live clock from topbar's clock settings.
pub(super) fn resolve_clock_mode(hour_setting: u8, forced_24h: Option<bool>, has_offset: bool) -> ClockMode {
    match hour_setting {
        12 => ClockMode::H12,
        24 => ClockMode::H24,
        _ if forced_24h.unwrap_or(has_offset) => ClockMode::H24,
        _ => ClockMode::System,
    }
}

/// Pure digital clock formatting with seconds (`HH:MM:SS` or `h:mm:ss AM/PM`).
pub(super) fn format_clock_hms(hour: u16, minute: u16, second: u16, mode: ClockMode) -> String {
    let (h, m, s) = (hour % 24, minute % 60, second % 60);
    match mode {
        ClockMode::H12 => {
            let h12 = match h % 12 { 0 => 12, v => v };
            let suffix = if h < 12 { "AM" } else { "PM" };
            format!("{h12}:{m:02}:{s:02} {suffix}")
        }
        ClockMode::H24 | ClockMode::System => format!("{h:02}:{m:02}:{s:02}"),
    }
}

/// Formats `t` with seconds for the Calendar live clock, honoring topbar's 12h/24h preferences.
pub(super) unsafe fn cal_clock_time(t: &SYSTEMTIME) -> String {
    let (off, h24) = crate::clock_prefs();
    match resolve_clock_mode(crate::settings::clock_format::hour_mode(), h24, off.is_some()) {
        ClockMode::H24 => format_clock_hms(t.wHour, t.wMinute, t.wSecond, ClockMode::H24),
        ClockMode::H12 => {
            let mut buf = [0u16; 40];
            let pat = wide("h:mm:ss tt");
            let n = GetTimeFormatW(0x0400, 0, t, pat.as_ptr(), buf.as_mut_ptr(), buf.len() as i32);
            if n > 1 {
                String::from_utf16_lossy(&buf[..n as usize - 1])
            } else {
                format_clock_hms(t.wHour, t.wMinute, t.wSecond, ClockMode::H12)
            }
        }
        ClockMode::System => {
            let mut buf = [0u16; 40];
            let n = GetTimeFormatW(0x0400, 0, t, null(), buf.as_mut_ptr(), buf.len() as i32);
            if n > 1 {
                String::from_utf16_lossy(&buf[..n as usize - 1])
            } else {
                format_clock_hms(t.wHour, t.wMinute, t.wSecond, ClockMode::H24)
            }
        }
    }
}

/// Full localized date line shown under the Calendar live clock.
pub(super) unsafe fn cal_clock_date(t: &SYSTEMTIME) -> String {
    let mut buf = [0u16; 80];
    let n = GetDateFormatW(0x0400, 2 /* DATE_LONGDATE */, t, null(), buf.as_mut_ptr(), buf.len() as i32);
    if n > 1 {
        String::from_utf16_lossy(&buf[..n as usize - 1])
    } else {
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_height_and_visibility_helpers_respect_options() {
        assert_eq!(cal_clock_height(false), 0);
        assert_eq!(cal_clock_height(true), CAL_CLOCK_H);
        assert!(cal_show_notifs(false));
        assert!(!cal_show_notifs(true));
    }

    #[test]
    fn calendar_metrics_shrink_compactly_when_sections_are_hidden() {
        let full = cal_metrics_for(false, false);
        assert_eq!((full.clock_h, full.note_y, full.total_h), (0, CAL_H, CAL_H + NOTES_H));

        let with_clock = cal_metrics_for(true, false);
        assert_eq!(with_clock.clock_h, CAL_CLOCK_H);
        assert_eq!(with_clock.note_y, CAL_CLOCK_H + CAL_H);
        assert_eq!(with_clock.total_h, CAL_CLOCK_H + CAL_H + NOTES_H);

        let clock_only = cal_metrics_for(true, true);
        assert_eq!(clock_only.total_h, CAL_CLOCK_H + CAL_H);
        assert!(!clock_only.show_notifs && clock_only.show_clock);

        let bare = cal_metrics_for(false, true);
        assert_eq!(bare.total_h, CAL_H);
    }

    #[test]
    fn clock_mode_and_hms_formatting_cover_12h_and_24h() {
        assert_eq!(resolve_clock_mode(24, Some(false), false), ClockMode::H24);
        assert_eq!(resolve_clock_mode(12, Some(true), true), ClockMode::H12);
        assert_eq!(resolve_clock_mode(0, Some(true), false), ClockMode::H24);
        assert_eq!(resolve_clock_mode(0, Some(false), true), ClockMode::System);
        assert_eq!(resolve_clock_mode(0, None, true), ClockMode::H24);
        assert_eq!(resolve_clock_mode(0, None, false), ClockMode::System);

        assert_eq!(format_clock_hms(0, 5, 9, ClockMode::H24), "00:05:09");
        assert_eq!(format_clock_hms(13, 45, 59, ClockMode::H24), "13:45:59");
        assert_eq!(format_clock_hms(23, 59, 59, ClockMode::H24), "23:59:59");
        assert_eq!(format_clock_hms(0, 5, 9, ClockMode::H12), "12:05:09 AM");
        assert_eq!(format_clock_hms(12, 0, 0, ClockMode::H12), "12:00:00 PM");
        assert_eq!(format_clock_hms(13, 7, 8, ClockMode::H12), "1:07:08 PM");
        assert_eq!(format_clock_hms(23, 59, 59, ClockMode::H12), "11:59:59 PM");
    }
}
