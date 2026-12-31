//! Safety net for topbar: if the bar process is gone while the real taskbar is still hidden (crash, kill, bad boot),
//! the user would have no taskbar at all. NativeBarHost is already running from its logon task (or the Run key), so it watches: first
//! `NativeBar.exe --restore` (the taskbar is back at once), then, if the bar crashed, it starts the bar again. A bar the user
//! ended (Task Manager, taskkill, Stop-Process) stays closed: they get the taskbar back and nothing more. A bar that keeps
//! dying is given up after `MAX_RESTARTS` tries in a row, so a bar that crashes on start cannot loop forever; the taskbar
//! then stays. What each try did goes to `%LOCALAPPDATA%\NativeBar\log.txt`.
use std::{io::{self, Write}, os::windows::{io::AsRawHandle, process::CommandExt}, path::{Path, PathBuf}, process::{Command, ExitStatus}, thread, time::Duration};
use windows_sys::Win32::{Foundation::{CloseHandle, HANDLE, STILL_ACTIVE, WAIT_OBJECT_0, WAIT_TIMEOUT}, System::{SystemInformation::GetLocalTime, Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, WaitForSingleObject}}, UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId, IsWindowVisible}};

const MAX_RESTARTS: u32 = 3;
const STABLE_CHECKS: u32 = 12; // ~60 s of a running bar: it was a one-off crash, the tries start over
const NO_WINDOW: u32 = 0x0800_0000;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Broken = no bar, and a taskbar that exists but is hidden.
fn broken(bar_up: bool, tray_present: bool, tray_visible: bool) -> bool {
    !bar_up && tray_present && !tray_visible
}

/// How the bar's last process ended, from its exit code once its window is gone.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum End {
    /// An exception nobody caught: an NTSTATUS warning or error code (0xC0000005, 0xC0000409 for a panic, ...).
    Crashed(u32),
    /// Ended on purpose: Task Manager and `taskkill /f` give 1, Stop-Process 0xFFFFFFFF (no NTSTATUS), its own exit 0.
    Stopped(u32),
    /// Still running without its window, never seen, or its exit code could not be read: handled like a crash.
    Unknown,
}

fn end_of(code: Option<u32>) -> End {
    match code {
        None => End::Unknown,
        Some(c) if c == STILL_ACTIVE as u32 => End::Unknown,
        Some(c) if c >= 0x8000_0000 && c != u32::MAX => End::Crashed(c),
        Some(c) => End::Stopped(c),
    }
}

/// The bar's process, held open while it runs so that its exit code can still be read once it is gone. An unelevated
/// process may open an elevated one for this (PROCESS_QUERY_LIMITED_INFORMATION).
struct BarProcess {
    pid: u32,
    handle: HANDLE,
    waitable: bool,
}

impl BarProcess {
    fn open(pid: u32) -> Option<Self> {
        const SYNCHRONIZE: u32 = 0x0010_0000;
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, pid) };
        if !handle.is_null() { return Some(Self { pid, handle, waitable: true }); }
        // A higher-integrity task may only grant query access. Keep the original fallback.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!handle.is_null()).then_some(Self { pid, handle, waitable: false })
    }

    fn wait_for_exit(&mut self) -> bool {
        if self.waitable {
            match unsafe { WaitForSingleObject(self.handle, 5000) } {
                WAIT_TIMEOUT => return false,
                WAIT_OBJECT_0 => {
                    self.waitable = false; // a signalled handle stays signalled
                    return true;
                }
                _ => self.waitable = false,
            }
        }
        thread::sleep(Duration::from_secs(5));
        false
    }

    fn exit_code(&self) -> Option<u32> {
        let mut code = 0;
        (unsafe { GetExitCodeProcess(self.handle, &mut code) } != 0).then_some(code)
    }
}

impl Drop for BarProcess {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Act {
    Nothing,
    /// The user ended the bar, or it keeps dying: bring the taskbar back and leave the bar closed.
    Restore,
    /// Bring the taskbar back, then start the bar again.
    Recover,
}

#[derive(Default)]
struct Guard {
    strikes: u32,
    restarts: u32,
    stable: u32,
}

impl Guard {
    /// One look (every 5 s): what to do now. `stopped`: the bar that is gone was ended on purpose.
    fn step(&mut self, bar_up: bool, broke: bool, stopped: bool) -> Act {
        self.stable = if bar_up { self.stable + 1 } else { 0 };
        if self.stable >= STABLE_CHECKS {
            self.restarts = 0;
        }
        self.strikes = if broke { self.strikes + 1 } else { 0 };
        // two checks in a row (~10 s): a bar that is only just starting must not be "restored" under its feet
        if self.strikes == 2 && (stopped || self.restarts >= MAX_RESTARTS) {
            self.strikes = 0;
            return Act::Restore; // uses no try: nothing is started
        }
        if self.strikes == 2 {
            self.strikes = 0;
            self.restarts += 1;
            return Act::Recover;
        }
        Act::Nothing
    }
}

pub struct Target {
    topbar: PathBuf,
    direct: bool,
}

impl Target {
    pub fn current() -> Option<Self> {
        Self::for_exe(&std::env::current_exe().ok()?, !nativebar_common::launch::standard_user())
    }

    fn for_exe(exe: &Path, elevated: bool) -> Option<Self> {
        // Match the layout even when an alternate administrator has a different LOCALAPPDATA.
        let dir = exe.parent()?;
        let mut parts = dir.iter().rev();
        let direct = ["NativeBar", "Programs"].into_iter()
            .all(|name| parts.next().is_some_and(|p| p.eq_ignore_ascii_case(name)));
        if direct && elevated { return None; } // even --restore must never run elevated from a user-writable directory
        Some(Self { topbar: dir.join("NativeBar.exe"), direct })
    }
}

pub fn run(target: Target) {
    let mut g = Guard::default();
    let mut seen: Option<BarProcess> = None;
    let mut confirmation = false;
    loop {
        // Only shorten the second check for a known
        // exited process. Missing windows during startup keep their original grace.
        let exited = if confirmation {
            thread::sleep(Duration::from_millis(350));
            false
        } else if let Some(process) = &mut seen {
            process.wait_for_exit()
        } else {
            thread::sleep(Duration::from_secs(5));
            false
        };
        let (bar, tray) = unsafe { (FindWindowW(wide("NativeBar").as_ptr(), std::ptr::null()), FindWindowW(wide("Shell_TrayWnd").as_ptr(), std::ptr::null())) };
        if !bar.is_null() {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(bar, &mut pid) };
            if seen.as_ref().map(|p| p.pid) != Some(pid) {
                seen = BarProcess::open(pid);
            }
        }
        let broke = broken(!bar.is_null(), !tray.is_null(), !tray.is_null() && unsafe { IsWindowVisible(tray) } != 0);
        confirmation = exited && broke;
        let end = if broke { end_of(seen.as_ref().and_then(BarProcess::exit_code)) } else { End::Unknown };
        let act = g.step(!bar.is_null(), broke, matches!(end, End::Stopped(_)));
        if act != Act::Nothing {
            // a bar started now is a new process. If --restore fails after a Stop, the next looks have no exit code, so the bar
            // is handled like a crashed one and comes back: better than no taskbar at all
            confirmation = false;
            seen = None;
            log(&recover(&target, end, act == Act::Recover));
        }
    }
}

/// Only a transient helper is owned here. Never wait indefinitely or terminate
/// a detached bar, even if the scheduler accepted a request but stopped replying.
pub(crate) fn run_helper(command: &mut Command, timeout_ms: u32) -> io::Result<ExitStatus> {
    let mut child = command.creation_flags(NO_WINDOW).spawn()?;
    let handle = child.as_raw_handle();
    match unsafe { WaitForSingleObject(handle, timeout_ms) } {
        WAIT_OBJECT_0 => child.try_wait()?.ok_or_else(|| io::Error::other("no exit status")),
        status => {
            let err = if status == WAIT_TIMEOUT { io::ErrorKind::TimedOut.into() }
                else { io::Error::last_os_error() };
            let _ = child.kill();
            unsafe { WaitForSingleObject(handle, 250); }
            Err(err)
        }
    }
}

fn bar_present(path: &Path) -> bool {
    use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
    if unsafe { !FindWindowW(windows_sys::w!("NativeBar"), std::ptr::null()).is_null() } { return true; }
    // Cover the interval between CreateProcess and creation of the bar HWND.
    let mut ours = 0;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut ours) } == 0 { return true; }
    nativebar_common::proc::pids("NativeBar.exe").into_iter().any(|pid| {
        let mut session = 0;
        (unsafe { ProcessIdToSessionId(pid, &mut session) != 0 && session == ours })
            && nativebar_common::proc::exe_path(pid).is_some_and(|p| p.eq_ignore_ascii_case(&path.to_string_lossy()))
    })
}

fn fallback_allowed(task: &io::Result<ExitStatus>, present: bool) -> bool {
    !present && match task {
        Ok(s) => !s.success(),
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

/// User installs restart the sibling directly. The bare "NativeBar" task belongs to the machine installer.
/// Other installations keep their logon task's Studio setting and the existing direct fallback.
fn recover(target: &Target, end: End, restart: bool) -> String {
    let topbar = &target.topbar;
    if unsafe { !FindWindowW(windows_sys::w!("NativeBar"), std::ptr::null()).is_null() } {
        return "bar already running, recovery deferred".into();
    }
    let restore = run_helper(Command::new(topbar).arg("--restore"), 6_000);
    let how = match end {
        End::Crashed(c) => format!("crashed, exit code {c:#X}"),
        End::Stopped(c) => format!("ended, exit code {c:#X}"),
        End::Unknown => "exit code unknown".into(),
    };
    let done = format!("NativeBar gone ({how}), taskbar hidden: --restore {}", shown(&restore));
    if !restart {
        return format!("{done}, bar left closed");
    }
    if bar_present(topbar) { return format!("{done}, another bar or helper is running"); }
    let start_exe = || {
        let exe = Command::new(topbar).creation_flags(NO_WINDOW).spawn();
        format!("bar started from the exe: {}", exe.map_or_else(|e| e.to_string(), |_| "yes".into()))
    };
    if target.direct { return format!("{done}, {}", start_exe()); }
    let task = run_helper(Command::new(nativebar_common::launch::system_program("schtasks")).args(["/run", "/tn", "NativeBar"]), 5_000);
    let present = bar_present(topbar);
    let start = if fallback_allowed(&task, present) {
        format!("task: {}, {}", shown(&task), start_exe())
    } else {
        format!("task: {}, bar present: {present}, no duplicate launch", shown(&task))
    };
    format!("{done}, {start}")
}

fn shown(r: &io::Result<ExitStatus>) -> String {
    r.as_ref().map_or_else(|e| e.to_string(), |s| s.to_string())
}

pub(crate) fn log(line: &str) {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(crate::data_dir().join("log.txt")) {
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {line}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_install_only_starts_its_sibling_with_standard_rights() {
        let exe = Path::new(r"\\?\D:\用户 甲\AppData\Local\PROGRAMS\NativeBar\NativeBarHost.exe");
        let target = Target::for_exe(exe, false).unwrap();
        assert!(target.direct);
        assert_eq!(target.topbar, exe.with_file_name("NativeBar.exe"));
        assert!(Target::for_exe(exe, true).is_none());
    }

    #[test]
    fn other_layouts_keep_the_existing_launch_policy() {
        for exe in [r"C:\Program Files\NativeBar\NativeBarHost.exe", r"D:\NotPrograms\NativeBar\NativeBarHost.exe",
                    r"C:\Programs\NativeBar\sandbox\NativeBarHost.exe"] {
            for elevated in [false, true] {
                assert!(!Target::for_exe(Path::new(exe), elevated).unwrap().direct);
            }
        }
    }

    #[test]
    fn hung_child_does_not_block_watchdog_or_trigger_a_duplicate() {
        use std::os::windows::process::ExitStatusExt;
        if std::env::var_os("NATIVEBAR_TEST_HUNG_CHILD").is_some() {
            thread::sleep(Duration::from_secs(15));
            return;
        }
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "watchdog::tests::hung_child_does_not_block_watchdog_or_trigger_a_duplicate"])
            .env("NATIVEBAR_TEST_HUNG_CHILD", "1");
        let start = std::time::Instant::now();
        let result = run_helper(&mut cmd, 150);
        assert!(result.as_ref().is_err_and(|e| e.kind() == io::ErrorKind::TimedOut));
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(!fallback_allowed(&result, false));
        assert!(!fallback_allowed(&Ok(ExitStatus::from_raw(0)), false));
        assert!(!fallback_allowed(&Ok(ExitStatus::from_raw(1)), true));
        assert!(fallback_allowed(&Ok(ExitStatus::from_raw(1)), false));
    }
    #[test]
    fn only_bar_gone_and_taskbar_hidden_is_broken() {
        assert!(broken(false, true, false));
        assert!(!broken(true, true, false)); // bar running: taskbar is meant to be hidden
        assert!(!broken(false, true, true)); // taskbar already back
        assert!(!broken(false, false, false)); // explorer restarting
    }

    #[test]
    fn recovers_after_two_broken_checks() {
        let mut g = Guard::default();
        assert_eq!(g.step(false, true, false), Act::Nothing);
        assert_eq!(g.step(false, true, false), Act::Recover);
    }

    #[test]
    fn a_bar_that_keeps_crashing_is_given_up() {
        let mut g = Guard::default();
        let mut recovered = 0;
        for _ in 0..40 {
            // the bar starts, dies at once: broken again
            if g.step(false, true, false) == Act::Recover {
                recovered += 1;
            }
        }
        assert_eq!(recovered, MAX_RESTARTS);
        g.step(false, true, false);
        assert_eq!(g.step(false, true, false), Act::Restore, "the taskbar still comes back");
    }

    #[test]
    fn exhausted_restarts_still_restores_the_taskbar() {
        let mut g = Guard::default();
        for _ in 0..MAX_RESTARTS {
            assert_eq!(g.step(false, true, false), Act::Nothing);
            assert_eq!(g.step(false, true, false), Act::Recover);
        }
        assert_eq!(g.restarts, MAX_RESTARTS);
        assert_eq!(g.step(false, true, false), Act::Nothing);
        assert_eq!(g.step(false, true, false), Act::Restore);
        assert_eq!(g.restarts, MAX_RESTARTS);
    }

    #[test]
    fn a_crash_is_told_from_an_end_by_hand() {
        assert_eq!(end_of(Some(0xC000_0409)), End::Crashed(0xC000_0409)); // a panic under panic = "abort"
        assert_eq!(end_of(Some(0xC000_0005)), End::Crashed(0xC000_0005)); // access violation
        assert_eq!(end_of(Some(0xE06D_7363)), End::Crashed(0xE06D_7363)); // a C++ exception nobody caught
        assert_eq!(end_of(Some(1)), End::Stopped(1)); // Task Manager, taskkill /f
        assert_eq!(end_of(Some(u32::MAX)), End::Stopped(u32::MAX)); // Stop-Process
        assert_eq!(end_of(Some(0)), End::Stopped(0));
        assert_eq!(end_of(Some(259)), End::Unknown); // STILL_ACTIVE: the window is gone, the process not yet
        assert_eq!(end_of(None), End::Unknown); // never seen, or its exit code could not be read
    }

    #[test]
    fn a_bar_ended_on_purpose_only_gets_the_taskbar_back() {
        let mut g = Guard::default();
        assert_eq!(g.step(false, true, true), Act::Nothing);
        assert_eq!(g.step(false, true, true), Act::Restore);
        assert_eq!(g.restarts, 0); // no try used up: a crash right after is still brought back
        assert_eq!(g.step(false, true, false), Act::Nothing);
        assert_eq!(g.step(false, true, false), Act::Recover);
    }

    #[test]
    fn a_stable_bar_gives_the_tries_back() {
        let mut g = Guard::default();
        for _ in 0..4 {
            g.step(false, true, false);
        }
        assert_eq!(g.restarts, 2);
        for _ in 0..STABLE_CHECKS {
            g.step(true, false, false);
        }
        assert_eq!(g.restarts, 0);
    }
}
