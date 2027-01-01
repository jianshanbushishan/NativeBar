//! topbar flyouts: "Uninstall" in the right-click menu of Start's Store apps (#1898).
//! Packages are listed and removed the way `purge` does it, by PowerShell: only its `NonRemovable` tells which ones
//! Windows keeps. For the current user only, always on a worker.

use super::*;

static REMOVABLE: Mutex<Vec<String>> = Mutex::new(Vec::new()); // package families the user may remove, in lower case
static LISTED: Mutex<Vec<String>> = Mutex::new(Vec::new()); // the families Start listed when REMOVABLE was last read
static GONE: Mutex<Vec<String>> = Mutex::new(Vec::new()); // removed here: the Apps folder may list them a little longer

/// The package family (lower case) of a Start entry, None for anything but a packaged app. Its letters are checked: the pin
/// list is a file any program can write, and the family goes into a command.
fn family_of(path: &str) -> Option<String> {
    let (family, _) = path.strip_prefix(r"shell:AppsFolder\")?.split_once('!')?;
    let plain = family.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    (plain && family.contains('_')).then(|| family.to_lowercase())
}

/// The families that may go, from `family|IsFramework|NonRemovable|SignatureKind` lines. The Store stays too: without it
/// nothing brings an app back.
fn parse(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| match l.trim().split('|').collect::<Vec<_>>()[..] {
            [family, "False", fixed, kind] if fixed != "True" && kind != "System" => Some(family.to_lowercase()),
            _ => None,
        })
        .filter(|f| !f.starts_with("microsoft.windowsstore_"))
        .collect()
}

/// What the question calls the app `id`: its name, then the other apps of the same package, which go with it.
/// `names`: by app id in lower case.
fn names_of(names: &HashMap<String, String>, id: &str) -> Vec<String> {
    let id = id.to_lowercase();
    let family = id.split_once('!').map_or("", |x| x.0);
    let mut rest: Vec<String> = names.iter().filter(|(k, _)| **k != id && k.split_once('!').is_some_and(|x| x.0 == family)).map(|(_, n)| n.clone()).collect();
    rest.sort();
    let mut v = vec![names.get(&id).cloned().unwrap_or_else(|| family.to_string())];
    v.extend(rest);
    v
}

/// Runs `script` in a hidden Windows PowerShell: what it wrote, or Windows' reason for the failure.
fn powershell(script: &str) -> Result<String, String> {
    const BELOW_NORMAL: u32 = 0x4000;
    let script = format!("$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new(); try {{ {script} }} catch {{ $_.Exception.Message; exit 1 }}");
    let out = Command::new(nativebar_common::launch::system_program("powershell.exe")).args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .env("PSModulePath", nativebar_common::launch::system_modules())
        .creation_flags(NO_WINDOW | BELOW_NORMAL).output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() { Ok(text) } else if text.is_empty() { Err(out.status.to_string()) } else { Err(text) }
}

/// After Start's list was read: which of its packages may be removed, asked again only when other packages are listed.
pub(super) fn refresh(apps: &[AppEntry]) {
    static TURN: Mutex<()> = Mutex::new(()); // one at a time, so an older answer never replaces a newer one
    let mut now: Vec<String> = apps.iter().filter_map(|a| family_of(&a.path_str)).collect();
    now.sort_unstable();
    now.dedup();
    if std::mem::replace(&mut *LISTED.lock().unwrap(), now.clone()) == now {
        return;
    }
    crate::shared::spawn(|| {
        let _turn = TURN.lock().unwrap();
        match powershell(r#"Get-AppxPackage | ForEach-Object { "$($_.PackageFamilyName)|$($_.IsFramework)|$($_.NonRemovable)|$($_.SignatureKind)" }"#) {
            Ok(out) => {
                *REMOVABLE.lock().unwrap() = parse(&out);
                let hw = start_hwnd();
                if !hw.is_null() { unsafe { PostMessageW(hw, WM_APP_APPS, CATALOG_READY, 0); } }
            }
            Err(_) => LISTED.lock().unwrap().clear(), // asked again with the next list
        }
    });
}

/// Whether the menu of the Start entry `path` offers to uninstall it.
pub(super) fn removable(path: &str) -> bool {
    family_of(path).is_some_and(|f| REMOVABLE.lock().unwrap().contains(&f))
}

/// The Apps folder item `id` belongs to a package removed here and not installed again since.
pub(super) fn gone(id: &str) -> bool {
    let family = id.split_once('!').map_or("", |x| x.0).to_lowercase();
    GONE.lock().unwrap().contains(&family) && unsafe { crate::package_dir(&family) }.is_none()
}

pub(super) fn label() -> &'static str {
    t!("Uninstall", "卸载")
}

/// Asks first (Cancel has the focus), then removes the package of `path` for this user in the background.
pub(super) unsafe fn ask(path: &str) {
    let Some(family) = family_of(path) else { return };
    let id = path.strip_prefix(r"shell:AppsFolder\").unwrap_or(path);
    let name = APP_NAMES.lock().unwrap().as_ref().map_or_else(|| vec![family.clone()], |ids| names_of(ids, id)).join(", ");
    let question = tf!("Uninstall \"{}\"?\nThe app and its data will be removed for your account.", "要卸载“{}”吗？\n将从你的帐户中删除该应用及其数据。", name);
    if !crate::confirm("\u{E74D}", question, label(), true) {
        return;
    }
    let called = name.clone();
    let started = crate::shared::spawn(move || match powershell(&format!("Get-AppxPackage | Where-Object {{ $_.PackageFamilyName -eq '{family}' }} | Remove-AppxPackage")) {
        Ok(_) => forget(family),
        Err(why) => failed(&called, &why),
    });
    if !started {
        failed(&name, &std::io::Error::last_os_error().to_string());
    }
}

/// Takes the removed package out of Start's pins and list, on the worker that removed it.
fn forget(family: String) {
    pinned_load(); // Start may not have been opened yet, and the search card writes the same file
    {
        let mut layout = lock_pins();
        let pins: Vec<String> = layout.all_paths().into_iter().filter(|p| family_of(p).as_ref() == Some(&family)).map(str::to_string).collect();
        if !pins.is_empty() {
            pins.iter().for_each(|p| _ = layout.unpin(p));
            save_pins(&layout);
        }
    }
    GONE.lock().unwrap().push(family);
    let hw = START_HW.load(Relaxed);
    if hw != 0 {
        unsafe { PostMessageW(hw as HWND, WM_APP_APPS, 1, 0) };
    }
    // a read that began before the removal would bring the app back: let it end, then read again
    while APPS_LOADING.load(Acquire) {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    load_apps();
}

fn failed(name: &str, why: &str) {
    let text = tf!("Could not uninstall \"{}\".\n\n{}", "无法卸载“{}”。\n\n{}", name, why);
    unsafe { MessageBoxW(null_mut(), wide(&text).as_ptr(), wide("NativeBar").as_ptr(), MB_OK | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_packaged_apps_have_a_family() {
        assert_eq!(family_of(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App").as_deref(), Some("microsoft.windowscalculator_8wekyb3d8bbwe"));
        for p in [r"C:\Apps\x.lnk", r"shell:AppsFolder\Microsoft.Windows.Explorer", r"shell:AppsFolder\{6D809377-6AF0-444B-8957-A3773F02200E}\VLC\vlc.exe",
            r"shell:AppsFolder\Desktop!App", r"shell:AppsFolder\a_b'; calc; '!App", "group:Tools!x", ""] {
            assert_eq!(family_of(p), None, "{p}");
        }
    }

    #[test]
    fn system_framework_and_fixed_packages_are_not_offered() {
        let out = "A.App_1|False|False|Store\r\nB.Sys_1|False|True|System\r\nC.Lib_1|True|False|Store\r\nD.Fixed_1|False|True|Store\r\nE.Shell_1|False|False|System\r\n\
            F.Side_1|False|False|Developer\r\nG.Old_1|False||Store\r\nMicrosoft.WindowsStore_8wekyb3d8bbwe|False|False|Store\r\nnoise\r\n";
        assert_eq!(parse(out), ["a.app_1", "f.side_1", "g.old_1"]);
    }

    #[test]
    fn the_question_names_every_app_of_the_package() {
        let names: HashMap<String, String> = [("mail_1!mail", "Mail"), ("mail_1!calendar", "Calendar"), ("mail_12!x", "Other"), ("c:\\x.exe", "X")].map(|(k, v)| (k.to_string(), v.to_string())).into();
        assert_eq!(names_of(&names, "Mail_1!Mail"), ["Mail", "Calendar"]);
        assert_eq!(names_of(&names, "Mail_12!X"), ["Other"]);
        assert_eq!(names_of(&names, "New_1!App"), ["new_1"]);
    }
}
