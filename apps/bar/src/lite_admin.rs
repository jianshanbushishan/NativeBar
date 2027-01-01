//! One-shot UAC helper for fixed Lite and ShellAppRuntime settings. No logon task,
//! command line supplied by Studio, network path or profile backup is accepted.
use std::{os::windows::fs::OpenOptionsExt, path::{Path, PathBuf}};
use nativebar_common::{install, launch, lite, proc};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_ACCESS_DISABLED_BY_POLICY, ERROR_BAD_PATHNAME, ERROR_BUSY,
        ERROR_CANCELLED, ERROR_ELEVATION_REQUIRED, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_RETRY,
        GetLastError, HWND, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Storage::FileSystem::{FILE_EXECUTE, FILE_SHARE_READ},
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        Threading::{GetExitCodeProcess, WaitForSingleObject},
    },
    UI::{
        Shell::{IsUserAnAdmin, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::{GetWindowThreadProcessId, SW_SHOWNORMAL},
    },
};

const COMMAND: &str = "--lite-mode";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Policy { Lite, Runtime }

impl Policy {
    fn action(self, enabled: bool) -> &'static str {
        match (self, enabled) {
            (Self::Lite, true) => "enable",
            (Self::Lite, false) => "restore",
            (Self::Runtime, true) => "runtime-enable",
            (Self::Runtime, false) => "runtime-restore",
        }
    }

    fn state(self) -> Result<lite::State, u32> {
        match self { Self::Lite => lite::state(), Self::Runtime => lite::runtime_state() }
    }
}

fn installed_exe() -> Option<PathBuf> {
    let current = std::env::current_exe().ok()?;
    let matches = |p: &Path| current.as_os_str().eq_ignore_ascii_case(p.as_os_str());
    let machine = PathBuf::from(launch::program_files_dir()).join(r"NativeBar\NativeBar.exe");
    if matches(&machine) { return Some(machine); }
    // Resolve LocalAppData independently in each process. A different UAC account
    // cannot approve another user's per-user installation.
    let dir = install::user_dir()?;
    let exe = dir.join("NativeBar.exe");
    (matches(&exe) && install::installed(&dir)).then_some(exe)
}

pub(crate) fn available() -> bool {
    installed_exe().is_some()
}

fn parse(args: &[String]) -> Option<Result<(Policy, bool), u32>> {
    if !args.iter().any(|s| s.get(..COMMAND.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(COMMAND))) {
        return None;
    }
    if let [cmd, action] = args && cmd == COMMAND {
        for policy in [Policy::Lite, Policy::Runtime] {
            for enabled in [true, false] {
                if action == policy.action(enabled) { return Some(Ok((policy, enabled))); }
            }
        }
    }
    Some(Err(ERROR_INVALID_PARAMETER))
}

fn apply((policy, enabled): (Policy, bool)) -> Result<(), u32> {
    if !proc::elevated() || unsafe { IsUserAnAdmin() == 0 } { return Err(ERROR_ELEVATION_REQUIRED); }
    if enabled && crate::settings::bar_settings_locked() { return Err(ERROR_ACCESS_DISABLED_BY_POLICY); }
    // Keep the installation stable across validation and the transaction. The
    // common helper re-enters this same Win32 mutex on the current thread.
    let _operation = install::Operation::acquire().map_err(|_| ERROR_BUSY)?;
    if install::recovery_pending() { return Err(ERROR_BUSY); }
    installed_exe().ok_or(ERROR_BAD_PATHNAME)?;
    match policy {
        Policy::Lite => lite::change(enabled)?,
        Policy::Runtime => lite::change_runtime(enabled)?,
    }
    // Verify under the same token, while the operation lock is still held.
    verify(enabled, policy.state())
}

const VERIFY_DENIED: u32 = 0x2000_0200;
const IMAGE_DENIED: u32 = 0x2000_0201;
const LAUNCH_DENIED: u32 = 0x2000_0202;

fn verify(enabled: bool, state: Result<lite::State, u32>) -> Result<(), u32> {
    let expected = if enabled { lite::State::On } else { lite::State::Off };
    match state {
        Ok(actual) if actual == expected => Ok(()),
        Ok(lite::State::Unverified(ERROR_ACCESS_DENIED)) | Err(ERROR_ACCESS_DENIED) => Err(VERIFY_DENIED),
        Ok(lite::State::Unverified(code)) | Err(code) => Err(code),
        Ok(_) => Err(ERROR_RETRY),
    }
}

/// Arguments exclude argv[0]. Even a malformed helper invocation must exit
/// before creating the taskbar singleton or touching Explorer.
pub(crate) fn handle_request(args: &[String]) -> Option<i32> {
    Some(parse(args)?.and_then(apply).err().unwrap_or(0) as i32)
}

fn error(code: u32) -> String {
    if let Some(name) = lite::denied_value(code) {
        let target = match name {
            "Original" => t!("policy backup", "策略备份"),
            "DisableSearch" => t!("Windows Search", "Windows 搜索策略"),
            "DisableFileExplorerPrelaunch" => t!("Explorer preloading", "资源管理器预加载策略"),
            "AllowNewsAndInterests" => t!("Widgets", "小组件策略"),
            "AllowAutoAppRestartOnCrash" => t!("Start auto-restart", "开始菜单自动重启设置"),
            "PrelaunchOverride" => t!("Start preloading", "开始菜单预加载设置"),
            "RuntimeStart" => t!("ShellAppRuntime backup", "ShellAppRuntime 设置备份"),
            "SuppressStartMenu" => t!("ShellAppRuntime Start setting", "ShellAppRuntime 开始菜单设置"),
            other => other,
        };
        return tf!("Access denied to {} (5)", "无权访问{}（5）。", target);
    }
    match code {
        ERROR_ELEVATION_REQUIRED => t!("Administrator approval is required.", "未获得管理员权限，请确认 UAC 授权。").into(),
        ERROR_ACCESS_DISABLED_BY_POLICY => t!("Group Policy blocks this change.", "组策略禁止此更改，请联系管理员。").into(),
        ERROR_ACCESS_DENIED => t!("Windows denied policy access (5).", "Windows 拒绝访问系统策略（5），请联系管理员。").into(),
        VERIFY_DENIED => t!("Saved, but verification was denied (5).", "已保存，但无权核验系统策略（5）。").into(),
        IMAGE_DENIED => t!("Cannot open NativeBar.exe (5).", "无权打开 NativeBar.exe（5），请检查安装权限。").into(),
        LAUNCH_DENIED => t!("Windows blocked elevation (5). Contact an administrator.", "Windows 拒绝启动提权程序（5），请联系管理员。").into(),
        ERROR_CANCELLED => t!("Change cancelled", "已取消更改").into(),
        ERROR_BAD_PATHNAME => t!("Approve UAC with the account that installed NativeBar.", "请使用安装 NativeBar 的同一账户确认提权。").into(),
        WAIT_TIMEOUT => t!("Timed out. Reopen Studio to check the result.", "等待超时，请重新打开 Studio 确认结果。").into(),
        ERROR_BUSY => t!("Another NativeBar operation is in progress", "另一个 NativeBar 操作正在进行").into(),
        ERROR_NOT_SUPPORTED => t!("Windows does not support this setting.", "当前 Windows 不支持此设置。").into(),
        ERROR_RETRY => t!("Policies changed. Check Windows modes.", "系统策略已变化，请检查 Windows 模式。").into(),
        _ => tf!("Could not change policies ({})", "无法更改系统策略（{}）", code),
    }
}

/// Always ask Windows to launch the fixed helper with runas. Even a bar
/// started by a highest-level task must not write policies in-process.
pub(crate) fn change(enabled: bool, owner: usize) -> Result<(), String> {
    change_policy(Policy::Lite, enabled, owner)
}

pub(crate) fn change_runtime(enabled: bool, owner: usize) -> Result<(), String> {
    change_policy(Policy::Runtime, enabled, owner)
}

fn change_policy(policy: Policy, enabled: bool, owner: usize) -> Result<(), String> {
    if !lite::eligible() { return Err(error(ERROR_BAD_PATHNAME)); }
    if enabled && crate::settings::bar_settings_locked() { return Err(error(ERROR_ACCESS_DISABLED_BY_POLICY)); }
    let exe = installed_exe().ok_or_else(|| error(ERROR_BAD_PATHNAME))?;
    request_uac(&exe, policy, enabled, owner as HWND).map_err(error)?;
    // The helper already read back all values under the lock. On machines
    // where policy reads require elevation, independently verify ownership.
    verify_caller(enabled, policy.state()).map_err(error)
}

fn verify_caller(enabled: bool, state: Result<lite::State, u32>) -> Result<(), u32> {
    if enabled && state == Ok(lite::State::Unverified(ERROR_ACCESS_DENIED)) { return Ok(()); }
    verify(enabled, state)
}

fn elevation_request(owner: HWND, file: &[u16], params: &[u16], directory: &[u16]) -> SHELLEXECUTEINFOW {
    SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // Suppress duplicate Shell error dialogs only. Security prompts are exempt.
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: owner,
        nShow: SW_SHOWNORMAL,
        lpVerb: windows_sys::w!("runas"),
        lpFile: file.as_ptr(),
        lpParameters: params.as_ptr(),
        lpDirectory: directory.as_ptr(),
        ..Default::default()
    }
}

fn pin_image(exe: &Path) -> Result<std::fs::File, u32> {
    // Pin the image against writes and replacement during consent. Executing
    // the installed file need not grant generic read access to its contents.
    std::fs::File::options().access_mode(FILE_EXECUTE).share_mode(FILE_SHARE_READ).open(exe)
        .map_err(|e| if e.kind() == std::io::ErrorKind::PermissionDenied { IMAGE_DENIED }
            else { e.raw_os_error().unwrap_or(ERROR_BAD_PATHNAME as i32) as u32 })
}

fn request_uac(exe: &Path, policy: Policy, enabled: bool, owner: HWND) -> Result<(), u32> {
    let _image = pin_image(exe)?;
    let file = crate::wide(exe.to_str().ok_or(ERROR_BAD_PATHNAME)?);
    let params = crate::wide(&format!("{COMMAND} {}", policy.action(enabled)));
    let directory = crate::wide(&launch::system32_dir());
    unsafe {
        let mut pid = 0;
        if GetWindowThreadProcessId(owner, &mut pid) == 0 || pid != std::process::id() { return Err(ERROR_CANCELLED); }
        let mut info = elevation_request(owner, &file, &params, &directory);
        let init = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let started = ShellExecuteExW(&mut info) != 0;
        let failure = GetLastError();
        if init >= 0 { CoUninitialize(); }
        if !started {
            return Err(if failure == ERROR_ACCESS_DENIED { LAUNCH_DENIED } else { failure });
        }
        if info.hProcess.is_null() { return Err(ERROR_ELEVATION_REQUIRED); }
        let mut code = 0;
        let result = match WaitForSingleObject(info.hProcess, 30_000) {
            WAIT_TIMEOUT => Err(WAIT_TIMEOUT),
            WAIT_OBJECT_0 if GetExitCodeProcess(info.hProcess, &mut code) != 0 =>
                if code == 0 { Ok(()) } else { Err(code) },
            _ => Err(GetLastError()),
        };
        CloseHandle(info.hProcess);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevation_is_interactive_and_owned_by_studio_without_launching_anything() {
        let _image = pin_image(&std::env::current_exe().unwrap()).unwrap();
        let owner = std::ptr::dangling_mut();
        let file = crate::wide(r"C:\Program Files\NativeBar\NativeBar.exe");
        let params = crate::wide("--lite-mode enable");
        let dir = crate::wide(r"C:\Windows\System32");
        let info = elevation_request(owner, &file, &params, &dir);
        assert_eq!(info.hwnd, owner);
        assert_eq!(info.nShow, SW_SHOWNORMAL);
        assert_eq!(info.lpFile, file.as_ptr());
        assert_eq!(info.lpParameters, params.as_ptr());
        assert_ne!(info.fMask & SEE_MASK_NOCLOSEPROCESS, 0);
        assert_eq!(unsafe { std::slice::from_raw_parts(info.lpVerb, 6) }, crate::wide("runas"));
        assert_ne!(error(LAUNCH_DENIED), error(ERROR_ACCESS_DENIED));
        assert_ne!(error(IMAGE_DENIED), error(LAUNCH_DENIED));
    }

    #[test]
    fn only_confirmed_enable_with_valid_backup_can_tolerate_restricted_caller_reads() {
        let denied = Ok(lite::State::Unverified(ERROR_ACCESS_DENIED));
        assert_eq!(verify_caller(true, denied), Ok(()));
        assert_eq!(verify_caller(true, Err(ERROR_ACCESS_DENIED)), Err(VERIFY_DENIED));
        assert_eq!(verify_caller(false, denied), Err(VERIFY_DENIED));
        assert_eq!(verify(true, denied), Err(VERIFY_DENIED));
        assert_eq!(verify_caller(true, Ok(lite::State::Recovery)), Err(ERROR_RETRY));
        assert_eq!(verify_caller(true, Ok(lite::State::Unverified(ERROR_BUSY))), Err(ERROR_BUSY));
        assert_ne!(error(WAIT_TIMEOUT), error(ERROR_BUSY));
    }

    #[test]
    fn verification_distinguishes_stale_values_and_read_denial_from_write_failure() {
        for (enabled, expected) in [(true, lite::State::On), (false, lite::State::Off)] {
            assert_eq!(verify(enabled, Ok(expected)), Ok(()));
            assert_eq!(verify(!enabled, Ok(expected)), Err(ERROR_RETRY));
            assert_eq!(verify(enabled, Ok(lite::State::Recovery)), Err(ERROR_RETRY));
            assert_eq!(verify(enabled, Err(ERROR_ACCESS_DENIED)), Err(VERIFY_DENIED));
        }
        for code in [VERIFY_DENIED, ERROR_ACCESS_DISABLED_BY_POLICY, ERROR_ELEVATION_REQUIRED, ERROR_CANCELLED] {
            assert_ne!(error(code), error(ERROR_ACCESS_DENIED));
        }
    }

    #[test]
    fn only_fixed_lite_and_runtime_actions_are_accepted() {
        let read = |args: &[&str]| parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(read(&[]), None);
        assert_eq!(read(&["--restore"]), None);
        assert_eq!(read(&[COMMAND, "enable"]), Some(Ok((Policy::Lite, true))));
        assert_eq!(read(&[COMMAND, "restore"]), Some(Ok((Policy::Lite, false))));
        assert_eq!(read(&[COMMAND, "runtime-enable"]), Some(Ok((Policy::Runtime, true))));
        assert_eq!(read(&[COMMAND, "runtime-restore"]), Some(Ok((Policy::Runtime, false))));
        for invalid in [&[COMMAND][..], &["--lite-mode=enable"], &["--LITE-MODE", "enable"],
            &[COMMAND, "other"], &[COMMAND, "enable", "path"], &["--preview", COMMAND, "restore"],
            &[COMMAND, "runtime-enable", "path"], &[COMMAND, "runtime-restore", "0"],
            &["--sandbox", COMMAND, "runtime-enable"], &[COMMAND, "runtime-enable=1"]] {
            assert_eq!(read(invalid), Some(Err(ERROR_INVALID_PARAMETER)));
        }
    }
}
