//! Studio reads a snapshot. Even the initial probe runs off the UI thread.
use std::{sync::mpsc, time::{Duration, Instant}};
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
pub(crate) enum Status { Off, On, Upgrade, Recovery, Restricted, BackupError, #[default] Unavailable }

/// Positive observations only. A missing process is not proof that a policy
/// worked, and a COM launch does not identify which shell component requested it.
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub(crate) struct ShellHosts {
    pub start: bool,
    pub search: bool,
}

impl ShellHosts {
    fn observe(&mut self, name: &str, local: impl FnOnce() -> bool) {
        if name.eq_ignore_ascii_case("StartMenuExperienceHost.exe") {
            self.start |= local();
        } else if name.eq_ignore_ascii_case("SearchHost.exe") || name.eq_ignore_ascii_case("SearchApp.exe") {
            self.search |= local();
        }
    }

    fn capture() -> Self {
        use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
        let mut hosts = Self::default();
        let mut mine = 0;
        if unsafe { ProcessIdToSessionId(std::process::id(), &mut mine) } == 0 { return hosts; }
        for (pid, name) in nativebar_common::proc::list() {
            hosts.observe(&name, || {
                let mut session = 0;
                unsafe { ProcessIdToSessionId(pid, &mut session) != 0 && session == mine }
            });
        }
        hosts
    }
}

#[derive(Debug, Default)]
pub(crate) struct Snapshot {
    pub hosts: ShellHosts,
    pub lite: Status,
    pub native_supported: bool,
    pub native_start: Status,
    pub native_explorer: Status,
    pub runtime: Status,
    pending: Option<mpsc::Receiver<Snapshot>>,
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
            Status::Off => (!mode.requires_lite() || matches!(self.lite, Status::On | Status::Upgrade)).then_some(true),
            Status::On | Status::Upgrade | Status::Recovery | Status::Restricted => Some(false),
            Status::BackupError | Status::Unavailable => None,
        }
    }
}

// Only gate new opt-ins. A valid backup remains restorable even when a
// Windows update removes support or a live setting can no longer be queried.
fn status(state: Result<lite::State, u32>, supported: impl FnOnce() -> bool) -> Status {
    match state {
        Ok(lite::State::Off) if !supported() => Status::Unavailable,
        Ok(lite::State::Off) => Status::Off,
        Ok(lite::State::On) => Status::On,
        Ok(lite::State::Upgrade) => Status::Upgrade,
        Ok(lite::State::Unverified(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED)) => Status::Restricted,
        Ok(lite::State::Recovery | lite::State::Unverified(_)) => Status::Recovery,
        Err(_) => Status::BackupError,
    }
}

fn read() -> Snapshot {
    let mut s = Snapshot::default();
    if !lite::eligible() { return s; }
    if crate::lite_admin::available() {
        s.lite = status(lite::state(), || true);
        s.native_supported = nativebar_common::win11();
        s.runtime = status(lite::runtime_state(), lite::runtime_supported);
    }
    let (start, explorer) = lite::native_states();
    s.native_start = status(start, || true);
    s.native_explorer = status(explorer, || true);
    s
}

fn apply(s: &Snapshot, mode: Mode, enable: bool, owner: usize) -> Result<(), String> {
    let upgrade = mode == Mode::Lite && enable && s.lite == Status::Upgrade;
    if (!upgrade && s.action(mode) != Some(enable)) || (enable && nativebar_common::policy::read_shell_policy().no_set_taskbar) {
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
    if !lite::eligible() { return Err(t!("Unavailable", "不可用").into()); }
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

fn run(job: Job) -> Snapshot {
    let mut snapshot = match job {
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
    if snapshot.runtime == Status::On || (snapshot.native_supported && snapshot.lite == Status::On) {
        snapshot.hosts = ShellHosts::capture();
    }
    snapshot
}

impl Snapshot {
    pub(crate) fn busy(&self) -> bool { self.pending.is_some() }

    fn failed(&mut self) {
        self.pending = None;
        self.outcome = Some(Err(t!("Try again.", "操作未启动，请重试。").into()));
    }

    fn start(&mut self, job: Job) {
        if self.busy() { return; }
        self.outcome = None;
        self.feedback = None;
        let (tx, rx) = mpsc::channel();
        if crate::shared::spawn(move || { let _ = tx.send(run(job)); }) {
            self.pending = Some(rx);
        } else {
            self.failed();
        }
    }

    pub(crate) fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else { return false };
        match rx.try_recv() {
            Ok(next) => *self = next,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => self.failed(),
        }
        true
    }

    pub(crate) fn refresh(&mut self) { self.start(Job::Refresh); }

    pub(crate) fn start_watchdog(&mut self) { self.start(Job::Protect); }

    pub(crate) fn request(&mut self, mode: Mode, enable: bool, owner: usize) { self.start(Job::Set(mode, enable, owner)); }

    #[cfg(test)]
    pub(crate) fn simulate_job(&mut self) -> mpsc::Sender<Snapshot> {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        tx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_observations_ignore_other_sessions_and_the_search_indexer() {
        let mut hosts = ShellHosts::default();
        hosts.observe("SearchIndexer.exe", || panic!("unrelated service"));
        hosts.observe("SearchHost.exe", || false);
        hosts.observe("StartMenuExperienceHost.exe", || false);
        assert_eq!(hosts, ShellHosts::default());
        hosts.observe("startmenuexperiencehost.EXE", || true);
        hosts.observe("StartMenuExperienceHost.exe", || false);
        assert!(hosts.start && !hosts.search);
        hosts.observe("SearchApp.exe", || true);
        assert!(hosts.search);
    }

    #[test]
    fn native_options_require_lite_only_when_enabling() {
        for lite in [Status::Off, Status::On, Status::Upgrade, Status::Recovery, Status::Restricted, Status::Unavailable] {
            let mut s = Snapshot { lite, native_supported: true, ..Default::default() };
            if lite == Status::Restricted { assert_eq!(s.action(Mode::Lite), Some(false)); }
            for mode in [Mode::NativeStart, Mode::NativeExplorer] {
                assert_eq!(s.action(mode), None);
                for status in [Status::Off, Status::On, Status::Recovery] {
                    if mode == Mode::NativeStart { s.native_start = status; } else { s.native_explorer = status; }
                    let next = if status == Status::Off { matches!(lite, Status::On | Status::Upgrade).then_some(true) } else { Some(false) };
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
        s.runtime = status(Ok(lite::State::Off), || true);
        assert_eq!(s.action(Mode::Runtime), Some(true));
        s.runtime = status(Ok(lite::State::Off), || false);
        assert_eq!(s.action(Mode::Runtime), None);
        for (record, expected) in [(Ok(lite::State::On), Status::On), (Ok(lite::State::Recovery), Status::Recovery),
            (Ok(lite::State::Unverified(ERROR_ACCESS_DENIED)), Status::Restricted),
            (Ok(lite::State::Unverified(ERROR_FILE_NOT_FOUND)), Status::Recovery)] {
            s.runtime = status(record, || false);
            assert_eq!(s.runtime, expected);
            assert_eq!(s.action(Mode::Runtime), Some(false));
        }
        assert_eq!(status(Err(ERROR_ACCESS_DENIED), || true), Status::BackupError);
    }

    #[test]
    fn reopening_keeps_a_pending_result_and_a_lost_worker_does_not_block_studio() {
        let mut s = Snapshot::default();
        let tx = s.simulate_job();
        assert!(!s.poll());
        tx.send(Snapshot { outcome: Some(Ok(false)), ..Default::default() }).unwrap();
        s.refresh();
        assert!(s.poll());
        assert_eq!(s.outcome.take(), Some(Ok(false)));
        assert!(!s.poll());
        drop(s.simulate_job());
        assert!(s.poll());
        assert!(!s.busy());
        assert!(matches!(s.outcome, Some(Err(_))));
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
