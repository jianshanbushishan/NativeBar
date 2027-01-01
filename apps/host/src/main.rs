mod autostart;
mod watchdog;
mod shell;

fn main() {
    nativebar_common::launch::trust_env();
    let a: Vec<String> = nativebar_common::launch::args().skip(1).collect();
    let code = match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--takeover-shell", old, bar, desktop] => {
            // A standby opens the existing session locks before its predecessor
            // leaves. It never starts a fresh shell or an ordinary watchdog.
            let Some(_) = watchdog::Target::current() else { std::process::exit(1) };
            detach_console();
            match (old.parse(), bar.parse(), desktop.parse()) {
                (Ok(old), Ok(bar), Ok(desktop)) if shell::takeover(old, bar, desktop) => 0,
                _ => 1,
            }
        }
        ["--restore-shell"] => match nativebar_common::shell_mode::change(false) {
            Ok(()) => 0,
            Err(error) => { eprintln!("{error}"); 1 }
        },
        ["hotkeys"] | ["--shell"] | ["--resume-shell", _] | [] => {
            // Reject an elevated per-user copy before it can claim the session's watchdog mutex.
            let Some(target) = watchdog::Target::current() else { std::process::exit(1) };
            if nativebar_common::shell_mode::defer_logon_start(&a) { return; }
            // one watchdog per session: the copy in Program Files and the one in the user folder must not both run
            let _heartbeat = unsafe {
                use windows_sys::Win32::{Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError}, System::Threading::CreateMutexW};
                let name: Vec<u16> = "Local\\NativeBar-host\0".encode_utf16().collect();
                let single = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    if !single.is_null() { CloseHandle(single); }
                    std::process::exit(0);
                }
                let hb_name: Vec<u16> = nativebar_common::ipc::HOST_HEARTBEAT_MUTEX.encode_utf16().chain([0]).collect();
                let hb = CreateMutexW(std::ptr::null(), 0, hb_name.as_ptr());
                (single, hb)
            };
            detach_console(); // console exe, but the watchdog needs no window
            if a.first().is_some_and(|arg| arg == "--resume-shell") {
                if let Ok(pid) = a[1].parse::<u32>() { shell::run(Some(pid)); }
            } else if a.first().is_some_and(|arg| arg == "--shell") {
                shell::run(None);
            } else {
                watchdog::run(target);
            }
            unsafe {
                use windows_sys::Win32::Foundation::CloseHandle;
                if !_heartbeat.1.is_null() { CloseHandle(_heartbeat.1); }
                if !_heartbeat.0.is_null() { CloseHandle(_heartbeat.0); }
            }
            0
        }
        _ => {
            eprintln!("{}", nativebar_common::t!("usage: NativeBarHost [hotkeys]", "用法：NativeBarHost [hotkeys]"));
            2
        }
    };
    std::process::exit(code);
}

/// `%LOCALAPPDATA%\NativeBar`: the watchdog's log.
fn data_dir() -> std::path::PathBuf {
    let dir = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("NativeBar");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Leaves the console NativeBarHost was started with (the logon task and `launch::program` give a console exe one of its own).
/// FreeConsole closes the console's handles but leaves them set as the std handles, and `Command` hands the std handles to
/// every child: each start failed with "The handle is invalid" (os error 6), so the watchdog never brought anything back.
/// With no std handles a child simply gets none.
fn detach_console() {
    use windows_sys::Win32::System::Console::{FreeConsole, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    unsafe {
        FreeConsole();
        for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            SetStdHandle(id, std::ptr::null_mut());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{os::windows::process::CommandExt, process::Command};

    const NO_WINDOW: u32 = 0x0800_0000;

    /// The watchdog's starts in a process that has left its console. Std handles belong to the whole process and the test
    /// harness prints through them, so the check runs in a child of this test binary.
    #[test]
    fn programs_start_after_the_console_is_left() {
        if std::env::var_os("NATIVEBAR_HOST_LEFT_CONSOLE").is_none() {
            let me = std::env::current_exe().unwrap();
            let child = Command::new(me).args(["--exact", "tests::programs_start_after_the_console_is_left"]).env("NATIVEBAR_HOST_LEFT_CONSOLE", "1").creation_flags(NO_WINDOW).output().unwrap();
            assert!(child.status.success(), "{}{}", String::from_utf8_lossy(&child.stdout), String::from_utf8_lossy(&child.stderr));
            return;
        }
        unsafe {
            // std handles as FreeConsole leaves them: closed, but still set
            use windows_sys::Win32::{Foundation::CloseHandle, System::{Console::{STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle}, Threading::CreateEventW}};
            let gone = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
            for id in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
                SetStdHandle(id, gone);
            }
            CloseHandle(gone);
        }
        super::detach_console();
        let run = Command::new("cmd").args(["/c", "exit", "7"]).creation_flags(NO_WINDOW).status();
        assert_eq!(run.map(|s| s.code()).map_err(|e| e.raw_os_error()), Ok(Some(7)));
    }

    #[test]
    fn heartbeat_mutex_name_uses_local_session_namespace() {
        let name = nativebar_common::ipc::HOST_HEARTBEAT_MUTEX;
        assert!(!name.is_empty() && name.starts_with("Local\\"));
    }
}
