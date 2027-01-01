//! Group Policy (GPO) values that NativeBar must honor.
//!
//! - `HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\NoSetTaskbar`

pub(crate) const TASKBAR_POLICY: (&str, &str) = (
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer", "NoSetTaskbar",
);

/// What the GPO says about the taskbar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShellPolicy {
    /// True when the "Prevent changes to Taskbar and Start Menu Settings" policy is on.
    pub no_set_taskbar: bool,
}

/// Reads the policy values for the signed-in user (honors NATIVEBAR_SID like the rest of nativebar-common).
pub fn read_shell_policy() -> ShellPolicy {
    let (path, name) = TASKBAR_POLICY;
    let no_set_taskbar = crate::reg::get_dword(path, name).is_some_and(|v| v != 0);
    ShellPolicy { no_set_taskbar }
}
