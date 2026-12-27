use crate::proc;
use std::{thread::sleep, time::Duration};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{FindWindowExW, GetShellWindow, GetWindowThreadProcessId},
};

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn pid_of(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, &mut p) };
    p
}

fn shell_pid() -> Option<u32> {
    let h = unsafe { GetShellWindow() };
    (!h.is_null()).then(|| pid_of(h))
}

pub fn explorer_shell() -> bool {
    shell_pid().is_some_and(|p| proc::list().iter().any(|(i, n)| *i == p && n.eq_ignore_ascii_case("explorer.exe")))
}

/// The shell's own taskbar (topbar has a Shell_TrayWnd of its own, so only one owned by the shell process counts).
fn explorer_tray() -> bool {
    let Some(sp) = shell_pid() else { return false };
    let cls = w("Shell_TrayWnd");
    let mut t = std::ptr::null_mut();
    loop {
        t = unsafe { FindWindowExW(std::ptr::null_mut(), t, cls.as_ptr(), std::ptr::null()) };
        if t.is_null() {
            return false;
        }
        if pid_of(t) == sp {
            return true;
        }
    }
}

fn wait(n: u32, mut done: impl FnMut() -> bool) {
    for _ in 0..n {
        if done() {
            return;
        }
        sleep(Duration::from_millis(100));
    }
}

/// Marks this session's autostart as done so restarting Explorer does not re-run Run keys or Startup folder entries.
pub fn mark_autostart_done() {
    use windows_sys::Win32::System::{Registry::*, RemoteDesktop::ProcessIdToSessionId};
    let mut sid = 0u32;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut sid) } == 0 {
        return;
    }
    for name in ["RunStuffHasBeenRun", "StartupHasBeenRun"] {
        let key = w(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{sid}\{name}"));
        let mut h: HKEY = std::ptr::null_mut();
        let mut disposition = 0;
        if unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, std::ptr::null(), REG_OPTION_VOLATILE, KEY_WRITE, std::ptr::null(), &mut h, &mut disposition) } == 0 {
            if disposition == REG_CREATED_NEW_KEY {
                unsafe { RegSetValueExW(h, w(super::AUTOSTART_SUPPRESSED).as_ptr(), 0, REG_DWORD, 1u32.to_le_bytes().as_ptr(), 4) };
            }
            unsafe { RegCloseKey(h) };
        }
    }
}

/// Makes sure Explorer is running as the shell with its taskbar.
pub fn ensure_explorer_shell() {
    let up = || explorer_shell() && explorer_tray();
    wait(30, up);
    if up() {
        return;
    }
    proc::kill_shell_explorers();
    mark_autostart_done();
    let _ = proc::start_shell_explorer();
    wait(200, up);
}

/// Whether Windows starts Explorer as this user's shell.
fn explorer_is_configured_shell() -> bool {
    const WL: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
    let shell = crate::reg::get_text(&format!(r"HKCU\{WL}"), "Shell").or_else(|| crate::reg::get_text(&format!(r"HKLM\{WL}"), "Shell"));
    shell.is_none_or(|s| s.trim().is_empty() || s.to_ascii_lowercase().trim_matches('"').ends_with("explorer.exe"))
}

/// Explorer is the shell and its own taskbar is up.
pub fn explorer_ready() -> bool {
    explorer_shell() && explorer_tray()
}

/// Windows starts Explorer as the shell.
pub fn explorer_comes() -> bool {
    explorer_is_configured_shell()
}

/// Waits at sign-in until Explorer registers its shell window and taskbar so topbar does not race it.
pub fn wait_for_explorer(max: Duration) -> bool {
    if explorer_ready() {
        return true;
    }
    if !explorer_is_configured_shell() {
        return false;
    }
    let t = std::time::Instant::now();
    while !explorer_ready() {
        let e = t.elapsed();
        if e >= max || (e >= Duration::from_secs(10) && proc::pids("explorer.exe").is_empty()) {
            return false;
        }
        sleep(Duration::from_millis(250));
    }
    true
}
