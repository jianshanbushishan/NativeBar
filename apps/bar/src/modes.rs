//! Studio reads a snapshot. Even the initial probe runs off the UI thread.
use std::{sync::{LazyLock, Mutex}, time::{Duration, Instant}};
use nativebar_common::{ipc, launch, lite};

enum Job { Refresh, Protect, Set(Mode, bool, usize) }

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum Mode { Lite, NativeStart, NativeExplorer, Runtime }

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
    pub runtime: Status,
    pub busy: bool,
    pub outcome: Option<Result<bool, String>>,
    pub feedback: Option<Result<&'static str, String>>,
}

impl Snapshot {
    fn recorded_status(&self, mode: Mode) -> Status {
        match mode {
            Mode::Lite => self.lite,
            Mode::NativeStart => self.native_start,
            Mode::NativeExplorer => self.native_explorer,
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

pub(crate) fn completed() -> Option<Snapshot> {
    let state = STATE.lock().unwrap();
    (!state.busy).then(|| state.clone())
}

fn eligible() -> bool {
    !launch::args().skip(1).any(|arg| matches!(arg.as_str(), "--sandbox" | "--preview"))
        && ipc::sandbox_config_root().is_none()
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

fn protect() -> Result<&'static str, String> {
    if !eligible() { return Err(t!("Unavailable", "不可用").into()); }
    if !ipc::host_is_alive() {
        let error = || t!("Could not start crash recovery.", "未能启动崩溃自动保护。").to_owned();
        let exe = std::env::current_exe().map_err(|_| error())?.with_file_name("NativeBarHost.exe");
        let exe = if exe.is_file() { exe } else {
            std::path::PathBuf::from(launch::program_files_dir()).join(r"NativeBar\NativeBarHost.exe")
        };
        if !exe.is_file() || !launch::executable_args(&exe, &[]) || !wait_until(ipc::host_is_alive) {
            return Err(error());
        }
    }
    Ok(t!("Crash recovery is active", "崩溃自动保护已启动"))
}

fn start(job: Job) {
    {
        let mut s = STATE.lock().unwrap();
        if s.busy { return; }
        s.busy = true;
        s.outcome = None;
        s.feedback = None;
    }
    if !crate::shared::spawn(move || {
        let s = match job {
            Job::Refresh => read(),
            Job::Protect => Snapshot { feedback: Some(protect()), ..read() },
            Job::Set(mode, enable, owner) => {
                let result = apply(&read(), mode, enable, owner);
                let mut next = read();
                let expected = if enable { Status::On } else { Status::Off };
                next.outcome = Some(match result {
                    Err(e) => Err(e),
                    Ok(()) if mode.requires_lite() && next.recorded_status(mode) != expected =>
                        Err(t!("Could not verify the change. Check Windows settings.", "未能确认更改，请检查 Windows 设置。").into()),
                    Ok(()) => Ok(enable),
                });
                next
            }
        };
        *STATE.lock().unwrap() = s;
    }) {
        let mut s = STATE.lock().unwrap();
        s.busy = false;
        s.outcome = Some(Err(t!("Try again.", "操作未启动，请重试。").into()));
    }
}

pub(crate) fn refresh() { start(Job::Refresh); }

pub(crate) fn start_watchdog() { start(Job::Protect); }

pub(crate) fn request(mode: Mode, enable: bool, owner: usize) { start(Job::Set(mode, enable, owner)); }

#[cfg(test)]
mod tests {
    use super::*;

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
            let s = Snapshot { lite: status, ..Default::default() };
            assert_eq!(s.action(Mode::Lite), next);
        }
    }
}
