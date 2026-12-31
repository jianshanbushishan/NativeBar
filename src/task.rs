//! Installation policy for the NativeBar logon task.
pub use nativebar_common::task::{Task, When, delete, launches, run};
use nativebar_common::task::{BarMode, bar_mode};
use std::path::Path;

fn preserve_admin(previous: Option<BarMode>) -> bool {
    previous == Some(BarMode::Administrator)
}

pub fn register_bar(exe: &Path, sid: &str) -> Result<(), String> {
    let highest = preserve_admin(bar_mode(exe, sid));
    Task { name: "NativeBar", exe, args: "", user: Some(sid), highest, when: When::Logon }.register()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installation_and_legacy_updates_use_standard_privileges_by_default() {
        assert!(!preserve_admin(None));
        assert!(!preserve_admin(Some(BarMode::LegacyHighest)));
        assert!(!preserve_admin(Some(BarMode::Standard)));
        assert!(preserve_admin(Some(BarMode::Administrator)));
    }
}
