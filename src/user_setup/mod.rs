//! Current-user installation. The ZIP installer owns the same marker, logon
//! tasks, fallback Run values and directory.
use crate::*;
use std::{io, path::Path, time::Duration};
use i18n::{launch, proc as processes, profile::{InstallProfile, WorkspacePreset}, reg};
pub(crate) use i18n::install::Operation;
#[path = "../install/desktop.rs"]
mod desktop;
#[path = "../install/owned.rs"]
mod owned;
#[path = "../install/put.rs"]
mod put;
mod policy;
pub(crate) use desktop::*;
use policy::{Before, COMPONENTS, MARKER, OWNER, Startup, Tasks, create_file, invalid, startup_command, startup_owned};
use i18n::task::UserLogon;
use put::{Desktop, Intent, Journal};

const RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const EXES: [&str; 2] = ["NativeBar.exe", "NativeBarHost.exe"];

pub(crate) fn audit_lines() -> Vec<String> {
    vec![
        r"%LOCALAPPDATA%\Programs\NativeBar\NativeBar.exe, NativeBarHost.exe".into(),
        t!("Standard-user logon tasks with HKCU Run fallback", "普通权限登录任务，注册失败时使用 HKCU Run").into(),
        "NativeBar.<SID>, NativeBarHost.<SID>".into(),
        r"%APPDATA%\NativeBar · %ProgramData%\NativeBar".into(),
        t!("Trial uses temporary files and no startup entries.", "试用仅使用临时目录，不添加登录启动项。").into(),
    ]
}

// Keep the Hub's action-specific label for the entire background job.
pub(crate) fn phase_label() -> Option<&'static str> { None }

fn io_error(e: io::Error) -> String { e.to_string() }
fn reg_error(rc: u32) -> String { io_error(io::Error::from_raw_os_error(rc as i32)) }
fn sid() -> Result<String, String> {
    i18n::task::process_sid(std::process::id()).filter(|s| reg::valid_sid(s)).ok_or_else(invalid)
}

fn check_location(dir: &Path) -> Result<(), String> {
    for path in dir.ancestors().take(3) { owned::plain_dir(path)?; }
    if dir.join(".pending.json").try_exists().map_err(io_error)? {
        return Err(t!("Complete the interrupted ZIP update with Install.cmd first.", "旧版 ZIP 安装尚未完成，请先用原包的 Install.cmd 恢复。").into());
    }
    Ok(())
}

fn managed(dir: &Path) -> Result<bool, String> {
    check_location(dir)?;
    policy::managed_directory(dir)
}

pub(crate) fn has_installation(dir: &Path) -> bool {
    dir.join(EXES[0]).is_file() || (check_location(dir).is_ok() && policy::managed_watchdog(dir))
}

pub(crate) fn recovery_pending() -> bool {
    let dir = bar_dir();
    [i18n::install::PENDING, i18n::install::DONE, Operation::PREPARING, Operation::STAGE]
        .iter().any(|f| dir.join(f).try_exists().unwrap_or(true))
}

fn machine_conflict() -> String {
    t!("Remove the machine installation with its original installer first.", "检测到机器版或旧版启动项。请先使用原安装器完成恢复或卸载。").into()
}

// Read-only compatibility check. Never create or take ownership of a mutex.
fn previous_owner(name: &str) -> Result<bool, String> {
    use windows_sys::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    let name = wide(name);
    let handle = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if handle.is_null() {
        let rc = unsafe { GetLastError() };
        return if rc == ERROR_FILE_NOT_FOUND { Ok(false) } else { Err(reg_error(rc)) };
    }
    unsafe { CloseHandle(handle); }
    Ok(true)
}

fn acquire_operation() -> Result<Operation, String> {
    let lock = Operation::acquire()?;
    let key = r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
    let read = |name| reg::query_typed(key, name).map(|v| v.map(|(_, value)| value)).map_err(reg_error);
    let command = read("Shell")?.unwrap_or_default();
    policy::check_previous_version(&bar_dir(), &command, read("NativeBar.PreviousShell")?.as_deref(), previous_owner)?;
    Ok(lock)
}

pub(crate) fn begin_operation() -> Result<Operation, String> {
    let lock = acquire_operation()?;
    if recovery_pending() { return Err(invalid()); }
    check_location(&bar_dir())?;
    if i18n::install::recovery_pending() || i18n::install::component_exe_paths("nativebar").iter().any(|p| p.try_exists().unwrap_or(true)) {
        return Err(machine_conflict());
    }
    Ok(lock)
}

fn check_machine_startup(scheduler: Option<&UserLogon>) -> Result<(), String> {
    for name in COMPONENTS {
        if reg::query_typed(RUN, name).map_err(reg_error)?.is_some()
            || scheduler.map(|s| s.machine_task_exists(name)).transpose()?.unwrap_or(false) {
            return Err(machine_conflict());
        }
    }
    Ok(())
}

fn registered(name: &str) -> Result<bool, String> {
    let expected = startup_command(&bar_dir(), name)?;
    let existing = reg::query_typed(RUN, &format!("{name}.User")).map_err(reg_error)?;
    startup_owned(existing, &expected)
}

fn register_run(wanted: [bool; 2]) -> Result<(), String> {
    for (name, enable) in COMPONENTS.into_iter().zip(wanted) {
        if registered(name)? == enable { continue; }
        let key = format!("{name}.User");
        if enable {
            reg::set_str_err(RUN, &key, &startup_command(&bar_dir(), name)?, false).map_err(reg_error)?;
        } else {
            reg::delete_existing_value(RUN, &key).map_err(reg_error)?;
        }
        if registered(name)? != enable { return Err(invalid()); }
    }
    Ok(())
}

fn running(name: &str) -> Result<Option<u32>, String> {
    let mut found = None;
    let session = process_session(std::process::id()).ok_or_else(invalid)?;
    for pid in processes::pids(name) {
        if process_session(pid) != Some(session) { continue; }
        if !installed_pid(pid, name) || found.replace(pid).is_some() {
            return Err(t!("Close the other NativeBar instance first.", "请先关闭其他正在运行的 NativeBar 实例。").into());
        }
    }
    Ok(found)
}

fn running_pair() -> Result<[bool; 2], String> {
    let running = [running(EXES[0])?.is_some(), running(EXES[1])?.is_some()];
    if (!running[0] && bar_window().is_some()) || (!running[1] && i18n::ipc::host_is_alive()) { return Err(invalid()); }
    Ok(running)
}

fn start_pair(wanted: [bool; 2]) -> Result<(), String> {
    use std::{os::windows::process::CommandExt, process::{Command, Stdio}};
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
    let dir = bar_dir();
    for i in [1, 0] {
        if !wanted[i] || running(EXES[i])?.is_some() { continue; }
        Command::new(dir.join(EXES[i])).current_dir(&dir).creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(io_error)?;
    }
    let mut streak = 0;
    if wait_until(Duration::from_secs(12), || {
        let ok = (!wanted[0] || bar_window().is_some_and(|(w, pid)| installed_pid(pid, EXES[0]) && responds(w)))
            && (!wanted[1] || (i18n::ipc::host_is_alive() && matches!(running(EXES[1]), Ok(Some(_)))));
        streak = if ok { streak + 1 } else { 0 };
        streak >= 3
    }) { return Ok(()); }
    Err(t!("Could not verify startup of the bar and watchdog.", "未能确认任务栏与守护程序已正常启动。").into())
}

struct UserDesktop {
    before: Before,
    intent: Intent,
    profile: Option<InstallProfile>,
    scheduler: Option<UserLogon>,
    using_tasks: bool,
}

fn scheduler_error() -> String {
    t!("Cannot verify existing logon tasks. Check Task Scheduler and retry.", "无法核对已有登录任务，请检查任务计划程序服务后重试。").into()
}

fn task_states(scheduler: &UserLogon) -> Result<Tasks, String> {
    Ok([scheduler.state(COMPONENTS[0])?, scheduler.state(COMPONENTS[1])?])
}

impl Startup for UserDesktop {
    fn tasks(&self) -> Result<Tasks, String> {
        task_states(self.scheduler.as_ref().ok_or_else(scheduler_error)?)
    }
    fn create(&self, i: usize, enabled: bool) -> Result<(), String> {
        self.scheduler.as_ref().ok_or_else(scheduler_error)?.create(COMPONENTS[i], enabled)
    }
    fn remove(&self, i: usize) -> Result<(), String> {
        self.scheduler.as_ref().ok_or_else(scheduler_error)?.remove(COMPONENTS[i])
    }
    fn run_entries(&self, wanted: [bool; 2]) -> Result<(), String> { register_run(wanted) }
}

impl UserDesktop {
    fn capture(intent: Intent, before: Option<Before>) -> Result<Self, String> {
        let running = running_pair()?;
        let startup = [registered(COMPONENTS[0])?, registered(COMPONENTS[1])?];
        let scheduler = UserLogon::connect(&bar_dir())?;
        let tasks = scheduler.as_ref().map(task_states).transpose()?;
        // An installed pair without both Run values may already use tasks.
        // Do not leave orphan tasks on uninstall or duplicate them on update.
        let needs_scheduler = match before {
            Some(original) => original.tasks.is_some(),
            None => matches!(intent, Intent::Update | Intent::Remove) && startup != [true; 2],
        };
        if tasks.is_none() && needs_scheduler { return Err(scheduler_error()); }
        let before = before.unwrap_or(Before { running, startup, tasks });
        Ok(Self { before, intent, profile: None, scheduler, using_tasks: false })
    }

    fn finish_removal(&mut self, journal: &Journal) -> Result<(), String> {
        let dir = bar_dir();
        journal.finish_removal(&dir, &dir, || {
            self.stop()?;
            self.restore_desktop()?;
            if self.before.tasks.is_some() { self.restore_tasks([None; 2])?; }
            register_run([false; 2])
        }, || {
            let files: Vec<_> = EXES.iter().flat_map(|name| update::target_files(&dir.join(name))).collect();
            owned::remove(&dir, &files)
        })?;
        owned::remove(&dir, &[dir.join(MARKER)])
    }
}

impl Desktop for UserDesktop {
    fn intent(&self, _: bool) -> Intent { self.intent }
    fn record(&self) -> Result<Vec<u8>, String> {
        let profile = self.profile.as_ref().map(InstallProfile::record).transpose()?.unwrap_or_default();
        Ok(self.before.encode(&sid()?, &profile))
    }
    fn apply_settings(&mut self) -> Result<(), String> {
        self.profile.as_mut().map_or(Ok(()), InstallProfile::apply)
    }
    fn undo_settings(&mut self) -> Result<(), String> {
        self.profile.as_ref().map_or(Ok(()), InstallProfile::undo)
    }
    fn stop(&mut self) -> Result<(), String> { stop_pair() }
    fn register(&mut self) -> Result<(), String> {
        self.using_tasks = Startup::register(self, self.before.tasks)?;
        Ok(())
    }
    fn undo_registration(&mut self) -> Result<(), String> {
        if let Some(tasks) = self.before.tasks { self.restore_tasks(tasks)?; }
        register_run(self.before.startup)
    }
    fn resume(&mut self) -> Result<(), String> { start_pair(self.before.running) }
    fn start_and_verify(&mut self) -> Result<(), String> { start_pair([true; 2]) }
    fn restore_desktop(&mut self) -> Result<(), String> { restore_stock() }
    fn cleanup_warning(&self, _error: String) {
        // The committed journal stays on disk and is surfaced on the next Hub refresh.
    }
}

fn user_files<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    launch::as_user(f).ok_or_else(invalid)?
}

fn deploy(intent: Intent, preset: Option<WorkspacePreset>, stale: Option<bool>) -> Result<String, String> {
    let dir = bar_dir();
    let existing = managed(&dir)?;
    let pair = put::snapshot(&dir)?;
    if !intent.accepts_pair(pair) || (intent == Intent::Update && !existing) || (intent != Intent::Update && pair[1].is_some())
        || stale.is_some_and(|s| s != update::StaleCheck::new().is_stale("nativebar")) { return Err(invalid()); }
    let mut desktop = UserDesktop::capture(intent, None)?;
    check_machine_startup(desktop.scheduler.as_ref())?;
    if intent != Intent::Update { desktop.profile = Some(InstallProfile::prepare(preset)?); }
    user_files(|| {
        if !existing {
            fs::create_dir_all(&dir).map_err(io_error)?;
            create_file(&dir.join(MARKER), OWNER)?;
        }
        let stage = owned::create_stage(&dir)?;
        let result = (|| {
            for (name, data) in PAYLOAD { create_file(&stage.join(name), data)?; }
            if put::snapshot(&dir)? != pair { return Err(invalid()); }
            put::install_pair(&stage, &dir, &mut desktop)
        })();
        let cleanup = owned::discard_stage(&dir);
        if result.is_err() && !existing && !recovery_pending() {
            let _ = owned::remove(&dir, &[dir.join(MARKER)]);
        }
        result?;
        if cleanup.is_err() || recovery_pending() {
            return Ok(t!("Installed. Reopen Setup to finish cleanup.", "安装成功。请返回安装器完成清理。").into());
        }
        Ok(if desktop.using_tasks {
            t!("NativeBar is running. Standard-user logon tasks are configured.", "NativeBar 已启动，已配置普通权限登录任务。")
        } else {
            t!("NativeBar is running. Sign-in uses the HKCU Run fallback.", "NativeBar 已启动，登录时将通过 HKCU Run 备用方式启动。")
        }.into())
    })
}

pub(crate) fn install_profile(_operation: &Operation, preset: Option<WorkspacePreset>) -> Result<String, String> {
    let result = deploy(if preset.is_some() { Intent::Install } else { Intent::Promote }, preset, None);
    if result.is_ok() { i18n::style::broadcast(); }
    result
}

pub(crate) fn update_plugin(_: usize, stale: Option<bool>) -> Result<String, String> {
    let _lock = begin_operation()?;
    deploy(Intent::Update, None, stale)
}

fn installed() -> Result<Operation, String> {
    let lock = begin_operation()?;
    if !managed(&bar_dir())? || put::snapshot(&bar_dir())?.contains(&None) { return Err(invalid()); }
    Ok(lock)
}

fn stop_pair() -> Result<(), String> {
    if let Some(pid) = running(EXES[0])? { stop_bar_pid(pid, |p| installed_pid(p, EXES[0]))?; }
    if let Some(pid) = running(EXES[1])? {
        if installed_pid(pid, EXES[1]) { processes::kill(pid); }
    }
    wait_until(Duration::from_secs(3), || EXES.iter().all(|n| matches!(running(n), Ok(None))))
        .then_some(()).ok_or_else(invalid)
}

fn restore_stock() -> Result<(), String> {
    if trial_live::stock_restored() { return Ok(()); }
    let exe = bar_dir().join(EXES[0]);
    if exe.is_file() && launch::executable_args(&exe, &["--restore"])
        && wait_until(Duration::from_secs(6), || matches!(running(EXES[0]), Ok(None)) && trial_live::stock_restored()) {
        return Ok(());
    }
    Err(t!("Could not confirm Windows taskbar recovery.", "未能确认 Windows 任务栏已恢复。").into())
}

pub(crate) fn pause_bar() -> Result<(), String> {
    let _lock = installed()?;
    // Pause affects only this session, even when the scheduler is offline.
    let running = running_pair()?;
    if let Err(e) = stop_pair().and_then(|()| restore_stock()) {
        start_pair(running)?;
        return Err(e);
    }
    Ok(())
}

pub(crate) fn resume_bar() -> Result<(), String> {
    let _lock = installed()?;
    start_pair([true; 2])
}

pub(crate) fn uninstall_from_hub(_keep: bool) -> Result<String, String> {
    let _lock = begin_operation()?;
    i18n::lite::removal_guard()?;
    let dir = bar_dir();
    if !managed(&dir)? { return Err(invalid()); }
    let mut desktop = UserDesktop::capture(Intent::Remove, None)?;
    let record = Journal { intent: Intent::Remove, original: put::snapshot(&dir)?, payload: [None; 2],
        desktop: desktop.record()?, committed: false };
    // A published removal can only roll forward. Keep repair available if the
    // missing bar is needed to bring back the Windows taskbar first.
    if record.original[0].is_none() && !trial_live::stock_restored() {
        return Err(t!("Repair NativeBar with Hot-Update before uninstalling.", "请先通过热更新修复 NativeBar，再卸载。").into());
    }
    user_files(|| {
        record.publish(&dir)?;
        desktop.finish_removal(&record)
    })?;
    Ok(t!("NativeBar was uninstalled. Your settings were kept.", "NativeBar 已卸载，个人设置已保留。").into())
}

pub(crate) fn recover_install() -> Result<(), String> {
    let _lock = acquire_operation()?;
    let dir = bar_dir();
    if !managed(&dir)? { return Err(invalid()); }
    user_files(|| {
        if let Some(record) = Journal::load(&dir)? {
            let (before, settings) = Before::decode(&record.desktop, &sid()?)?;
            if record.committed {
                record.cleanup(&dir, &dir)?;
            } else {
                let mut desktop = UserDesktop::capture(record.intent, Some(before))?;
                if record.intent == Intent::Remove { return desktop.finish_removal(&record); }
                if !settings.is_empty() { desktop.profile = Some(InstallProfile::from_record(settings)?); }
                record.rollback(&dir, &mut desktop, true)?;
                if !settings.is_empty() { i18n::style::broadcast(); }
            }
        }
        Journal::discard_unpublished(&dir)?;
        owned::discard_stage(&dir)
    })
}
