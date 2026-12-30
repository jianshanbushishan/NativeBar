//! Shared WinRust installation paths, hashing, and recovery-operation metadata (`%ProgramFiles%\WinRust`).
use std::path::PathBuf;

mod operation;
pub use operation::{Operation, recovery_pending, PENDING, DONE};

/// Lowercase hex SHA-256 digest (used for local backup integrity checks and offline payload comparison).
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// `%ProgramFiles%\WinRust`, where the installed `WinRust.exe` lives.
pub fn home() -> PathBuf {
    PathBuf::from(crate::launch::program_files_dir()).join("WinRust")
}

/// `%ProgramFiles%\WinRust\WinRust.exe`.
pub fn self_exe() -> PathBuf {
    home().join("WinRust.exe")
}

/// Returns the executable paths belonging to a component id under `%ProgramFiles%`.
pub fn component_exe_paths(id: &str) -> Vec<PathBuf> {
    let pf = PathBuf::from(crate::launch::program_files_dir());
    match id {
        "topbar" => vec![pf.join(r"topbar\topbar.exe"), pf.join(r"topbar\reshell.exe")],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topbar_component_tracks_topbar_and_reshell() {
        let pf = PathBuf::from(crate::launch::program_files_dir());
        assert_eq!(
            component_exe_paths("topbar"),
            vec![pf.join(r"topbar\topbar.exe"), pf.join(r"topbar\reshell.exe")]
        );
    }
}
