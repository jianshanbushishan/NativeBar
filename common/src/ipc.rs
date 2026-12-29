//! Lightweight cross-process IPC anchors, ReShell watchdog heartbeat probe, and sandbox trial lease helpers.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::Threading::OpenMutexW,
    UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, RegisterWindowMessageW},
};

const SYNCHRONIZE_ACCESS: u32 = 0x0010_0000;

/// Target Studio section/card anchor passed in `wparam` of `open_studio_msg()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum StudioAnchor {
    Overview = 0,
    Appearance = 1,
    AutoDark = 2,
    Layout = 3,
    MultiMonitor = 4,
    Modules = 5,
    Telemetry = 6,
    TrayManager = 7,
    ClockFormat = 8,
    Interaction = 9,
    Shortcuts = 10,
    SystemSafety = 11,
}

impl StudioAnchor {
    pub fn from_wparam(v: usize) -> Self {
        match v {
            1 => Self::Appearance,
            2 => Self::AutoDark,
            3 => Self::Layout,
            4 => Self::MultiMonitor,
            5 => Self::Modules,
            6 => Self::Telemetry,
            7 => Self::TrayManager,
            8 => Self::ClockFormat,
            9 => Self::Interaction,
            10 => Self::Shortcuts,
            11 => Self::SystemSafety,
            _ => Self::Overview,
        }
    }

    /// Maps an anchor to one of the 9 single-responsibility Studio tabs (`0..9`).
    pub fn pillar_index(self) -> usize {
        match self {
            Self::Overview | Self::Appearance | Self::AutoDark => 0,
            Self::Layout | Self::MultiMonitor => 1,
            Self::Modules => 2,
            Self::Telemetry => 3,
            Self::ClockFormat => 4,
            Self::TrayManager => 5,
            Self::Interaction => 6,
            Self::Shortcuts => 7,
            Self::SystemSafety => 8,
        }
    }

    /// Maps an anchor to its secondary sub-tab index within its Studio tab (`0` when unnested).
    pub fn sub_tab_index(self) -> usize {
        match self {
            Self::AutoDark | Self::MultiMonitor | Self::SystemSafety => 1,
            _ => 0,
        }
    }
}

fn reg_msg(slot: &AtomicU32, name: &str) -> u32 {
    match slot.load(Relaxed) {
        0 => {
            let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
            let id = unsafe { RegisterWindowMessageW(wide.as_ptr()) };
            slot.store(id, Relaxed);
            id
        }
        id => id,
    }
}

pub fn open_studio_msg() -> u32 {
    static M: AtomicU32 = AtomicU32::new(0);
    reg_msg(&M, "WinRustOpenBarSettings")
}

pub fn reload_opts_msg() -> u32 {
    static M: AtomicU32 = AtomicU32::new(0);
    reg_msg(&M, "WinRustReloadBarOpts")
}

pub fn sandbox_stop_msg() -> u32 {
    static M: AtomicU32 = AtomicU32::new(0);
    reg_msg(&M, "WinRustSandboxStop")
}

/// Broadcasts a request for `topbar` to open WinRust Studio scrolled to `anchor`.
pub fn request_open_studio(anchor: StudioAnchor) {
    let m = open_studio_msg();
    if m != 0 {
        unsafe { PostMessageW(HWND_BROADCAST, m, anchor as usize, 0) };
    }
}

/// Broadcasts a clean stop request to any running `--sandbox` trial `topbar` instance.
pub fn request_stop_sandbox() {
    let m = sandbox_stop_msg();
    if m != 0 {
        unsafe { PostMessageW(HWND_BROADCAST, m, 0, 0) };
    }
}

/// Named session mutex held by `reshell.exe` while the crash-recovery watchdog is active.
pub const RESHELL_HEARTBEAT_MUTEX: &str = "Local\\winrust-reshell-heartbeat";

/// Zero-cost (< 5 µs) probe checking whether `reshell.exe` holds its session watchdog mutex.
pub fn reshell_is_alive() -> bool {
    for name in [RESHELL_HEARTBEAT_MUTEX, "Local\\reshell-hotkeys"] {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let h = unsafe { OpenMutexW(SYNCHRONIZE_ACCESS, 0, wide.as_ptr()) };
        if !h.is_null() {
            unsafe { CloseHandle(h) };
            return true;
        }
    }
    false
}

/// Shared sandbox trial directory resolved against the interactive user's profile so elevated
/// `plugin-launcher.exe` and de-elevated `topbar.exe --sandbox` always agree on the lease path.
pub fn sandbox_trial_dir() -> std::path::PathBuf {
    static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(|| crate::launch::user_profile()
        .map(|p| p.join(r"AppData\Local\Temp"))
        .unwrap_or_else(std::env::temp_dir)
        .join("WinRust-Trial")).clone()
}

pub fn sandbox_lease_path() -> std::path::PathBuf {
    sandbox_trial_dir().join("lease.txt")
}

/// The trial profile survives a failed conversion until it is retried or discarded.
pub fn sandbox_profile_dir() -> std::path::PathBuf {
    sandbox_trial_dir().join("profile")
}

/// Resolve once, before loading any settings. A lease alone must never redirect an
/// installer, a normal bar, or a different user's session to the trial profile.
pub fn sandbox_config_root() -> Option<std::path::PathBuf> {
    static ROOT: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    ROOT.get_or_init(|| {
        let mut args = crate::launch::args();
        let exe = args.next()?;
        let is_bar = std::path::Path::new(&exe).file_name()?.eq_ignore_ascii_case("topbar.exe");
        (is_bar && args.any(|arg| arg == "--sandbox")).then(sandbox_profile_dir)
    }).clone()
}

/// Parses a lease file's unix deadline string against `now_secs`.
pub(crate) fn parse_lease_remaining(text: &str, now_secs: u64) -> Option<u64> {
    let deadline: u64 = text.trim().parse().ok()?;
    (deadline > 0).then(|| deadline.saturating_sub(now_secs))
}

/// Writes the sandbox trial deadline atomically so `topbar` and `plugin-launcher` share countdown state.
pub fn write_sandbox_lease(duration_secs: u64) -> std::io::Result<()> {
    let path = sandbox_lease_path();
    let deadline = if duration_secs == 0 {
        0
    } else {
        now_unix_secs().saturating_add(duration_secs)
    };
    crate::style::write_atomic_bytes(&path, deadline.to_string().as_bytes())?;
    set_sandbox_duration_secs(duration_secs);
    Ok(())
}

pub fn clear_sandbox_lease() {
    let _ = std::fs::remove_file(sandbox_lease_path());
    set_sandbox_duration_secs(0);
}

/// Reads the cross-process sandbox trial deadline file, returning remaining seconds if active.
pub fn read_sandbox_lease_remaining_secs() -> Option<u64> {
    let text = std::fs::read_to_string(sandbox_lease_path()).ok()?;
    parse_lease_remaining(&text, now_unix_secs())
}

static SANDBOX_DEADLINE_SECS: AtomicU64 = AtomicU64::new(0);

pub fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn set_sandbox_duration_secs(duration_secs: u64) {
    let deadline = if duration_secs == 0 {
        0
    } else {
        now_unix_secs().saturating_add(duration_secs)
    };
    SANDBOX_DEADLINE_SECS.store(deadline, Relaxed);
}

/// Remaining seconds in an active 15-minute zero-registry sandbox session (`None` when installed normally).
pub fn sandbox_remaining_secs() -> Option<u64> {
    let deadline = SANDBOX_DEADLINE_SECS.load(Relaxed);
    (deadline != 0).then(|| deadline.saturating_sub(now_unix_secs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_anchors_map_to_expected_nine_tabs_and_subtabs() {
        assert_eq!(StudioAnchor::from_wparam(2), StudioAnchor::AutoDark);
        assert_eq!(StudioAnchor::Appearance.pillar_index(), 0);
        assert_eq!(StudioAnchor::Appearance.sub_tab_index(), 0);
        assert_eq!(StudioAnchor::AutoDark.pillar_index(), 0);
        assert_eq!(StudioAnchor::AutoDark.sub_tab_index(), 1);
        assert_eq!(StudioAnchor::Layout.pillar_index(), 1);
        assert_eq!(StudioAnchor::MultiMonitor.pillar_index(), 1);
        assert_eq!(StudioAnchor::MultiMonitor.sub_tab_index(), 1);
        assert_eq!(StudioAnchor::Modules.pillar_index(), 2);
        assert_eq!(StudioAnchor::Telemetry.pillar_index(), 3);
        assert_eq!(StudioAnchor::ClockFormat.pillar_index(), 4);
        assert_eq!(StudioAnchor::TrayManager.pillar_index(), 5);
        assert_eq!(StudioAnchor::Interaction.pillar_index(), 6);
        assert_eq!(StudioAnchor::Shortcuts.pillar_index(), 7);
        assert_eq!(StudioAnchor::SystemSafety.pillar_index(), 8);
        assert_eq!(StudioAnchor::SystemSafety.sub_tab_index(), 1);
        assert_eq!(StudioAnchor::from_wparam(999), StudioAnchor::Overview);
    }

    #[test]
    fn sandbox_lease_counts_down() {
        set_sandbox_duration_secs(0);
        assert_eq!(sandbox_remaining_secs(), None);
        set_sandbox_duration_secs(900);
        let rem = sandbox_remaining_secs().unwrap();
        assert!((895..=900).contains(&rem), "unexpected remaining {rem}");
        set_sandbox_duration_secs(0);
    }

    #[test]
    fn lease_parser_and_heartbeat_mutex_are_well_formed() {
        assert!(RESHELL_HEARTBEAT_MUTEX.starts_with("Local\\") && RESHELL_HEARTBEAT_MUTEX.len() > 6);
        assert_eq!(parse_lease_remaining("1900\n", 1000), Some(900));
        assert_eq!(parse_lease_remaining("900", 1000), Some(0));
        assert_eq!(parse_lease_remaining("0", 1000), None);
        assert_eq!(parse_lease_remaining("invalid", 1000), None);
    }
}
