//! Scheduled tasks through the Task Scheduler COM API (ITaskService): no hidden PowerShell or schtasks.exe children,
//! which antivirus heuristics read as malware persistence (#519, #546, #603).
mod identity;
mod user;
pub use identity::{name_sid, process_sid};
pub use user::UserLogon;

use std::path::Path;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::TaskScheduler::{ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TASK_LOGON_SERVICE_ACCOUNT, TaskScheduler};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface};

/// When a task starts.
#[derive(Clone, Copy, PartialEq)]
pub enum When {
    /// At the user's sign-in.
    Logon,
}

/// Who it runs as: a user's SID with their interactive token, or None for SYSTEM.
pub struct Task<'a> {
    pub name: &'a str,
    pub exe: &'a Path,
    pub args: &'a str,
    pub user: Option<&'a str>,
    pub highest: bool,
    pub when: When,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

impl Task<'_> {
    /// The task definition. Normal priority (4): the default 7 gives every child Low I/O priority (#486).
    pub fn xml(&self) -> String {
        // Only a marked machine task records a conscious opt-in to elevation.
        self.definition(if self.name == "NativeBar" { Some(SOURCE) } else { None }, true)
    }

    fn definition(&self, source: Option<&str>, enabled: bool) -> String {
        let user = self.user.map(esc);
        let triggers = match (self.when, &user) {
            (When::Logon, Some(u)) => format!("<LogonTrigger><UserId>{u}</UserId></LogonTrigger>"),
            (When::Logon, None) => "<LogonTrigger/>".into(),
        };
        let principal = match &user {
            Some(u) => format!("<UserId>{u}</UserId><LogonType>InteractiveToken</LogonType>"),
            None => "<UserId>S-1-5-18</UserId>".into(),
        };
        let level = if self.highest { "HighestAvailable" } else { "LeastPrivilege" };
        let source = source.map(|s| format!("<RegistrationInfo><Source>{s}</Source></RegistrationInfo>")).unwrap_or_default();
        let disabled = if enabled { "" } else { "<Enabled>false</Enabled>" };
        let args = if self.args.is_empty() { String::new() } else { format!("<Arguments>{}</Arguments>", esc(self.args)) };
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">{source}<Triggers>{triggers}</Triggers><Principals><Principal id="Author">{principal}<RunLevel>{level}</RunLevel></Principal></Principals><Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>{disabled}<ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings><Actions Context="Author"><Exec><Command>{}</Command>{args}</Exec></Actions></Task>"#,
            esc(&self.exe.to_string_lossy())
        )
    }

    /// Creates or replaces the task in the root folder.
    pub fn register(&self) -> Result<(), String> {
        // Keep the apartment alive until the returned IRegisteredTask has been released.
        // In edition 2024 a temporary in the unsafe block is dropped before the outer map.
        let folder = root()?;
        let logon = if self.user.is_some() { TASK_LOGON_INTERACTIVE_TOKEN } else { TASK_LOGON_SERVICE_ACCOUNT };
        let v = VARIANT::default();
        unsafe { folder.RegisterTask(&BSTR::from(self.name), &BSTR::from(self.xml()), TASK_CREATE_OR_UPDATE.0, &v, &v, logon, &v) }
            .map(|_| ())
            .map_err(|e| format!("task {}: {e}", self.name))
    }
}

// The installer's thread may already be STA. Only balance a successful initialization,
// and release the folder before COM on short-lived Studio workers.
struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 { unsafe { windows::Win32::System::Com::CoUninitialize() }; }
    }
}
struct Folder { folder: ITaskFolder, _apartment: Apartment }
impl std::ops::Deref for Folder {
    type Target = ITaskFolder;
    fn deref(&self) -> &ITaskFolder { &self.folder }
}

fn root() -> Result<Folder, String> {
    unsafe {
        let apartment = Apartment(CoInitializeEx(None, COINIT_MULTITHREADED).is_ok());
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let v = VARIANT::default();
        s.Connect(&v, &v, &v, &v).map_err(|e| e.to_string())?;
        s.GetFolder(&BSTR::from("\\")).map(|folder| Folder { folder, _apartment: apartment }).map_err(|e| e.to_string())
    }
}

/// A logon task can survive the program it starts. Match the command as well as the task name.
pub fn launches(name: &str, exe: &Path) -> bool {
    let Ok(folder) = root() else { return false };
    let xml = unsafe { folder.GetTask(&BSTR::from(name)).and_then(|t| t.Xml()) };
    let command = format!("<Command>{}</Command>", esc(&exe.to_string_lossy()));
    xml.is_ok_and(|s| s.to_string().to_lowercase().contains(&command.to_lowercase()))
}

/// Starts a registered task now.
pub fn run(name: &str) -> Result<(), String> {
    let folder = root()?;
    unsafe { folder.GetTask(&BSTR::from(name)).and_then(|t| t.Run(&VARIANT::default())) }.map(|_| ()).map_err(|e| format!("task {name}: {e}"))
}

/// Removes a task; a missing one is not an error worth reporting (callers ignore the result).
pub fn delete(name: &str) -> Result<(), String> {
    let folder = root()?;
    unsafe { folder.DeleteTask(&BSTR::from(name), 0) }.map_err(|e| format!("task {name}: {e}"))
}

const SOURCE: &str = "NativeBar.Logon.v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BarMode {
    Standard,
    LegacyHighest,
    Administrator,
}

fn classify(highest: bool, source: &str) -> BarMode {
    match (highest, source) {
        (false, _) => BarMode::Standard,
        (true, SOURCE) => BarMode::Administrator,
        (true, _) => BarMode::LegacyHighest,
    }
}

/// Only a single interactive action for the installed binary and this user is ours.
/// Never copy an existing action or arguments into a newly elevated task.
pub fn bar_mode(exe: &Path, sid: &str) -> Option<BarMode> {
    let folder = root().ok()?;
    let task = unsafe { folder.GetTask(&BSTR::from("NativeBar")).ok()?.Definition().ok()? };
    action_mode(&task, exe, sid)
}

use windows::Win32::System::TaskScheduler::{ITaskDefinition, TASK_IGNORE_REGISTRATION_TRIGGERS};

fn action_mode(task: &ITaskDefinition, exe: &Path, sid: &str) -> Option<BarMode> {
    use windows::Win32::System::TaskScheduler::{IExecAction, TASK_RUNLEVEL_HIGHEST, TASK_RUNLEVEL_LUA};
    unsafe {
        let principal = task.Principal().ok()?;
        let (mut logon, mut level, mut user) = (Default::default(), Default::default(), BSTR::default());
        principal.LogonType(&mut logon).ok()?;
        principal.RunLevel(&mut level).ok()?;
        principal.UserId(&mut user).ok()?;
        if logon != TASK_LOGON_INTERACTIVE_TOKEN || !matches!(level, TASK_RUNLEVEL_LUA | TASK_RUNLEVEL_HIGHEST) {
            return None;
        }
        let user = user.to_string();
        if !crate::reg::valid_sid(sid) || (user != sid && name_sid(&user).as_deref() != Some(sid)) {
            return None;
        }
        let actions = task.Actions().ok()?;
        let mut count = 0;
        actions.Count(&mut count).ok()?;
        if count != 1 { return None; }
        let exec: IExecAction = actions.get_Item(1).ok()?.cast().ok()?;
        let (mut command, mut arguments, mut source) = (BSTR::default(), BSTR::default(), BSTR::default());
        exec.Path(&mut command).ok()?;
        exec.Arguments(&mut arguments).ok()?;
        if !command.to_string().eq_ignore_ascii_case(exe.to_str()?) || !arguments.is_empty() {
            return None;
        }
        task.RegistrationInfo().ok()?.Source(&mut source).ok()?;
        Some(classify(level == TASK_RUNLEVEL_HIGHEST, &source.to_string()))
    }
}

/// Installer-only rollback state. Keep the validated definition in the same apartment, never in
/// a file. A task inaccessible to the installer is not equivalent to a missing task.
pub struct LogonSnapshot {
    name: String,
    previous: Option<ITaskDefinition>,
    folder: Folder,
}

impl LogonSnapshot {
    /// No scheduler connection means the caller may use Run but must not write any task.
    pub fn capture(name: &str, exe: &Path, sid: &str) -> Result<Option<Self>, String> {
        let Ok(folder) = root() else { return Ok(None) };
        let previous = match unsafe { folder.GetTask(&BSTR::from(name)) } {
            Ok(task) => {
                let definition = unsafe { task.Definition() }.map_err(|e| format!("task {name}: {e}"))?;
                if action_mode(&definition, exe, sid).is_none() {
                    return Err(format!("task {name}: {}", crate::t!("different user or command", "用户或启动命令不匹配")));
                }
                Some(definition)
            }
            Err(e) if matches!(e.code().0 as u32, 0x80070002 | 0x80070003) => None,
            Err(e) => return Err(format!("task {name}: {e}")),
        };
        Ok(Some(Self { name: name.into(), previous, folder }))
    }

    /// Updates leave a disabled task alone, including its definition and triggers.
    pub fn disabled(&self) -> Result<bool, String> {
        let Some(task) = &self.previous else { return Ok(false) };
        let mut enabled = Default::default();
        unsafe { task.Settings().and_then(|s| s.Enabled(&mut enabled)) }
            .map_err(|e| format!("task {}: {e}", self.name))?;
        Ok(!enabled.as_bool())
    }

    pub fn mode(&self, exe: &Path, sid: &str) -> Option<BarMode> {
        self.previous.as_ref().and_then(|task| action_mode(task, exe, sid))
    }

    pub fn existed(&self) -> bool { self.previous.is_some() }

    /// Only call after our own successful registration. Avoid firing registration triggers on undo.
    pub fn restore(&self) -> Result<(), String> {
        let name = BSTR::from(self.name.as_str());
        let result = if let Some(definition) = &self.previous {
            let v = VARIANT::default();
            let flags = TASK_CREATE_OR_UPDATE.0 | TASK_IGNORE_REGISTRATION_TRIGGERS.0;
            unsafe { self.folder.RegisterTaskDefinition(&name, definition, flags, &v, &v, TASK_LOGON_INTERACTIVE_TOKEN, &v) }.map(|_| ())
        } else {
            unsafe { self.folder.DeleteTask(&name, 0) }
        };
        result.map_err(|e| format!("task {}: {e}", self.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TASK_VALIDATE_ONLY: Task Scheduler reads the definition and registers nothing.
    #[test]
    fn task_scheduler_accepts_the_logon_definition() {
        use windows::Win32::System::TaskScheduler::{TASK_LOGON_SERVICE_ACCOUNT, TASK_VALIDATE_ONLY};
        let x = Task { name: "x", exe: Path::new(r"C:\x.exe"), args: "", user: None, highest: false, when: When::Logon }.xml();
        let v = VARIANT::default();
        let folder = root().unwrap();
        let check = |x: &str| match unsafe { folder.RegisterTask(&BSTR::from("NativeBar-test-validate"), &BSTR::from(x), TASK_VALIDATE_ONLY.0, &v, &v, TASK_LOGON_SERVICE_ACCOUNT, &v) } {
            Err(e) if e.code().is_err() => Err(e),
            _ => Ok(()),
        };
        assert_eq!(check(&x), Ok(()));
        assert!(check(&x.replace("IgnoreNew", "InvalidPolicy")).is_err(), "a broken definition is refused");
    }

    #[test]
    fn xml_escapes_and_picks_the_settings() {
        let t = Task { name: "x", exe: Path::new(r"C:\A & B\x.exe"), args: "--overlay", user: Some("S-1-5-21-1"), highest: false, when: When::Logon };
        let x = t.xml();
        assert!(x.contains(r"<Command>C:\A &amp; B\x.exe</Command><Arguments>--overlay</Arguments>"));
        assert!(x.contains("<LogonTrigger><UserId>S-1-5-21-1</UserId></LogonTrigger>"));
        assert!(x.contains("<LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel>"));
        assert!(x.contains("<Priority>4</Priority>"));
    }

    /// Optional read-only integration check on an installed desktop.
    #[test]
    #[ignore = "requires an installed NativeBar logon task"]
    fn read_installed_task() {
        let dir = crate::shell_mode::user_dir().expect("local user installation directory");
        let tasks = UserLogon::connect(&dir).unwrap().expect("Task Scheduler connection");
        if !tasks.machine_task_exists("NativeBar").unwrap() {
            // Per-user installers use SID-scoped names and limited rights.
            // A missing machine task alone is not proof of a user install.
            let enabled = tasks.state("NativeBar").unwrap().expect("expected a per-user NativeBar task");
            let wrong = UserLogon::connect(&dir.join("other")).unwrap().unwrap();
            assert!(wrong.state("NativeBar").is_err());
            eprintln!("Installed per-user NativeBar task: enabled={enabled}");
            return;
        }
        let exe = std::path::PathBuf::from(crate::launch::program_files_dir()).join(r"NativeBar\NativeBar.exe");
        let sid = process_sid(std::process::id()).unwrap();
        let level = bar_mode(&exe, &sid).expect("expected this user's installed task");
        eprintln!("Installed NativeBar task: {level:?}");
        assert_eq!(bar_mode(&exe.with_file_name("other.exe"), &sid), None);
        assert_eq!(bar_mode(&exe, "S-1-5-18"), None);
    }

    #[test]
    fn only_explicit_admin_survives_upgrade() {
        assert_eq!(classify(true, ""), BarMode::LegacyHighest);
        assert_eq!(classify(true, "other"), BarMode::LegacyHighest);
        assert_eq!(classify(false, SOURCE), BarMode::Standard);
        assert_eq!(classify(true, SOURCE), BarMode::Administrator);
    }

    #[test]
    fn scheduler_validates_both_interactive_levels_without_registration() {
        use windows::Win32::System::TaskScheduler::TASK_VALIDATE_ONLY;
        let sid = process_sid(std::process::id()).unwrap();
        let folder = root().unwrap();
        for highest in [false, true] {
            let xml = Task { name: "NativeBar", exe: Path::new(r"C:\Program Files\NativeBar\NativeBar.exe"), args: "", user: Some(&sid), highest, when: When::Logon }.xml();
            assert!(xml.contains(SOURCE));
            assert_eq!(xml.contains("HighestAvailable"), highest);
            let v = VARIANT::default();
            let result = unsafe { folder.RegisterTask(&BSTR::from("NativeBar-test-validate"), &BSTR::from(xml), TASK_VALIDATE_ONLY.0, &v, &v, TASK_LOGON_INTERACTIVE_TOKEN, &v) };
            if let Err(e) = result { assert!(e.code().is_ok(), "{e}"); }
        }
    }
}
