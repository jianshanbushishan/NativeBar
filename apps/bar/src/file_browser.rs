//! File browsing for NativeBarHost's two unelevated children. Never change Windows
//! associations or redirect Explorer's system, recovery or elevation commands.
use std::{
    ffi::OsString, os::windows::{ffi::OsStringExt, io::AsRawHandle},
    path::{Component, Path, PathBuf, Prefix}, process::{Command, Stdio},
    time::Duration,
};
use crate::startup::standalone;
use nativebar_common::{THIS_PC, launch, reg};
use windows_sys::Win32::{
    Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT}, System::Threading::WaitForSingleObject,
    UI::{Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_SHOWNORMAL},
};

pub(crate) fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath}};
    unsafe {
        let s = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = PathBuf::from(OsString::from_wide(s.as_wide()));
        CoTaskMemFree(Some(s.0.cast()));
        path.is_absolute().then_some(path)
    }
}

// Arke's Inno Setup AppId. InstallLocation may point outside the default folder.
const SETUP: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{3593FF9D-559F-4CAF-98F5-21A310C846D4}_is1";
const APP_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths\arke.exe";
const HANDLER: &str = r"HKCU\Software\Classes\CLSID\{8F3B6C21-4E7A-4D2B-9C5E-A1D04F7E3340}\LocalServer32";

fn candidate(path: &Path) -> bool {
    // Only an absolute local executable, never a registry command line or PATH search.
    path.is_absolute() && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("arke.exe"))
        && !path.components().any(|c| c == Component::ParentDir)
}

fn discover(read: impl Fn(&str, &str) -> Option<String>, exists: impl Fn(&Path) -> bool,
    defaults: impl FnOnce() -> Vec<PathBuf>) -> Option<PathBuf>
{
    let valid = |p: &PathBuf| candidate(p) && exists(p);
    let registered = |key: &str| read(key, "").map(|s| PathBuf::from(s.trim().trim_matches('"'))).filter(valid);
    for hive in ["HKCU", "HKLM"] {
        if let Some(p) = read(&format!(r"{hive}\{SETUP}"), "InstallLocation")
            .map(|s| PathBuf::from(s.trim().trim_matches('"')).join("arke.exe")).filter(valid)
        { return Some(p); }
        if let Some(p) = registered(&format!(r"{hive}\{APP_PATH}")) { return Some(p); }
    }
    registered(HANDLER).or_else(|| defaults().into_iter().find(valid))
}

fn arke() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::FOLDERID_LocalAppData;
    discover(reg::get_text, Path::is_file, || {
        let mut paths = Vec::new();
        if let Some(dir) = known_folder(&FOLDERID_LocalAppData) {
            paths.push(dir.join(r"Programs\Arke\arke.exe"));
            paths.push(dir.join(r"Microsoft\WinGet\Links\arke.exe"));
        }
        paths.push(PathBuf::from(launch::program_files_dir()).join(r"Arke\arke.exe"));
        paths
    })
}

#[derive(Debug, PartialEq, Eq)]
enum Destination<'a> { Home, Desktop, Folder(&'a str), RecycleBin }

// A pinned File Explorer link may store a namespace PIDL rather than an exe.
// Match only the root, never descendants such as devices or Control Panel.
pub(crate) fn namespace(name: &str) -> Option<&'static str> {
    let root = name.trim_end_matches('\\');
    let root = root.get(..6).filter(|s| s.eq_ignore_ascii_case("shell:")).map_or(root, |_| &root[6..]);
    if ["::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}",
        "::{679F85CB-0220-4080-B29B-5540CC05AAB6}"].iter().any(|s| root.eq_ignore_ascii_case(s))
    { return Some(THIS_PC); }
    root.eq_ignore_ascii_case("::{645FF040-5081-101B-9F08-00AA002F954E}").then_some("shell:RecycleBinFolder")
}

fn destination<'a>(target: &'a str, explorer: &str, is_dir: impl FnOnce(&Path) -> bool) -> Option<Destination<'a>> {
    if [THIS_PC, "shell:HomeFolder", r"shell:AppsFolder\Microsoft.Windows.Explorer", "explorer.exe", explorer]
        .iter().any(|s| target.eq_ignore_ascii_case(s))
    { return Some(Destination::Home); }
    if target.eq_ignore_ascii_case("shell:Desktop") { return Some(Destination::Desktop); }
    if target.eq_ignore_ascii_case("shell:RecycleBinFolder") { return Some(Destination::RecycleBin); }
    let path = Path::new(target);
    (path.is_absolute() && is_dir(path)).then_some(Destination::Folder(target))
}

fn start(exe: &Path, args: &[&str], api: bool) -> bool {
    let Some(dir) = exe.parent() else { return false };
    let Ok(mut child) = Command::new(exe).args(args).current_dir(dir)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    // A normal launch can become the resident GUI. Only --api is a one-shot
    // client with a result code (Arke allows 20 s to cold-start its server).
    match unsafe { WaitForSingleObject(child.as_raw_handle(), if api { 22_000 } else { 100 }) } {
        WAIT_OBJECT_0 => matches!(child.try_wait(), Ok(Some(status)) if status.success()),
        WAIT_TIMEOUT => !api,
        _ => false,
    }
}

fn system_open(target: &str) -> bool {
    let path = crate::wide(target);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI, lpFile: path.as_ptr(),
        nShow: SW_SHOWNORMAL, ..unsafe { std::mem::zeroed() }
    };
    // A removed file manager can leave a broken default verb behind.
    (unsafe { ShellExecuteExW(&mut info) != 0 })
        || launch::executable_args(Path::new(&launch::system_program("explorer.exe")), &[target])
}

fn prefer_arke(exe: Option<PathBuf>, run: impl FnOnce(&Path) -> bool, fallback: impl FnOnce() -> bool) -> bool {
    exe.as_deref().is_some_and(run) || fallback()
}

/// None leaves documents and unrelated commands to the original launcher.
/// Some(false) has already exhausted the system fallback. Do not try again.
pub(crate) fn open(target: &str, new_window: bool) -> Option<bool> {
    if !standalone() { return None; }
    let target = namespace(target).unwrap_or(target);
    let dest = destination(target, &launch::system_program("explorer.exe"), Path::is_dir)?;
    let fallback = if dest == Destination::Home { THIS_PC } else { target };
    Some(prefer_arke(arke(), |exe| {
        let desktop;
        let arg = match dest {
            Destination::Home => "--home",
            Destination::Folder(path) => path,
            Destination::RecycleBin => "shell:RecycleBinFolder",
            Destination::Desktop => {
                desktop = known_folder(&windows::Win32::UI::Shell::FOLDERID_Desktop);
                let Some(path) = desktop.as_deref().and_then(Path::to_str) else { return false };
                path
            }
        };
        if new_window { start(exe, &["--new-window", arg], false) } else { start(exe, &[arg], false) }
    }, || system_open(fallback)))
}

fn selection(path: &Path) -> Option<(&str, String)> {
    if !path.is_absolute() { return None; }
    let parent = path.parent()?.to_str()?;
    let name = path.file_name()?.to_str()?;
    let request = serde_json::json!({
        "v": 1, "cmd": "open", "path": parent, "select": [name], "new_tab": true
    });
    Some((parent, request.to_string()))
}

/// A cold API client must not hold up normal launches or the Start menu.
pub(crate) fn reveal(path: &str) {
    static REVEAL: crate::shared::StaWorker<String, ()> = crate::shared::StaWorker::new(
        Duration::from_secs(2), || (), |_, path, _| {
            if standalone() && let Some((parent, request)) = selection(Path::new(&path)) {
                prefer_arke(arke(), |exe| start(exe, &["--api", &request], true), || system_open(parent));
            } else {
                nativebar_common::reveal(&path);
            }
        });
    REVEAL.submit(path.to_owned());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovery_uses_custom_install_and_skips_stale_paths() {
        let user = PathBuf::from(r"D:\工具 & Apps\Arke\arke.exe");
        let machine = PathBuf::from(r"C:\Arke\arke.exe");
        let registry = |key: &str, name: &str| {
            if key == format!(r"HKCU\{SETUP}") && name == "InstallLocation" {
                Some(r"D:\工具 & Apps\Arke\".into())
            } else if key == format!(r"HKLM\{APP_PATH}") && name.is_empty() {
                Some(r#""C:\Arke\arke.exe""#.into())
            } else { None }
        };
        assert_eq!(discover(registry, |_| true, || unreachable!()), Some(user.clone()));
        assert_eq!(discover(registry, |p| p == machine, || unreachable!()), Some(machine));
        assert_eq!(discover(|_, _| None, |_| true, || vec![user.clone()]), Some(user));
        assert_eq!(discover(registry, |_| false, Vec::new), None);
    }

    #[test]
    fn only_local_arke_executables_are_candidates() {
        for invalid in ["arke.exe", r"C:arke.exe", r"..\arke.exe", r"C:\A\..\arke.exe",
            r"\\host\share\arke.exe", r"C:\Arke\arke-indexd.exe", r#""C:\arke.exe" --home"#] {
            assert!(!candidate(Path::new(invalid)), "{invalid}");
        }
        assert!(candidate(Path::new(r"C:\Program Files\Arke\ARKE.EXE")));
    }

    #[test]
    fn only_browsing_requests_use_arke() {
        const EXE: &str = r"C:\Windows\explorer.exe";
        for target in [EXE, "EXPLORER.EXE", THIS_PC, r"shell:AppsFolder\Microsoft.Windows.Explorer"] {
            assert_eq!(destination(target, EXE, |_| unreachable!()), Some(Destination::Home));
        }
        assert_eq!(destination("shell:desktop", EXE, |_| unreachable!()), Some(Destination::Desktop));
        assert_eq!(destination("shell:RecycleBinFolder", EXE, |_| unreachable!()), Some(Destination::RecycleBin));
        for dir in [r"D:\", r"D:\我的 文件", r"\\server\share\folder"] {
            assert_eq!(destination(dir, EXE, |_| true), Some(Destination::Folder(dir)));
        }
        for other in ["shell:AppsFolder", "shell:ControlPanelFolder", "ms-settings:display", "https://example.org",
            r"D:\Other\explorer.exe", r"D:\document.txt", r"D:\Editor.exe", "relative"] {
            assert_eq!(destination(other, EXE, |_| false), None);
        }
        // Unit tests run as ordinary processes, even if Studio has selected the next sign-in.
        assert!(!standalone());
        assert_eq!(open(THIS_PC, false), None);
    }

    #[test]
    fn namespace_pins_match_roots_only() {
        let pc = "::{20d04fe0-3aea-1069-a2d8-08002b30309d}";
        assert_eq!(namespace(pc), Some(THIS_PC));
        assert_eq!(namespace(&format!("shell:{pc}")), Some(THIS_PC));
        assert_eq!(namespace(&format!(r"{pc}\phone")), None);
        assert_eq!(namespace("::{645FF040-5081-101B-9F08-00AA002F954E}"), Some("shell:RecycleBinFolder"));
        assert_eq!(namespace("shell:ControlPanelFolder"), None);
    }

    #[test]
    fn missing_or_failed_arke_uses_the_default_once() {
        let installed = || Some(PathBuf::from(r"C:\Arke\arke.exe"));
        assert!(prefer_arke(None, |_| unreachable!(), || true));
        assert!(prefer_arke(installed(), |_| true, || unreachable!()));
        let mut calls = 0;
        assert!(prefer_arke(installed(), |_| false, || { calls += 1; true }));
        assert_eq!(calls, 1);
        assert!(!prefer_arke(installed(), |_| false, || false));
    }

    #[test]
    fn selection_uses_the_parent_and_one_literal_item_name() {
        let (parent, request) = selection(Path::new(r"D:\我的 文件\a & b, 1.lnk")).unwrap();
        assert_eq!(parent, r"D:\我的 文件");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&request).unwrap(), serde_json::json!({
            "v": 1, "cmd": "open", "path": parent, "select": ["a & b, 1.lnk"], "new_tab": true
        }));
        assert!(selection(Path::new(r"D:\")).is_none());
        assert!(selection(Path::new("shell:Desktop")).is_none());
    }
}
