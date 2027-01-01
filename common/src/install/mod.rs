//! Shared NativeBar installation paths, hashing, and recovery-operation metadata.
use std::path::{Path, PathBuf};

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

/// Resolve the current account's local install directory independently of the environment.
pub fn user_dir() -> Option<PathBuf> {
    use windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData;
    let dir = PathBuf::from(crate::launch::known_folder_opt(&FOLDERID_LocalAppData)?).join(r"Programs\NativeBar");
    (dir.is_absolute() && !dir.to_str()?.starts_with(r"\\")).then_some(dir)
}

/// The running program belongs to a complete per-user installation outside an update.
pub fn installed(dir: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let plain = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0);
    let Ok(me) = std::env::current_exe() else { return false };
    let pair = [dir.join("NativeBar.exe"), dir.join("NativeBarHost.exe")];
    let marker = dir.join(".nativebar-user");
    pair.iter().any(|p| p.as_os_str().eq_ignore_ascii_case(me.as_os_str()))
        && dir.ancestors().take(3).all(plain)
        && pair.iter().all(|p| p.is_file() && plain(p))
        && plain(&marker) && marker.metadata().is_ok_and(|m| m.is_file() && m.len() == 17)
        && std::fs::read(marker).is_ok_and(|b| b == b"NativeBar-user-v1")
        && [PENDING, DONE, Operation::STAGE, Operation::PREPARING, ".pending.json"]
            .iter().all(|n| matches!(dir.join(n).try_exists(), Ok(false)))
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
