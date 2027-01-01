//! One best-effort logon pass for the installed user shell. The supervisor
//! owns the cancellation guard from the first healthy frame until handoff.
//! Never process RunOnce, policy scripts, scheduled tasks or packaged tasks.
use std::{
    collections::HashSet, path::PathBuf, ptr::{null, null_mut},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}},
};
use windows::{
    core::GUID,
    Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath},
    },
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND, HANDLE, WAIT_TIMEOUT},
    System::{
        Registry::*, RemoteDesktop::ProcessIdToSessionId,
        Threading::{OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject},
    },
    UI::{
        Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT},
        WindowsAndMessaging::{GetShellWindow, GetSystemMetrics, SM_CLEANBOOT, SM_SHUTTINGDOWN},
    },
};
use nativebar_common::{launch, settings, shell_mode};
use nativebar_common::shell_report::{Outcome, Publisher, Report, Source, State};
use crate::watchdog::log;

mod item;
use item::Item;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

pub(crate) struct Pass {
    stop: Arc<AtomicBool>,
    publisher: Option<Arc<Publisher>>,
}

impl Drop for Pass {
    fn drop(&mut self) { self.stop.store(true, Ordering::Release); }
}

fn expected_mode(once: bool) -> shell_mode::State {
    // A one-session trial has already restored Explorer for the next logon.
    if once { shell_mode::State::Off } else { shell_mode::State::On }
}

pub(crate) type RuntimeOwner = Arc<Mutex<Option<u32>>>;

pub(crate) fn start(once: bool, claims: Option<Claims>, runtime: RuntimeOwner) -> Pass {
    static STARTED: AtomicBool = AtomicBool::new(false);
    let mut pass = Pass { stop: Arc::new(AtomicBool::new(false)), publisher: None };
    if !STARTED.swap(true, Ordering::AcqRel) && launch::args().skip(1).eq(["--shell"]) && launch::standard_user() {
        pass.publisher = Publisher::create().map(Arc::new);
        let channel = pass.publisher.clone();
        let cancel = pass.stop.clone();
        if std::thread::Builder::new().name("shell-startup".into()).spawn(move || {
            let mut report = Report::new(State::Running);
            report.state = run(cancel, &mut report, expected_mode(once), claims, runtime);
            if let Some(channel) = channel { channel.publish(&report); }
        }).is_err() {
            if let Some(channel) = &pass.publisher { channel.publish(&Report::new(State::Unavailable)); }
            log("Shell: could not start logon worker");
        }
    }
    pass
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) { unsafe { RegCloseKey(self.0); } }
}

const RUN_MARKER: &str = "RunStuffHasBeenRun";
const FOLDER_MARKER: &str = "StartupHasBeenRun";

// ShellAppRuntime can process logon entries itself. Reserve the two passes
// before starting it, but still launch nothing until both surfaces are ready.
// Only this supervisor's successful claims authorize a pass, never an old key.
pub(crate) struct Claims {
    run: Result<(), Outcome>,
    folders: Result<(), Outcome>,
}

impl Claims {
    pub(crate) fn reserve(session: u32) -> Self {
        Self { run: claim(session, RUN_MARKER), folders: claim(session, FOLDER_MARKER) }
    }

    pub(crate) fn covered(&self) -> bool {
        [self.run, self.folders].into_iter().all(|r| matches!(r, Ok(()) | Err(Outcome::AlreadyProcessed)))
    }
}

fn marker_path(session: u32, name: &str) -> String {
    format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\SessionInfo\{session}\{name}")
}

// A pre-existing volatile marker covers a pass even if Explorer created
// it without our DWORD. Reattachment must never claim or replay a pass.
pub(crate) fn already_reserved(session: u32) -> bool {
    [RUN_MARKER, FOLDER_MARKER].into_iter().all(|name| {
        let path = wide(&marker_path(session, name));
        let mut raw = null_mut();
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_QUERY_VALUE, &mut raw) } != 0 {
            return false;
        }
        drop(Key(raw));
        true
    })
}

// Use the same volatile SessionInfo keys as settings::mark_autostart_done.
// Creation is the atomic test-and-set against Explorer and later supervisors.
// Never update an existing marker or write to a Run/StartupApproved key.
fn claim(session: u32, name: &str) -> Result<(), Outcome> {
    let path = wide(&marker_path(session, name));
    let mut raw = null_mut();
    let mut created = 0;
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, null(), REG_OPTION_VOLATILE,
            KEY_SET_VALUE, null(), &mut raw, &mut created) != 0 { return Err(Outcome::Unavailable); }
        let key = Key(raw);
        if created != REG_CREATED_NEW_KEY { return Err(Outcome::AlreadyProcessed); }
        if RegSetValueExW(key.0, wide(settings::AUTOSTART_SUPPRESSED).as_ptr(), 0, REG_DWORD,
            1u32.to_le_bytes().as_ptr(), 4) != 0 { return Err(Outcome::Unavailable); }
        Ok(())
    }
}

fn allowed_value(root: HKEY, path: &str, name: &str, ty: u32, allowed: impl FnOnce(&[u8]) -> bool) -> Result<(), Outcome> {
    let mut buf = [0u8; 12];
    let mut size = buf.len() as u32;
    let rc = unsafe { RegGetValueW(root, wide(path).as_ptr(), wide(name).as_ptr(), ty,
        null_mut(), buf.as_mut_ptr().cast(), &mut size) };
    read_allowed(rc, buf.get(..size as usize), allowed)
}

fn read_allowed(rc: u32, value: Option<&[u8]>, allowed: impl FnOnce(&[u8]) -> bool) -> Result<(), Outcome> {
    match rc {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
        0 if value.is_some_and(allowed) => Ok(()),
        0 if value.is_some_and(|d| d.len() == 12 && matches!(d[0], 3 | 7) && d[1..4] == [0; 3]) => Err(Outcome::Disabled),
        _ => Err(Outcome::Unavailable),
    }
}

fn unrestricted(name: &str) -> bool {
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().all(|root| {
        allowed_value(root, POLICY, name, RRF_RT_REG_DWORD, |data| data == [0; 4]).is_ok()
    })
}

// StartupApproved is an implementation detail. Recognize only known enabled
// records. A missing record is the normal default for a newly added entry.
fn enabled(data: &[u8]) -> bool {
    data.len() == 12 && matches!(data[0], 2 | 6) && data[1..4] == [0; 3]
}

fn approved(group: &str, name: &str) -> Result<(), Outcome> {
    if name.is_empty() || name.contains('\0') || name.to_ascii_lowercase().starts_with("nativebar") {
        return Err(Outcome::Unsupported);
    }
    let path = format!(r"{APPROVED}\{group}");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().try_for_each(|root| {
        allowed_value(root, &path, name, RRF_RT_REG_BINARY, enabled)
    })
}

struct Worker<'a> {
    stop: Arc<AtomicBool>,
    logoff: HANDLE,
    seen: HashSet<(String, String)>,
    report: &'a mut Report,
    expected: shell_mode::State,
    runtime: RuntimeOwner,
}

impl Drop for Worker<'_> {
    fn drop(&mut self) { unsafe { CloseHandle(self.logoff); } }
}

// Once the shell changes, never resume this pass or claim the next startup
// group, even if another shell exits or the registry setting changes back.
fn still_running(stop: &AtomicBool, check: impl FnOnce() -> bool) -> bool {
    if stop.load(Ordering::Acquire) { return false; }
    if !check() { stop.store(true, Ordering::Release); }
    !stop.load(Ordering::Acquire)
}

fn shell_unchanged(runtime: Option<u32>, owner: Option<u32>) -> bool {
    owner.is_none() || (owner != Some(0) && owner == runtime)
}

impl Worker<'_> {
    fn active(&self) -> bool {
        still_running(&self.stop, || unsafe {
            // A demand can arrive during logon. Sample the owner and the
            // runtime PID on the same side of CreateProcessW.
            let runtime = self.runtime.lock().unwrap();
            let shell = GetShellWindow();
            let owner = (!shell.is_null()).then(|| {
                let mut pid = 0;
                windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(shell, &mut pid);
                pid
            });
            WaitForSingleObject(self.logoff, 0) == WAIT_TIMEOUT &&
                GetSystemMetrics(SM_SHUTTINGDOWN) == 0 && shell_unchanged(*runtime, owner)
        })
    }

    fn current(&self) -> bool {
        still_running(&self.stop, || shell_mode::status() == Ok(self.expected)) && self.active()
    }

    fn launch(&mut self, item: Item) -> Outcome {
        if !self.active() { return Outcome::Stopped; }
        let Some(item) = item.checked() else { return Outcome::Unavailable };
        if !self.seen.insert(item.identity()) { return Outcome::Duplicate; }
        // Link loading and file probes can outlive the shell session.
        if !self.current() { return Outcome::Stopped; }
        if let Err(e) = item.spawn() {
            // Command lines and shortcut arguments may contain private data.
            log(&format!("Shell: logon application skipped ({:?})", e.kind()));
            return Outcome::Failed;
        }
        Outcome::Started
    }

    fn process(&mut self, source: Source, group: &str, name: &str, load: impl FnOnce() -> Option<Item>) {
        let outcome = match approved(group, name) {
            Ok(()) => load().map_or(Outcome::Unsupported, |item| self.launch(item)),
            Err(reason) => reason,
        };
        self.report.record(source, name, outcome);
    }

    fn run_key(&mut self, root: HKEY, view: u32, group: &str, source: Source) {
        if !self.active() { return; }
        let mut raw = null_mut();
        match unsafe { RegOpenKeyExW(root, wide(RUN).as_ptr(), 0, KEY_QUERY_VALUE | view, &mut raw) } {
            0 => {}
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return,
            _ => return self.report.record(source, "", Outcome::Unavailable),
        }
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
                ERROR_NO_MORE_ITEMS => break,
                ERROR_MORE_DATA => {
                    self.report.record(source, "", Outcome::Unsupported);
                    continue;
                }
                0 => {}
                _ => return self.report.record(source, "", Outcome::Unavailable),
            }
            let name = String::from_utf16(&name[..len as usize]).unwrap_or_default();
            if !matches!(ty, REG_SZ | REG_EXPAND_SZ) || !bytes.is_multiple_of(2) {
                self.report.record(source, &name, Outcome::Unsupported);
                continue;
            }
            self.process(source, group, &name, || {
                let text = data[..bytes as usize / 2].strip_suffix(&[0])?;
                Item::command(&String::from_utf16(text).ok()?, ty == REG_EXPAND_SZ)
            });
        }
    }

    fn folder(&mut self, id: &GUID, source: Source) {
        if !self.active() { return; }
        let Some(entries) = startup_files(id) else { return self.report.record(source, "", Outcome::Unavailable) };
        for entry in entries {
            if !self.active() { break; }
            let Ok(file) = entry else {
                self.report.record(source, "", Outcome::Unavailable);
                continue;
            };
            let name = file.file_name().into_string().unwrap_or_default();
            self.process(source, "StartupFolder", &name, || Item::startup_file(file.path()));
        }
    }
}

fn startup_files(id: &GUID) -> Option<std::fs::ReadDir> {
    let dir = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) }.ok()?;
    let path = unsafe { dir.to_string() };
    unsafe { CoTaskMemFree(Some(dir.0.cast())); }
    let dir = item::fixed(&PathBuf::from(path.ok()?))?;
    std::fs::read_dir(dir).ok()
}

fn run(stop: Arc<AtomicBool>, report: &mut Report, expected: shell_mode::State,
    claims: Option<Claims>, runtime: RuntimeOwner) -> State {
    if !launch::args().skip(1).eq(["--shell"]) || !launch::standard_user() || !shell_mode::active()
        || !shell_mode::user_dir().is_some_and(|d| shell_mode::installed(&d))
        || shell_mode::status() != Ok(expected) { return State::Unavailable; }
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) } == 0 || session == 0 { return State::Unavailable; }
    if unsafe { GetSystemMetrics(SM_CLEANBOOT) } != 0 { return State::SafeMode; }
    if unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0 { return State::Shift; }
    let logoff = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(shell_mode::LOGOFF).as_ptr()) };
    if logoff.is_null() { return State::Unavailable; }
    let mut worker = Worker { stop, logoff, seen: HashSet::new(), report, expected, runtime };
    // Do not bypass Explorer-only application restrictions through CreateProcess.
    if !worker.active() { return State::Stopped; }
    if !unrestricted("RestrictRun") || !unrestricted("DisallowRun") { return State::Policy; }
    if !worker.current() { return State::Stopped; }
    if let Err(reason) = claims.as_ref().map_or_else(|| claim(session, RUN_MARKER), |c| c.run) {
        for source in [Source::MachineRun, Source::MachineRun32, Source::UserRun] {
            worker.report.record(source, "", reason);
        }
    } else {
        if unrestricted("DisableLocalMachineRun") {
            worker.run_key(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY, "Run", Source::MachineRun);
            worker.run_key(HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY, "Run32", Source::MachineRun32);
        } else {
            worker.report.record(Source::MachineRun, "", Outcome::Policy);
            worker.report.record(Source::MachineRun32, "", Outcome::Policy);
        }
        if unrestricted("DisableCurrentUserRun") {
            worker.run_key(HKEY_CURRENT_USER, 0, "Run", Source::UserRun);
        } else {
            worker.report.record(Source::UserRun, "", Outcome::Policy);
        }
    }
    if !worker.active() { return State::Stopped; }
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
        worker.report.record(Source::CommonFolder, "", Outcome::Unavailable);
        worker.report.record(Source::UserFolder, "", Outcome::Unavailable);
        return State::Complete;
    }
    if worker.current() {
        if let Err(reason) = claims.map_or_else(|| claim(session, FOLDER_MARKER), |c| c.folders) {
            worker.report.record(Source::CommonFolder, "", reason);
            worker.report.record(Source::UserFolder, "", reason);
        } else {
            worker.folder(&FOLDERID_CommonStartup, Source::CommonFolder);
            worker.folder(&FOLDERID_Startup, Source::UserFolder);
        }
    }
    unsafe { CoUninitialize(); }
    if worker.current() { State::Complete } else { State::Stopped }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_requires_both_passes_covered_and_never_replays_an_old_claim() {
        let old = Err(Outcome::AlreadyProcessed);
        let unavailable = Err(Outcome::Unavailable);
        for run in [Ok(()), old, unavailable] {
            for folders in [Ok(()), old, unavailable] {
                let claims = Claims { run, folders };
                assert_eq!(claims.covered(), run != unavailable && folders != unavailable);
                assert_eq!(claims.run.is_ok(), run == Ok(()));
                assert_eq!(claims.folders.is_ok(), folders == Ok(()));
            }
        }
    }

    #[test]
    fn only_the_supervised_runtime_may_hold_the_shell_during_autostart() {
        assert!(shell_unchanged(None, None));
        assert!(shell_unchanged(Some(42), None));
        assert!(shell_unchanged(Some(42), Some(42)));
        assert!(!shell_unchanged(None, Some(42)));
        assert!(!shell_unchanged(Some(42), Some(0)));
        assert!(!shell_unchanged(Some(42), Some(43)));
    }

    #[test]
    fn one_session_only_starts_apps_after_the_shell_has_been_restored() {
        assert_eq!(expected_mode(true), shell_mode::State::Off);
        assert_eq!(expected_mode(false), shell_mode::State::On);
    }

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
            assert!(read_allowed(err, None, off).is_ok());
        }
        assert!(read_allowed(0, Some(&[0; 4]), off).is_ok());
        assert!(read_allowed(0, Some(&[1, 0, 0, 0]), off).is_err());
        assert!(read_allowed(0, None, off).is_err());
        assert!(read_allowed(ERROR_MORE_DATA, None, off).is_err());
        assert!(read_allowed(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED, Some(&[0; 4]), off).is_err());
    }

    #[test]
    fn only_recognized_disabled_records_are_reported_as_disabled() {
        for (state, reason) in [(3, Outcome::Disabled), (7, Outcome::Disabled), (0, Outcome::Unavailable)] {
            let mut data = [0; 12];
            data[0] = state;
            assert_eq!(read_allowed(0, Some(&data), enabled), Err(reason));
            data[2] = 1;
            assert_eq!(read_allowed(0, Some(&data), enabled), Err(Outcome::Unavailable));
        }
        assert_eq!(approved("Run", "NativeBar.User"), Err(Outcome::Unsupported));
    }

    #[test]
    fn a_shell_change_ends_the_whole_pass_even_when_the_original_mode_returns() {
        let stop = AtomicBool::new(false);
        assert!(still_running(&stop, || true));
        assert!(!still_running(&stop, || false));
        assert!(!still_running(&stop, || panic!("must not process the next startup group")));
        let canceled = AtomicBool::new(false);
        assert!(!still_running(&canceled, || {
            canceled.store(true, Ordering::Release);
            true
        }));
    }

    #[test]
    fn supervisor_stopping_cancels_the_worker_even_during_io() {
        let stop = Arc::new(AtomicBool::new(false));
        let pass = Pass { stop: stop.clone(), publisher: None };
        assert!(!stop.load(Ordering::Acquire));
        drop(pass);
        assert!(stop.load(Ordering::Acquire));
    }
}
