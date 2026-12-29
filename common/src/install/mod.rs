//! Shared WinRust installation paths and metadata (`%ProgramFiles%\WinRust`, `version.txt`, and HKLM Uninstall metadata).
//! Local offline build: all remote update checks and auto-update scheduling have been removed.
use crate::t;
use std::{
    fs,
    path::{Path, PathBuf},
};

mod operation;
pub use operation::{Operation, recovery_pending, PENDING, DONE};
mod stale;
mod updates;

pub use stale::{
    CompState, component_exe_paths, component_statuses, is_running_stale, matches_exe_or_old,
    restart_all_stale_components, restart_stale_component, running_exe_snapshot, stale_components,
};
pub use updates::{is_fullscreen_or_busy, parse_ver};

/// Lowercase hex SHA-256 digest (used for local backup integrity checks and offline payload comparison).
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// The "Installed apps" entry in HKLM: WinRust can be removed from Windows Settings even when the installer exe is gone (#178).
pub const ARP_KEY: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\WinRust";

/// `%ProgramFiles%\WinRust`, where the installed `WinRust.exe` and its version marker live.
pub fn home() -> PathBuf {
    PathBuf::from(crate::launch::program_files_dir()).join("WinRust")
}

/// `%ProgramFiles%\WinRust\WinRust.exe`.
pub fn self_exe() -> PathBuf {
    home().join("WinRust.exe")
}

/// `%ProgramFiles%\WinRust\version.txt`.
pub fn version_file() -> PathBuf {
    home().join("version.txt")
}

fn installed_version_in(home_dir: &Path, arp_display_version: Option<&str>) -> Option<String> {
    let ver_txt = fs::read_to_string(home_dir.join("version.txt")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let plug_txt = fs::read_to_string(home_dir.join("plugins.txt")).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let (Some(v), Some(p)) = (&ver_txt, &plug_txt) {
        if let (Some(vv), Some(pv)) = (parse_ver(v), parse_ver(p)) {
            if pv < vv {
                return Some(p.clone());
            }
        }
    }
    if let Some(v) = ver_txt {
        return Some(v);
    }
    let v = arp_display_version?.trim();
    if v.is_empty() {
        return None;
    }
    Some(if v.starts_with('v') { v.to_string() } else { format!("v{v}") })
}

/// The installed WinRust version: `version.txt` first, falling back to the HKLM Uninstall `DisplayVersion` value.
pub fn installed_version() -> Option<String> {
    let arp = crate::reg::get_text(ARP_KEY, "DisplayVersion");
    installed_version_in(&home(), arp.as_deref())
}

/// Localized display label for a kept component id.
pub fn component_label(id: &str) -> &'static str {
    match id {
        "topbar" => t!("Панель задач (topbar)", "Taskbar (topbar)", ar: "شريط المهام (topbar)", ja: "タスクバー (topbar)", pt: "Barra de tarefas (topbar)", zh: "任务栏 (topbar)", es: "Barra de tareas (topbar)", de: "Taskleiste (topbar)", fr: "Barre des tâches (topbar)", tr: "Görev çubuğu (topbar)", tw: "工作列 (topbar)", ko: "작업 표시줄 (topbar)", uk: "Панель завдань (topbar)", pl: "Pasek zadań (topbar)"),
        _ => "WinRust",
    }
}

/// Returns `(id, localized label)` for every WinRust component currently installed under `pf` (`%ProgramFiles%`).
pub fn installed_components_in(pf: &Path) -> Vec<(&'static str, &'static str)> {
    let checks: &[(&str, &str)] = &[("topbar", r"topbar\topbar.exe")];
    checks
        .iter()
        .filter(|(_, rel)| pf.join(rel).is_file())
        .map(|(id, _)| (*id, component_label(id)))
        .collect()
}

/// Returns `(id, label)` for every WinRust component currently installed under `%ProgramFiles%`.
pub fn installed_components() -> Vec<(&'static str, &'static str)> {
    let pf = PathBuf::from(crate::launch::program_files_dir());
    installed_components_in(&pf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_version_prefers_marker_and_prefixes_arp_fallback() {
        let dir = std::env::temp_dir().join(format!("winrust-install-meta-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        assert_eq!(installed_version_in(&dir, None), None);
        assert_eq!(installed_version_in(&dir, Some("  ")), None);
        assert_eq!(installed_version_in(&dir, Some("0.8.7")).as_deref(), Some("v0.8.7"));
        assert_eq!(installed_version_in(&dir, Some("v0.8.7")).as_deref(), Some("v0.8.7"));

        fs::write(dir.join("version.txt"), " v0.8.8\r\n").unwrap();
        assert_eq!(installed_version_in(&dir, Some("0.8.7")).as_deref(), Some("v0.8.8"));

        fs::write(dir.join("plugins.txt"), "v0.8.7\r\n").unwrap();
        assert_eq!(installed_version_in(&dir, Some("0.8.8")).as_deref(), Some("v0.8.7"));
        fs::write(dir.join("plugins.txt"), "v0.8.8\r\n").unwrap();
        assert_eq!(installed_version_in(&dir, Some("0.8.8")).as_deref(), Some("v0.8.8"));
        let _ = fs::remove_file(dir.join("plugins.txt"));

        fs::write(dir.join("version.txt"), "   \n").unwrap();
        assert_eq!(installed_version_in(&dir, Some("0.8.7")).as_deref(), Some("v0.8.7"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn installed_components_matches_real_program_files_layout() {
        let dir = std::env::temp_dir().join(format!("winrust-components-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let p = dir.join(r"topbar\topbar.exe");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, b"").unwrap();
        let ids: Vec<&str> = installed_components_in(&dir).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids, vec!["topbar"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn running_stale_detects_old_image_and_older_start_time() {
        assert!(is_running_stale(r"c:\program files\topbar\topbar.exe.old", r"c:\program files\topbar\topbar.exe", None, None));
        assert!(is_running_stale(r"c:\program files\topbar\topbar.exe.old123", r"c:\program files\topbar\topbar.exe", None, None));
        assert!(is_running_stale(r"c:\program files\topbar\topbar.exe", r"c:\program files\topbar\topbar.exe", Some(100), Some(20_000_000)));
        assert!(!is_running_stale(r"c:\program files\topbar\topbar.exe", r"c:\program files\topbar\topbar.exe", Some(20_000_000), Some(100)));
        assert!(!is_running_stale(r"c:\other\topbar.exe", r"c:\program files\topbar\topbar.exe", Some(100), Some(20_000_000)));
    }

    #[test]
    fn parse_ver_accepts_only_strict_numeric_versions() {
        assert_eq!(parse_ver("v0.8.9"), Some(vec![0, 8, 9]));
        assert_eq!(parse_ver("V1.2.3"), Some(vec![1, 2, 3]));
        assert_eq!(parse_ver("0.9.0"), Some(vec![0, 9, 0]));
        assert_eq!(parse_ver("1.2.3.4"), Some(vec![1, 2, 3, 4]));
        for bad in ["", "v", "V", "vv0.8.9", " v0.8.9", "v0.8.9 ", "v0.8.9\0", "v9.9.9 --lang=en", "+0.8.9", "-0.8.9", "0..9", "v0.8.9-rc1"] {
            assert_eq!(parse_ver(bad), None, "expected None for {bad:?}");
        }
    }
}
