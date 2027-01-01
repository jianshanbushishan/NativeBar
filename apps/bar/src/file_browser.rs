//! File browsing for NativeBarHost's two unelevated children. Never change Windows
//! associations or redirect Explorer's system, recovery or elevation commands.
use std::{
    ffi::OsString, os::windows::{ffi::OsStringExt, io::AsRawHandle},
    io::Read, sync::{Arc, Mutex, atomic::Ordering::Relaxed},
    path::{Component, Path, PathBuf, Prefix}, process::{Command, Stdio},
    time::Duration,
};
use crate::startup::standalone;
use nativebar_common::{THIS_PC, launch, reg};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::{
    Foundation::{HWND, WAIT_OBJECT_0, WAIT_TIMEOUT}, System::Threading::WaitForSingleObject,
    UI::{Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::{FindWindowW, PostMessageW, SW_SHOWNORMAL, WM_APP}},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum Manager { #[default] Auto, Arke, System, Custom }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum Home { #[default] Default, ThisPc, Desktop, Downloads }

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Preferences {
    pub manager: Manager,
    pub home: Home,
    pub new_window: bool,
    pub custom: String,
}

// A machine-specific executable path is never imported from roaming profiles.
fn prefs_path() -> Option<PathBuf> {
    known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)
        .map(|p| p.join(r"NativeBar\file-browser.json"))
}

const MAX_PREFS: u64 = 32 * 1024;

pub(crate) fn preferences() -> Preferences {
    let read = || {
        let mut buf = Vec::new();
        std::fs::File::open(prefs_path()?).ok()?.take(MAX_PREFS + 1).read_to_end(&mut buf).ok()?;
        if buf.len() as u64 > MAX_PREFS { return None; }
        serde_json::from_slice(&buf).ok()
    };
    read().unwrap_or_default()
}

pub(crate) fn save(prefs: &Preferences) -> Result<(), String> {
    if nativebar_common::proc::elevated() || nativebar_common::ipc::sandbox_config_root().is_some()
        || launch::args().any(|s| matches!(s.as_str(), "--preview" | "--sandbox")) {
        return Err(t!("Use the installed app without elevation.", "请使用普通权限的安装版。").into());
    }
    let _guard = RESOLVE.lock().unwrap();
    let resolved = resolve(prefs);
    if prefs.manager == Manager::Custom && resolved.is_none() {
        return Err(t!("Choose a local .exe file without arguments.", "请选择本机的 .exe 文件，不要附加参数。").into());
    }
    let failed = || t!("Could not save file manager settings.", "无法保存文件管理器设置。").to_string();
    let path = prefs_path().ok_or_else(failed)?;
    let bytes = serde_json::to_vec(prefs).map_err(|_| failed())?;
    if bytes.len() as u64 > MAX_PREFS { return Err(failed()); }
    launch::as_standard_user(|| nativebar_common::style::write_atomic_bytes(&path, &bytes))
        .ok_or_else(failed)?.map_err(|_| failed())?;
    publish(resolved);
    Ok(())
}

fn local_executable(path: &Path) -> bool {
    path.is_absolute() && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
        && path.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe"))
        && !path.components().any(|c| c == Component::ParentDir)
        && path.to_str().is_some_and(|s| !s[2..].contains([':', '"', '\0', '\r', '\n', '*', '?']))
}

fn local_file(path: &Path) -> Option<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let fixed = |p: &Path| {
        if !local_executable(p) { return false; }
        let root = crate::wide(&p.to_string_lossy()[..3].replace('/', r"\"));
        unsafe { GetDriveTypeW(root.as_ptr()) == 3 } // DRIVE_FIXED
    };
    if !fixed(path) || !path.is_file() { return None; }
    let resolved = path.canonicalize().ok()?;
    let text = resolved.to_str()?;
    let plain = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text));
    fixed(&plain).then_some(plain)
}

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
    local_executable(path)
        && path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("arke.exe"))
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
    discover(reg::get_text, |path| local_file(path).is_some(), || {
        let mut paths = Vec::new();
        if let Some(dir) = known_folder(&FOLDERID_LocalAppData) {
            paths.push(dir.join(r"Programs\Arke\arke.exe"));
            paths.push(dir.join(r"Microsoft\WinGet\Links\arke.exe"));
        }
        paths.push(PathBuf::from(launch::program_files_dir()).join(r"Arke\arke.exe"));
        paths
    })
}

/// Both spellings matter for WinGet aliases. Window paths use the resolved
/// target while the user's own pin can name the original link.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Browser {
    exe: PathBuf,
    key: String,
    alias: String,
    arke: bool,
}

impl Browser {
    pub(crate) fn matches(&self, lower: &str) -> bool { lower == self.key || lower == self.alias }

    /// A dedicated pin always wins. Otherwise use the plain Explorer launcher
    /// whose clicks are redirected here. Do not claim a folder-specific pin.
    pub(crate) fn pin(&self, pins: &[crate::Pin], explorer: &str) -> Option<usize> {
        if let Some(i) = pins.iter().position(|p| p.args.is_empty() && self.matches(&p.target)) { return Some(i); }
        pins.iter().position(|p| p.args.is_empty() && (p.target == explorer ||
            (p.target.is_empty() && p.aumid == "microsoft.windows.explorer") || p.target.eq_ignore_ascii_case(THIS_PC)))
    }
}

// Worker-only serialization for discovery vs Studio writes. UI readers only
// take the separate short-lived cache lock, never a lock held during IO.
static RESOLVE: Mutex<()> = Mutex::new(());
static BROWSER: Mutex<Option<Arc<Browser>>> = Mutex::new(None);

pub(crate) fn cached() -> Option<Arc<Browser>> {
    if !standalone() { return None; }
    BROWSER.lock().unwrap().clone()
}

fn resolve(prefs: &Preferences) -> Option<Arc<Browser>> {
    let path = match prefs.manager {
        Manager::System => return None,
        Manager::Custom => PathBuf::from(&prefs.custom),
        Manager::Auto | Manager::Arke => arke()?,
    };
    let exe = local_file(&path)?;
    let key = exe.to_str()?.to_lowercase();
    let alias = path.to_str()?.replace('/', r"\").to_lowercase();
    Some(Arc::new(Browser { exe, key, alias, arke: prefs.manager != Manager::Custom }))
}

fn publish(browser: Option<Arc<Browser>>) {
    if !standalone() || crate::BAR.load(Relaxed) == 0 { return; }
    let mut cache = BROWSER.lock().unwrap();
    if *cache == browser { return; }
    *cache = browser;
    drop(cache);
    signal(REBUILD);
}

/// The desktop and taskbar have separate address spaces. Read the atomic
/// snapshot on their respective shell workers for every browsing request.
pub(crate) fn current() -> (Preferences, Option<Arc<Browser>>) {
    let _guard = RESOLVE.lock().unwrap();
    let prefs = preferences();
    let browser = resolve(&prefs);
    publish(browser.clone());
    (prefs, browser)
}

pub(crate) fn init() {
    if standalone() { crate::shared::spawn(|| { current(); }); }
}

pub(crate) const MESSAGE: u32 = WM_APP + 193;
const REBUILD: usize = 1;
const FALLBACK: usize = 2;
const FAILED: usize = 3;
const NO_SELECTION: usize = 4;
const TERMINAL_FAILED: usize = 5;

// Only fixed event IDs cross the desktop/bar boundary. No path, command or
// pointer is accepted by the receiving window.
fn signal(event: usize) {
    unsafe {
        let mut bar = crate::BAR.load(Relaxed) as HWND;
        if bar.is_null() { bar = FindWindowW(windows_sys::w!("NativeBar"), std::ptr::null()); }
        if !bar.is_null() { PostMessageW(bar, MESSAGE, event, 0); }
    }
}

pub(crate) unsafe fn on_message(hwnd: HWND, event: usize) {
    let message = match event {
        REBUILD => {
            crate::refresh_buttons();
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
            crate::second::invalidate();
            return;
        }
        FALLBACK => t!("File manager unavailable. Used the system default.", "文件管理器不可用，已改用系统默认程序。"),
        FAILED => t!("Could not open the folder.", "无法打开文件夹。"),
        NO_SELECTION => t!("Opened the folder without selecting the item.", "已打开文件夹，未能选中该项目。"),
        TERMINAL_FAILED => t!("Could not open a terminal here.", "无法在此处打开终端。"),
        _ => return,
    };
    crate::notif::push_balloon(crate::notif::BalloonSource::FileBrowser, Some(crate::notif::Note {
        id: 0, aumid: String::new(), app: t!("File manager", "文件管理器").into(), text: message.into(),
    }));
}

/// Called on the desktop worker. Never interpolate a folder into shell code
/// or Terminal's own command grammar, including names containing semicolons.
pub(crate) fn terminal_at(path: &Path) -> bool {
    if !standalone() || !path.is_absolute() { return false; }
    let wt = PathBuf::from(crate::launch::terminal_target());
    if wt.file_name().is_some_and(|n| n.eq_ignore_ascii_case("wt.exe")) {
        nativebar_common::shell_mode::request_runtime();
        if Command::new(wt).current_dir(path).args(["-d", "."]).spawn().is_ok() { return true; }
    }
    if Command::new(launch::system_program("powershell")).current_dir(path).arg("-NoLogo")
        .env("PSModulePath", launch::system_modules()).spawn().is_ok() { return true; }
    signal(TERMINAL_FAILED);
    false
}

#[derive(Debug, PartialEq, Eq)]
enum Destination<'a> { Home, ThisPc, Desktop, Profile, Folder(&'a str), RecycleBin }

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
    // The desktop's explicit This PC icon must ignore the Win+E start folder.
    if target.eq_ignore_ascii_case("shell:ThisPCFolder") { return Some(Destination::ThisPc); }
    if target.eq_ignore_ascii_case("shell:Desktop") { return Some(Destination::Desktop); }
    if target.eq_ignore_ascii_case("shell:UsersFilesFolder") { return Some(Destination::Profile); }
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

fn route(manager: Manager, browser: Option<&Browser>, run: impl FnOnce(&Browser) -> bool,
    fallback: impl FnOnce() -> bool, notify: impl FnOnce(usize)) -> bool {
    if browser.is_some_and(run) { return true; }
    let ok = fallback();
    if !ok { notify(FAILED); }
    else if browser.is_some() || matches!(manager, Manager::Custom | Manager::Arke) { notify(FALLBACK); }
    ok
}

fn location(dest: Destination<'_>, home: Home) -> Option<String> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Downloads, FOLDERID_Profile};
    let id = match dest {
        Destination::Home => match home {
            Home::Default | Home::ThisPc => return Some(THIS_PC.into()),
            Home::Downloads => &FOLDERID_Downloads,
            Home::Desktop => &FOLDERID_Desktop,
        },
        Destination::Desktop => &FOLDERID_Desktop,
        Destination::ThisPc => return Some(THIS_PC.into()),
        Destination::Profile => &FOLDERID_Profile,
        Destination::Folder(path) => return Some(path.into()),
        Destination::RecycleBin => return Some("shell:RecycleBinFolder".into()),
    };
    known_folder(id)?.into_os_string().into_string().ok()
}

fn browser_args(path: &str, arke: bool, home: Home, new_window: bool) -> Option<Vec<&str>> {
    if !arke {
        // Custom executables accept an optional single directory. Virtual
        // folders stay with Windows, never pass shell verbs or Arke flags.
        if path == THIS_PC && home == Home::Default { return Some(Vec::new()); }
        return Path::new(path).is_absolute().then_some(vec![path]);
    }
    let arg = if path == THIS_PC && home == Home::Default { "--home" } else { path };
    Some(if new_window { vec!["--new-window", arg] } else { vec![arg] })
}

/// None leaves documents and unrelated commands to the original launcher.
/// Some(false) has already exhausted the system fallback. Do not try again.
pub(crate) fn open(target: &str, new_window: bool) -> Option<bool> {
    if !standalone() { return None; }
    let target = namespace(target).unwrap_or(target);
    let dest = if new_window && cached().is_some_and(|b| b.matches(&target.to_lowercase())) {
        Destination::Home
    } else { destination(target, &launch::system_program("explorer.exe"), Path::is_dir)? };
    let (prefs, browser) = current();
    let home = if dest == Destination::ThisPc { Home::ThisPc } else { prefs.home };
    let fallback = if matches!(dest, Destination::Home | Destination::ThisPc) { THIS_PC } else { target };
    let path = location(dest, home);
    let path = path.as_deref().unwrap_or(fallback);
    let args = browser_args(path, prefs.manager != Manager::Custom, home, new_window || prefs.new_window);
    let Some(args) = args else {
        return Some(route(Manager::System, None, |_| false, || system_open(path), signal));
    };
    Some(route(prefs.manager, browser.as_deref(), |browser| {
        start(&browser.exe, &args, false)
    }, || system_open(path), signal))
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
                let (prefs, browser) = current();
                let select = browser.as_ref().is_some_and(|b| b.arke);
                route(prefs.manager, browser.as_deref(), |browser| {
                    if browser.arke { start(&browser.exe, &["--api", &request], true) }
                    else { start(&browser.exe, &[parent], false) }
                }, || system_open(parent), |event| {
                    signal(if select && event == FALLBACK { NO_SELECTION } else { event });
                });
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
        let b = example_browser();
        assert!(route(Manager::Auto, None, |_| unreachable!(), || true, |_| unreachable!()));
        assert!(route(Manager::Arke, None, |_| unreachable!(), || true, |e| assert_eq!(e, FALLBACK)));
        assert!(route(Manager::Arke, Some(&b), |_| true, || unreachable!(), |_| unreachable!()));
        let mut calls = 0;
        assert!(route(Manager::Custom, Some(&b), |_| false, || { calls += 1; true }, |e| assert_eq!(e, FALLBACK)));
        assert_eq!(calls, 1);
        assert!(!route(Manager::Auto, Some(&b), |_| false, || false, |e| assert_eq!(e, FAILED)));
    }

    fn example_browser() -> Browser {
        let path = r"c:\arke\arke.exe";
        Browser { exe: path.into(), key: path.into(), alias: r"c:\links\arke.exe".into(), arke: true }
    }

    #[test]
    fn redirected_windows_keep_their_own_pin_then_use_a_plain_explorer_pin() {
        let browser = example_browser();
        let explorer = r"c:\windows\explorer.exe";
        let pin = |target: &str, args: &str| crate::Pin { lnk: vec![], target: target.into(), args: args.into(),
            aumid: String::new(), revision: 1 };
        let mut pins = vec![pin(explorer, "/select,File"), pin(r"d:\portable\arke.exe", "")];
        assert_eq!(browser.pin(&pins, explorer), None);
        pins.push(pin(explorer, ""));
        assert_eq!(browser.pin(&pins, explorer), Some(2));
        pins.push(pin(&browser.alias, ""));
        assert_eq!(browser.pin(&pins, explorer), Some(3));
        assert!(browser.matches(&browser.key));
        assert!(!browser.matches(&pins[1].target));
        let mut folder = pin(r"d:\docs", "");
        folder.aumid = "microsoft.windows.explorer".into();
        assert_eq!(browser.pin(&[folder, pin(&browser.alias, "D:\\Docs")], explorer), None);
    }

    #[test]
    fn only_arke_receives_special_flags_and_custom_programs_get_literal_folders() {
        let path = r"D:\项目 & Files\Example, a";
        assert_eq!(browser_args(THIS_PC, true, Home::Default, true), Some(vec!["--new-window", "--home"]));
        assert_eq!(browser_args(THIS_PC, true, Home::ThisPc, false), Some(vec![THIS_PC]));
        assert_eq!(browser_args(THIS_PC, false, Home::Default, true), Some(vec![]));
        assert_eq!(browser_args(path, false, Home::Desktop, true), Some(vec![path]));
        assert_eq!(browser_args(path, true, Home::Downloads, true), Some(vec!["--new-window", path]));
        assert_eq!(browser_args("shell:RecycleBinFolder", false, Home::Desktop, false), None);
        assert_eq!(destination("shell:UsersFilesFolder", "", |_| unreachable!()), Some(Destination::Profile));
        assert_eq!(destination("shell:ThisPCFolder", "", |_| unreachable!()), Some(Destination::ThisPc));
        assert_eq!(location(Destination::ThisPc, Home::Downloads).as_deref(), Some(THIS_PC));
    }

    #[test]
    fn saved_preferences_are_data_not_a_command_line() {
        let prefs = Preferences { manager: Manager::Custom, home: Home::Downloads,
            new_window: true, custom: r"C:\我的 程序\Files.exe".into() };
        let json = serde_json::to_vec(&prefs).unwrap();
        assert_eq!(serde_json::from_slice::<Preferences>(&json).unwrap(), prefs);
        assert_eq!(serde_json::from_str::<Preferences>("{}").unwrap(), Preferences::default());
        assert!(serde_json::from_str::<Preferences>(r#"{"args":"--install"}"#).is_err());
        assert!(local_executable(Path::new(&prefs.custom)));
        for bad in [r"C:\Files.exe --open", r#"C:\Apps\"foo.exe" --bar.exe"#, r"C:\file:other.exe",
            r"C:\apps\..\tool.exe", r"\\host\share\tool.exe", "app.exe", r"C:\file.cmd"] {
            assert!(!local_executable(Path::new(bad)), "{bad}");
        }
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
