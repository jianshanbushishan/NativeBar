//! Shared desktop checks and graceful shutdown for both setup scopes.
use crate::*;
use std::time::{Duration, Instant};
use winrust_common::proc as processes;

pub(crate) fn installed_pid(pid: u32, name: &str) -> bool {
    let session = process_session(std::process::id());
    session.is_some() && session == process_session(pid) &&
        processes::exe_path(pid).is_some_and(|path| path.eq_ignore_ascii_case(&bar_dir().join(name).to_string_lossy()))
}

pub(crate) fn responds(hwnd: HWND) -> bool {
    unsafe { SendMessageTimeoutW(hwnd, WM_NULL, 0, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 250, null_mut()) != 0 }
}

/// Called on the Hub worker, including after Pause, Resume and Back to Hub.
pub(crate) fn installed_runtime() -> BarRuntime {
    let processes = processes::list();
    let present = |name: &str| processes.iter().any(|(pid, file)| file.eq_ignore_ascii_case(name) && installed_pid(*pid, name));
    let responsive = bar_window().is_some_and(|(hwnd, pid)| installed_pid(pid, "topbar.exe") && responds(hwnd));
    BarRuntime::observe(present("topbar.exe"), responsive, present("reshell.exe") && i18n::ipc::reshell_is_alive())
}

/// Confirm the visible Studio window belongs to the same bar that received
/// the request. A stale Hub or a different running copy must not receive it.
pub(crate) fn open_studio(matches: impl Fn(u32) -> bool) -> Result<(), String> {
    let error = || t!("Studio не отвечает. Проверьте панель и повторите попытку.",
        "Studio did not respond. Check the bar and retry.", zh: "Studio 未响应。请检查任务栏运行状态后重试。").to_string();
    let (hwnd, pid) = bar_window().filter(|&(_, owner)| matches(owner)).ok_or_else(error)?;
    let msg = i18n::ipc::open_studio_msg();
    if msg == 0 || unsafe { PostMessageW(hwnd, msg, i18n::ipc::StudioAnchor::Overview as usize, 0) } == 0 { return Err(error()); }
    wait_until(Duration::from_secs(5), || unsafe {
        let studio = FindWindowW(windows_sys::w!("WinRustBarSettings"), null());
        let mut owner = 0;
        !studio.is_null() && GetWindowThreadProcessId(studio, &mut owner) != 0 && owner == pid && matches(owner)
            && IsWindowVisible(studio) != 0 && IsIconic(studio) == 0 && responds(studio)
    }).then_some(()).ok_or_else(error)
}

pub(crate) fn open_installed_studio() -> Result<(), String> {
    open_studio(|pid| installed_pid(pid, "topbar.exe"))
}

pub(crate) fn bar_window() -> Option<(HWND, u32)> {
    let mut pid = 0;
    unsafe {
        let hwnd = FindWindowW(windows_sys::w!("topbar"), null());
        if hwnd.is_null() { return None; }
        GetWindowThreadProcessId(hwnd, &mut pid);
        (pid != 0).then_some((hwnd, pid))
    }
}

/// A request is scoped to the exact executable, session and HWND owner. Keep
/// pumping Setup on its own thread. Never terminate a bar in the middle of a
/// profile commit, including when stopping a replacement during rollback.
pub(crate) fn stop_bar_pid(pid: u32, matches: impl Fn(u32) -> bool) -> Result<(), String> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let error = || t!("Дождитесь сохранения в Studio и заметках и повторите попытку.",
        "Could not confirm exit. Check Studio and note saves, then retry.",
        zh: "无法确认任务栏已退出。请检查 Studio 和便签保存状态后重试。").to_string();
    let session = process_session(std::process::id()).ok_or_else(error)?;
    // ReShell can hold a process handle long after the bar exits. A path query
    // can still succeed then. Check the kernel object's signalled state instead.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() { return (!matches(pid)).then_some(()).ok_or_else(error); }
    let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
    let exited = || unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) == WAIT_OBJECT_0 };
    let msg = i18n::ipc::drain_bar_msg();
    if msg == 0 { return Err(error()); }
    let until = Instant::now() + Duration::from_secs(12);
    let mut modern = false;
    while Instant::now() < until && !exited() {
        if process_session(pid) != Some(session) || !matches(pid) { break; }
        if let Some((hwnd, owner)) = bar_window().filter(|&(_, owner)| owner == pid) {
            let mut ack = 0;
            let sent = unsafe { SendMessageTimeoutW(hwnd, msg, owner as usize, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 250, &mut ack) };
            if sent != 0 {
                if ack == 0 && !modern {
                    // A pre-handshake version has no way to drain queued edits.
                    // Require Studio to be closed and serialize with the old writer.
                    return i18n::ipc::with_profile_idle(|| unsafe {
                        if !FindWindowW(windows_sys::w!("WinRustBarSettings"), null()).is_null()
                            || !matches(pid) || bar_window() != Some((hwnd, pid))
                            || PostMessageW(hwnd, WM_CLOSE, 0, 0) == 0 {
                            return Err(t!("Закройте Studio и повторите попытку.",
                                "Close Studio and retry.", zh: "请先关闭旧版 Studio，再重试。").to_string());
                        }
                        wait_until(Duration::from_secs(5), exited).then_some(()).ok_or_else(error)
                    })?;
                }
                modern = true;
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    // Let the final drain lease expire before starting any rollback.
    wait_until(Duration::from_secs(2), exited).then_some(()).ok_or_else(error)
}

pub(crate) fn process_session(pid: u32) -> Option<u32> {
    let mut session = 0;
    (unsafe { windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(pid, &mut session) } != 0).then_some(session)
}

pub(crate) fn wait_until(timeout: Duration, mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if ready() { return true; }
        if Instant::now() >= deadline { return false; }
        thread::sleep(Duration::from_millis(100));
    }
}
