//! Studio changes only the installed logon task. The current desktop stays intact.
use std::path::{Path, PathBuf};
use winrust_common::{launch, proc, task::{self, Task, TopbarMode, When}};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0},
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Threading::{GetExitCodeProcess, WaitForSingleObject},
    },
    UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
};

const COMMAND: &str = "--set-logon-level";
const ADMIN: &str = "admin";
const STANDARD: &str = "standard";

fn installed_exe() -> Option<PathBuf> {
    let exe = PathBuf::from(launch::program_files_dir()).join("topbar").join("topbar.exe");
    let current = std::env::current_exe().ok()?;
    current.to_str()?.eq_ignore_ascii_case(exe.to_str()?).then_some(exe)
}

fn mode(exe: &Path) -> Option<(String, TopbarMode)> {
    let sid = task::process_sid(std::process::id())?;
    let level = task::topbar_mode(exe, &sid)?;
    Some((sid, level))
}

/// No changes from previews, sandbox trials, development builds or Run-key-only installs.
pub(crate) fn configured() -> Option<bool> {
    if launch::args().skip(1).any(|a| matches!(a.as_str(), "--sandbox" | "--preview")) { return None; }
    let (_, level) = mode(&installed_exe()?)?;
    Some(level != TopbarMode::Standard)
}

fn failed() -> String {
    t!("Не удалось изменить задачу входа", "Could not update the logon task", zh: "无法更改登录任务", tw: "無法變更登入工作").into()
}

/// Executed on a Studio worker. Only acknowledge the value read back from Task Scheduler.
pub(crate) fn change(enabled: bool) -> Result<(), String> {
    if configured().is_none() || crate::settings::bar_settings_locked() { return Err(failed()); }
    let exe = installed_exe().ok_or_else(failed)?;
    if proc::elevated() {
        apply(&exe, enabled)?;
    } else {
        request_uac(&exe, enabled)?;
    }
    if configured() != Some(enabled) { return Err(failed()); }
    Ok(())
}

/// The helper accepts no path, user, task name or arbitrary command. A different UAC
/// account must never replace the interactive user's task with one for the administrator.
fn apply(exe: &Path, enabled: bool) -> Result<(), String> {
    if !proc::elevated() || crate::settings::bar_settings_locked() { return Err(failed()); }
    let _operation = winrust_common::install::Operation::acquire()?;
    if winrust_common::install::recovery_pending() { return Err(failed()); }
    let (sid, _) = mode(exe).ok_or_else(failed)?;
    Task { name: "topbar", exe, args: "", user: Some(&sid), highest: enabled, when: When::Logon }
        .register().map_err(|_| failed())
}

fn parse(argv: &[String]) -> Option<Result<bool, ()>> {
    if argv.get(1)?.as_str() != COMMAND { return None; }
    Some(match &argv[2..] {
        [arg] if arg == ADMIN => Ok(true),
        [arg] if arg == STANDARD => Ok(false),
        _ => Err(()),
    })
}

/// Handle before creating the singleton mutex or touching Explorer, even on malformed input.
pub(super) fn handle_request(argv: &[String]) -> Option<i32> {
    let request = parse(argv)?;
    let (Ok(enabled), Some(exe)) = (request, installed_exe()) else { return Some(1) };
    Some(i32::from(apply(&exe, enabled).is_err()))
}

fn request_uac(exe: &Path, enabled: bool) -> Result<(), String> {
    let file = crate::wide(exe.to_str().ok_or_else(failed)?);
    let params = crate::wide(&format!("{COMMAND} {}", if enabled { ADMIN } else { STANDARD }));
    let verb = crate::wide("runas");
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: params.as_ptr(),
        ..Default::default()
    };
    unsafe {
        let init = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let started = ShellExecuteExW(&mut info) != 0;
        let cancelled = !started && GetLastError() == ERROR_CANCELLED;
        if init >= 0 { CoUninitialize(); }
        if cancelled {
            return Err(t!("Изменение отменено", "Change cancelled", zh: "已取消更改", tw: "已取消變更").into());
        }
        if !started || info.hProcess.is_null() { return Err(failed()); }
        let mut code = 1;
        let ok = WaitForSingleObject(info.hProcess, 30_000) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut code) != 0 && code == 0;
        CloseHandle(info.hProcess);
        if ok { Ok(()) } else { Err(failed()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_is_strict_and_never_falls_through_to_the_desktop() {
        let read = |args: &[&str]| parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(read(&["topbar"]), None);
        assert_eq!(read(&["topbar", "--sandbox", "15"]), None);
        assert_eq!(read(&["topbar", COMMAND]), Some(Err(())));
        assert_eq!(read(&["topbar", COMMAND, "other"]), Some(Err(())));
        assert_eq!(read(&["topbar", COMMAND, ADMIN, "extra"]), Some(Err(())));
        assert_eq!(read(&["topbar", COMMAND, ADMIN]), Some(Ok(true)));
        assert_eq!(read(&["topbar", COMMAND, STANDARD]), Some(Ok(false)));
        assert_eq!(configured(), None);
    }
}
