//! One-shot UAC helper for the three fixed machine policies only. No logon task,
//! command line supplied by Studio, network path or profile backup is accepted.
use std::{os::windows::fs::OpenOptionsExt, path::{Path, PathBuf}};
use winrust_common::{install, launch, lite, proc, shell_mode};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_BAD_PATHNAME, ERROR_BUSY, ERROR_CANCELLED, ERROR_INVALID_PARAMETER,
        ERROR_RETRY, GetLastError, WAIT_OBJECT_0,
    },
    Storage::FileSystem::FILE_SHARE_READ,
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Threading::{GetExitCodeProcess, WaitForSingleObject},
    },
    UI::Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
};

const COMMAND: &str = "--lite-mode";
const ENABLE: &str = "enable";
const RESTORE: &str = "restore";

fn installed_exe() -> Option<PathBuf> {
    let current = std::env::current_exe().ok()?;
    let matches = |p: &Path| current.as_os_str().eq_ignore_ascii_case(p.as_os_str());
    let machine = PathBuf::from(launch::program_files_dir()).join(r"topbar\topbar.exe");
    if matches(&machine) { return Some(machine); }
    // Resolve LocalAppData independently in each process. A different UAC account
    // cannot approve another user's per-user installation.
    let dir = shell_mode::user_dir()?;
    let exe = dir.join("topbar.exe");
    (matches(&exe) && shell_mode::installed(&dir)).then_some(exe)
}

pub(crate) fn available() -> bool {
    !launch::args().skip(1).any(|a| matches!(a.as_str(), "--sandbox" | "--preview"))
        && installed_exe().is_some()
}

fn parse(args: &[String]) -> Option<Result<bool, u32>> {
    if !args.iter().any(|s| s.get(..COMMAND.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(COMMAND))) {
        return None;
    }
    Some(match args {
        [cmd, action] if cmd == COMMAND && action == ENABLE => Ok(true),
        [cmd, action] if cmd == COMMAND && action == RESTORE => Ok(false),
        _ => Err(ERROR_INVALID_PARAMETER),
    })
}

fn apply(enabled: bool) -> Result<(), u32> {
    if !proc::elevated() || (enabled && crate::settings::bar_settings_locked()) {
        return Err(ERROR_ACCESS_DENIED);
    }
    // Keep the installation stable across validation and the transaction. The
    // common helper re-enters this same Win32 mutex on the current thread.
    let _operation = install::Operation::acquire().map_err(|_| ERROR_BUSY)?;
    if install::recovery_pending() { return Err(ERROR_BUSY); }
    installed_exe().ok_or(ERROR_BAD_PATHNAME)?;
    lite::change(enabled)
}

/// Arguments exclude argv[0]. Even a malformed helper invocation must exit
/// before creating the taskbar singleton or touching Explorer.
pub(crate) fn handle_request(args: &[String]) -> Option<i32> {
    Some(parse(args)?.and_then(apply).err().unwrap_or(0) as i32)
}

fn error(code: u32) -> String {
    match code {
        ERROR_CANCELLED => t!("Изменение отменено", "Change cancelled", zh: "已取消更改", tw: "已取消變更").into(),
        ERROR_BAD_PATHNAME => t!(
            "Подтвердите запрос от имени владельца установки.",
            "Approve UAC with the account that installed WinRust.",
            zh: "请使用安装 WinRust 的同一账户确认提权。", tw: "請使用安裝 WinRust 的同一帳戶確認提升權限。"
        ).into(),
        ERROR_BUSY => t!("WinRust занят", "Another WinRust operation is in progress", zh: "另一个 WinRust 操作正在进行").into(),
        ERROR_RETRY => t!("Политики изменились. Проверьте режим.", "Policies changed. Check Lite Mode.", zh: "系统策略已变化，请检查精简模式。").into(),
        _ => tf!("Ошибка изменения политик ({})", "Could not change policies ({})", zh: "无法更改系统策略（{}）", tw: "無法變更系統原則（{}）", code),
    }
}

/// Only on a Studio worker. A successful exit alone does not confirm the change.
pub(crate) fn change(enabled: bool) -> Result<(), String> {
    if !available() || (enabled && crate::settings::bar_settings_locked()) { return Err(error(ERROR_ACCESS_DENIED)); }
    if proc::elevated() {
        apply(enabled).map_err(error)?;
    } else {
        let exe = installed_exe().ok_or_else(|| error(ERROR_BAD_PATHNAME))?;
        request_uac(&exe, enabled).map_err(error)?;
    }
    let expected = if enabled { lite::State::On } else { lite::State::Off };
    if lite::state().map_err(error)? != expected { return Err(error(ERROR_RETRY)); }
    Ok(())
}

fn request_uac(exe: &Path, enabled: bool) -> Result<(), u32> {
    // Keep the installed executable open without sharing writes or delete while
    // the user reviews the elevation prompt.
    let _image = std::fs::File::options().read(true).share_mode(FILE_SHARE_READ).open(exe)
        .map_err(|e| e.raw_os_error().unwrap_or(ERROR_ACCESS_DENIED as i32) as u32)?;
    let file = crate::wide(exe.to_str().ok_or(ERROR_BAD_PATHNAME)?);
    let params = crate::wide(&format!("{COMMAND} {}", if enabled { ENABLE } else { RESTORE }));
    let directory = crate::wide(&launch::system32_dir());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: windows_sys::w!("runas"),
        lpFile: file.as_ptr(),
        lpParameters: params.as_ptr(),
        lpDirectory: directory.as_ptr(),
        ..Default::default()
    };
    unsafe {
        let init = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let started = ShellExecuteExW(&mut info) != 0;
        let failure = GetLastError();
        if init >= 0 { CoUninitialize(); }
        if !started { return Err(failure); }
        if info.hProcess.is_null() { return Err(ERROR_ACCESS_DENIED); }
        let mut code = 0;
        let ok = WaitForSingleObject(info.hProcess, 30_000) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut code) != 0;
        CloseHandle(info.hProcess);
        if !ok { return Err(ERROR_BUSY); }
        if code == 0 { Ok(()) } else { Err(code) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_two_fixed_actions_are_accepted() {
        let read = |args: &[&str]| parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(read(&[]), None);
        assert_eq!(read(&["--restore"]), None);
        assert_eq!(read(&[COMMAND, ENABLE]), Some(Ok(true)));
        assert_eq!(read(&[COMMAND, RESTORE]), Some(Ok(false)));
        for invalid in [&[COMMAND][..], &["--lite-mode=enable"], &["--LITE-MODE", ENABLE],
            &[COMMAND, "other"], &[COMMAND, ENABLE, "path"], &["--preview", COMMAND, RESTORE]] {
            assert_eq!(read(invalid), Some(Err(ERROR_INVALID_PARAMETER)));
        }
    }
}
