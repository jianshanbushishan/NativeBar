//! Logon shell supervisor. Keep ownership of the session until the native
//! shell has actually taken over, including while the bar drains its writes.
use std::{
    os::windows::{io::{AsRawHandle, FromRawHandle, OwnedHandle}, process::CommandExt},
    path::Path, process::{Command, Stdio}, ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, WAIT_OBJECT_0, WAIT_TIMEOUT},
    System::Threading::{
        CREATE_NO_WINDOW, CreateEventW, CreateMutexW, INFINITE, WaitForMultipleObjects, WaitForSingleObject,
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, GetExitCodeProcess, TerminateProcess,
    },
    UI::WindowsAndMessaging::*,
};
use nativebar_common::{launch, proc, shell_mode::{self, Restart}, t};
use crate::watchdog::{log, run_helper};
mod runtime;
use runtime::Session;
mod replacement;
pub(super) use replacement::takeover;

const STARTUP: Duration = Duration::from_secs(25);
const HEALTHY_MS: u32 = 15_000;
const RECHECK_MS: u32 = 3_000;
const MAX_MISSES: u8 = 5;
const BAR: &str = "NativeBar";
const DESKTOP: &str = "NativeBarShellDesktop";

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { CloseHandle(self.0); } } }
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
    process: OwnedHandle,
    pid: u32,
    owned: bool,
    class: &'static str,
}

impl Surface {
    fn start(dir: &Path, class: &'static str, arg: &str) -> Option<Self> {
        let child = quiet(&dir.join("NativeBar.exe")).arg(arg).current_dir(dir)
            .creation_flags(CREATE_NO_WINDOW).spawn().ok()?;
        Some(Self { pid: child.id(), process: child.into(), class, owned: true })
    }

    // A replacement Host may wait for an existing surface but never gets a
    // termination handle. Pin the process before checking the image and HWND.
    fn attach(dir: &Path, class: &'static str, expected: Option<u32>) -> Option<Self> {
        let pid = pid_of(unsafe { FindWindowW(wide(class).as_ptr(), null()) });
        if pid == 0 || expected.is_some_and(|p| p != pid) { return None; }
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid) };
        if h.is_null() { return None; }
        let surface = Self { process: unsafe { OwnedHandle::from_raw_handle(h) }, class, pid, owned: false };
        (dir.join("NativeBar.exe").as_os_str().eq_ignore_ascii_case(proc::exe_path(pid)?)
            && surface.ready() && !surface.exited()).then_some(surface)
    }

    fn handle(&self) -> HANDLE { self.process.as_raw_handle() }

    fn success(&self) -> bool {
        let mut code = 1;
        self.exited() && unsafe { GetExitCodeProcess(self.handle(), &mut code) != 0 && code == 0 }
    }

    fn stop_owned(&self) -> bool {
        self.owned && unsafe { TerminateProcess(self.handle(), 1) != 0 }
    }

    fn window(&self) -> Option<HWND> {
        let class = wide(self.class);
        let mut hwnd = null_mut();
        loop {
            hwnd = unsafe { FindWindowExW(null_mut(), hwnd, class.as_ptr(), null()) };
            if hwnd.is_null() { return None; }
            if pid_of(hwnd) == self.pid { return Some(hwnd); }
        }
    }

    fn ready(&self) -> bool {
        self.window().is_some_and(|hwnd| unsafe {
            // A healthy auto-hidden bar may be invisible at sign-in.
            (self.class == BAR || IsWindowVisible(hwnd) != 0) && responds(hwnd)
        })
    }

    fn exited(&self) -> bool { unsafe { WaitForSingleObject(self.handle(), 0) == WAIT_OBJECT_0 } }

    fn request_close(&self) -> bool {
        self.window().is_some_and(|hwnd| unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 })
    }

    fn close(&self, logoff: HANDLE) -> bool {
        // A window may still be under construction at the startup deadline.
        // Once posted, give the bar its full 12 s save/drain interval.
        let handles = [logoff, self.handle()];
        let deadline = Instant::now() + Duration::from_secs(3);
        while !ending(logoff) && !self.exited() {
            let posted = self.request_close();
            let wait = if !posted { 100 } else if self.class == BAR { 15_000 } else { 3000 };
            let event = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, wait) };
            // A responsive desktop defers WM_CLOSE until its file operation and
            // any interactive Shell prompts finish. Do not race that transfer.
            if posted && self.class == DESKTOP && event == WAIT_TIMEOUT && self.ready() {
                while !ending(logoff) && unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 3000) } == WAIT_TIMEOUT
                    && self.ready() {}
            }
            if posted || event != WAIT_TIMEOUT || Instant::now() >= deadline { break; }
        }
        self.exited()
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Exit { Logoff, Retire, Restore, Failed, Restart(Restart) }

fn outcome(event: u32, shutting_down: bool, started: bool, bar_success: bool, commands: &[Restart]) -> Exit {
    if event == WAIT_OBJECT_0 || shutting_down { Exit::Logoff }
    else if let Some(&command) = commands.get(event.wrapping_sub(WAIT_OBJECT_0 + 3) as usize) { Exit::Restart(command) }
    else if started && event == WAIT_OBJECT_0 + 1 && bar_success { Exit::Restore }
    else { Exit::Failed }
}

// Only a clean desktop exit completes a pending restart. A simultaneous
// logoff or bar exit takes priority via the order of the three wait handles.
fn during_desktop_restart(event: u32, shutting_down: bool, bar_success: bool, desktop_success: bool) -> Exit {
    if !shutting_down && event == WAIT_OBJECT_0 + 2 && desktop_success {
        Exit::Restart(Restart::Desktop)
    } else {
        outcome(event, shutting_down, true, bar_success, &[])
    }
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

// Runtime requests share the current health interval. Never sample an
// unresponsive peer faster just because the other surface is still busy.
fn wait_watch(handles: &[HANDLE], first: usize, wait: Option<u32>, mut respond: impl FnMut(usize)) -> u32 {
    debug_assert!(first >= 3 && first <= handles.len());
    let deadline = Instant::now() + Duration::from_millis(wait.unwrap_or(0) as u64);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let count = if remaining.is_zero() { first } else { handles.len() };
        let event = unsafe { WaitForMultipleObjects(count as u32, handles.as_ptr(), 0, remaining.as_millis() as u32) };
        let index = event.wrapping_sub(WAIT_OBJECT_0) as usize;
        if !(first..count).contains(&index) { return event; }
        if ending(handles[0]) { return WAIT_OBJECT_0; }
        respond(index - first);
    }
}

fn watch(logoff: HANDLE, bar: &Surface, desktop: &Surface, session: &mut Session) -> Exit {
    let mut handles = vec![logoff, bar.handle(), desktop.handle()];
    session.listen([bar.pid, desktop.pid]);
    let start = Instant::now();
    let mut health = Health::default();
    let mut controls = Vec::new();
    let mut commands = Vec::new();
    let mut retire = None;
    let mut request_start = handles.len();
    let mut draining_desktop = false;
    loop {
        let ready = [bar.ready(), desktop.ready()];
        let wait = health.sample(start.elapsed(), ready);
        if !draining_desktop && controls.is_empty() && ready == [true, true]
            && unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, 0) } == WAIT_TIMEOUT {
            for command in [Restart::Bar, Restart::Desktop] {
                let name = wide(&command.event(bar.pid));
                let event = Handle(unsafe { CreateEventW(null(), 0, 0, name.as_ptr()) });
                if !event.0.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
                    handles.push(event.0);
                    controls.push(event);
                    commands.push(command);
                }
            }
            let name = wide(&shell_mode::retire_event(std::process::id()));
            let handoff = Handle(unsafe { CreateEventW(null(), 0, 0, name.as_ptr()) });
            if !handoff.0.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
                retire = Some(handles.len() as u32);
                handles.push(handoff.0);
                controls.push(handoff);
            }
            let signal = unsafe { CreateMutexW(null(), 0, wide(&shell_mode::ready_name(bar.pid)).as_ptr()) };
            if signal.is_null() { log("Shell: could not publish supervision state"); }
            controls.push(Handle(signal));
            session.ready();
            request_start = handles.len();
            session.append_requests(&mut handles, 0);
        }
        // Check process handles even at the deadline. A clean close can race
        // the last failed probe, and a confirmed logoff always wins.
        let event = wait_watch(&handles, request_start, wait, |index| { session.respond(index); });
        if event == WAIT_TIMEOUT && wait.is_some() {
            if !draining_desktop && ready == [true, true] {
                session.retry_listeners([bar.pid, desktop.pid], &mut handles);
                session.check_idle();
            }
            continue;
        }
        if event == WAIT_TIMEOUT {
            log(&format!("Shell: {} (bar/desktop misses {:?})",
                if health.started { "persistent window failure" } else { "startup timed out" }, health.misses));
        }
        if draining_desktop {
            return during_desktop_restart(event, ending(logoff), bar.success(), desktop.success());
        }
        if retire == Some(event) && !ending(logoff) {
            if shell_mode::user_dir().is_some_and(|dir| shell_mode::updating_host(&dir)) {
                log("Shell: yielding supervision for hot update");
                return Exit::Retire;
            }
            continue;
        }
        let result = outcome(event, ending(logoff), health.started, bar.success(), &commands);
        if result != Exit::Restart(Restart::Desktop) { return result; }
        // A copy or confirmation dialog can defer WM_CLOSE indefinitely.
        // Keep both process handles and the regular hang checks active, but
        // accept no further restart commands until the replacement is ready.
        if desktop.request_close() {
            draining_desktop = true;
            handles.truncate(3);
            request_start = handles.len();
            session.append_requests(&mut handles, 0);
            controls.clear();
            commands.clear();
        } else {
            log("Shell: could not request desktop restart");
        }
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
    if !bar.owned {
        task_manager();
        unsafe { WaitForMultipleObjects(2, [logoff, bar.handle()].as_ptr(), 0, INFINITE); }
        return;
    }
    let pid = bar.pid;
    let answer = std::thread::Builder::new().spawn(move || {
        let prompt = nativebar_common::tf!("NativeBar bar (PID {}) has not closed. Force it to close and restore Explorer? Unsaved notes may be lost. No opens Task Manager and waits for the bar to exit.", "NativeBar 任务栏（进程 {}）未能退出。是否强制关闭它并恢复资源管理器？未保存的便签可能丢失。选择“否”将打开任务管理器并等待任务栏退出。", pid);
        unsafe { MessageBoxW(null_mut(), wide(&prompt).as_ptr(), wide("NativeBar").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) == IDYES }
    });
    let handles = [logoff, bar.handle()];
    if let Ok(answer) = answer {
        while !answer.is_finished() {
            if ending(logoff) || unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 250) } != WAIT_TIMEOUT { return; }
        }
        if matches!(answer.join(), Ok(true)) && !ending(logoff) && !bar.exited() {
            if !bar.stop_owned() { log("Shell: could not stop owned bar"); }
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
/// Explorer folder, or NativeBar's own Shell_TrayWnd cannot satisfy this check.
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
            let text = t!("Explorer did not restore the Windows taskbar. Retry? Cancel opens Task Manager.", "未能确认 Windows 任务栏已恢复。是否重试？选择“取消”将打开任务管理器。");
            unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("NativeBar").as_ptr(),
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

struct RestoreFailure {
    detail: String,
    retry: fn() -> Result<(), String>,
}

fn revert(logoff: HANDLE, restore: fn() -> Result<(), String>) -> Option<RestoreFailure> {
    if ending(logoff) { return None; }
    log("Shell: reverting next sign-in to Explorer");
    let mut error = None;
    for delay in [0, 250, 750] {
        if delay != 0 { pause(logoff, delay); }
        if ending(logoff) { return None; }
        match restore() {
            Ok(()) => return None,
            Err(e) => {
                log(&format!("Shell: restore failed: {e}"));
                error = Some(RestoreFailure { detail: e, retry: restore });
            }
        }
    }
    error
}

// Never block Explorer's return on a registry error or a user response.
fn report_restore(logoff: HANDLE, mut error: Option<RestoreFailure>) {
    while let Some(RestoreFailure { detail, retry }) = error {
        if ending(logoff) { return; }
        let text = nativebar_common::tf!(
            "Explorer is running now. The next sign-in could still start NativeBar.\n{}\n\nRetry restoring the sign-in setting? You can also run this as a standard user from Task Manager:\n{}",
            "当前已切回 Explorer，但下次登录仍可能启动 NativeBar。\n{}\n\n是否重试还原登录设置？也可从任务管理器以普通权限运行以下命令：\n{}",
            detail, shell_mode::RESCUE);
        if unsafe { MessageBoxW(null_mut(), wide(&text).as_ptr(), wide("NativeBar").as_ptr(),
            MB_RETRYCANCEL | MB_ICONWARNING | MB_SETFOREGROUND) } != IDRETRY { break; }
        // Retrying a failed one-time cancellation must still preserve a
        // permanent choice made while the recovery dialog was open.
        error = revert(logoff, retry);
    }
}

fn recover(logoff: HANDLE) {
    let error = revert(logoff, || shell_mode::change(false));
    if handoff(logoff) { report_restore(logoff, error); }
}

fn supervise(dir: &Path, logoff: HANDLE, mut bar: Option<Surface>, mut desktop: Option<Surface>, mut session: Session) {
    let result = loop {
        let (Some(b), Some(d)) = (&bar, &desktop) else { break Exit::Failed };
        let result = watch(logoff, b, d, &mut session);
        let Exit::Restart(which) = result else { break result };
        if ending(logoff) { return; }
        let (surface, class, arg) = match which {
            Restart::Desktop => (&mut desktop, DESKTOP, "--shell-desktop"),
            Restart::Bar => (&mut bar, BAR, "--shell-bar"),
        };
        // Do not run two copies or throw away a pending save to satisfy a restart.
        let old = surface.as_ref().unwrap();
        if !old.close(logoff) {
            if ending(logoff) { return; }
            if !old.exited() && old.ready() {
                // A save may have vetoed the close. Keep supervising the same
                // processes without changing the user's next sign-in.
                log("Shell: restart canceled because the window is still active");
                continue;
            }
            break Exit::Failed;
        }
        if !old.success() { break Exit::Failed; }
        if ending(logoff) { return; }
        *surface = Surface::start(dir, class, arg);
    };
    session.cancel_startup();
    if matches!(result, Exit::Logoff | Exit::Retire) || ending(logoff) { return; }
    let error = if result == Exit::Failed { revert(logoff, || shell_mode::change(false)) } else { None };
    if let Some(b) = bar.as_mut() {
        if !b.close(logoff) && !ending(logoff) { stalled_bar(b, logoff); }
        if ending(logoff) || !b.exited() { return; }
        if !b.success() {
            // Only a crashed bar skipped WM_DESTROY. --restore reclaims work
            // areas and the saved auto-hide mode before Explorer reserves space.
            let restore = run_helper(quiet(&dir.join("NativeBar.exe")).current_dir(dir).arg("--restore"), 6000);
            if !restore.as_ref().is_ok_and(|s| s.success()) { log(&format!("Shell: --restore failed: {restore:?}")); }
        }
    }
    session.release_shell();
    if !handoff(logoff) || ending(logoff) { return; }
    if let Some(d) = desktop.as_mut() && !d.close(logoff) && !ending(logoff) {
        // Never terminate a desktop that could still be moving user files.
        log("Shell: desktop did not exit after Explorer took over");
        task_manager();
    }
    report_restore(logoff, error);
}

pub(super) fn run(resume: Option<u32>) {
    if !launch::standard_user() { return; }
    // A replacement supervisor must attach explicitly. Starting a second pair
    // would mistake the single-instance bar's exit for a failed sign-in.
    if resume.is_none() && shell_mode::surfaces_running() { return; }
    // An unsuccessful reattachment must never launch Explorer, alter the next
    // sign-in, replay startup apps, or replace a surviving child.
    let attached = if let Some(pid) = resume {
        if !shell_mode::surfaces_running() { return; }
        let Some(dir) = shell_mode::user_dir().filter(|dir| shell_mode::installed(dir)) else { return };
        let Some(bar) = Surface::attach(&dir, BAR, Some(pid)) else { return };
        let Some(desktop) = Surface::attach(&dir, DESKTOP, None) else { return };
        if bar.pid == desktop.pid { return; }
        Some((dir, bar, desktop))
    } else { None };
    let session_name = wide(shell_mode::ACTIVE);
    let session = Handle(unsafe { CreateMutexW(null(), 0, session_name.as_ptr()) });
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS && !session.0.is_null() { return; }
    let logoff_name = wide(shell_mode::LOGOFF);
    let logoff = Handle(unsafe { CreateEventW(null(), 1, 0, logoff_name.as_ptr()) });
    let fresh = !logoff.0.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
    if !fresh || session.0.is_null() {
        log("Shell: session synchronization unavailable");
        if attached.is_none() { recover(null_mut()); }
        return;
    }
    if ending(logoff.0) { return; }
    if let Some((dir, bar, desktop)) = attached {
        supervise(&dir, logoff.0, Some(bar), Some(desktop), Session::resume());
        return;
    }
    if nativebar_common::settings::explorer_ready() {
        // An existing ordinary bar deliberately hides Explorer. Do not
        // fight it if --shell was invoked outside the logon flow.
        if unsafe { FindWindowW(windows_sys::w!("NativeBar"), null()).is_null() } { handoff(logoff.0); }
        return;
    }
    if let Some(dir) = shell_mode::user_dir()
        && shell_mode::installed(&dir)
        && let Ok(state @ (shell_mode::State::On | shell_mode::State::Once)) = shell_mode::status()
    {
        let once = state == shell_mode::State::Once;
        if once && shell_mode::consume_once().is_err() {
            let error = revert(logoff.0, shell_mode::cancel_once);
            if handoff(logoff.0) { report_restore(logoff.0, error); }
            return;
        }
        let session = Session::login(once);
        if ending(logoff.0) { return; }
        let desktop = Surface::start(&dir, DESKTOP, "--shell-desktop");
        let bar = desktop.as_ref().and_then(|_| Surface::start(&dir, BAR, "--shell-bar"));
        supervise(&dir, logoff.0, bar, desktop, session);
    } else {
        recover(logoff.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activation_cannot_mask_early_exit_or_resample_health_during_a_desktop_transfer() {
        let events: [_; 4] = std::array::from_fn(|_| Handle(unsafe { CreateEventW(null(), 0, 0, null()) }));
        let handles = events.each_ref().map(|h| h.0);
        unsafe { windows_sys::Win32::System::Threading::SetEvent(handles[1]); }
        assert_eq!(wait_watch(&handles[..3], 3, Some(100), |_| panic!("child exit is not a request")), 1);
        unsafe { windows_sys::Win32::System::Threading::SetEvent(handles[3]); }
        let mut requests = 0;
        let event = wait_watch(&handles, 3, Some(1000), |index| {
            assert_eq!(index, 0);
            requests += 1;
            unsafe { windows_sys::Win32::System::Threading::SetEvent(handles[2]); }
        });
        assert_eq!((event, requests), (2, 1));
        unsafe { windows_sys::Win32::System::Threading::SetEvent(handles[3]); }
        assert_eq!(wait_watch(&handles, 3, None, |_| panic!("deadline must win")), WAIT_TIMEOUT);
    }

    #[test]
    fn restart_signals_follow_the_handles_actually_registered_and_logoff_wins() {
        let both = &[Restart::Bar, Restart::Desktop];
        assert_eq!(outcome(3, false, true, false, both), Exit::Restart(Restart::Bar));
        assert_eq!(outcome(4, false, true, false, both), Exit::Restart(Restart::Desktop));
        assert_eq!(outcome(3, false, true, false, &both[1..]), Exit::Restart(Restart::Desktop));
        assert_eq!(outcome(4, true, true, false, both), Exit::Logoff);
        assert_eq!(outcome(WAIT_TIMEOUT, false, true, false, both), Exit::Failed);
    }

    #[test]
    fn a_deferred_desktop_restart_still_detects_bar_exit_and_hangs() {
        let mut health = Health::default();
        for _ in 0..20 {
            assert_eq!(health.sample(STARTUP * 100, [true, true]), Some(HEALTHY_MS));
        }
        for _ in 1..MAX_MISSES {
            assert_eq!(health.sample(STARTUP * 100, [false, true]), Some(RECHECK_MS));
        }
        assert_eq!(health.sample(STARTUP * 100, [false, true]), None);
        assert_eq!(during_desktop_restart(WAIT_TIMEOUT, false, false, false), Exit::Failed);
        assert_eq!(during_desktop_restart(1, false, false, false), Exit::Failed);
        assert_eq!(during_desktop_restart(1, false, true, true), Exit::Restore);
        assert_eq!(during_desktop_restart(2, false, false, false), Exit::Failed);
        assert_eq!(during_desktop_restart(2, false, false, true), Exit::Restart(Restart::Desktop));
        assert_eq!(during_desktop_restart(2, true, false, true), Exit::Logoff);
        assert_eq!(during_desktop_restart(0, false, false, true), Exit::Logoff);
    }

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
            assert_eq!(outcome(WAIT_TIMEOUT, false, health.started, false, &[]), Exit::Failed);
            assert_eq!(outcome(1, false, health.started, true, &[]), Exit::Restore);
            assert_eq!(outcome(WAIT_TIMEOUT, true, health.started, false, &[]), Exit::Logoff);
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
        assert_eq!(outcome(WAIT_OBJECT_0, false, true, false, &[]), Exit::Logoff);
        assert_eq!(outcome(2, true, true, false, &[]), Exit::Logoff);
        assert_eq!(outcome(1, true, false, false, &[]), Exit::Logoff);
    }

    #[test]
    fn only_a_clean_bar_close_preserves_the_configured_shell() {
        assert_eq!(outcome(1, false, true, true, &[]), Exit::Restore);
        for (event, ready, ok) in [(1, false, true), (1, true, false), (2, true, true), (WAIT_TIMEOUT, false, false)] {
            assert_eq!(outcome(event, false, ready, ok, &[]), Exit::Failed);
        }
    }
}
