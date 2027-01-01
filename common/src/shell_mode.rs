//! Opt-in per-user shell for the installed, unelevated pair. We only take over
//! the implicit Explorer default. Never store or replay third-party commands.
use crate::{install, launch, reg, registry_transaction};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::{path::{Path, PathBuf}, ptr::{null, null_mut}};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INVALID_DATA, ERROR_ACCESS_DENIED},
    System::Registry::*,
    UI::Shell::FOLDERID_LocalAppData,
};

const KEY: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const BACKUP: &str = "NativeBar.PreviousShell";
const ABSENT: &str = "v1:absent";
const ONCE: &str = "v1:absent:once";
pub const ACTIVE: &str = r"Local\NativeBar.Shell.Session.v1";
const SURFACES: &str = r"Local\NativeBar.Shell.Surfaces.v1";
pub const LOGOFF: &str = r"Local\NativeBar.Shell.Logoff.v1";
pub const RESCUE: &str = r#""%LOCALAPPDATA%\Programs\NativeBar\NativeBarHost.exe" --restore-shell"#;

/// Called only on confirmed WM_ENDSESSION, never during a cancelable query.
pub fn notify_logoff() {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::{OpenEventW, EVENT_MODIFY_STATE, SetEvent}};
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide(LOGOFF).as_ptr());
        if !h.is_null() {
            SetEvent(h);
            CloseHandle(h);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum State { Off, On, Once, Recovery }

pub fn user_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(launch::known_folder_opt(&FOLDERID_LocalAppData)?).join(r"Programs\NativeBar");
    (dir.is_absolute() && !dir.to_str()?.starts_with(r"\\")).then_some(dir)
}

fn command(dir: &Path) -> Option<String> {
    let path = dir.join("NativeBarHost.exe");
    let path = path.to_str()?;
    // Winlogon treats a comma as a command separator.
    if path.contains([',', '"', '%', '\0', '\n', '\r']) || path.encode_utf16().count() > 240 { return None; }
    Some(format!(r#""{path}" --shell"#))
}

fn user_context() -> bool {
    launch::standard_user() && std::env::var_os(reg::SID_ENV).is_none()
        && crate::ipc::sandbox_config_root().is_none()
        && !launch::args().any(|a| matches!(a.as_str(), "--preview" | "--sandbox"))
}

pub fn installed(dir: &Path) -> bool {
    installed_pair(dir) && [install::PENDING, install::Operation::STAGE]
        .iter().all(|n| matches!(dir.join(n).try_exists(), Ok(false)))
}

fn installed_pair(dir: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let plain = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0);
    let Ok(me) = std::env::current_exe() else { return false };
    let pair = [dir.join("NativeBar.exe"), dir.join("NativeBarHost.exe")];
    let marker = dir.join(".nativebar-user");
    pair.iter().any(|p| p.as_os_str().eq_ignore_ascii_case(me.as_os_str()))
        && dir.ancestors().take(3).all(plain)
        && pair.iter().all(|p| p.is_file() && plain(p))
        && plain(&marker) && marker.metadata().is_ok_and(|m| m.is_file() && m.len() == 17)
        && std::fs::read(marker).is_ok_and(|b| b == b"NativeBar-user-v1")
        && [install::DONE, install::Operation::PREPARING, ".pending.json"]
            .iter().all(|n| matches!(dir.join(n).try_exists(), Ok(false)))
}

fn default_shell() -> Result<bool, u32> {
    let policy = r"Software\Microsoft\Windows\CurrentVersion\Policies\System";
    for hive in ["HKCU", "HKLM"] {
        if reg::query_typed(&format!(r"{hive}\{policy}"), "Shell")?.is_some() { return Ok(false); }
    }
    Ok(reg::query_typed(&format!(r"HKLM\{KEY}"), "Shell")?.is_some_and(|(_, s)| s.eq_ignore_ascii_case("explorer.exe")))
}

fn classify(backup: Option<&str>, shell: Option<&str>, ours: &str) -> Result<State, u32> {
    match (backup, shell) {
        (None, None) => Ok(State::Off),
        (Some(ABSENT), Some(s)) if s == ours => Ok(State::On),
        (Some(ONCE), Some(s)) if s == ours => Ok(State::Once),
        (Some(ABSENT | ONCE), _) => Ok(State::Recovery),
        _ => Err(ERROR_INVALID_DATA),
    }
}

fn read(name: &str) -> Result<Option<String>, u32> {
    match reg::query_typed(&format!(r"HKCU\{KEY}"), name)? {
        None => Ok(None),
        Some((ty, v)) if ty == "REG_SZ" => Ok(Some(v)),
        _ => Err(ERROR_INVALID_DATA),
    }
}

pub fn status() -> Result<State, u32> {
    if !user_context() { return Err(ERROR_ACCESS_DENIED); }
    let dir = user_dir().ok_or(ERROR_INVALID_DATA)?;
    let ours = command(&dir).ok_or(ERROR_INVALID_DATA)?;
    let state = classify(read(BACKUP)?.as_deref(), read("Shell")?.as_deref(), &ours)?;
    if state == State::Off && (!installed(&dir) || !default_shell()?) { return Err(ERROR_ACCESS_DENIED); }
    Ok(state)
}

pub fn active() -> bool {
    mutex_exists(ACTIVE)
}

// Process-local role, distinct from the next-login preference and from any
// other process holding a session mutex. Also used by profile IO workers.
static SURFACE: std::sync::OnceLock<std::os::windows::io::OwnedHandle> = std::sync::OnceLock::new();

pub fn is_surface() -> bool { SURFACE.get().is_some() }

/// The two surfaces outlive a failed supervisor. Keep maintenance and the
/// ordinary logon watchdog out until both release their installation.
pub fn enter_surface() -> bool {
    use std::os::windows::io::FromRawHandle;
    if !user_context() || !active() { return false; }
    let h = unsafe { windows_sys::Win32::System::Threading::CreateMutexW(null(), 0, wide(SURFACES).as_ptr()) };
    if h.is_null() { return false; }
    let _ = SURFACE.set(unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(h) });
    true
}

pub fn surfaces_running() -> bool { mutex_exists(SURFACES) }

fn mutex_exists(name: &str) -> bool {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE}};
    let handle = unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(name).as_ptr()) };
    if handle.is_null() { return false; }
    unsafe { CloseHandle(handle); }
    true
}

/// A regular watchdog, or a shell still starting up, cannot acknowledge supervision.
pub fn ready_name(pid: u32) -> String { format!(r"Local\NativeBar.Shell.Watching.{pid}") }

pub fn supervised() -> bool {
    supervising(std::process::id())
}

pub fn supervising(bar_pid: u32) -> bool {
    active() && mutex_exists(&ready_name(bar_pid))
}

pub fn update_mutex(sid: &str) -> String { format!(r"Global\NativeBar.Shell.Update.v1.{sid}") }
pub fn retire_event(host: u32) -> String { format!(r"Local\NativeBar.Shell.Retire.{host}") }
pub fn takeover_event(new: u32, old: u32, bar: u32, desktop: u32) -> String {
    format!(r"Local\NativeBar.Shell.Takeover.{new}.{old}.{bar}.{desktop}")
}

/// Only the live update path may attach before commit. Ordinary logon and
/// Studio recovery still reject any pending update or staging directory.
pub fn updating_host(dir: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let plain = |name: &str, folder| dir.join(name).symlink_metadata().is_ok_and(|m|
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 && if folder { m.is_dir() } else { m.is_file() });
    refresh_allowed(dir) && installed_pair(dir)
        && plain(install::PENDING, false) && plain(install::Operation::STAGE, true)
        && crate::identity::process_sid(std::process::id()).is_some_and(|sid| mutex_exists(&update_mutex(&sid)))
}

/// Setup validates both installed executables, the ownership marker and the
/// live windows separately. A one-time session has already consumed its key.
pub fn refresh_allowed(dir: &Path) -> bool {
    if !user_context() || !active() || !surfaces_running() || user_dir().as_deref() != Some(dir) { return false; }
    let (Some(ours), Ok(backup), Ok(shell)) = (command(dir), read(BACKUP), read("Shell")) else { return false };
    match classify(backup.as_deref(), shell.as_deref(), &ours) {
        Ok(State::On | State::Once) => true,
        Ok(State::Off) => default_shell().unwrap_or(false),
        _ => false,
    }
}

// One request/ack pair per supervised surface. A desktop launch must not
// consume the bar's acknowledgement. The request carries no executable,
// arguments, or application identity.
pub struct RuntimeSignal {
    request: OwnedHandle,
    reply: OwnedHandle,
}

impl RuntimeSignal {
    fn connect(pid: u32, listen: bool) -> Option<Self> {
        use windows_sys::Win32::{Foundation::{ERROR_ALREADY_EXISTS, GetLastError}, System::Threading::*};
        let event = |kind: &str, access| unsafe {
            let name = wide(&format!(r"Local\NativeBar.Shell.Runtime.{pid}.{kind}"));
            let h = if listen { CreateEventW(null(), 0, 0, name.as_ptr()) }
                else { OpenEventW(access, 0, name.as_ptr()) };
            if h.is_null() { return None; }
            let handle = OwnedHandle::from_raw_handle(h);
            if listen && GetLastError() == ERROR_ALREADY_EXISTS { return None; }
            Some(handle)
        };
        Some(Self {
            reply: event("Reply", EVENT_MODIFY_STATE | SYNCHRONIZATION_SYNCHRONIZE)?,
            request: event("Request", EVENT_MODIFY_STATE)?,
        })
    }

    pub fn listen(pid: u32) -> Option<Self> { Self::connect(pid, true) }

    pub fn request_handle(&self) -> windows_sys::Win32::Foundation::HANDLE { self.request.as_raw_handle() }

    pub fn acknowledge(&self) {
        unsafe { windows_sys::Win32::System::Threading::SetEvent(self.reply.as_raw_handle()); }
    }

    fn send(&self, timeout: u32) -> bool {
        use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::*};
        unsafe {
            ResetEvent(self.reply.as_raw_handle()) != 0 && SetEvent(self.request_handle()) != 0
                && WaitForSingleObject(self.reply.as_raw_handle(), timeout) == WAIT_OBJECT_0
        }
    }
}

/// Activation workers only. Always try the real launch even if supervision
/// is paused, the runtime is unavailable or the bounded handshake times out.
pub fn request_runtime() {
    if !is_surface() { return; }
    static REQUEST: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = REQUEST.lock().unwrap();
    if let Some(signal) = RuntimeSignal::connect(std::process::id(), false) {
        signal.send(2200);
    }
}

#[test]
fn runtime_handshake_is_per_surface_and_disallows_stale_replies() {
    use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject};
    let pid = std::process::id();
    let host = RuntimeSignal::listen(pid).unwrap();
    assert!(RuntimeSignal::listen(pid).is_none());
    let client = RuntimeSignal::connect(pid, false).unwrap();
    host.acknowledge();
    assert!(!client.send(0));
    assert_eq!(unsafe { WaitForSingleObject(host.request_handle(), 0) }, WAIT_OBJECT_0);
    let handle = std::thread::spawn(move || client.send(3000));
    assert_eq!(unsafe { WaitForSingleObject(host.request_handle(), 3000) }, WAIT_OBJECT_0);
    host.acknowledge();
    assert!(handle.join().unwrap());
    drop(host);
    assert!(RuntimeSignal::connect(pid, false).is_none());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart { Bar, Desktop }

impl Restart {
    pub fn event(self, pid: u32) -> String {
        format!(r"Local\NativeBar.Shell.Restart{self:?}.{pid}")
    }

    pub fn request(self) -> bool {
        use windows_sys::Win32::{Foundation::CloseHandle, System::Threading::{OpenEventW, EVENT_MODIFY_STATE, SetEvent}};
        if !user_context() || !supervised() { return false; }
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, 0, wide(&self.event(std::process::id())).as_ptr());
            if event.is_null() { return false; }
            let ok = SetEvent(event) != 0;
            CloseHandle(event);
            ok
        }
    }
}

fn configured() -> bool {
    let Ok(Some(shell)) = read("Shell") else { return false };
    user_dir().and_then(|d| command(&d)).is_some_and(|ours| shell == ours)
}

fn shell_owns_startup(running: bool, selected: bool, explorer_ready: impl FnOnce() -> bool) -> bool {
    running || (selected && !explorer_ready())
}

/// Logon tasks can run before Winlogon starts NativeBarHost. Leave both singletons free
/// for --shell and its children. Enabling the mode in an existing Explorer session
/// must still allow a regular bar restart before the user signs out.
pub fn defer_logon_start(args: &[String]) -> bool {
    if !args.is_empty() && !matches!(args, [arg] if arg == "hotkeys") { return false; }
    // Host acquires ACTIVE before consuming a one-time selection. Read the
    // selection first so an ordinary logon task cannot miss both markers.
    let selected = configured();
    shell_owns_startup(active() || surfaces_running(), selected, crate::settings::explorer_ready)
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

fn check(rc: u32) -> Result<(), u32> { if rc == 0 { Ok(()) } else { Err(rc) } }

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) { unsafe { RegCloseKey(self.0); } }
}

impl Key {
    fn read(&self, name: &str) -> Result<Option<String>, u32> {
        let mut ty = 0;
        let mut buf = [0u16; 1024];
        let mut size = std::mem::size_of_val(&buf) as u32;
        let rc = unsafe { RegQueryValueExW(self.0, wide(name).as_ptr(), null(), &mut ty, buf.as_mut_ptr().cast(), &mut size) };
        if rc == ERROR_FILE_NOT_FOUND { return Ok(None); }
        check(rc)?;
        let text = &buf[..size as usize / 2];
        if ty != REG_SZ || !size.is_multiple_of(2) || text.last() != Some(&0) { return Err(ERROR_INVALID_DATA); }
        String::from_utf16(&text[..text.len()-1]).map(Some).map_err(|_| ERROR_INVALID_DATA)
    }

    fn set(&self, name: &str, value: &str) -> Result<(), u32> {
        let buf = wide(value);
        check(unsafe { RegSetValueExW(self.0, wide(name).as_ptr(), 0, REG_SZ, buf.as_ptr().cast(), (buf.len()*2) as u32) })
    }

    fn delete(&self, name: &str) -> Result<(), u32> {
        check(unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change { Enable, Once, Consume, CancelOnce, Restore }

enum Edit { Set(&'static str), Remove, Forget, Unchanged }

fn transition(change: Change, state: State) -> Result<Edit, u32> {
    match (change, state) {
        (Change::Enable, State::Off) => Ok(Edit::Set(ABSENT)),
        (Change::Once, State::Off) => Ok(Edit::Set(ONCE)),
        (Change::Restore, State::On | State::Once) | (Change::Consume | Change::CancelOnce, State::Once) => Ok(Edit::Remove),
        (Change::CancelOnce, _) => Ok(Edit::Unchanged),
        (Change::Restore, State::Recovery) => Ok(Edit::Forget),
        (Change::Restore, State::Off) | (Change::Enable, State::On) => Ok(Edit::Unchanged),
        _ => Err(ERROR_ACCESS_DENIED),
    }
}

fn update(change: Change, ours: &str) -> Result<(), u32> {
    registry_transaction::run(|tx| {
        let mut key = null_mut();
        check(unsafe { RegCreateKeyTransactedW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), 0, null(), 0,
            KEY_QUERY_VALUE | KEY_SET_VALUE, null(), &mut key, null_mut(), tx, null()) })?;
        let key = Key(key);
        let state = classify(key.read(BACKUP)?.as_deref(), key.read("Shell")?.as_deref(), ours)?;
        match transition(change, state)? {
            Edit::Set(marker) => {
                key.set(BACKUP, marker)?;
                key.set("Shell", ours)
            }
            Edit::Remove => { key.delete("Shell")?; key.delete(BACKUP) }
            Edit::Forget => key.delete(BACKUP), // preserve the external replacement
            Edit::Unchanged => Ok(()),
        }
    })
}

pub fn change(enable: bool) -> Result<(), String> {
    apply(if enable { Change::Enable } else { Change::Restore })
}

pub fn enable_once() -> Result<(), String> { apply(Change::Once) }

/// Consume before either surface starts. Even a subsequent crash leaves the
/// next logon on the implicit system shell. Recheck ownership inside the tx.
pub fn consume_once() -> Result<(), String> { apply(Change::Consume) }

/// Recovery after a failed consume must never clear a newer permanent choice.
pub fn cancel_once() -> Result<(), String> { apply(Change::CancelOnce) }

fn apply(change: Change) -> Result<(), String> {
    let _guard = install::Operation::acquire()?;
    let invalid = || crate::t!("Check user installation and shell policy.", "请检查用户版安装和桌面策略。").to_owned();
    let dir = user_dir().ok_or_else(invalid)?;
    if !user_context() || (!matches!(change, Change::Restore | Change::CancelOnce) && (!installed(&dir) || !default_shell().unwrap_or(false)
        || crate::policy::read_shell_policy().no_set_taskbar)) { return Err(invalid()); }
    update(change, &command(&dir).ok_or_else(invalid)?).map_err(|rc| std::io::Error::from_raw_os_error(rc as i32).to_string())
}

/// Block maintenance while the running desktop or the next sign-in needs this pair.
pub fn maintenance_guard() -> Result<(), String> {
    if active() || surfaces_running() || !matches!(read(BACKUP), Ok(None)) || configured() {
        return Err(crate::t!("Restore the shell in Studio and sign out and back in first.", "请先在 Studio 还原独立 Shell 并重新登录。").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_sign_in_cannot_replace_or_consume_another_choice() {
        assert!(matches!(transition(Change::Once, State::Off), Ok(Edit::Set(ONCE))));
        assert_eq!(classify(Some(ONCE), Some("ours"), "ours"), Ok(State::Once));
        assert_eq!(classify(Some(ONCE), Some("other"), "ours"), Ok(State::Recovery));
        assert!(matches!(transition(Change::Consume, State::Once), Ok(Edit::Remove)));
        assert!(matches!(transition(Change::CancelOnce, State::Once), Ok(Edit::Remove)));
        assert!(matches!(transition(Change::Restore, State::Recovery), Ok(Edit::Forget)));
        for state in [State::Recovery, State::On, State::Off] {
            assert!(transition(Change::Consume, state).is_err());
            assert!(matches!(transition(Change::CancelOnce, state), Ok(Edit::Unchanged)));
        }
        assert!(transition(Change::Once, State::On).is_err());
    }

    #[test]
    fn ordinary_logon_yields_before_and_during_shell_supervision() {
        assert!(shell_owns_startup(false, true, || false));
        assert!(shell_owns_startup(true, false, || unreachable!())); // next sign-in restored in Studio
        assert!(!shell_owns_startup(false, true, || true));
        assert!(!shell_owns_startup(false, false, || unreachable!()));
        for mode in ["--shell", "--shell-desktop", "--shell-bar", "--restore", "--sandbox"] {
            assert!(!defer_logon_start(&[mode.to_string()]));
        }
    }

    #[test]
    fn owns_only_an_implicit_default_and_the_exact_installed_command() {
        let ours = command(Path::new(r"C:\Users\Test Name\Programs\NativeBar")).unwrap();
        assert_eq!(ours, r#""C:\Users\Test Name\Programs\NativeBar\NativeBarHost.exe" --shell"#);
        assert_eq!(classify(None, None, &ours), Ok(State::Off));
        assert_eq!(classify(Some(ABSENT), Some(&ours), &ours), Ok(State::On));
        for other in ["", "explorer.exe", "other.exe", &ours] {
            assert!(classify(None, Some(other), &ours).is_err());
        }
        assert_eq!(classify(Some(ABSENT), Some("other.exe"), &ours), Ok(State::Recovery));
        assert_eq!(classify(Some(ABSENT), None, &ours), Ok(State::Recovery));
        assert!(classify(Some("invalid"), Some(&ours), &ours).is_err());
        assert!(command(Path::new("a,b")).is_none());
    }
}
