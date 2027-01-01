//! Runtime scheduler for 3-mode AutoDark, echo-guarded global Windows light/dark theme sync,
//! and `--sandbox <minutes>` trial lease handling.

use super::*;
use nativebar_common::{
    autodark::{self, AutoDarkMode},
    ipc,
    style::Style,
};

const PERSONALIZE: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Tracks the last evaluated local minute so `autodark_rt::tick` performs zero registry/disk I/O
/// between minute boundaries.
#[derive(Default)]
struct ScheduleTracker {
    last_minute: Option<(u16, u16)>,
    last_look: Option<(Style, u8, bool)>,
}

impl ScheduleTracker {
    fn poll_transition(
        &mut self,
        mode: AutoDarkMode,
        now: (u16, u16),
        eval: impl FnOnce() -> Option<(Style, u8, bool)>,
    ) -> Option<(Style, u8, bool)> {
        if mode != AutoDarkMode::Schedule {
            self.last_minute = None;
            self.last_look = None;
            return None;
        }
        if self.last_minute == Some(now) {
            return None;
        }
        self.last_minute = Some(now);
        let cur = eval();
        let prev = self.last_look;
        self.last_look = cur;
        match (prev, cur) {
            (Some(p), Some(c)) if p != c => Some(c),
            _ => None,
        }
    }
}

thread_local! {
    static TRACKER: RefCell<ScheduleTracker> = RefCell::new(ScheduleTracker::default());
}

/// After the helper commands, only a normal launch or a trial may hide the
/// Windows taskbar. Reject stale launcher arguments before creating the bar.
pub(crate) fn parse_sandbox_minutes(args: &[String]) -> Result<Option<u64>, ()> {
    match args {
        [] => Ok(None),
        [flag] if flag == "--sandbox" => Ok(Some(15)),
        [flag, minutes] if flag == "--sandbox" => minutes.parse::<u64>()
            .map(|n| Some(n.clamp(1, 60))).map_err(|_| ()),
        _ => Err(()),
    }
}

/// Safely checks whether a `WM_SETTINGCHANGE` `lparam` points to `"ImmersiveColorSet"`.
pub(crate) unsafe fn is_immersive_color_set(lp: LPARAM) -> bool {
    if lp == 0 {
        return false;
    }
    let ptr = lp as *const u16;
    let mut len = 0usize;
    while len < 64 && *ptr.add(len) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr, len);
    String::from_utf16_lossy(slice).eq_ignore_ascii_case("ImmersiveColorSet")
}

/// Returns whether `sync_windows_global_theme` should write Windows theme registry keys.
fn should_sync_windows_theme(sync_enabled: bool) -> bool {
    sync_enabled
}

/// Synchronizes Windows `AppsUseLightTheme` and `SystemUsesLightTheme` when `sync_global_apps` is on,
/// marking the write so incoming `WM_SETTINGCHANGE("ImmersiveColorSet")` echoes are suppressed.
pub(crate) fn sync_windows_global_theme(light: bool) {
    if ipc::sandbox_config_root().is_some() || !should_sync_windows_theme(autodark::config().sync_global_apps) {
        return;
    }
    let want = u32::from(light);
    let mut changed = false;
    for key in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
        if i18n::reg::get_dword(PERSONALIZE, key) != Some(want) {
            autodark::mark_self_theme_write();
            if i18n::reg::set_dword(PERSONALIZE, key, want) {
                changed = true;
            }
        }
    }
    if changed {
        crate::shared::spawn(crate::system_theme::broadcast_theme_change);
    }
}

/// Handles `WM_SETTINGCHANGE("ImmersiveColorSet")`. Returns `true` if swallowed (self-echo) or
/// already handled under `AutoDarkMode::FollowSystem`.
pub(crate) unsafe fn on_system_theme_change(hwnd: HWND) -> bool {
    if autodark::is_self_theme_echo() {
        return true;
    }
    autodark::refresh_system_theme();
    if autodark::config().mode == AutoDarkMode::FollowSystem {
        i18n::style::reload();
        if BAR.load(Relaxed) != 0 {
            bar_timer::apply_style_change(hwnd);
        }
        i18n::style::broadcast();
        fly::invalidate();
        settings::invalidate();
        for popup in [thumbs::PVWND.get(), TIPWND.get(), TRAYFLY.get()] {
            if !popup.is_null() && IsWindowVisible(popup) != 0 {
                InvalidateRect(popup, null(), 0);
            }
        }
        return true;
    }
    false
}

/// Called on wall-clock changes and minute boundaries. Checks
/// AutoDark schedule transitions without doing redundant I/O between minutes.
pub(crate) unsafe fn tick(hwnd: HWND) {
    let cfg = autodark::config();
    let now = autodark::local_clock_now();
    let switched = TRACKER.with_borrow_mut(|tr| {
        tr.poll_transition(cfg.mode, now, autodark::active_look)
    });
    if let Some((_, _, is_day)) = switched {
        i18n::style::reload();
        sync_windows_global_theme(is_day);
        bar_timer::apply_style_change(hwnd);
        fly::invalidate();
        settings::invalidate();
    }
}

/// Cleanly ends a sandbox trial session by clearing its lease and destroying the bar window
/// (`WM_DESTROY` restores the stock Windows taskbar and removes the appbar registration).
pub(crate) unsafe fn stop_sandbox(hwnd: HWND) {
    if settings::defer_trial_stop() { return; }
    // WM_DESTROY clears the lease only after the final note write completes.
    crate::bar_proc::request_close(hwnd);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_tracker_fires_once_on_minute_boundary_flip() {
        let mut tr = ScheduleTracker::default();
        let day = Some((Style::Win11Light, 90, true));
        let night = Some((Style::Win11Dark, 88, false));

        // Initial observation establishes baseline without firing.
        assert_eq!(tr.poll_transition(AutoDarkMode::Schedule, (18, 59), || day), None);
        // Same minute: eval closure is not even invoked.
        let mut called = false;
        assert_eq!(
            tr.poll_transition(AutoDarkMode::Schedule, (18, 59), || { called = true; night }),
            None
        );
        assert!(!called);
        // Minute crosses to sunset -> triggers once.
        assert_eq!(tr.poll_transition(AutoDarkMode::Schedule, (19, 0), || night), night);
        // Subsequent ticks inside the same minute stay silent.
        assert_eq!(tr.poll_transition(AutoDarkMode::Schedule, (19, 0), || day), None);
        // Leaving Schedule mode clears cached baseline.
        assert_eq!(tr.poll_transition(AutoDarkMode::Fixed, (19, 1), || day), None);
        assert_eq!(tr.last_minute, None);
    }

    #[test]
    fn sandbox_cli_parser_defaults_and_clamps() {
        let parse = |args: &[&str]| parse_sandbox_minutes(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(parse(&[]), Ok(None));
        assert_eq!(parse(&["--sandbox"]), Ok(Some(15)));
        assert_eq!(parse(&["--sandbox", "20"]), Ok(Some(20)));
        assert_eq!(parse(&["--sandbox", "0"]), Ok(Some(1)));
        assert_eq!(parse(&["--sandbox", "999"]), Ok(Some(60)));
    }

    #[test]
    fn unknown_launch_requests_cannot_start_a_taskbar() {
        for flag in ["--shell-bar", "--shell-desktop", "--activate", "--unknown"] {
            for args in [vec![flag], vec![flag, "--sandbox"], vec!["--sandbox", flag], vec!["--sandbox", "15", flag]] {
                assert!(parse_sandbox_minutes(&args.into_iter().map(String::from).collect::<Vec<_>>()).is_err());
            }
        }
    }

    #[test]
    fn sync_windows_global_theme_is_a_noop_when_disabled() {
        assert!(!should_sync_windows_theme(false));
        assert!(should_sync_windows_theme(true));
        // Only invoke the live-registry path when the current host config has sync disabled.
        if !autodark::config().sync_global_apps {
            sync_windows_global_theme(true);
            sync_windows_global_theme(false);
        }
    }
}
