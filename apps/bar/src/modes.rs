//! Studio reads a snapshot. Even the initial probe runs off the UI thread.
use std::{sync::{Arc, Mutex, LazyLock}, time::{Duration, Instant}};
use nativebar_common::{ipc, launch, lite, shell_mode, shell_report};
use crate::file_browser::{self, Home, Manager};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum BrowserChoice { Manager(Manager), Home(Home), NewWindow(bool) }

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum Job {
    Refresh, Protect, Once, Restart(shell_mode::Restart), Set(Mode, bool, usize),
    Browser(BrowserChoice, usize),
}

#[derive(Debug, Default, Clone)]
pub(crate) struct Recovery {
    pub session: bool,
    pub once: bool,
    pub desktop: Option<u32>,
    pub bar: u32,
    pub browser_available: bool,
    pub browser: file_browser::Preferences,
    pub report: Option<Arc<shell_report::Report>>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum Mode { Lite, NativeStart, NativeExplorer, Shell, Runtime }

impl Mode {
    pub(crate) fn requires_lite(self) -> bool {
        matches!(self, Self::NativeStart | Self::NativeExplorer)
    }
}

#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub(crate) enum Status { Off, On, Recovery, Restricted, #[default] Unavailable }

#[derive(Debug, Default, Clone)]
pub(crate) struct Snapshot {
    pub lite: Status,
    pub native_supported: bool,
    pub native_start: Status,
    pub native_explorer: Status,
    pub shell: Status,
    pub runtime: Status,
    pub busy: bool,
    pub outcome: Option<Result<bool, String>>,
    pub recovery: Option<Recovery>,
    pub feedback: Option<Result<&'static str, String>>,
}

impl Snapshot {
    fn recorded_status(&self, mode: Mode) -> Status {
        match mode {
            Mode::Lite => self.lite,
            Mode::NativeStart => self.native_start,
            Mode::NativeExplorer => self.native_explorer,
            Mode::Shell => self.shell,
            Mode::Runtime => self.runtime,
        }
    }

    pub(crate) fn status(&self, mode: Mode) -> Status {
        match self.recorded_status(mode) {
            Status::Off if mode.requires_lite() && !self.native_supported => Status::Unavailable,
            state => state,
        }
    }

    /// Both Studio and the worker check this transition. Losing Lite mode
    /// must never strand a per-user backup.
    pub(crate) fn action(&self, mode: Mode) -> Option<bool> {
        match self.status(mode) {
            Status::Off => (!mode.requires_lite() || self.lite == Status::On).then_some(true),
            Status::On | Status::Recovery | Status::Restricted => Some(false),
            Status::Unavailable => None,
        }
    }
}

static STATE: LazyLock<Mutex<Snapshot>> = LazyLock::new(Default::default);

pub(crate) fn snapshot() -> Snapshot {
    STATE.lock().unwrap().clone()
}

/// The polling timer only needs to copy a result once. A custom file manager
/// path can be long and its picker may remain open for several minutes.
pub(crate) fn completed() -> Option<Snapshot> {
    let state = STATE.lock().unwrap();
    (!state.busy).then(|| state.clone())
}

fn eligible() -> bool {
    !launch::args().skip(1).any(|arg| matches!(arg.as_str(), "--sandbox" | "--preview"))
        && nativebar_common::ipc::sandbox_config_root().is_none()
}

fn lite_status(state: Result<lite::State, u32>) -> Status {
    match state {
        Ok(lite::State::Off) => Status::Off,
        Ok(lite::State::On) => Status::On,
        Ok(lite::State::Recovery) => Status::Recovery,
        Err(_) => Status::Unavailable,
    }
}

// A Windows update can remove ShellAppRuntime or restrict access to its
// settings. Only gate a new opt-in. An existing backup must remain restorable.
fn runtime_status(state: Result<lite::State, u32>, supported: impl FnOnce() -> bool, backup: impl FnOnce() -> bool) -> Status {
    match state {
        Ok(lite::State::Off) if !supported() => Status::Unavailable,
        Err(code) if backup() => {
            if code == windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED { Status::Restricted } else { Status::Recovery }
        }
        other => lite_status(other),
    }
}

fn desktop_pid(check_response: bool) -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let hwnd = FindWindowW(windows_sys::w!("NativeBarShellDesktop"), std::ptr::null());
        let mut pid = 0;
        if hwnd.is_null() || GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == 0 { return None; }
        if check_response && (IsWindowVisible(hwnd) == 0
            || SendMessageTimeoutW(hwnd, WM_NULL, 0, 0, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, 500, std::ptr::null_mut()) == 0)
        { return None; }
        Some(pid)
    }
}

pub(crate) fn protected() -> bool {
    if crate::startup::standalone() { shell_mode::supervised() } else { ipc::host_is_alive() }
}

fn read() -> Snapshot {
    let mut s = Snapshot::default();
    if !eligible() { return s; }
    if crate::lite_admin::available() {
        s.lite = match lite::state() {
            Err(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED) if lite::has_machine_backup() => Status::Restricted,
            state => lite_status(state),
        };
        s.native_supported = nativebar_common::win11();
        s.runtime = runtime_status(lite::runtime_state(), lite::runtime_supported, lite::has_runtime_backup);
    }
    s.native_start = lite_status(lite::native_start_state());
    s.native_explorer = lite_status(lite::native_explorer_state());
    let state = shell_mode::status();
    s.shell = match state {
        Ok(shell_mode::State::Off) => Status::Off,
        Ok(shell_mode::State::On | shell_mode::State::Once) => Status::On,
        Ok(shell_mode::State::Recovery) => Status::Recovery,
        Err(_) => Status::Unavailable,
    };
    let session = crate::startup::standalone();
    if session || state.is_ok() {
        let (browser, resolved) = file_browser::current();
        s.recovery = Some(Recovery {
            session, once: state == Ok(shell_mode::State::Once),
            bar: std::process::id(), desktop: session.then(|| desktop_pid(true)).flatten(),
            browser_available: resolved.is_some(), browser,
            report: session.then(shell_report::read).flatten().map(Arc::new),
            error: None,
        });
    }
    s
}

fn apply(s: &Snapshot, mode: Mode, enable: bool, owner: usize) -> Result<(), String> {
    if s.action(mode) != Some(enable) || (enable && nativebar_common::policy::read_shell_policy().no_set_taskbar) {
        return Err(t!("Check mode and policy status.", "请检查模式状态和组策略。").into());
    }
    match mode {
        Mode::Lite => crate::lite_admin::change(enable, owner),
        Mode::NativeStart => lite::change_native_start(enable).map_err(|rc| tf!("Could not change Windows Start settings ({})", "无法更改原生开始菜单设置（{}）", rc)),
        Mode::NativeExplorer => lite::change_native_explorer(enable).map_err(|rc| tf!("Could not change File Explorer settings ({})", "无法更改原生资源管理器设置（{}）", rc)),
        Mode::Shell => shell_mode::change(enable),
        Mode::Runtime => crate::lite_admin::change_runtime(enable, owner),
    }
}

fn wait_until(check: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if check() { return true; }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() { return false; }
        std::thread::sleep(remaining.min(Duration::from_millis(100)));
    }
}

fn desktop_replaced(old: Option<u32>, new: Option<u32>) -> bool {
    matches!((old, new), (Some(before), Some(after)) if before != after)
}

fn protect() -> Result<&'static str, String> {
    let session = crate::startup::standalone();
    let error = || t!("Recovery not confirmed. Check the recovery center.", "未确认保护已启动，请查看恢复中心。").to_owned();
    if !protected() {
        let exe = std::env::current_exe().map_err(|_| error())?.with_file_name("NativeBarHost.exe");
        let started = if session {
            exe.is_file() && launch::executable_args(&exe, &["--resume-shell", &std::process::id().to_string()])
        } else {
            let exe = if exe.is_file() { exe } else {
                std::path::PathBuf::from(launch::program_files_dir()).join(r"NativeBar\NativeBarHost.exe")
            };
            exe.is_file() && launch::executable_args(&exe, &[])
        };
        if !started || !wait_until(protected) { return Err(error()); }
    }
    Ok(t!("Crash recovery is active", "崩溃自动保护已启动"))
}

fn choose_program(owner: usize) -> Result<Option<String>, String> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter = crate::wide(t!("Applications (*.exe)\0*.exe\0", "应用程序 (*.exe)\0*.exe\0"));
    let mut path = vec![0u16; 32768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32, hwndOwner: owner as _,
        lpstrFilter: filter.as_ptr(), lpstrFile: path.as_mut_ptr(), nMaxFile: path.len() as u32,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
        ..Default::default()
    };
    let error = || t!("Could not select a program.", "无法选择程序。").to_owned();
    unsafe {
        let init = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let ok = GetOpenFileNameW(&mut dialog) != 0;
        let code = CommDlgExtendedError();
        if init.is_ok() { windows::Win32::System::Com::CoUninitialize(); }
        if !ok { return if code == 0 { Ok(None) } else { Err(error()) }; }
    }
    let end = path.iter().position(|&c| c == 0).ok_or_else(error)?;
    String::from_utf16(&path[..end]).map(Some).map_err(|_| error())
}

fn service(job: Job) -> Result<&'static str, String> {
    match job {
        Job::Protect if eligible() => protect(),
        Job::Browser(choice, owner) if eligible() && launch::standard_user() && !nativebar_common::policy::read_shell_policy().no_set_taskbar => {
            let mut p = file_browser::preferences();
            match choice {
                BrowserChoice::Manager(manager) => {
                    if manager == Manager::Custom {
                        let Some(exe) = choose_program(owner)? else { return Ok(t!("Canceled", "已取消")) };
                        if nativebar_common::policy::read_shell_policy().no_set_taskbar {
                            return Err(t!("Taskbar settings are locked by Windows Group Policy", "任务栏设置已被 Windows 组策略锁定").into());
                        }
                        p.custom = exe;
                    } else { p.custom.clear(); }
                    p.manager = manager;
                }
                BrowserChoice::Home(home) => p.home = home,
                BrowserChoice::NewWindow(enabled) => p.new_window = enabled,
            }
            file_browser::save(&p)?;
            Ok(t!("File manager settings saved", "文件管理器设置已保存"))
        }
        Job::Restart(which) if crate::startup::standalone() => {
            // Keep the old PID even if its window times out. The same window
            // becoming responsive again is not proof of a successful restart.
            let old = (which == shell_mode::Restart::Desktop).then(|| desktop_pid(false)).flatten();
            if which.request() {
                if which == shell_mode::Restart::Bar { return Ok(t!("Restart requested", "已请求重启任务栏")); }
                if old.is_some() && wait_until(|| protected() && desktop_replaced(old, desktop_pid(true))) {
                    return Ok(t!("Desktop restarted", "桌面已重启"));
                }
            }
            Err(t!("Restart not confirmed. Refresh the status.", "未确认重启成功，请刷新状态。").into())
        }
        _ => Err(t!("Unavailable", "不可用").into()),
    }
}

pub(crate) fn start(job: Job) {
    {
        let mut s = STATE.lock().unwrap();
        if s.busy { return; }
        s.busy = true;
        s.outcome = None;
        s.feedback = None;
    }
    if !crate::shared::spawn(move || {
        let mut s = if matches!(job, Job::Protect | Job::Restart(_) | Job::Browser(..)) {
            let result = service(job);
            Snapshot { feedback: Some(result), ..read() }
        } else { read() };
        if let Job::Set(mode, enable, owner) = job {
            let result = apply(&s, mode, enable, owner);
            let mut next = read();
            if mode == Mode::Shell && next.recovery.is_none() { next.recovery = s.recovery.take(); }
            s = next;
            s.outcome = Some(match result {
                Err(e) => Err(e),
                Ok(()) if (mode.requires_lite() || mode == Mode::Shell) && s.recorded_status(mode) != (if enable { Status::On } else { Status::Off }) =>
                    Err(t!("Could not verify the change. Check Windows settings.", "未能确认更改，请检查 Windows 设置。").into()),
                Ok(()) => Ok(enable),
            });
        } else if job == Job::Once {
            let result = shell_mode::enable_once();
            s = read();
            s.outcome = Some(result.and_then(|()| {
                if s.recovery.as_ref().is_some_and(|r| r.once) { Ok(true) }
                else { Err(t!("Unable to verify the next sign-in.", "无法确认下次登录设置。").into()) }
            }));
        }
        if matches!(job, Job::Once | Job::Set(Mode::Shell, _, _) | Job::Protect | Job::Restart(_))
            && let Some(r) = &mut s.recovery {
            r.error = s.outcome.as_ref().and_then(|v| v.as_ref().err()).or_else(|| s.feedback.as_ref()?.as_ref().err()).cloned();
        }
        *STATE.lock().unwrap() = s;
    }) {
        let mut s = STATE.lock().unwrap();
        s.busy = false;
        s.outcome = Some(Err(t!("Try again.", "操作未启动，请重试。").into()));
    }
}

pub(crate) fn refresh() { start(Job::Refresh); }

pub(crate) fn request(mode: Mode, enable: bool, owner: usize) { start(Job::Set(mode, enable, owner)); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_restart_needs_two_distinct_known_processes() {
        assert!(!desktop_replaced(None, Some(7)));
        assert!(!desktop_replaced(Some(7), None));
        assert!(!desktop_replaced(Some(7), Some(7)));
        assert!(desktop_replaced(Some(7), Some(8)));
    }

    #[test]
    fn native_options_require_lite_only_when_enabling() {
        for lite in [Status::Off, Status::On, Status::Recovery, Status::Restricted, Status::Unavailable] {
            let mut s = Snapshot { lite, native_supported: true, ..Default::default() };
            if lite == Status::Restricted { assert_eq!(s.action(Mode::Lite), Some(false)); }
            for mode in [Mode::NativeStart, Mode::NativeExplorer] {
                assert_eq!(s.action(mode), None);
                for status in [Status::Off, Status::On, Status::Recovery] {
                    if mode == Mode::NativeStart { s.native_start = status; } else { s.native_explorer = status; }
                    let next = if status == Status::Off { (lite == Status::On).then_some(true) } else { Some(false) };
                    assert_eq!(s.action(mode), next);
                }
            }
        }
    }

    #[test]
    fn runtime_is_independent_and_can_be_restored_after_support_or_read_access_changes() {
        use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND};
        let mut s = Snapshot::default();
        assert_eq!(s.action(Mode::Runtime), None);
        s.runtime = runtime_status(Ok(lite::State::Off), || true, || false);
        assert_eq!(s.action(Mode::Runtime), Some(true));
        s.runtime = runtime_status(Ok(lite::State::Off), || false, || false);
        assert_eq!(s.action(Mode::Runtime), None);
        for (record, status) in [(Ok(lite::State::On), Status::On), (Ok(lite::State::Recovery), Status::Recovery),
            (Err(ERROR_ACCESS_DENIED), Status::Restricted), (Err(ERROR_FILE_NOT_FOUND), Status::Recovery)] {
            s.runtime = runtime_status(record, || false, || true);
            assert_eq!(s.runtime, status);
            assert_eq!(s.action(Mode::Runtime), Some(false));
        }
        assert_eq!(runtime_status(Err(ERROR_ACCESS_DENIED), || true, || false), Status::Unavailable);
    }

    #[test]
    fn unsupported_native_options_still_offer_restore_and_verify_the_record() {
        let mut s = Snapshot { lite: Status::On, native_start: Status::Recovery, native_explorer: Status::On, ..Default::default() };
        for mode in [Mode::NativeStart, Mode::NativeExplorer] {
            assert_eq!(s.action(mode), Some(false));
        }
        s.native_start = Status::Off;
        s.native_explorer = Status::Off;
        for mode in [Mode::NativeStart, Mode::NativeExplorer] {
            assert_eq!(s.recorded_status(mode), Status::Off);
            assert_eq!(s.status(mode), Status::Unavailable);
            assert_eq!(s.action(mode), None);
        }
    }

    #[test]
    fn stale_requests_cannot_overwrite_a_backup() {
        for (status, next) in [(Status::Off, Some(true)), (Status::On, Some(false)),
            (Status::Recovery, Some(false)), (Status::Unavailable, None)] {
            let s = Snapshot { lite: status, shell: status, ..Default::default() };
            assert_eq!(s.action(Mode::Lite), next);
            assert_eq!(s.action(Mode::Shell), next);
        }
    }
}
