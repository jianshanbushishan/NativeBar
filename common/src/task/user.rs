//! Current-user setup shares these task names and definitions with the ZIP installer.
//! Never update an existing definition or use the machine installer's elevation marker.
use super::*;
use windows::Win32::System::TaskScheduler::{
    IExecAction, ILogonTrigger, TASK_CREATE, TASK_INSTANCES_IGNORE_NEW,
};

const USER_SOURCE: &str = "WinRust.User.Logon.v1";

pub struct UserLogon {
    folder: Folder,
    sid: String,
    dir: std::path::PathBuf,
}

fn definition(name: &str, exe: &Path, sid: &str, enabled: bool) -> String {
    Task { name, exe, args: "", user: Some(sid), highest: false, when: When::Logon }
        .definition(Some(USER_SOURCE), enabled)
}

fn read(get: impl FnOnce(*mut BSTR) -> windows::core::Result<()>) -> Option<BSTR> {
    let mut value = BSTR::default();
    get(&mut value).ok()?;
    Some(value)
}

// Only accept the definition the two installers create. A user may disable the
// task in Task Scheduler. Preserve that choice across updates and recovery.
fn owned(task: &ITaskDefinition, exe: &Path, sid: &str) -> Option<bool> {
    if action_mode(task, exe, sid)? != TopbarMode::Standard { return None; }
    unsafe {
        if read(|v| task.RegistrationInfo()?.Source(v))? != USER_SOURCE { return None; }
        let exec: IExecAction = task.Actions().ok()?.get_Item(1).ok()?.cast().ok()?;
        if !read(|v| exec.WorkingDirectory(v))?.is_empty() { return None; }
        let triggers = task.Triggers().ok()?;
        let mut count = 0;
        triggers.Count(&mut count).ok()?;
        if count != 1 { return None; }
        let trigger: ILogonTrigger = triggers.get_Item(1).ok()?.cast().ok()?;
        let mut flag = Default::default();
        trigger.Enabled(&mut flag).ok()?;
        if !flag.as_bool() { return None; }
        let user = read(|v| trigger.UserId(v))?;
        if user != sid && name_sid(&user.to_string()).as_deref() != Some(sid) { return None; }
        let delay = read(|v| trigger.Delay(v))?;
        if !delay.is_empty() && delay != "PT0S" { return None; }
        if !read(|v| trigger.StartBoundary(v))?.is_empty() || !read(|v| trigger.EndBoundary(v))?.is_empty()
            || !read(|v| trigger.Repetition()?.Interval(v))?.is_empty() { return None; }
        let settings = task.Settings().ok()?;
        settings.DisallowStartIfOnBatteries(&mut flag).ok()?;
        if flag.as_bool() { return None; }
        settings.StopIfGoingOnBatteries(&mut flag).ok()?;
        if flag.as_bool() { return None; }
        settings.RunOnlyIfIdle(&mut flag).ok()?;
        if flag.as_bool() { return None; }
        settings.RunOnlyIfNetworkAvailable(&mut flag).ok()?;
        if flag.as_bool() { return None; }
        if read(|v| settings.ExecutionTimeLimit(v))? != "PT0S" { return None; }
        let mut policy = Default::default();
        settings.MultipleInstances(&mut policy).ok()?;
        settings.Priority(&mut count).ok()?;
        if policy != TASK_INSTANCES_IGNORE_NEW || count != 4 { return None; }
        settings.Enabled(&mut flag).ok()?;
        Some(flag.as_bool())
    }
}

impl UserLogon {
    /// Connection failure is distinct from a task that exists but cannot be inspected.
    pub fn connect(dir: &Path) -> Result<Option<Self>, String> {
        let sid = process_sid(std::process::id()).filter(|s| crate::reg::valid_sid(s))
            .ok_or_else(|| crate::t!("Не удалось определить пользователя.", "Cannot identify the current user.", zh: "无法识别当前用户。").to_owned())?;
        Ok(root().ok().map(|folder| Self { folder, sid, dir: dir.into() }))
    }

    fn lookup(&self, name: &str) -> Result<Option<ITaskDefinition>, String> {
        match unsafe { self.folder.GetTask(&BSTR::from(name)) } {
            Ok(task) => unsafe { task.Definition() }.map(Some).map_err(|e| format!("task {name}: {e}")),
            Err(e) if matches!(e.code().0 as u32, 0x80070002 | 0x80070003) => Ok(None),
            Err(e) => Err(format!("task {name}: {e}")),
        }
    }

    pub fn machine_task_exists(&self, component: &str) -> Result<bool, String> {
        Ok(self.lookup(component)?.is_some())
    }

    fn target(&self, component: &str) -> (String, std::path::PathBuf) {
        assert!(matches!(component, "topbar" | "reshell"));
        (format!("WinRust.{component}.{}", self.sid), self.dir.join(format!("{component}.exe")))
    }

    /// None = absent. A different user, trigger, elevation or action is a conflict.
    pub fn state(&self, component: &str) -> Result<Option<bool>, String> {
        let (name, exe) = self.target(component);
        self.lookup(&name)?.map(|task| owned(&task, &exe, &self.sid).ok_or_else(||
            format!("task {name}: {}", crate::t!("другая задача", "unexpected logon task", zh: "登录任务与当前安装不匹配")))).transpose()
    }

    /// CREATE (never CREATE_OR_UPDATE) also protects a task added since preflight.
    pub fn create(&self, component: &str, enabled: bool) -> Result<(), String> {
        let (name, exe) = self.target(component);
        let xml = definition(&name, &exe, &self.sid, enabled);
        let v = VARIANT::default();
        unsafe { self.folder.RegisterTask(&BSTR::from(&name), &BSTR::from(xml), TASK_CREATE.0, &v, &v, TASK_LOGON_INTERACTIVE_TOKEN, &v) }
            .map(|_| ()).map_err(|e| format!("task {name}: {e}"))
    }

    pub fn remove(&self, component: &str) -> Result<(), String> {
        if self.state(component)?.is_none() { return Ok(()); }
        let (name, _) = self.target(component);
        unsafe { self.folder.DeleteTask(&BSTR::from(&name), 0) }.map_err(|e| format!("task {name}: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::TaskScheduler::TASK_VALIDATE_ONLY;

    #[test]
    fn limited_user_tasks_round_trip_in_memory_without_registering() {
        let folder = root().unwrap();
        let sid = process_sid(std::process::id()).unwrap();
        let service: ITaskService = unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let v = VARIANT::default();
        unsafe { service.Connect(&v, &v, &v, &v) }.unwrap();
        let inspect = |xml: &str, exe: &Path| {
            let task = unsafe { service.NewTask(0) }.unwrap();
            unsafe { task.SetXmlText(&BSTR::from(xml)) }.unwrap();
            owned(&task, exe, &sid)
        };
        for component in ["topbar", "reshell"] {
            let exe = Path::new(r"C:\Users\A & B\Programs\WinRust\topbar").join(format!("{component}.exe"));
            let name = format!("WinRust.{component}.{sid}");
            for enabled in [true, false] {
                let xml = definition(&name, &exe, &sid, enabled);
                assert!(!xml.contains("<Delay>"));
                let check = unsafe { folder.RegisterTask(&BSTR::from("WinRust-test-validate"), &BSTR::from(&xml),
                    TASK_VALIDATE_ONLY.0, &v, &v, TASK_LOGON_INTERACTIVE_TOKEN, &v) };
                if let Err(e) = check { assert!(e.code().is_ok(), "{e}"); }
                assert_eq!(inspect(&xml, &exe), Some(enabled));
                assert_eq!(inspect(&xml, Path::new(r"C:\other.exe")), None);
                assert_eq!(inspect(&xml.replace(USER_SOURCE, "other"), &exe), None);
                assert_eq!(inspect(&xml.replace("LeastPrivilege", "HighestAvailable"), &exe), None);
                assert_eq!(inspect(&xml.replace("</LogonTrigger>", "<Delay>PT5S</Delay></LogonTrigger>"), &exe), None);
            }
        }
    }
}
