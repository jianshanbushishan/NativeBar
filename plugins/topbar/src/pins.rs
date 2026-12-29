//! topbar: pinned apps: load, pin, unpin, drop a file on the bar.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;


mod relaunch;
pub(crate) use relaunch::{pin_relaunch, relaunch_of};
mod args;
pub(crate) use args::proc_args;
mod load;
mod store;
pub(crate) use store::{pin_store_app, store_window_id};
pub(crate) use load::{key_line, load_pins};
use load::{unpinned_file, real_dir};
#[cfg(test)]
use load::{arrange_pins, order_rank, unique_by_key};
#[cfg(test)]
pub(crate) use load::load_pin_files;

pub(super) fn file_explorer_exe() -> String {
    expand_env(r"%windir%\explorer.exe").to_lowercase()
}

/// Keep the original pin matching for standalone installs that do not replace the Windows shell.
pub(super) fn as_pinned_exe(exe: &str, explorer: &str, explorer_pinned: bool) -> String {
    if explorer_pinned && exe.ends_with(r"\rust-explorer\rust-explorer.exe") { explorer.to_string() } else { exe.to_string() }
}

/// `...\app-1.0.9001\discord.exe` without the version folder: Squirrel apps (Discord, Slack...) move on every update.
/// Discord's newer updater names that folder `phoenix-<version>` (#1742).
fn unversioned(exe: &str) -> impl Iterator<Item = &str> {
    let mut parts = exe.split('\\').filter(|p| !p.strip_prefix("app-").or_else(|| p.strip_prefix("phoenix-"))
        .is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit())));
    // A path consisting solely of version components used to join to the empty string.
    std::iter::once(parts.next().unwrap_or_default()).chain(parts)
}

/// A window of `exe` (with AppUserModelID `id`) belongs to a pin of another exe (#198): the same AppUserModelID, a pin of
/// Squirrel's launcher (`Update.exe --processStart App.exe`), of an older version folder, or of Steam for its own windows.
/// All lower-case but `args`.
pub(super) fn pin_of_other_exe(target: &str, args: &str, aumid: &str, exe: &str, id: &str) -> bool {
    if !aumid.is_empty() && aumid == id {
        return true;
    }
    if let Some(dir) = target.strip_suffix(r"\update.exe") {
        let args = args.to_lowercase();
        if let Some(at) = args.find("--processstart") {
            let name = args[at + "--processstart".len()..].trim_start_matches(['=', ' ', '"']).split(['"', ' ']).next().unwrap_or("");
            return !name.is_empty() && exe.strip_prefix(dir).is_some_and(|r| r.starts_with('\\') && r.rsplit('\\').next() == Some(name));
        }
    }
    // Steam's windows are its browser helper's, deep in its own folder; its games lie elsewhere and stay their own programs
    if let Some(dir) = target.strip_suffix(r"\steam.exe") {
        return exe.ends_with(r"\steamwebhelper.exe") && exe.strip_prefix(dir).is_some_and(|r| r.starts_with(r"\bin\"));
    }
    !exe.is_empty() && unversioned(target).eq(unversioned(exe))
}

/// The pin a window of `exe` (AppUserModelID `id`) joins when no pin is of `exe` itself: one of another exe of the same app,
/// else, when the user asked for it (`Opt::JoinCopies`), one of another copy of the same program.
pub(super) fn pin_for_other_exe(p: &[Pin], exe: &str, id: &str) -> Option<usize> {
    let find = |of: &dyn Fn(&Pin) -> bool| (0..p.len()).find(|&i| of(&p[i]));
    find(&|p| pin_of_other_exe(&p.target, &p.args, &p.aumid, exe, id)).or_else(|| {
        // two different app ids are two apps, whatever their files say
        let copy = |p: &Pin| (id.is_empty() || p.aumid.is_empty()) && pin_of_a_copy(&p.target, exe, |f| unsafe { exe_names(f).into_iter().next().unwrap_or_default() });
        if opt(Opt::JoinCopies) != 0 { find(&copy) } else { None }
    })
}

/// A window of `exe` belongs to a pin of another copy of the same program (a portable one is pinned, the installed one runs):
/// same file name, and both files call themselves the same. `name` gives a file's own name, or its bare file name when it
/// has none; that says nothing, and neither does a host's or a bare Electron's. Paths are lower-case.
pub(super) fn pin_of_a_copy(target: &str, exe: &str, name: impl Fn(&str) -> String) -> bool {
    fn file(p: &str) -> &str { p.rsplit('\\').next().unwrap_or("") }
    let stem = file(exe);
    if stem.is_empty() || stem != file(target) || crate::grouping::is_host(exe) || stem == "electron.exe" {
        return false;
    }
    let own = name(exe);
    !own.is_empty() && own != stem.trim_end_matches(".exe") && own == name(target)
}

/// Windows taskbar shortcuts belong to Explorer. Trial/preview sessions can show
/// existing links but must not create, repair, restore or remove any of them.
pub(crate) fn can_edit_shortcuts() -> bool {
    !fly::PREVIEW.load(Relaxed) && winrust_common::ipc::sandbox_config_root().is_none()
}

pub(super) fn pin_dir() -> PathBuf {
    appdata_file(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")
}

/// Adds an app to the unpinned list, unless the list cannot be read: writing it would forget every other unpinned app.
fn list_unpinned(file: &std::path::Path, key: &(String, String)) {
    let Ok(mut t) = winrust_common::style::read_or_missing(file) else { return };
    t.push_str(&key_line(key));
    t.push('\n');
    let _ = std::fs::write(file, t);
}

pub(super) unsafe fn unpin(i: usize) {
    if !can_edit_shortcuts() { return; }
    let Some(p) = PINS.with_borrow_mut(|p| (i < p.len()).then(|| p.remove(i))) else { return };
    let n = p.lnk.iter().position(|&c| c == 0).unwrap_or(p.lnk.len());
    // remembered, or the next start would bring it back from the Windows taskbar's list
    let key = pin_key(&p.lnk);
    if !key.0.is_empty() {
        let _ = std::fs::create_dir_all(appdata_file("topbar-taskband"));
        list_unpinned(&unpinned_file(), &key);
    }
    let lnk = PathBuf::from(String::from_utf16_lossy(&p.lnk[..n]));
    if lnk.parent().is_some_and(real_dir) {
        let _ = std::fs::remove_file(lnk);
    }
    icon_service::forget_pin(p.revision);
}

/// Arguments of a shortcut ("" if none).
pub(super) unsafe fn lnk_args(lnk: &[u16]) -> String {
    load_shell_link(lnk, None).as_ref().map(|sl| link_args(sl)).unwrap_or_default()
}

/// The pin of a shortcut just put in the pin folder, with the app id it carries, as `load_pin_files` reads it at the next start.
unsafe fn new_pin(lnk: Vec<u16>, exe: &str, args: String) -> Pin {
    let aumid = lnk_aumid(&lnk).to_lowercase();
    Pin { lnk, target: exe.to_string(), args, aumid, revision: icon_service::next_pin() }
}

/// A free name: two pins of one exe with different arguments (two browser profiles) must not overwrite each other.
fn free_pin_file(name: &str) -> Option<PathBuf> {
    (1..).map(|n| pin_dir().join(if n == 1 { format!("{name}.lnk") } else { format!("{name} ({n}).lnk") })).find(|p| !p.exists())
}

/// Pinned again: no longer on the unpinned list.
fn forget_unpinned(key: &(String, String)) {
    let line = key_line(key);
    if let Ok(t) = std::fs::read_to_string(unpinned_file()) {
        let _ = std::fs::write(unpinned_file(), t.lines().filter(|l| *l != line).map(|l| format!("{l}\n")).collect::<String>());
    }
}

/// Pins an app: a shortcut to its exe (with `args`) in the folder where Windows keeps taskbar pins.
/// A dropped .lnk is copied as it is, so its arguments (browser profile) and icon stay. Already pinned (same target and
/// arguments) = nothing.
pub(super) unsafe fn pin_exe(path: &str, args: &str) {
    if !can_edit_shortcuts() { return; }
    let is_lnk = path.to_lowercase().ends_with(".lnk");
    // targets are compared with exe_of(), which is lower-case
    let exe = if is_lnk { lnk_target(&wide(path)) } else { path.to_lowercase() };
    let args = if is_lnk { lnk_args(&wide(path)) } else { args.to_string() };
    let exe = exe.as_str();
    if exe.is_empty() || PINS.with_borrow(|p| p.iter().any(|p| p.target == exe && p.args == args)) {
        return;
    }
    let stem = std::path::Path::new(if is_lnk { path } else { exe }).file_stem().unwrap_or_default().to_string_lossy().to_string();
    let name: String = stem.chars().enumerate().map(|(i, c)| if i == 0 { c.to_ascii_uppercase() } else { c }).collect();
    let _ = std::fs::create_dir_all(pin_dir());
    let Some(file) = free_pin_file(&name) else { return };
    let lnk = wide(&file.to_string_lossy());
    let ok = if is_lnk && std::fs::copy(path, &file).is_ok() {
        Some(())
    } else {
        (|| -> Option<()> {
            let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            sl.SetPath(PCWSTR(wide(exe).as_ptr())).ok()?;
            if !args.is_empty() {
                sl.SetArguments(PCWSTR(wide(&args).as_ptr())).ok()?;
            }
            sl.cast::<IPersistFile>().ok()?.Save(PCWSTR(lnk.as_ptr()), true).ok()
        })()
    };
    if ok.is_some() {
        forget_unpinned(&(exe.to_string(), args.to_lowercase()));
        let pin = new_pin(lnk, exe, args);
        PINS.with_borrow_mut(|p| p.push(pin));
    }
}

/// The primary bar uses its own layout to resolve the client point of a WM_DROPFILES drop.
pub(super) unsafe fn on_drop(hwnd: HWND, hd: HDROP) {
    let mut pt: POINT = zeroed();
    DragQueryPoint(hd, &mut pt);
    let files = dropped_files(hd);
    DragFinish(hd);
    drop_files(hwnd, hit(hwnd, pt.x, pt.y), files);
}

/// The paths in a CF_HDROP block (which stays the caller's).
pub(super) unsafe fn dropped_files(hd: HDROP) -> Vec<String> {
    let n = DragQueryFileW(hd, u32::MAX, null_mut(), 0);
    (0..n)
        .map(|i| {
            let len = DragQueryFileW(hd, i, null_mut(), 0) as usize;
            let mut b = vec![0u16; len + 1];
            DragQueryFileW(hd, i, b.as_mut_ptr(), b.len() as u32);
            String::from_utf16_lossy(&b[..len])
        })
        .collect()
}

/// The program the app button `h` stands for and the arguments its shortcut passes:
/// a pin's target, or the exe of the button's window. None for anything that is not an app button.
fn button_app(h: i32) -> Option<(String, String)> {
    if h < 1 {
        return None;
    }
    let (pin, window) = BTNS.with_borrow(|b| b.get(h as usize).map(|btn| (btn.pin, btn.wins.first().copied())))?;
    if let Some(i) = pin {
        let (lnk, args) = PINS.with_borrow(|p| p.get(i).map(|p| (p.lnk.clone(), p.args.clone())))?;
        // Never launch the icon provider of a namespace shortcut. Release both borrows before calling COM.
        let exe = unsafe { activate::direct_link_path(&lnk) }.unwrap_or_default();
        return Some((exe, args));
    }
    window.map(|w| (unsafe { exe_of(w) }, String::new()))
}

/// `files` dropped on the button `h` of the bar `hwnd` (that bar's hit test): Start adds them to Start, an app's button has
/// the app open them (like Windows' own taskbar), anywhere else pins.
pub(super) unsafe fn drop_files(hwnd: HWND, h: i32, files: Vec<String>) {
    if hwnd == BAR.load(Relaxed) as HWND {
        press(if h == NONE { 0 } else { h });
    }
    if h == 0 {
        let added: Vec<&String> = files.iter().filter(|f| fly::start_pin(f)).collect();
        let name = |p: &str| std::path::Path::new(p).file_stem().unwrap_or_default().to_string_lossy().to_string();
        if !fly::is_open(fly::Kind::Start) {
            fly::toggle(fly::Kind::Start);
        }
        fly::note(&match added.len() {
            0 => t!("Уже в «Пуске»", "Already in Start", ar: "موجود في قائمة ابدأ بالفعل", zh: "已在开始菜单中", es: "Ya está en Inicio", tw: "已釘選到「開始」", uk: "Уже в Пуску", fr: "Déjà dans Démarrer", de: "Bereits in Start", tr: "Zaten Başlat'ta", pl: "Już w menu Start").to_string(),
            1 => tf!("Добавлено в «Пуск»: {}", "Added to Start: {}", ar: "أُضيف إلى قائمة ابدأ: {}", zh: "已添加到开始菜单：{}", es: "Agregado a Inicio: {}", tw: "已將「{}」釘選到「開始」", uk: "Додано до Пуску: {}", fr: "Ajouté à Démarrer : {}", de: "Zu Start hinzugefügt: {}", tr: "Başlat'a eklendi: {}", pl: "Dodano do menu Start: {}", name(added[0])),
            n => tf!("Добавлено в «Пуск» элементов: {n}", "Added {n} items to Start", ar: "أُضيفت {n} عناصر إلى قائمة ابدأ", zh: "已将 {n} 项添加到开始菜单", es: "Se agregaron {n} elementos a Inicio", tw: "已將 {n} 個項目釘選到「開始」", uk: "Додано елементів до Пуску: {n}", fr: "{n} éléments ajoutés à Démarrer", de: "{n} Elemente zu Start hinzugefügt", tr: "Başlat'a {n} öğe eklendi", pl: "Elementy dodane do menu Start: {n}"),
        });
    } else if let Some((exe, args)) = button_app(h) {
        // the app that starts from here must be allowed to come to the front, the bar never holds the foreground
        AllowSetForegroundWindow(u32::MAX); // ASFW_ANY
        match dropopen::plan(&exe, false) {
            dropopen::Plan::Open => {
                winrust_common::launch::open_files_with(&exe, &args, &files);
            }
            dropopen::Plan::Folders => files.iter().filter(|f| std::path::Path::new(f).is_dir()).for_each(|f| activate::open(&wide(f))),
            dropopen::Plan::Nothing => {}
        }
    } else if h < 1 && can_edit_shortcuts() {
        files.iter().for_each(|f| pin_exe(f, ""));
        refresh_buttons();
    }
    InvalidateRect(hwnd, null(), 0);
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_only_discovery_and_menu_actions_leave_shortcuts_untouched() {
        // The profile and PREVIEW flag are process-wide. Isolate this test from all the
        // other test threads and use a disposable folder, never the real TaskBar.
        const CHILD: &str = "WINRUST_READ_ONLY_PINS_TEST";
        let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().join("target");
        if std::env::var_os(CHILD).is_none() {
            let dir = target.join(format!("readonly-pins-{}", std::process::id()));
            std::fs::create_dir_all(dir.parent().unwrap()).unwrap();
            std::fs::create_dir(&dir).unwrap();
            let run = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "pins::tests::read_only_discovery_and_menu_actions_leave_shortcuts_untouched", "--nocapture"])
                .env(CHILD, &dir).env("APPDATA", &dir).output().unwrap();
            let checked = dir.join("checked").is_file();
            std::fs::remove_dir_all(dir).unwrap();
            assert!(run.status.success() && checked, "{}", String::from_utf8_lossy(&run.stderr));
            return;
        }
        let dir = PathBuf::from(std::env::var_os(CHILD).unwrap());
        assert_eq!(dir.parent(), Some(target.as_path()));
        assert!(pin_dir().starts_with(&dir));
        fly::PREVIEW.store(true, Relaxed);
        assert!(!can_edit_shortcuts());
        std::fs::create_dir_all(pin_dir()).unwrap();
        let file = pin_dir().join("existing.lnk");
        assert!(!file.exists());
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let exe = std::env::current_exe().unwrap().to_string_lossy().into_owned();
            {
                let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                sl.SetPath(PCWSTR(wide(&exe).as_ptr())).unwrap();
                sl.cast::<IPersistFile>().unwrap().Save(PCWSTR(wide(&file.to_string_lossy()).as_ptr()), true).unwrap();
            }
            let original = std::fs::read(&file).unwrap();
            load_pins();
            assert_eq!(PINS.with_borrow(Vec::len), 1);
            unpin(0);
            pin_exe(&exe, "--different");
            assert_eq!(PINS.with_borrow(Vec::len), 1);
            assert_eq!(std::fs::read(&file).unwrap(), original);
            assert_eq!(std::fs::read_dir(pin_dir()).unwrap().count(), 1);
            assert!(!dir.join("topbar-taskband").exists());
            PINS.take();
            windows::Win32::System::Com::CoUninitialize();
        }
        std::fs::write(dir.join("checked"), []).unwrap();
    }

    #[test]
    fn a_dropped_shortcut_keeps_its_app_id() {
        use windows::{core::GUID, Win32::{Foundation::PROPERTYKEY, System::Com::StructuredStorage::PROPVARIANT, UI::Shell::PropertiesSystem::IPropertyStore}};
        let dir = std::env::temp_dir().join(format!("winrust-pin-id-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let exe = std::env::current_exe().unwrap().to_string_lossy().to_lowercase();
            for (name, id) in [("profile.lnk", "Browser.Profile1"), ("plain.lnk", "")] {
                let lnk = wide(&dir.join(name).to_string_lossy());
                let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
                sl.SetPath(PCWSTR(wide(&exe).as_ptr())).unwrap();
                if !id.is_empty() {
                    let ps: IPropertyStore = sl.cast().unwrap();
                    let key = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 }; // PKEY_AppUserModel_ID
                    ps.SetValue(&key, &PROPVARIANT::from(id)).unwrap();
                    ps.Commit().unwrap();
                }
                sl.cast::<IPersistFile>().unwrap().Save(PCWSTR(lnk.as_ptr()), true).unwrap();
                let pin = new_pin(lnk, &exe, String::new());
                assert_eq!(pin.aumid, id.to_lowercase(), "{name}");
            }
            windows::Win32::System::Com::CoUninitialize();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unpinned_list_that_cannot_be_read_is_not_replaced() {
        let f = std::env::temp_dir().join(format!("winrust-unpinned-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&f);
        let app = (r"c:\apps\a.exe".to_string(), String::new());
        list_unpinned(&f, &app);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), format!("{}\n", key_line(&app)));

        let other = b"\xff\xfec\0:\0"; // UTF-16
        std::fs::write(&f, other).unwrap();
        list_unpinned(&f, &app);
        assert_eq!(std::fs::read(&f).unwrap(), other);
        std::fs::remove_file(&f).unwrap();
    }

    #[test]
    fn a_renamed_shortcut_keeps_its_place() {
        let order = vec![r"c:\apps\chrome.exe|".to_string(), "opencode.lnk".to_string()];
        // the key matches even when the .lnk is now called "Chrome (2).lnk"
        assert_eq!(order_rank(&order, &(r"c:\apps\chrome.exe".into(), String::new()), "Chrome (2).lnk"), 0);
        // the old file-name format still works
        assert_eq!(order_rank(&order, &(r"c:\apps\oc.exe".into(), String::new()), "OpenCode.lnk"), 1);
        assert_eq!(order_rank(&["яндекс.lnk".to_string()], &Default::default(), "Яндекс.lnk"), 0);
        // unlisted pins go after the listed ones
        assert_eq!(order_rank(&order, &(r"c:\apps\x.exe".into(), String::new()), "x.lnk"), usize::MAX);
    }

    #[test]
    fn a_second_shortcut_for_one_app_is_dropped() {
        // this machine's TaskBar folder had discord.lnk and discord (2).lnk for one exe; pins.log listed it twice
        let mut files = vec![PathBuf::from(r"C:\p\discord.lnk"), PathBuf::from(r"C:\p\discord (2).lnk"), PathBuf::from(r"C:\p\chrome.lnk")];
        unique_by_key(&mut files, |f| {
            let n = f.file_name().unwrap().to_string_lossy();
            (n.trim_end_matches(" (2).lnk").trim_end_matches(".lnk").to_string(), String::new())
        });
        assert_eq!(files, [PathBuf::from(r"C:\p\discord.lnk"), PathBuf::from(r"C:\p\chrome.lnk")], "the first (most used) one stays");
    }

    #[test]
    fn each_shortcut_is_read_once_while_the_pins_are_ordered() {
        let calls = std::cell::Cell::new(0);
        let key_of = |f: &PathBuf| {
            calls.set(calls.get() + 1);
            let n = f.file_stem().unwrap().to_string_lossy().trim_end_matches(" (2)").to_string();
            (if n.starts_with("nokey") { String::new() } else { format!(r"c:\apps\{n}.exe") }, String::new())
        };
        let mut files: Vec<PathBuf> = (0..40).map(|i| PathBuf::from(format!(r"C:\p\app{i}.lnk"))).collect();
        files.insert(3, PathBuf::from(r"C:\p\app1 (2).lnk"));
        files.extend([PathBuf::from(r"C:\p\nokey1.lnk"), PathBuf::from(r"C:\p\nokey2.lnk")]);
        let fav: Vec<_> = [7, 2, 50].iter().map(|i| ((format!(r"c:\apps\app{i}.exe"), String::new()), PathBuf::from(format!(r"C:\t\app{i}.lnk")))).collect();
        let order = vec![r"c:\apps\app9.exe|".to_string(), "nokey2.lnk".to_string(), r"c:\apps\app50.exe|".to_string()];
        let out = arrange_pins(files, key_of, &fav, &order);
        // 43 files in the folder and the one listed pin without a file: one read each, none during the sorts
        assert_eq!(calls.get(), 44);
        let names: Vec<String> = out.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names[..6], ["app9.lnk", "nokey2.lnk", "app50.lnk", "app7.lnk", "app2.lnk", "app0.lnk"]);
        assert_eq!(out.len(), 43, "the second app1 shortcut is dropped, both pins without a key stay");
        assert_eq!(out[42], PathBuf::from(r"C:\p\nokey1.lnk"));
        assert_eq!(out[41], PathBuf::from(r"C:\p\app39.lnk"));
    }

    #[test]
    fn pins_without_a_key_are_all_kept() {
        let mut files = vec![1, 2];
        unique_by_key(&mut files, |_| (String::new(), String::new()));
        assert_eq!(files, [1, 2]);
    }
}
