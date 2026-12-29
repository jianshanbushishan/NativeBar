//! Installation policy for the Topbar logon task.
pub use winrust_common::task::{Task, When, delete, launches, run};
use winrust_common::task::{TopbarMode, topbar_mode};
use std::path::Path;

fn preserve_admin(previous: Option<TopbarMode>) -> bool {
    previous == Some(TopbarMode::Administrator)
}

pub fn register_topbar(exe: &Path, sid: &str) -> Result<(), String> {
    let highest = preserve_admin(topbar_mode(exe, sid));
    Task { name: "topbar", exe, args: "", user: Some(sid), highest, when: When::Logon }.register()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installation_and_legacy_updates_use_standard_privileges_by_default() {
        assert!(!preserve_admin(None));
        assert!(!preserve_admin(Some(TopbarMode::LegacyHighest)));
        assert!(!preserve_admin(Some(TopbarMode::Standard)));
        assert!(preserve_admin(Some(TopbarMode::Administrator)));
    }
}
