//! topbar flyouts: fractional WM_MOUSEWHEEL accumulation for Start and calendar flyouts.

use super::*;

const WHEEL_UNIT: i32 = 120;

thread_local! {
    static START_WHEEL_ACC: Cell<i32> = const { Cell::new(0) };
}

/// Resets Start's fractional wheel accumulator so sub-detent remainders never leak across sessions or views.
pub(super) fn reset_start_wheel() {
    START_WHEEL_ACC.set(0);
}

/// Accumulates fractional `WM_MOUSEWHEEL` deltas (`120` per detent) into proportional pixels (`step_px` per detent).
/// Positive `delta` (wheel up) emits positive pixels; reversing direction resets any leftover remainder first.
pub(super) fn wheel_scroll_px(rem: &mut i32, delta: i16, step_px: i32) -> i32 {
    let d = i32::from(delta);
    if d == 0 || step_px <= 0 {
        return 0;
    }
    if (*rem > 0 && d < 0) || (*rem < 0 && d > 0) {
        *rem = 0;
    }
    let unit = i64::from(WHEEL_UNIT);
    let total = i64::from(*rem) + i64::from(d) * i64::from(step_px);
    *rem = (total % unit) as i32;
    (total / unit).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Accumulates fractional `WM_MOUSEWHEEL` deltas into whole 120-unit detents (positive = up, negative = down).
/// Reversing direction resets any leftover remainder first.
pub(super) fn wheel_detents(acc: &mut i32, delta: i16) -> i32 {
    let d = i32::from(delta);
    if d == 0 {
        return 0;
    }
    if (*acc > 0 && d < 0) || (*acc < 0 && d > 0) {
        *acc = 0;
    }
    let unit = i64::from(WHEEL_UNIT);
    let total = i64::from(*acc) + i64::from(d);
    *acc = (total % unit) as i32;
    (total / unit).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

pub(super) fn start_wheel_steps(delta: i16) -> i32 {
    let mut acc = START_WHEEL_ACC.get();
    let steps = wheel_detents(&mut acc, delta);
    START_WHEEL_ACC.set(acc);
    steps
}

/// Handles `WM_MOUSEWHEEL` for `Kind::Start`: routes to the Bento Start Menu paging/scrolling handler.
pub(super) unsafe fn wheel_start(hw: HWND, delta: i16) {
    start_bento::wheel_bento(hw, delta);
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP_PX: i32 = 60;

    #[test]
    fn pixel_scroll_standard_mouse_detents() {
        let mut rem = 0;
        assert_eq!(wheel_scroll_px(&mut rem, 120, STEP_PX), 60);
        assert_eq!(rem, 0);
        assert_eq!(wheel_scroll_px(&mut rem, -120, STEP_PX), -60);
        assert_eq!(rem, 0);
        assert_eq!(wheel_scroll_px(&mut rem, 240, STEP_PX), 120);
        assert_eq!(rem, 0);
        assert_eq!(wheel_scroll_px(&mut rem, -240, STEP_PX), -120);
        assert_eq!(rem, 0);
    }

    #[test]
    fn pixel_scroll_touchpad_fractional_bursts() {
        // Single tiny Precision Touchpad event (+10) scrolls proportionally by 5 logical px, not 80 px.
        let mut rem = 0;
        assert_eq!(wheel_scroll_px(&mut rem, 10, STEP_PX), 5);
        assert_eq!(rem, 0);

        // Twelve +10 events sum to exact +60 logical px (= one +120 detent) with zero overshoot.
        let mut rem = 0;
        let total: i32 = (0..12).map(|_| wheel_scroll_px(&mut rem, 10, STEP_PX)).sum();
        assert_eq!((total, rem), (60, 0));

        // Twelve -10 events sum to exact -60 logical px.
        let total_down: i32 = (0..12).map(|_| wheel_scroll_px(&mut rem, -10, STEP_PX)).sum();
        assert_eq!((total_down, rem), (-60, 0));

        // Sub-pixel deltas carry remainder accurately until whole pixels complete.
        let mut rem = 0;
        assert_eq!(wheel_scroll_px(&mut rem, 1, STEP_PX), 0);
        assert_eq!(rem, 60);
        assert_eq!(wheel_scroll_px(&mut rem, 1, STEP_PX), 1);
        assert_eq!(rem, 0);

        // Odd fractional bursts (+7 x 12 = 84 units -> 84 * 60 / 120 = 42 px exact).
        let mut rem = 0;
        let total_odd: i32 = (0..12).map(|_| wheel_scroll_px(&mut rem, 7, STEP_PX)).sum();
        assert_eq!((total_odd, rem), (42, 0));
    }

    #[test]
    fn pixel_scroll_resets_remainder_on_direction_reversal() {
        let mut rem = 0;
        assert_eq!(wheel_scroll_px(&mut rem, 1, STEP_PX), 0);
        assert_eq!(rem, 60);
        // Reversing drops the positive remainder instead of cancelling against it.
        assert_eq!(wheel_scroll_px(&mut rem, -1, STEP_PX), 0);
        assert_eq!(rem, -60);
        assert_eq!(wheel_scroll_px(&mut rem, -1, STEP_PX), -1);
        assert_eq!(rem, 0);

        // Negative remainder resets cleanly on upward reversal too.
        assert_eq!(wheel_scroll_px(&mut rem, -1, STEP_PX), 0);
        assert_eq!(rem, -60);
        assert_eq!(wheel_scroll_px(&mut rem, 120, STEP_PX), 60);
        assert_eq!(rem, 0);
    }

    #[test]
    fn detent_scroll_accumulates_fractional_deltas_and_multi_steps() {
        let mut acc = 0;
        for i in 1..=11 {
            assert_eq!(wheel_detents(&mut acc, 10), 0);
            assert_eq!(acc, i * 10);
        }
        assert_eq!(wheel_detents(&mut acc, 10), 1);
        assert_eq!(acc, 0);

        // Multi-detent event emits exact whole steps and keeps remainder.
        assert_eq!(wheel_detents(&mut acc, 250), 2);
        assert_eq!(acc, 10);
        assert_eq!(wheel_detents(&mut acc, 110), 1);
        assert_eq!(acc, 0);

        // Standard detents in both directions.
        assert_eq!(wheel_detents(&mut acc, 120), 1);
        assert_eq!(wheel_detents(&mut acc, -120), -1);
        assert_eq!(wheel_detents(&mut acc, 240), 2);
        assert_eq!(wheel_detents(&mut acc, -240), -2);
        assert_eq!(acc, 0);
    }

    #[test]
    fn detent_scroll_resets_on_direction_reversal() {
        let mut acc = 0;
        assert_eq!(wheel_detents(&mut acc, 100), 0);
        assert_eq!(acc, 100);
        assert_eq!(wheel_detents(&mut acc, -10), 0);
        assert_eq!(acc, -10);
        assert_eq!(wheel_detents(&mut acc, -110), -1);
        assert_eq!(acc, 0);

        assert_eq!(wheel_detents(&mut acc, -100), 0);
        assert_eq!(wheel_detents(&mut acc, 120), 1);
        assert_eq!(acc, 0);
    }

    #[test]
    fn zero_delta_and_extreme_values_are_safe() {
        let mut rem = 42;
        assert_eq!(wheel_scroll_px(&mut rem, 0, STEP_PX), 0);
        assert_eq!(rem, 42);
        assert_eq!(wheel_scroll_px(&mut rem, 120, 0), 0);
        assert_eq!(rem, 42);

        let mut acc = 55;
        assert_eq!(wheel_detents(&mut acc, 0), 0);
        assert_eq!(acc, 55);

        // Extreme i16 bounds never overflow or panic.
        let mut rem = 0;
        assert_eq!(wheel_scroll_px(&mut rem, i16::MIN, STEP_PX), -16384);
        assert_eq!(rem, 0);
        assert_eq!(wheel_scroll_px(&mut rem, i16::MAX, STEP_PX), 16383);
        assert_eq!(rem, 60);

        let mut acc = 0;
        assert_eq!(wheel_detents(&mut acc, i16::MIN), -273);
        assert_eq!(acc, -8);
        assert_eq!(wheel_detents(&mut acc, i16::MAX), 273);
        assert_eq!(acc, 7);
    }

    #[test]
    fn reset_start_wheel_clears_accumulator() {
        reset_start_wheel();
        assert_eq!(start_wheel_steps(100), 0);
        reset_start_wheel();
        // After reset, leftover remainders do not trigger an immediate step.
        assert_eq!(start_wheel_steps(20), 0);
        reset_start_wheel();
    }
}
