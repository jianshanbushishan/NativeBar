//! Logon shell supervisor. Keep ownership of the session until the native
//! shell has actually taken over, including while the bar drains its writes.
use std::{
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::Path, process::{Child, Command, Stdio}, ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{
        CREATE_NO_WINDOW, CreateEventW, CreateMutexW, INFINITE, WaitForMultipleObjects, WaitForSingleObject,
    },
    UI::WindowsAndMessaging::*,
};
use winrust_common::{launch, proc, shell_mode, t};
use crate::watchdog::{log, run_helper};

const STARTUP: Duration = Duration::from_secs(25);
const HEALTHY_MS: u32 = 15_000;
const RECHECK_MS: u32 = 3_000;
const MAX_MISSES: u8 = 5;
const BAR: &str = "topbar";
const DESKTOP: &str = "WinRustShellDesktop";

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

fn ending(logoff: HANDLE) -> bool {
    unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 ||
        (!logoff.is_null() && WaitForSingleObject(logoff, 0) == WAIT_OBJECT_0) }
}

fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    if !hwnd.is_null() { unsafe { GetWindowThreadProcessId(hwnd, &mut pid); } }
    pid
}

fn responds(hwnd: HWND) -> bool {
    unsafe { SendMessageTimeoutW(hwnd, WM_NULL, 0, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
        500, null_mut()) != 0 }
}

fn quiet(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

struct Surface {
    child: Child,
    class: &'static str,
}

impl Surface {
    fn start(dir: &Path, class: &'static str, arg: &str) -> Option<Self> {
        let child = quiet(&dir.join("topbar.exe")).arg(arg).current_dir(dir)
            .creation_flags(CREATE_NO_WINDOW).spawn().ok()?;
        Some(Self { child, class })
    }

    fn handle(&self) -> HANDLE { self.child.as_raw_handle() }

    fn window(&self) -> Option<HWND> {
        let class = wide(self.class);
        let mut hwnd = null_mut();
        loop {
            hwnd = unsafe { FindWindowExW(null_mut(), hwnd, class.as_ptr(), null()) };
            if hwnd.is_null() { return None; }
            if pid_of(hwnd) == self.child.id() { return Some(hwnd); }
        }
    }

    fn ready(&self) -> bool {
        self.window().is_some_and(|hwnd| unsafe {
            // A healthy auto-hidden bar may be invisible at sign-in.
            (self.class == BAR || IsWindowVisible(hwnd) != 0) && responds(hwnd)
        })
    }

    fn exited(&self) -> bool { unsafe { WaitForSingleObject(self.handle(), 0) == WAIT_OBJECT_0 } }

    fn close(&self, logoff: HANDLE) -> bool {
        // A window may still be under construction at the startup deadline.
        // Once posted, give the bar its full 12 s save/drain interval.
        let handles = [logoff, self.handle()];
        let deadline = Instant::now() + Duration::from_secs(3);
        while !ending(logoff) && !self.exited() {
            let posted = self.window().is_some_and(|hwnd| unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 });
            let wait = if !posted { 100 } else if self.class == BAR { 15_000 } else { 3000 };
            let event = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, wait) };
            if posted || event != WAIT_TIMEOUT || Instant::now() >= deadline { break; }
        }
        self.exited()
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Exit { Logoff, Restore, Failed }

fn outcome(event: u32, shutting_down: bool, started: bool, bar_success: bool) -> Exit {
    if event == WAIT_OBJECT_0 || shutting_down { Exit::Logoff }
    else if started && event == WAIT_OBJECT_0 + 1 && bar_success { Exit::Restore }
    else { Exit::Failed }
}

/// Check each child independently. A transient stall, a sleep/resume gap or
/// alternating misses must not count as a sustained hang of either window.
#[derive(Default)]
struct Health {
    started: bool,
    misses: [u8; 2],
}

impl Health {
    fn sample(&mut self, elapsed: Duration, ready: [bool; 2]) -> Option<u32> {
        if !self.started {
            self.started = ready == [true, true];
            if !self.started { return (elapsed < STARTUP).then_some(100); }
        }
        for (count, ok) in self.misses.iter_mut().zip(ready) {
            *count = if ok { 0 } else { count.saturating_add(1) };
        }
        match self.misses[0].max(self.misses[1]) {
            0 => Some(HEALTHY_MS),
            MAX_MISSES.. => None,
            _ => Some(RECHECK_MS),
        }
    }
}

fn watch(logoff: HANDLE, bar: &mut Surface, desktop: &Surface) -> Exit {
    let handles = [logoff, bar.handle(), desktop.handle()];
    let start = Instant::now();
    let mut health = Health::default();
    let mut startup = None;
    loop {
        let ready = [bar.ready(), desktop.ready()];
        let wait = health.sample(start.elapsed(), ready);
        if startup.is_none() && ready == [true, true]
            && unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, 0) } == WAIT_TIMEOUT {
            startup = Some(crate::autostart::start());
        }
        // Check process handles even at the deadline. A clean close can race
        // the last failed probe, and a confirmed logoff always wins.
        let event = unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, wait.unwrap_or(0)) };
        if event == WAIT_TIMEOUT && wait.is_some() { continue; }
        if event == WAIT_TIMEOUT {
            log(&format!("Shell: {} (bar/desktop misses {:?})",
                if health.started { "persistent window failure" } else { "startup timed out" }, health.misses));
        }
        return outcome(event, ending(logoff), health.started, matches!(bar.child.try_wait(), Ok(Some(s)) if s.success()));
    }
}

fn task_manager() {
    if let Err(e) = quiet(Path::new(&launch::system_program("taskmgr.exe"))).spawn() {
        log(&format!("Shell: Task Manager unavailable: {e}"));
    }
}

// The bar may still have pending notes. Never force it out on a timer. If it
// recovers while a decision is pending, its handle still wakes the supervisor.
fn stalled_bar(bar: &mut Surface, logoff: HANDLE) {
    log("Shell: bar did not exit after the save interval");
    let pid = bar.child.id();
    let answer = std::thread::Builder::new().spawn(move || {
        let prompt = winrust_common::tf!(
            "Панель WinRust (PID {}) не закрылась. Принудительно закрыть её и вернуть Проводник? Несохранённые заметки могут быть потеряны. Нет — открыть диспетчер задач и дождаться закрытия панели.",
            "WinRust bar (PID {}) has not closed. Force it to close and restore Explorer? Unsaved notes may be lost. No opens Task Manager and waits for the bar to exit.",
            zh: "WinRust 任务栏（进程 {}）未能退出。是否强制关闭它并恢复资源管理器？未保存的便签可能丢失。选择“否”将打开任务管理器并等待任务栏退出。", pid);
        unsafe { MessageBoxW(null_mut(), wide(&prompt).as_ptr(), wide("WinRust").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) == IDYES }
    });
    let handles = [logoff, bar.handle()];
    if let Ok(answer) = answer {
        while !answer.is_finished() {
            if ending(logoff) || unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 250) } != WAIT_TIMEOUT { return; }
        }
        if matches!(answer.join(), Ok(true)) && !ending(logoff) && !bar.exited() {
            if let Err(e) = bar.child.kill() { log(&format!("Shell: could not stop owned bar: {e}")); }
            if unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 2000) } != WAIT_TIMEOUT { return; }
        }
    }
    if !ending(logoff) && !bar.exited() {
        task_manager();
        unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE); }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum TrayAction { Ignore, Show, Check }

fn tray_action(shell: u32, owner: u32, visible: bool) -> TrayAction {
    if shell == 0 || owner != shell { TrayAction::Ignore }
    else if !visible { TrayAction::Show }
    else { TrayAction::Check }
}

/// PID is checked against the actual desktop window. An Arke window, an
/// Explorer folder, or WinRust's own Shell_TrayWnd cannot satisfy this check.
fn native_tray(exe: &Path) -> Option<(u32, HWND)> {
    let shell = unsafe { GetShellWindow() };
    let pid = pid_of(shell);
    if pid == 0 || !proc::exe_path(pid).is_some_and(|p| exe.as_os_str().eq_ignore_ascii_case(&p))
        || !responds(shell) { return None; }
    let mut primary = None;
    let mut ready = true;
    for class in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let name = wide(class);
        let mut hwnd = null_mut();
        loop {
            hwnd = unsafe { FindWindowExW(null_mut(), hwnd, name.as_ptr(), null()) };
            if hwnd.is_null() { break; }
            match tray_action(pid, pid_of(hwnd), unsafe { IsWindowVisible(hwnd) != 0 }) {
                TrayAction::Ignore => continue,
                TrayAction::Show => {
                    unsafe { ShowWindowAsync(hwnd, SW_SHOWNA); }
                    ready = false; // verify on the next pass, not from ShowWindow's result
                }
                TrayAction::Check => ready &= responds(hwnd),
            }
            if class == "Shell_TrayWnd" { primary = Some((pid, hwnd)); }
        }
    }
    primary.filter(|_| ready && unsafe { GetShellWindow() == shell })
}

fn confirmed<T: Copy + Eq>(last: &mut Option<T>, now: Option<T>) -> bool {
    let stable = now.is_some() && now == *last;
    *last = now;
    stable
}

fn pause(logoff: HANDLE, ms: u32) {
    if logoff.is_null() {
        std::thread::sleep(Duration::from_millis(ms.into()));
    } else {
        unsafe { WaitForSingleObject(logoff, ms); }
    }
}

/// Keep the independent desktop available until the native shell responds
/// twice in a row. Never kill Explorer processes or trust CreateProcess alone.
fn handoff(logoff: HANDLE) -> bool {
    let exe = Path::new(&launch::windows_dir()).join("explorer.exe");
    let mut last = None;
    let mut attempts = 0;
    loop {
        let start = Instant::now();
        let mut launched = false;
        while start.elapsed() < Duration::from_secs(10) {
            if ending(logoff) { return false; }
            if confirmed(&mut last, native_tray(&exe)) { return true; }
            if !launched && last.is_none() && start.elapsed() >= Duration::from_millis(500) {
                if ending(logoff) { return false; }
                launched = true;
                if let Err(e) = quiet(&exe).spawn() {
                    log(&format!("Shell: Explorer could not start: {e}"));
                    break;
                }
            }
            pause(logoff, 250);
        }
        if ending(logoff) { return false; }
        attempts += 1;
        last = None;
        if attempts < 2 { continue; }
        log("Shell: Explorer handoff unconfirmed after two attempts");
        // A slow Explorer can still recover while the prompt is on screen.
        let answer = std::thread::Builder::new().spawn(|| {
            let text = t!(
                "Проводник не восстановил панель задач. Повторить попытку? Отмена откроет диспетчер задач.",
                "Explorer did not restore the Windows taskbar. Retry? Cancel opens Task Manager.",
                zh: "未能确认 Windows 任务栏已恢复。是否重试？选择“取消”将打开任务管理器。");
            unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("WinRust").as_ptr(),
                MB_RETRYCANCEL | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) == IDRETRY }
        });
        while answer.as_ref().is_ok_and(|a| !a.is_finished()) {
            if ending(logoff) { return false; }
            if confirmed(&mut last, native_tray(&exe)) { return true; }
            pause(logoff, 500);
        }
        let retry = answer.is_ok_and(|a| matches!(a.join(), Ok(true)));
        if ending(logoff) { return false; }
        if !retry {
            task_manager();
            // Do not restart Explorer behind the user's back during manual recovery.
            while !ending(logoff) {
                if confirmed(&mut last, native_tray(&exe)) { return true; }
                pause(logoff, 1000);
            }
            return false;
        }
        attempts = 0;
    }
}

fn revert(logoff: HANDLE) {
    if ending(logoff) { return; }
    log("Shell: reverting next sign-in to Explorer");
    for delay in [0, 250, 750] {
        if delay != 0 { pause(logoff, delay); }
        if ending(logoff) { return; }
        match shell_mode::change(false) {
            Ok(()) => return,
            Err(e) => log(&format!("Shell: restore failed: {e}")),
        }
    }
}

fn supervise(dir: &Path, logoff: HANDLE) {
    let mut desktop = Surface::start(dir, DESKTOP, "--shell-desktop");
    let mut bar = desktop.as_ref().and_then(|_| Surface::start(dir, BAR, "--shell-bar"));
    let result = match (&mut bar, &desktop) {
        (Some(b), Some(d)) => watch(logoff, b, d),
        _ => Exit::Failed,
    };
    if result == Exit::Logoff || ending(logoff) { return; }
    if result == Exit::Failed { revert(logoff); }
    if let Some(b) = bar.as_mut() {
        if !b.close(logoff) && !ending(logoff) { stalled_bar(b, logoff); }
        if ending(logoff) || !b.exited() { return; }
        if !matches!(b.child.try_wait(), Ok(Some(s)) if s.success()) {
            // Only a crashed bar skipped WM_DESTROY. --restore reclaims work
            // areas and the saved auto-hide mode before Explorer reserves space.
            let restore = run_helper(quiet(&dir.join("topbar.exe")).current_dir(dir).arg("--restore"), 6000);
            if !restore.as_ref().is_ok_and(|s| s.success()) { log(&format!("Shell: --restore failed: {restore:?}")); }
        }
    }
    if !handoff(logoff) || ending(logoff) { return; }
    if let Some(d) = desktop.as_mut() && !d.close(logoff) && !ending(logoff) {
        // This child only paints the desktop. Its icon layout has no unsaved state.
        log("Shell: desktop did not exit after Explorer took over");
        if d.child.kill().is_err() || unsafe { WaitForSingleObject(d.handle(), 2000) } != WAIT_OBJECT_0 {
            log("Shell: desktop shutdown failed");
            task_manager();
        }
    }
}

pub(super) fn run() {
    if proc::elevated() { return; }
    let session_name = wide(shell_mode::ACTIVE);
    let session = Handle(unsafe { CreateMutexW(null(), 0, session_name.as_ptr()) });
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS && !session.0.is_null() { return; }
    let logoff_name = wide(shell_mode::LOGOFF);
    let logoff = Handle(unsafe { CreateEventW(null(), 1, 0, logoff_name.as_ptr()) });
    let fresh = !logoff.0.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
    if !fresh || session.0.is_null() {
        log("Shell: session synchronization unavailable");
        revert(null_mut());
        handoff(null_mut());
        return;
    }
    if ending(logoff.0) { return; }
    if winrust_common::settings::explorer_ready() {
        // An existing ordinary bar deliberately hides Explorer. Do not
        // fight it if --shell was invoked outside the logon flow.
        if unsafe { FindWindowW(windows_sys::w!("topbar"), null()).is_null() } { handoff(logoff.0); }
        return;
    }
    if let Some(dir) = shell_mode::user_dir()
        && shell_mode::installed(&dir) && shell_mode::status() == Ok(shell_mode::State::On)
    {
        supervise(&dir, logoff.0);
    } else {
        revert(logoff.0);
        handoff(logoff.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_deadline_is_separate_from_runtime_health() {
        let mut health = Health::default();
        assert_eq!(health.sample(Duration::ZERO, [true, false]), Some(100));
        assert_eq!(health.sample(STARTUP, [true, false]), None);
        assert!(!health.started);
        let mut healthy = Health::default();
        assert_eq!(healthy.sample(Duration::ZERO, [true, true]), Some(HEALTHY_MS));
        assert_eq!(healthy.sample(STARTUP * 1000, [true, true]), Some(HEALTHY_MS));
    }

    #[test]
    fn each_surface_must_fail_consecutively_and_a_clean_exit_can_race_the_last_probe() {
        for stalled in [[true, false], [false, true], [false, false]] {
            let mut health = Health::default();
            health.sample(Duration::ZERO, [true, true]);
            for _ in 1..MAX_MISSES {
                assert_eq!(health.sample(STARTUP, stalled), Some(RECHECK_MS));
            }
            assert_eq!(health.sample(STARTUP, stalled), None);
            assert_eq!(outcome(WAIT_TIMEOUT, false, health.started, false), Exit::Failed);
            assert_eq!(outcome(1, false, health.started, true), Exit::Restore);
            assert_eq!(outcome(WAIT_TIMEOUT, true, health.started, false), Exit::Logoff);
        }
    }

    #[test]
    fn transient_stalls_do_not_accumulate_between_windows() {
        let mut health = Health::default();
        health.sample(Duration::ZERO, [true, true]);
        for _ in 0..10 {
            for _ in 1..MAX_MISSES {
                assert_eq!(health.sample(STARTUP, [false, true]), Some(RECHECK_MS));
            }
            assert_eq!(health.sample(STARTUP, [true, false]), Some(RECHECK_MS));
        }
        assert_eq!(health.sample(STARTUP, [true, true]), Some(HEALTHY_MS));
        assert_eq!(health.misses, [0, 0]);
    }

    #[test]
    fn handoff_requires_two_consecutive_samples_of_the_same_native_tray() {
        assert_eq!(tray_action(0, 0, true), TrayAction::Ignore);
        assert_eq!(tray_action(10, 20, false), TrayAction::Ignore);
        assert_eq!(tray_action(10, 10, false), TrayAction::Show);
        assert_eq!(tray_action(10, 10, true), TrayAction::Check);
        let mut last = None;
        for sample in [None, None, Some((1, 2)), None, Some((1, 2)), Some((1, 3)), Some((2, 3))] {
            assert!(!confirmed(&mut last, sample));
        }
        assert!(confirmed(&mut last, Some((2, 3))));
    }

    #[test]
    fn message_only_window_times_out_and_recovers_without_exiting() {
        use std::sync::mpsc::channel;
        let (created, window) = channel();
        let (resume, paused) = channel();
        let worker = std::thread::spawn(move || unsafe {
            // HWND_MESSAGE has no visible surface, taskbar entry or broadcast traffic.
            let hwnd = CreateWindowExW(0, windows_sys::w!("STATIC"), null(), 0, 0, 0, 0, 0,
                HWND_MESSAGE, null_mut(), null_mut(), null());
            assert!(!hwnd.is_null());
            created.send(hwnd as usize).unwrap();
            paused.recv_timeout(Duration::from_secs(10)).unwrap();
            let mut msg = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 && msg.message != WM_APP { DispatchMessageW(&msg); }
            DestroyWindow(hwnd);
        });
        let hwnd = window.recv_timeout(Duration::from_secs(5)).unwrap() as HWND;
        assert_eq!(pid_of(hwnd), std::process::id());
        let stalled = !responds(hwnd);
        resume.send(()).unwrap();
        let recovered = responds(hwnd) || responds(hwnd);
        unsafe { PostMessageW(hwnd, WM_APP, 0, 0); }
        worker.join().unwrap();
        assert!(stalled && recovered);
    }

    #[test]
    fn never_reset_the_next_sign_in_on_logoff() {
        assert_eq!(outcome(WAIT_OBJECT_0, false, true, false), Exit::Logoff);
        assert_eq!(outcome(2, true, true, false), Exit::Logoff);
        assert_eq!(outcome(1, true, false, false), Exit::Logoff);
    }

    #[test]
    fn only_a_clean_bar_close_preserves_the_configured_shell() {
        assert_eq!(outcome(1, false, true, true), Exit::Restore);
        for (event, ready, ok) in [(1, false, true), (1, true, false), (2, true, true), (WAIT_TIMEOUT, false, false)] {
            assert_eq!(outcome(event, false, ready, ok), Exit::Failed);
        }
    }
}
