//! Scheduled tasks through the Task Scheduler COM API (ITaskService): no hidden PowerShell or schtasks.exe children,
//! which antivirus heuristics read as malware persistence (#519, #546, #603).
use std::path::Path;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::TaskScheduler::{ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN, TASK_LOGON_SERVICE_ACCOUNT, TaskScheduler};
use windows::Win32::System::Variant::VARIANT;
use windows::core::BSTR;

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
        let args = if self.args.is_empty() { String::new() } else { format!("<Arguments>{}</Arguments>", esc(self.args)) };
        format!(
            r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><Triggers>{triggers}</Triggers><Principals><Principal id="Author">{principal}<RunLevel>{level}</RunLevel></Principal></Principals><Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings><Actions Context="Author"><Exec><Command>{}</Command>{args}</Exec></Actions></Task>"#,
            esc(&self.exe.to_string_lossy())
        )
    }

    /// Creates or replaces the task in the root folder.
    pub fn register(&self) -> Result<(), String> {
        let logon = if self.user.is_some() { TASK_LOGON_INTERACTIVE_TOKEN } else { TASK_LOGON_SERVICE_ACCOUNT };
        let v = VARIANT::default();
        unsafe { root()?.RegisterTask(&BSTR::from(self.name), &BSTR::from(self.xml()), TASK_CREATE_OR_UPDATE.0, &v, &v, logon, &v) }
            .map(|_| ())
            .map_err(|e| format!("task {}: {e}", self.name))
    }
}

fn root() -> Result<ITaskFolder, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // already initialized on this thread (either model) is fine
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        let v = VARIANT::default();
        s.Connect(&v, &v, &v, &v).map_err(|e| e.to_string())?;
        s.GetFolder(&BSTR::from("\\")).map_err(|e| e.to_string())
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
    unsafe { root()?.GetTask(&BSTR::from(name)).and_then(|t| t.Run(&VARIANT::default())) }.map(|_| ()).map_err(|e| format!("task {name}: {e}"))
}

/// Removes a task; a missing one is not an error worth reporting (callers ignore the result).
pub fn delete(name: &str) -> Result<(), String> {
    unsafe { root()?.DeleteTask(&BSTR::from(name), 0) }.map_err(|e| format!("task {name}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TASK_VALIDATE_ONLY: Task Scheduler reads the definition and registers nothing.
    #[test]
    fn task_scheduler_accepts_the_logon_definition() {
        use windows::Win32::System::TaskScheduler::TASK_VALIDATE_ONLY;
        let x = Task { name: "x", exe: Path::new(r"C:\x.exe"), args: "", user: None, highest: false, when: When::Logon }.xml();
        let v = VARIANT::default();
        let check = |x: &str| match unsafe { root().unwrap().RegisterTask(&BSTR::from("WinRust-test-validate"), &BSTR::from(x), TASK_VALIDATE_ONLY.0, &v, &v, TASK_LOGON_SERVICE_ACCOUNT, &v) } {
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
}
