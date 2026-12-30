//! topbar: the bottom bar instead of the taskbar, plus the reshell watchdog.
use crate::*;

pub(crate) fn bar_dir() -> PathBuf {
    program_files().join("topbar")
}

pub(crate) fn user_local_appdata() -> Option<PathBuf> {
    winrust_common::launch::user_profile().map(|p| p.join(r"AppData\Local"))
}

pub(crate) fn user_roaming_appdata() -> Option<PathBuf> {
    winrust_common::launch::user_profile().map(|p| p.join(r"AppData\Roaming"))
}

pub(crate) const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

use super::{put, set_phase};
use std::{os::windows::fs::OpenOptionsExt, time::{Duration, Instant}};
use winrust_common::{proc as processes, task::LogonSnapshot};

/// Excludes a second launcher, including an uninstall, while a pair of files is in transition.
/// The file lives in protected Program Files, never inside an existing plugin directory.
pub(super) fn operation_lock() -> Result<fs::File, String> {
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x04000000;
    fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
        .open(program_files().join("WinRust-topbar.lock"))
        .map_err(|e| tf!("Не удалось заблокировать установку: {e}", "Could not lock the installation: {e}", zh: "无法锁定安装目录：{e}"))
}

use winrust_common::profile::InstallProfile;
mod recovery;
pub(super) use recovery::recover;

pub(crate) fn bar_install(plan: InstallPlan, before: InstalledPair) -> Result<(), String> {
    if put::snapshot(&bar_dir())? != before { return Err(super::operation::changed()); }
    with_payload(&["topbar.exe", "reshell.exe"], |stage| {
        let dir = bar_dir();
        let existing = super::owned::plain_dir(&dir)?;
        let mut desktop = BarDesktop::capture(&dir)?;
        desktop.intent = plan.intent();
        if let InstallPlan::Profile(preset) = plan {
            desktop.profile = Some(InstallProfile::prepare(preset)?);
        }
        if put::snapshot(&dir)? != before { return Err(super::operation::changed()); }
        if !existing { fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?; }
        set_phase(InstallPhase::Replacing);
        let result = put::install_pair(stage, &dir, &mut desktop);
        if !existing && result.is_err() { let _ = fs::remove_dir(&dir); }
        result
    })
}

pub(crate) fn pause_bar() -> Result<(), String> {
    let _operation = begin_operation()?;
    init()?;
    let _lock = operation_lock()?;
    let mut desktop = BarDesktop::capture(&bar_dir())?;
    use put::Desktop;
    if let Err(error) = desktop.stop() {
        desktop.resume()?;
        return Err(error);
    }
    if !desktop.bar.was_running && !crate::trial_live::stock_restored() {
        desktop.restore_desktop()?;
    }
    Ok(())
}

pub(crate) fn resume_bar() -> Result<(), String> {
    let _operation = begin_operation()?;
    init()?;
    let _lock = operation_lock()?;
    let dir = bar_dir();
    if !super::owned::plain_dir(&dir)? || put::snapshot(&dir)?.contains(&None) {
        return Err(super::operation::changed());
    }
    let desktop = BarDesktop::capture(&dir)?;
    // Do not rewrite logon settings, change elevation or start duplicates.
    // A newly started guard also protects the interval before the bar is ready.
    if desktop.guard.pids().is_empty() { desktop.guard.start(false)?; }
    if desktop.bar.pids().is_empty() {
        let task = desktop.bar.task.as_ref().is_some_and(|t| {
            t.mode(&desktop.bar.exe, &task_sid()).is_some_and(|m| m != i18n::task::TopbarMode::LegacyHighest)
        });
        desktop.bar.start(task)?;
    }
    desktop.verify(true, true)
}

fn installed_pid(pid: u32, name: &str) -> bool {
    let session = process_session(std::process::id());
    session.is_some() && session == process_session(pid) &&
        processes::exe_path(pid).is_some_and(|path| path.eq_ignore_ascii_case(&bar_dir().join(name).to_string_lossy()))
}

fn responds(hwnd: HWND) -> bool {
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

fn bar_window() -> Option<(HWND, u32)> {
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

struct Component {
    name: &'static str,
    exe: PathBuf,
    task: Option<LogonSnapshot>,
    run: Option<(String, String)>,
    task_written: bool,
    run_written: bool,
    was_running: bool,
}

fn process_session(pid: u32) -> Option<u32> {
    let mut session = 0;
    (unsafe { windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(pid, &mut session) } != 0).then_some(session)
}

impl Component {
    fn capture(dir: &Path, name: &'static str, sid: &str) -> Result<Self, String> {
        let exe = dir.join(format!("{name}.exe"));
        let task = LogonSnapshot::capture(name, &exe, sid)?;
        let run = i18n::reg::query_typed(RUN_KEY, name).map_err(|rc| format!("{name} Run: {}", std::io::Error::from_raw_os_error(rc as i32)))?;
        if let Some((kind, command)) = &run {
            if !matches!(kind.as_str(), "REG_SZ" | "REG_EXPAND_SZ") || !command.trim_matches('"').eq_ignore_ascii_case(&exe.to_string_lossy()) {
                return Err(tf!("Другая команда в Run: {name}", "Different Run command for {name}", zh: "启动项 {name} 的命令不匹配"));
            }
        }
        let mut item = Self { name, exe, task, run, task_written: false, run_written: false, was_running: false };
        let pids = item.pids();
        let session = process_session(std::process::id());
        if session.is_none() || pids.iter().any(|&pid| process_session(pid) != session) {
            return Err(tf!("Проверьте сеансы {name}", "Check other sessions running {name}", zh: "请检查其他会话中运行的 {name}"));
        }
        item.was_running = !pids.is_empty();
        Ok(item)
    }

    fn matches(&self, pid: u32) -> bool {
        processes::exe_path(pid).is_some_and(|path| path.eq_ignore_ascii_case(&self.exe.to_string_lossy()))
    }

    fn pids(&self) -> Vec<u32> {
        processes::pids(&format!("{}.exe", self.name)).into_iter().filter(|&pid| self.matches(pid)).collect()
    }

    fn stop(&self) -> Result<(), String> {
        let session = process_session(std::process::id());
        for pid in self.pids() {
            if self.name == "topbar" {
                stop_bar_pid(pid, |id| self.matches(id))?;
            } else if self.name == "reshell" && session.is_some() && process_session(pid) == session {
                processes::kill(pid);
            }
        }
        if wait_until(Duration::from_secs(3), || self.pids().is_empty()) { return Ok(()); }
        let name = self.name;
        Err(tf!("Не удалось остановить {name}", "Could not stop {name}", zh: "无法停止 {name}"))
    }

    fn register(&mut self, updating: bool) -> Result<(), String> {
        let name = self.name;
        if let Some(task) = &self.task && task.disabled()? { return Ok(()); }
        let result = if self.task.is_none() {
            Err(tf!("Планировщик недоступен: {name}", "Task Scheduler unavailable for {name}", zh: "{name} 计划任务服务不可用"))
        } else if name == "topbar" {
            crate::task::register_topbar(&self.exe, &task_sid())
        } else {
            user_task(name, &self.exe, "", false, crate::task::When::Logon)
        };
        match result {
            Ok(()) => {
                self.task_written = true;
                if self.run.is_some() {
                    reg_del_val(RUN_KEY, name)?;
                    self.run_written = true;
                }
            }
            Err(e) => {
                // An update must not silently replace a previous task with a less privileged Run
                // entry. A fresh install or existing Run-only install can use the normal fallback.
                if self.task.as_ref().is_some_and(LogonSnapshot::existed) || (updating && self.run.is_none()) {
                    return Err(e);
                }
                if self.run.is_none() {
                    reg_add_str(RUN_KEY, name, &format!("\"{}\"", self.exe.display()))?;
                    self.run_written = true;
                }
                soft(t!("Запуск через Run", "Using Run at sign-in", zh: "改用 Run 登录启动"), Err(e));
            }
        }
        Ok(())
    }

    fn undo(&self) -> Result<(), String> {
        let mut errors = Vec::new();
        if self.task_written && let Some(task) = &self.task && let Err(e) = task.restore() { errors.push(e); }
        if self.run_written {
            let result = match &self.run {
                Some((kind, value)) => i18n::reg::set_str_err(RUN_KEY, self.name, value, kind == "REG_EXPAND_SZ")
                    .map_err(|rc| format!("{} Run: {}", self.name, std::io::Error::from_raw_os_error(rc as i32))),
                None => reg_del_val(RUN_KEY, self.name),
            };
            if let Err(e) = result { errors.push(e); }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.join(" | ")) }
    }

    fn start(&self, use_task: bool) -> Result<(), String> {
        if use_task && self.name == "topbar" {
            match crate::task::run(self.name) {
                Ok(()) => return Ok(()),
                Err(e) => soft("topbar", Err(e)),
            }
        }
        if i18n::launch::program(&self.exe.to_string_lossy()) { return Ok(()); }
        let name = self.name;
        Err(tf!("Не удалось запустить {name}", "Could not start {name}", zh: "无法启动 {name}"))
    }

    fn ready(&self) -> bool {
        if self.name == "reshell" {
            return i18n::ipc::reshell_is_alive() && !self.pids().is_empty();
        }
        let mut pid = 0;
        unsafe {
            let hwnd = FindWindowW(windows_sys::w!("topbar"), null());
            if hwnd.is_null() { return false; }
            GetWindowThreadProcessId(hwnd, &mut pid);
            // A healthy auto-hidden or fullscreen bar can be invisible. Require its message
            // loop to be accepting input, rather than merely seeing a process or an HWND.
            self.matches(pid) && responds(hwnd)
        }
    }
}

fn wait_until(timeout: Duration, mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if ready() { return true; }
        if Instant::now() >= deadline { return false; }
        thread::sleep(Duration::from_millis(100));
    }
}

struct BarDesktop {
    bar: Component,
    guard: Component,
    updating: bool,
    verifying: bool,
    intent: put::Intent,
    profile: Option<InstallProfile>,
    recovery: Option<[recovery::Startup; 2]>,
}

impl BarDesktop {
    fn capture(dir: &Path) -> Result<Self, String> {
        let sid = task_sid();
        let bar = Component::capture(dir, "topbar", &sid)?;
        let guard = Component::capture(dir, "reshell", &sid)?;
        let mut pid = 0;
        unsafe {
            let hwnd = FindWindowW(windows_sys::w!("topbar"), null());
            if !hwnd.is_null() { GetWindowThreadProcessId(hwnd, &mut pid); }
        }
        if (pid != 0 && !bar.matches(pid)) || (!guard.was_running && i18n::ipc::reshell_is_alive()) {
            return Err(t!("Сначала закройте другую копию WinRust", "Close the other WinRust instance first", zh: "请先关闭其他 WinRust 实例").into());
        }
        let updating = bar.exe.is_file();
        Ok(Self { bar, guard, updating, verifying: false, intent: put::Intent::Remove, profile: None, recovery: None })
    }

    fn verify(&self, bar: bool, guard: bool) -> Result<(), String> {
        let mut consecutive = 0;
        if wait_until(Duration::from_secs(12), || {
            if (!bar || self.bar.ready()) && (!guard || self.guard.ready()) { consecutive += 1; } else { consecutive = 0; }
            consecutive >= 3
        }) { return Ok(()); }
        Err(t!("Не удалось проверить запуск панели и защиты", "Could not verify taskbar and watchdog startup", zh: "无法确认主栏和守护进程已启动").into())
    }
}

impl put::Desktop for BarDesktop {
    fn intent(&self, _: bool) -> put::Intent { self.intent }
    fn journal_root(&self, _: &Path) -> PathBuf { program_files() }
    fn record(&self) -> Result<Vec<u8>, String> { self.serialize() }

    fn apply_settings(&mut self) -> Result<(), String> {
        self.profile.as_mut().map_or(Ok(()), InstallProfile::apply)
    }

    fn undo_settings(&mut self) -> Result<(), String> {
        self.profile.as_ref().map_or(Ok(()), InstallProfile::undo)
    }

    fn stop(&mut self) -> Result<(), String> {
        if self.verifying { set_phase(InstallPhase::Restoring); }
        self.bar.stop()?;
        self.guard.stop()?;
        if !self.verifying && self.bar.was_running { self.restore_desktop()?; }
        Ok(())
    }

    fn register(&mut self) -> Result<(), String> {
        set_phase(InstallPhase::Registering);
        self.guard.register(self.updating)?;
        self.bar.register(self.updating)
    }

    fn start_and_verify(&mut self) -> Result<(), String> {
        set_phase(InstallPhase::Verifying);
        self.verifying = true;
        if !self.bar.was_running { self.restore_desktop()?; }
        self.guard.start(false)?;
        self.bar.start(self.bar.task_written)?;
        self.verify(true, true)
    }

    fn restore_desktop(&mut self) -> Result<(), String> {
        // No saved state and a healthy Explorer taskbar: running --restore here would
        // replace the user's own auto-hide setting with the fallback mode.
        if crate::trial_live::stock_restored() && self.bar.pids().is_empty() { return Ok(()); }
        // The recovery record is in the interactive user's profile, which can differ from
        // the account answering UAC. Wait for the helper to exit before swapping its exe.
        if !i18n::launch::executable_args(&self.bar.exe, &["--restore"])
            || !wait_until(Duration::from_secs(6), || self.bar.pids().is_empty() && crate::trial_live::stock_restored()) {
            return Err(t!("Проверьте панель задач Windows", "Could not confirm Windows taskbar recovery", zh: "无法确认 Windows 任务栏已恢复").into());
        }
        Ok(())
    }

    fn undo_registration(&mut self) -> Result<(), String> {
        set_phase(InstallPhase::Restoring);
        let results = match self.recovery {
            Some([bar, guard]) => (bar.restore(&self.bar), guard.restore(&self.guard)),
            None => (self.bar.undo(), self.guard.undo()),
        };
        match results {
            (Err(a), Err(b)) => Err(format!("{a} | {b}")),
            (a, b) => a.and(b),
        }
    }

    fn resume(&mut self) -> Result<(), String> {
        let resume = |item: &Component| {
            if item.was_running && item.pids().is_empty() {
                let task = if self.recovery.is_some() { crate::task::launches(item.name, &item.exe) }
                    else { item.task.as_ref().is_some_and(LogonSnapshot::existed) };
                item.start(task)?;
            }
            Ok::<(), String>(())
        };
        let guard = resume(&self.guard);
        let bar = resume(&self.bar);
        let result = guard.and(bar).and_then(|_| self.verify(self.bar.was_running, self.guard.was_running));
        if result.is_err() && self.bar.was_running && !self.bar.ready() {
            self.restore_desktop()?;
        }
        result
    }

    fn cleanup_warning(&self, error: String) { soft("backup", Err(error)); }
}

pub(crate) fn tool_files(name: &str) -> Result<Vec<PathBuf>, String> {
    let exes = i18n::install::component_exe_paths(name);
    let Some(dir) = exes.first().and_then(|p| p.parent()) else { return Ok(vec![]) };
    if !super::owned::plain_dir(dir)? { return Ok(vec![]); }
    Ok(exes.iter().flat_map(|exe| crate::update::target_files(exe)).collect())
}

pub(crate) fn bar_uninstall() -> Result<(), String> {
    recovery::remove()
}
