//! Installed apps as Windows' own Start lists them: the shell's Apps folder, AUMID lookup,
//! Store app activation, and uninstalled-target detection.
//! Reading the Apps folder and activating Store apps require the `apps` feature (COM via `windows`).

/// "Uninstall Foo", "Foo - Uninstall": the entry that removes a program, by its lower-case name. An app such as
/// "Revo Uninstaller" is no such entry.
pub fn is_uninstall_entry(lower: &str) -> bool {
    lower.split(|c: char| !c.is_alphanumeric()).any(|word| word == "uninstall")
}

#[cfg(feature = "apps")]
mod shell;
#[cfg(feature = "apps")]
pub use shell::{activate, apps_folder, proc_aumid, program_path};

mod gone;
pub use gone::is_gone;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstaller_apps_are_apps() {
        assert!(["uninstall tool", "tool - uninstall", "uninstall", "tool (uninstall)"].iter().all(|n| is_uninstall_entry(n)));
        assert!(["revo uninstaller", "iobit uninstaller 14", "bulk crap uninstaller"].iter().all(|n| !is_uninstall_entry(n)));
    }
}
