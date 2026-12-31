//! topbar: the power button, its menus and the keys in front of the pins.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;


mod actions;
mod dialog;
mod close;
mod paint;

pub(crate) use actions::{hibernate_glyph, power_confirm, power_question, power_verb, power_cancel, ask_power, restart_menu, sleep_menu, start_power, start_power_shown, visible_start_power, toggle_power_bit, has_other_accounts, switch_user};
pub(crate) use close::{close_bar, close_bar_confirmed};
pub(crate) use dialog::confirm;
pub(crate) use paint::{symbol_font, lead_keys, paint_lead};
#[cfg(test)]
use close::{CloseEnv, CloseOutcome, SavedProc, close_bar_with};

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeCloseEnv {
        ready_seq: Vec<bool>,
        ready_i: usize,
        start_ok: bool,
        overlay: Vec<SavedProc>,
        desktop: Vec<SavedProc>,
        log: Vec<String>,
    }

    impl FakeCloseEnv {
        fn new(ready_seq: Vec<bool>, start_ok: bool) -> Self {
            Self {
                ready_seq,
                ready_i: 0,
                start_ok,
                overlay: vec![SavedProc { exe: PathBuf::from(r"C:\Program Files\rust-explorer\rs-shell.exe"), arg: "--overlay" }],
                desktop: vec![SavedProc { exe: PathBuf::from(r"C:\Program Files\rust-explorer\rust-explorer.exe"), arg: "--desktop" }],
                log: vec![],
            }
        }
    }

    impl CloseEnv for FakeCloseEnv {
        fn explorer_ready(&mut self) -> bool {
            let v = self.ready_seq.get(self.ready_i).copied().unwrap_or_else(|| self.ready_seq.last().copied().unwrap_or(false));
            self.ready_i += 1;
            v
        }
        fn stop_overlay(&mut self) -> Vec<SavedProc> {
            self.log.push("stop_overlay".into());
            self.overlay.clone()
        }
        fn release_host(&mut self) {
            self.log.push("release_host".into());
        }
        fn stop_desktop(&mut self) -> Vec<SavedProc> {
            self.log.push("stop_desktop".into());
            self.desktop.clone()
        }
        fn start_explorer(&mut self) -> bool {
            self.log.push("start_explorer".into());
            self.start_ok
        }
        fn sleep_tick(&mut self) {
            self.log.push("sleep".into());
        }
        fn cleanup_failed_explorer(&mut self) {
            self.log.push("cleanup_failed_explorer".into());
        }
        fn respawn(&mut self, procs: &[SavedProc]) {
            for p in procs {
                self.log.push(format!("respawn:{}", p.arg));
            }
        }
        fn restore_host(&mut self) {
            self.log.push("restore_host".into());
        }
        fn close_window(&mut self) {
            self.log.push("close_window".into());
        }
    }

    #[test]
    fn every_power_action_has_its_own_question() {
        let qs: Vec<&str> = (0..=6).map(power_question).collect();
        assert!(qs.iter().all(|q| q.ends_with('?') || q.ends_with('？') || q.ends_with(" ?")), "{qs:?}");
        for (i, a) in qs.iter().enumerate() {
            assert!(qs.iter().skip(i + 1).all(|b| a != b), "two actions share a question: {qs:?}");
        }
    }

    #[test]
    fn closes_directly_when_explorer_is_already_ready() {
        let mut env = FakeCloseEnv::new(vec![true], true);
        assert_eq!(close_bar_with(&mut env, 5), CloseOutcome::Closed);
        assert_eq!(env.log, ["stop_overlay", "close_window"]);
    }

    #[test]
    fn hidden_native_taskbar_still_counts_as_ready_and_closes_directly() {
        // settings::explorer_ready() checks shell window + Shell_TrayWnd owner PID, not visibility.
        let mut env = FakeCloseEnv::new(vec![true], false);
        assert_eq!(close_bar_with(&mut env, 5), CloseOutcome::Closed);
        assert_eq!(env.log, ["stop_overlay", "close_window"]);
    }

    #[test]
    fn replace_explorer_releases_host_and_desktop_before_starting_explorer() {
        let mut env = FakeCloseEnv::new(vec![false, false, true, true], true);
        assert_eq!(close_bar_with(&mut env, 10), CloseOutcome::Closed);
        assert_eq!(env.log, ["stop_overlay", "release_host", "stop_desktop", "start_explorer", "sleep", "sleep", "close_window"]);
    }

    #[test]
    fn rolls_back_when_explorer_fails_to_start() {
        let mut env = FakeCloseEnv::new(vec![false], false);
        assert_eq!(close_bar_with(&mut env, 5), CloseOutcome::RolledBack);
        assert_eq!(env.log, ["stop_overlay", "release_host", "stop_desktop", "start_explorer", "cleanup_failed_explorer", "respawn:--desktop", "respawn:--overlay", "restore_host"]);
    }

    #[test]
    fn rolls_back_when_explorer_times_out() {
        let mut env = FakeCloseEnv::new(vec![false], true);
        assert_eq!(close_bar_with(&mut env, 3), CloseOutcome::RolledBack);
        assert_eq!(env.log, ["stop_overlay", "release_host", "stop_desktop", "start_explorer", "sleep", "sleep", "cleanup_failed_explorer", "respawn:--desktop", "respawn:--overlay", "restore_host"]);
    }

    #[test]
    fn find_other_ignores_host_hwnd_from_another_thread() {
        unsafe {
            let w = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP, -28000, -24900, 10, 10, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            assert!(!w.is_null());
            let prev = HOST_HWND.swap(w as isize, Relaxed);
            let target = w as usize;
            let seen_by_other = thread::spawn(move || find_other("STATIC") as usize == target).join().unwrap();
            HOST_HWND.store(prev, Relaxed);
            DestroyWindow(w);
            assert!(!seen_by_other);
        }
    }

    #[test]
    fn hibernate_glyph_is_the_clock() {
        assert_eq!(hibernate_glyph(), "\u{E823}");
    }
}
