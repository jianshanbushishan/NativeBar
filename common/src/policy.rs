//! Group Policy (GPO) values that NativeBar must honor.
//!
//! - `HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\NoSetTaskbar`

/// What the GPO says about the taskbar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShellPolicy {
    /// True when the "Prevent changes to Taskbar and Start Menu Settings" policy is on.
    pub no_set_taskbar: bool,
}

/// Reads the policy values for the signed-in user (honors NATIVEBAR_SID like the rest of nativebar-common).
pub fn read_shell_policy() -> ShellPolicy {
    let no_set_taskbar = crate::reg::get_dword(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer",
        "NoSetTaskbar",
    )
    .map(|v| v != 0)
    .unwrap_or(false);
    ShellPolicy { no_set_taskbar }
}
