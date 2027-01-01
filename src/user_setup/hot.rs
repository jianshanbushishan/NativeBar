//! Current-user Setup only. Refresh both surfaces, then replace their
//! supervisor without replaying startup or changing the next sign-in.
use super::*;
use policy::Shell;
use i18n::shell_mode::{self, Restart};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::System::Threading::*;
use std::{os::windows::process::CommandExt, process::{Child, Command, Stdio}};

fn unavailable() -> String {
    t!("Shell supervision is not ready. Check protection in Studio and retry when the bar and desktop respond.",
        "独立 Shell 保护尚未就绪。请在 Studio 检查保护状态，等待任务栏和桌面响应后重试。").into()
}

fn process(pid: u32) -> Option<OwnedHandle> {
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    (!handle.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn exited(handle: &OwnedHandle) -> bool {
    unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) == WAIT_OBJECT_0 }
}

fn event(bar: u32, which: Restart) -> Option<OwnedHandle> {
    let h = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide(&which.event(bar)).as_ptr()) };
    (!h.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(h) })
}

fn observe() -> Option<Shell> {
    if !shell_mode::surfaces_running() || !i18n::ipc::host_is_alive()
        || unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 { return None; }
    let (hwnd, bar) = bar_window()?;
    if !shell_mode::supervising(bar) || !installed_pid(bar, EXES[0]) || !responds(hwnd) { return None; }
    let desk = unsafe { FindWindowW(windows_sys::w!("NativeBarShellDesktop"), null()) };
    let mut desktop = 0;
    if desk.is_null() || unsafe { GetWindowThreadProcessId(desk, &mut desktop) } == 0 || desktop == bar
        || !installed_pid(desktop, EXES[0]) || unsafe { IsWindowVisible(desk) } == 0 || !responds(desk) { return None; }
    let host = running(EXES[1]).ok()??;
    let session = process_session(bar)?;
    if processes::pids(EXES[0]).into_iter().any(|pid|
        pid != bar && pid != desktop && process_session(pid) == Some(session)) { return None; }
    for which in [Restart::Bar, Restart::Desktop] { drop(event(bar, which)?); }
    Some(Shell { host, bar, desktop })
}

fn restart(current: Shell, which: Restart) -> Option<Shell> {
    let old = process(if which == Restart::Bar { current.bar } else { current.desktop })?;
    if observe()? != current || exited(&old) { return None; }
    let signal = event(current.bar, which)?;
    if unsafe { SetEvent(signal.as_raw_handle()) } == 0 { return None; }
    // Host recreates the events and ready mutex for every pair. In
    // particular, desktop restart reuses the same bar PID and event names.
    drop(signal);
    let mut ready = None;
    let mut streak = 0;
    wait_until(Duration::from_secs(45), || {
        if !exited(&old) { return false; }
        let next = observe().filter(|&s| current.replacement(s, which));
        streak = if next == ready { streak + 1 } else { 1 };
        ready = next;
        ready.is_some() && streak >= 3
    });
    ready.filter(|_| streak >= 3)
}

fn launch_host(args: &[&str]) -> Option<Child> {
    let dir = bar_dir();
    Command::new(dir.join(EXES[1])).args(args).current_dir(dir).creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()
}

fn confirm_host(pair: Shell, child: &mut Child) -> bool {
    let mut streak = 0;
    wait_until(Duration::from_secs(15), || {
        if !matches!(child.try_wait(), Ok(None)) { streak = 0; return true; }
        if observe().is_some_and(|next| pair.taken_over(next, child.id())) { streak += 1; }
        else { streak = 0; }
        streak >= 3
    }) && streak >= 3
}

fn takeover(pair: Shell, old: &OwnedHandle) -> bool {
    if exited(old) || observe() != Some(pair) { return false; }
    let Some(mut child) = launch_host(&["--takeover-shell", &pair.host.to_string(), &pair.bar.to_string(),
        &pair.desktop.to_string()]) else { return false };
    let name = wide(&shell_mode::takeover_event(child.id(), pair.host, pair.bar, pair.desktop));
    let mut sent = false;
    wait_until(Duration::from_secs(6), || {
        if exited(old) || !matches!(child.try_wait(), Ok(None)) || unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 {
            return true;
        }
        let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
        if event.is_null() { return false; }
        let event = unsafe { OwnedHandle::from_raw_handle(event) };
        sent = installed_pid(child.id(), EXES[1]) && unsafe { SetEvent(event.as_raw_handle()) } != 0;
        true
    });
    sent && confirm_host(pair, &mut child) && exited(old)
}

// Once rollback and stage cleanup have finished, the restored Host can
// use its normal Studio reattach path. Never launch a second desktop.
fn recover_supervision(pair: Shell) -> bool {
    if observe().is_some_and(|s| s.bar == pair.bar && s.desktop == pair.desktop) { return true; }
    if shell_mode::active() || !shell_mode::surfaces_running() || recovery_pending()
        || unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0
        || !matches!(running(EXES[1]), Ok(None))
        || !installed_pid(pair.bar, EXES[0]) || !installed_pid(pair.desktop, EXES[0]) { return false; }
    launch_host(&["--resume-shell", &pair.bar.to_string()]).is_some_and(|mut child| confirm_host(pair, &mut child))
}

fn publish(dir: &Path, shell: Shell, stale: Option<bool>, verify: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if !managed(dir)? || !shell_mode::refresh_allowed(dir) || put::snapshot(dir)?.contains(&None)
        || stale.is_some_and(|seen| seen != update::StaleCheck::new().is_stale("nativebar")) { return Err(invalid()); }
    check_machine_startup(UserLogon::connect(dir)?.as_ref())?;
    let owner = sid()?;
    user_files(|| {
        if i18n::shell_report::read().is_some_and(|r| r.state == i18n::shell_report::State::Running) {
            return Err(t!("Startup apps are still being processed. Retry shortly.",
                "登录启动项仍在处理中，请稍后重试。").into());
        }
        live::sweep(dir);
        let stage = owned::create_stage(dir)?;
        let result = (|| {
            for (name, data) in PAYLOAD { create_file(&stage.join(name), data)?; }
            if observe() != Some(shell) || !shell_mode::refresh_allowed(dir) { return Err(unavailable()); }
            live::install(dir, &stage, &owner, verify)
        })();
        let cleanup = owned::discard_stage(dir);
        result?;
        cleanup
    })
}

// Block a concurrent recovery even if Setup opens in another session for
// this account. The global operation lock must be free for Host fallback.
pub(super) fn exclusive() -> Result<OwnedHandle, String> {
    let name = wide(&shell_mode::update_mutex(&sid()?));
    let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    if handle.is_null() { return Err(unavailable()); }
    let busy = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let refresh = unsafe { OwnedHandle::from_raw_handle(handle) };
    if busy { return Err(t!("Shell update already in progress.", "独立 Shell 正在更新。").into()); }
    Ok(refresh)
}

pub(super) fn update(lock: Operation, stale: Option<bool>) -> Result<String, String> {
    let _refresh = exclusive()?;
    let shell = observe().ok_or_else(unavailable)?;
    let host = process(shell.host).ok_or_else(unavailable)?;
    let mut refreshed = None;
    let result = publish(&bar_dir(), shell, stale, || {
        // The pending journal now excludes all other Setup operations.
        drop(lock);
        let pair = shell.refresh(|current, which| if exited(&host) { None } else { restart(current, which) })
            .map_err(|which| match which {
                Restart::Bar => t!("Bar restart unconfirmed. Previous files restored. Check Studio and note saves and retry.",
                    "未确认任务栏重启，已还原原文件。请检查 Studio 和便签保存情况后重试。"),
                Restart::Desktop => t!("Desktop restart unconfirmed. Files restored. The new bar may still be running. Finish file operations and retry.",
                    "未确认桌面重启，已还原原文件。任务栏可能仍在运行新版，请完成桌面文件操作后重新热更新。"),
            }.to_string())?;
        refreshed = Some(pair);
        takeover(pair, &host).then_some(()).ok_or_else(||
            t!("Host takeover unconfirmed. Files restored. The new bar and desktop may still be running. Retry Hot-Update.",
                "未确认守护程序接管，已还原原文件。任务栏和桌面可能仍在运行新版，请重新热更新。").to_string())
    });
    if let Err(error) = result {
        if let Some(pair) = refreshed && !recover_supervision(pair) {
            return Err(tf!("{}\nCheck protection in Studio's shell recovery center.",
                "{}\n请在 Studio 的独立 Shell 安全恢复中心检查保护状态。", error));
        }
        return Err(error);
    }
    Ok(t!("Bar, desktop and Host updated. Shell protection is active.",
        "任务栏、桌面和守护程序已热更新，独立 Shell 保护已生效。").into())
}
