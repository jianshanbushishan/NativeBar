//! Studio reads a snapshot. Even the initial probe runs off the UI thread.
use std::sync::{Mutex, LazyLock};
use nativebar_common::{launch, lite, shell_mode};

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(crate) enum Mode { Lite, NativeStart, NativeExplorer, Shell }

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
    pub busy: bool,
    pub outcome: Option<Result<bool, String>>,
}

impl Snapshot {
    fn recorded_status(&self, mode: Mode) -> Status {
        match mode {
            Mode::Lite => self.lite,
            Mode::NativeStart => self.native_start,
            Mode::NativeExplorer => self.native_explorer,
            Mode::Shell => self.shell,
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

fn read() -> Snapshot {
    let mut s = Snapshot::default();
    if !eligible() { return s; }
    if crate::lite_admin::available() {
        s.lite = match lite::state() {
            Err(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED) if lite::has_machine_backup() => Status::Restricted,
            state => lite_status(state),
        };
        s.native_supported = nativebar_common::win11();
    }
    s.native_start = lite_status(lite::native_start_state());
    s.native_explorer = lite_status(lite::native_explorer_state());
    s.shell = match shell_mode::status() {
        Ok(shell_mode::State::Off) => Status::Off,
        Ok(shell_mode::State::On) => Status::On,
        Ok(shell_mode::State::Recovery) => Status::Recovery,
        Err(_) => Status::Unavailable,
    };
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
    }
}

fn start(action: Option<(Mode, bool, usize)>) {
    {
        let mut s = STATE.lock().unwrap();
        if s.busy { return; }
        s.busy = true;
        s.outcome = None;
    }
    if !crate::shared::spawn(move || {
        let mut s = read();
        if let Some((mode, enable, owner)) = action {
            let result = apply(&s, mode, enable, owner);
            s = read();
            s.outcome = Some(match result {
                Err(e) => Err(e),
                Ok(()) if mode.requires_lite() && s.recorded_status(mode) != (if enable { Status::On } else { Status::Off }) =>
                    Err(t!("Could not verify the change. Check Windows settings.", "未能确认更改，请检查 Windows 设置。").into()),
                Ok(()) => Ok(enable),
            });
        }
        *STATE.lock().unwrap() = s;
    }) {
        let mut s = STATE.lock().unwrap();
        s.busy = false;
        s.outcome = Some(Err(t!("Try again.", "操作未启动，请重试。").into()));
    }
}

pub(crate) fn refresh() { start(None); }

pub(crate) fn request(mode: Mode, enable: bool, owner: usize) { start(Some((mode, enable, owner))); }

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
