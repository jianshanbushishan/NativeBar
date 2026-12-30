//! The wheel over the month card of the calendar.

use super::*;
use super::actions_panel::run_panel_act;

pub(super) mod glide;

/// The wheel over the month card turns its pages: up is the month before.
pub(super) unsafe fn month_wheel(hw: HWND, pt: POINT, wp: WPARAM) -> bool {
    wheel_at(hw, pt, wp, active_cal_metrics())
}

unsafe fn wheel_at(hw: HWND, mut pt: POINT, wp: WPARAM, cm: CalMetrics) -> bool {
    if ScreenToClient(hw, &mut pt) == 0 || !(sc(cm.cal_y)..sc(cm.cal_y + cm.cal_h)).contains(&pt.y) {
        return false;
    }
    let steps = crate::bar_input::wheel_notches(i32::MIN + 2, wp);
    if steps != 0 {
        for _ in 0..steps.abs() {
            run_panel_act(if steps > 0 { Act::CalPrev } else { Act::CalNext }, RECT::default(), 0);
        }
        refresh_calendar();
        hover_calendar(hw);
        InvalidateRect(hw, null(), 0);
    }
    true
}

#[test]
fn the_wheel_over_the_month_turns_its_pages() {
    unsafe {
        let hw = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP, 0, 0, 2000, 2000, null_mut(), null_mut(), GetModuleHandleW(null()), null());
        assert!(!hw.is_null());
        let cm = cal_metrics();
        let wheel = |y: i32, delta: i16| {
            let mut point = POINT { x: 20, y };
            assert_ne!(ClientToScreen(hw, &mut point), 0);
            wheel_at(hw, point, (delta as u16 as usize) << 16, cm)
        };
        CAL.set((2026, 1));
        assert!(wheel(sc(cm.cal_y + 20), 120)); // up
        assert_eq!(CAL.get(), (2025, 12));
        assert!(wheel(sc(cm.cal_y + 20), -240));
        assert_eq!(CAL.get(), (2026, 2));
        assert!(wheel(sc(cm.cal_y + 20), -40) && CAL.get() == (2026, 2)); // a third of a notch
        assert!(!wheel(sc(cm.bottom_y + 20), -120)); // bottom To-Do/Pomodoro card
        assert_eq!(CAL.get(), (2026, 2));
        DestroyWindow(hw);
    }
}
