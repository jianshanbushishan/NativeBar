//! One best-effort logon pass for the installed user shell. The supervisor
//! owns the cancellation guard from the first healthy frame until handoff.
//! Never process RunOnce, policy scripts, scheduled tasks or packaged tasks.
use std::{
    collections::HashSet, path::PathBuf, ptr::{null, null_mut},
    sync::{Arc, atomic::{AtomicBool, Ordering}},
};
use windows::{
    core::GUID,
    Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath},
    },
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_PATH_NOT_FOUND, HANDLE, WAIT_TIMEOUT},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    System::{
        Registry::*, RemoteDesktop::ProcessIdToSessionId,
        Threading::{GetCurrentProcess, OpenEventW, OpenProcessToken, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject},
    },
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT},
        WindowsAndMessaging::{GetShellWindow, GetSystemMetrics, SM_CLEANBOOT, SM_SHUTTINGDOWN},
    },
};
use nativebar_common::{launch, settings, shell_mode};
use crate::watchdog::log;

mod item;
use item::Item;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

pub(crate) struct Pass(Arc<AtomicBool>);

impl Drop for Pass {
    fn drop(&mut self) { self.0.store(true, Ordering::Release); }
}

pub(crate) fn start() -> Pass {
    static STARTED: AtomicBool = AtomicBool::new(false);
    let stop = Arc::new(AtomicBool::new(false));
    if !STARTED.swap(true, Ordering::AcqRel) {
        let cancel = stop.clone();
        if std::thread::Builder::new().name("shell-startup".into()).spawn(move || run(cancel)).is_err() {
            log("Shell: could not start logon worker");
        }
    }
    Pass(stop)
}

// Require a positive answer. A failed token query must never be interpreted
// as permission to run commands read from the user profile.
fn standard_user() -> bool {
    let mut token = null_mut();
    let mut data = TOKEN_ELEVATION { TokenIsElevated: 1 };
    let mut size = 0;
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 { return false; }
        let ok = GetTokenInformation(token, TokenElevation, (&mut data as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32, &mut size);
        CloseHandle(token);
        ok != 0 && size as usize == size_of::<TOKEN_ELEVATION>() && data.TokenIsElevated == 0
    }
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) { unsafe { RegCloseKey(self.0); } }
}

// Use the same volatile SessionInfo keys as settings::mark_autostart_done.
// Creation is the atomic test-and-set against Explorer and later supervisors.
// Never update an existing marker or write to a Run/StartupApproved key.
fn claim(session: u32, name: &str) -> bool {
    let path = wide(&format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{session}\{name}"));
    let mut raw = null_mut();
    let mut created = 0;
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, null(), REG_OPTION_VOLATILE,
            KEY_SET_VALUE, null(), &mut raw, &mut created) != 0 { return false; }
        let key = Key(raw);
        if created != REG_CREATED_NEW_KEY { return false; }
        RegSetValueExW(key.0, wide(settings::AUTOSTART_SUPPRESSED).as_ptr(), 0, REG_DWORD,
            1u32.to_le_bytes().as_ptr(), 4) == 0
    }
}

fn allowed_value(root: HKEY, path: &str, name: &str, ty: u32, allowed: impl FnOnce(&[u8]) -> bool) -> bool {
    let mut buf = [0u8; 12];
    let mut size = buf.len() as u32;
    let rc = unsafe { RegGetValueW(root, wide(path).as_ptr(), wide(name).as_ptr(), ty,
        null_mut(), buf.as_mut_ptr().cast(), &mut size) };
    read_allowed(rc, buf.get(..size as usize), allowed)
}

fn read_allowed(rc: u32, value: Option<&[u8]>, allowed: impl FnOnce(&[u8]) -> bool) -> bool {
    match rc {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => true,
        0 => value.is_some_and(allowed),
        _ => false,
    }
}

fn unrestricted(name: &str) -> bool {
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().all(|root| {
        allowed_value(root, POLICY, name, RRF_RT_REG_DWORD, |data| data == [0; 4])
    })
}

// StartupApproved is an implementation detail. Recognize only known enabled
// records. A missing record is the normal default for a newly added entry.
fn enabled(data: &[u8]) -> bool {
    data.len() == 12 && matches!(data[0], 2 | 6) && data[1..4] == [0; 3]
}

fn approved(group: &str, name: &str) -> bool {
    if name.is_empty() || name.contains('\0') || name.to_ascii_lowercase().starts_with("nativebar") { return false; }
    let path = format!(r"{APPROVED}\{group}");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().all(|root| {
        allowed_value(root, &path, name, RRF_RT_REG_BINARY, enabled)
    })
}

struct Worker {
    stop: Arc<AtomicBool>,
    logoff: HANDLE,
    seen: HashSet<(String, String)>,
}

impl Drop for Worker {
    fn drop(&mut self) { unsafe { CloseHandle(self.logoff); } }
}

impl Worker {
    fn active(&self) -> bool {
        !self.stop.load(Ordering::Acquire) && unsafe {
            WaitForSingleObject(self.logoff, 0) == WAIT_TIMEOUT &&
                GetSystemMetrics(SM_SHUTTINGDOWN) == 0 && GetShellWindow().is_null()
        }
    }

    fn launch(&mut self, item: Item) {
        if !self.active() { return; }
        let Some(item) = item.checked() else { return };
        if !self.seen.insert(item.identity()) { return; }
        // Link loading and file probes can outlive the shell session.
        if shell_mode::status() != Ok(shell_mode::State::On) || !self.active() { return; }
        if let Err(e) = item.spawn() {
            // Command lines and shortcut arguments may contain private data.
            log(&format!("Shell: logon application skipped ({:?})", e.kind()));
        }
    }

    fn run_key(&mut self, root: HKEY, view: u32, group: &str) {
        let mut raw = null_mut();
        if unsafe { RegOpenKeyExW(root, wide(RUN).as_ptr(), 0, KEY_QUERY_VALUE | view, &mut raw) } != 0 { return; }
        let key = Key(raw);
        let mut name = vec![0u16; 16_384];
        let mut data = vec![0u16; 32_768];
        for index in 0.. {
            if !self.active() { break; }
            let mut len = name.len() as u32;
            let mut bytes = (data.len() * 2) as u32;
            let mut ty = 0;
            match unsafe { RegEnumValueW(key.0, index, name.as_mut_ptr(), &mut len, null(), &mut ty,
                data.as_mut_ptr().cast(), &mut bytes) } {
                ERROR_MORE_DATA => continue,
                0 => {}
                _ => break,
            }
            if !matches!(ty, REG_SZ | REG_EXPAND_SZ) || !bytes.is_multiple_of(2) { continue; }
            let Ok(name) = String::from_utf16(&name[..len as usize]) else { continue };
            if !approved(group, &name) { continue; }
            let Some(text) = data[..bytes as usize / 2].strip_suffix(&[0]) else { continue };
            if let Ok(line) = String::from_utf16(text)
                && let Some(item) = Item::command(&line, ty == REG_EXPAND_SZ)
            { self.launch(item); }
        }
    }

    fn folder(&mut self, id: &GUID) {
        if !self.active() { return; }
        let Ok(dir) = (unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) }) else { return };
        let path = unsafe { dir.to_string() };
        unsafe { CoTaskMemFree(Some(dir.0.cast())); }
        let Ok(dir) = path.map(PathBuf::from) else { return };
        let Some(dir) = item::fixed(&dir) else { return };
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for file in entries.flatten() {
            if !self.active() { break; }
            let Ok(name) = file.file_name().into_string() else { continue };
            if approved("StartupFolder", &name) && let Some(item) = Item::startup_file(file.path()) {
                self.launch(item);
            }
        }
    }
}

fn run(stop: Arc<AtomicBool>) {
    if !launch::args().skip(1).eq(["--shell"]) || !standard_user() || !shell_mode::active()
        || !shell_mode::user_dir().is_some_and(|d| shell_mode::installed(&d))
        || shell_mode::status() != Ok(shell_mode::State::On) { return; }
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) == 0 || session == 0
        || GetSystemMetrics(SM_CLEANBOOT) != 0 || GetAsyncKeyState(VK_SHIFT as i32) < 0 } { return; }
    let logoff = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(shell_mode::LOGOFF).as_ptr()) };
    if logoff.is_null() { return; }
    let mut worker = Worker { stop, logoff, seen: HashSet::new() };
    // Do not bypass Explorer-only application restrictions through CreateProcess.
    if !worker.active() || !unrestricted("RestrictRun") || !unrestricted("DisallowRun") { return; }
    if claim(session, "RunStuffHasBeenRun") {
        if unrestricted("DisableLocalMachineRun") {
            worker.run_key(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "Run");
            worker.run_key(HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "Run32");
        }
        if unrestricted("DisableCurrentUserRun") {
            worker.run_key(HKEY_CURRENT_USER, 0, "Run");
        }
    }
    if !worker.active() || unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() { return; }
    if worker.active() && claim(session, "StartupHasBeenRun") {
        worker.folder(&FOLDERID_CommonStartup);
        worker.folder(&FOLDERID_Startup);
    }
    unsafe { CoUninitialize(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_or_malformed_startup_approval_fails_closed() {
        for state in [0, 1, 2, 3, 4, 5, 6, 7, 255] {
            let mut record = [0; 12];
            record[0] = state;
            assert_eq!(enabled(&record), matches!(state, 2 | 6));
            record[1] = 1;
            assert!(!enabled(&record));
        }
        assert!(!enabled(&[2]));
        assert!(!enabled(&[]));
    }

    #[test]
    fn only_absence_and_explicit_permission_allow_a_start() {
        let off = |data: &[u8]| data == [0; 4];
        for err in [ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND] {
            assert!(read_allowed(err, None, off));
        }
        assert!(read_allowed(0, Some(&[0; 4]), off));
        assert!(!read_allowed(0, Some(&[1, 0, 0, 0]), off));
        assert!(!read_allowed(0, None, off));
        assert!(!read_allowed(ERROR_MORE_DATA, None, off));
        assert!(!read_allowed(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED, Some(&[0; 4]), off));
    }

    #[test]
    fn supervisor_stopping_cancels_the_worker_even_during_io() {
        let stop = Arc::new(AtomicBool::new(false));
        let pass = Pass(stop.clone());
        assert!(!stop.load(Ordering::Acquire));
        drop(pass);
        assert!(stop.load(Ordering::Acquire));
    }
}
