//! The rule for a tray icon update (NIF_ICON), kept free of Windows types so it can be tested on any host.
//!
//! Apps blink by alternating a real icon with an empty frame (#622). Keep the last good image
//! through the off phase so a missed or unreadable on frame cannot leave a permanent hole.

#[derive(Default)]
pub(crate) enum Blink {
    #[default]
    On,
    Off { until: u64 },
    // Ignore duplicate empty frames until the sender actually supplies an on frame.
    Recovered,
}

impl Blink {
    pub fn off(&self) -> bool { matches!(self, Self::Off { .. }) }

    pub fn hide(&mut self, now: u64) -> bool {
        if !matches!(self, Self::On) { return false; }
        // Allow normal blinking, then restore on the next scheduled status sweep.
        *self = Self::Off { until: now + 1200 };
        true
    }

    pub fn show(&mut self) {
        *self = Self::On;
    }

    pub fn recover(&mut self, now: u64) -> bool {
        if !matches!(self, Self::Off { until } if now >= *until) { return false; }
        *self = Self::Recovered;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_blink_ends_with_the_new_icon() {
        let mut blink = Blink::default();
        assert!(blink.hide(100));
        assert!(blink.off());
        blink.show();
        assert!(!blink.off());
        assert!(!blink.recover(5000));
        assert!(blink.hide(5100));
    }

    #[test]
    fn repeated_empty_frames_cannot_postpone_or_undo_recovery() {
        let mut blink = Blink::default();
        assert!(blink.hide(100));
        assert!(!blink.hide(1100));
        assert!(!blink.recover(1299));
        assert!(blink.recover(1300));
        assert!(!blink.off());
        assert!(!blink.recover(1301));
        assert!(!blink.hide(1400));
        blink.show();
        assert!(blink.hide(1500));
    }
}
