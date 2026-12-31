//! Shared NativeBar installation paths, hashing, and recovery-operation metadata (`%ProgramFiles%\NativeBar`).
use std::path::PathBuf;

mod operation;
pub use operation::{Operation, recovery_pending, PENDING, DONE};

/// Lowercase hex SHA-256 digest (used for local backup integrity checks and offline payload comparison).
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// `%ProgramFiles%\NativeBar`, where the installed `NativeBar-Admin.exe` lives.
pub fn home() -> PathBuf {
    PathBuf::from(crate::launch::program_files_dir()).join("NativeBar")
}

/// `%ProgramFiles%\NativeBar\NativeBar-Admin.exe`.
pub fn self_exe() -> PathBuf {
    home().join("NativeBar-Admin.exe")
}

/// Returns the executable paths belonging to a component id under `%ProgramFiles%`.
pub fn component_exe_paths(id: &str) -> Vec<PathBuf> {
    let pf = PathBuf::from(crate::launch::program_files_dir());
    match id {
        "nativebar" => vec![pf.join(r"NativeBar\NativeBar.exe"), pf.join(r"NativeBar\NativeBarHost.exe")],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nativebar_component_tracks_bar_and_host() {
        let pf = PathBuf::from(crate::launch::program_files_dir());
        assert_eq!(
            component_exe_paths("nativebar"),
            vec![pf.join(r"NativeBar\NativeBar.exe"), pf.join(r"NativeBar\NativeBarHost.exe")]
        );
    }
}
