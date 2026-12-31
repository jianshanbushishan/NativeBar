//! topbar: starting system programs, Win+X menu, and media keys.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// True only when `p` is an authentic Windows App Execution Alias (`IO_REPARSE_TAG_APPEXECLINK`),
/// never a regular file or symlink planted inside the user-writable `%LOCALAPPDATA%\Microsoft\WindowsApps` folder.
fn is_app_exec_alias(p: &std::path::Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::{FindClose, FindFirstFileW, WIN32_FIND_DATAW};
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;
    let s = p.to_string_lossy();
    if s.is_empty() || s.contains(['*', '?']) {
        return false;
    }
    let w = wide(&s);
    let mut fd: WIN32_FIND_DATAW = unsafe { zeroed() };
    let h = unsafe { FindFirstFileW(w.as_ptr(), &mut fd) };
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    unsafe { FindClose(h) };
    (fd.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) == 0
        && (fd.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0
        && fd.dwReserved0 == IO_REPARSE_TAG_APPEXECLINK
}

fn terminal_target() -> String {
    let wt = std::env::var_os("LOCALAPPDATA")
        .map(|b| PathBuf::from(b).join(r"Microsoft\WindowsApps\wt.exe"))
        .filter(|p| is_app_exec_alias(p));
    match wt {
        Some(p) => p.to_string_lossy().into_owned(),
        None => winrust_common::launch::system_program("powershell"),
    }
}

/// Opens Windows Terminal when its authentic app execution alias exists, falling back to PowerShell.
pub(crate) unsafe fn open_terminal() {
    open(&wide(&terminal_target()));
}

/// Opens Windows Terminal (if authentic AppX execution alias) or PowerShell elevated via `runas`.
pub(crate) unsafe fn open_terminal_admin() {
    AllowSetForegroundWindow(u32::MAX);
    ShellExecuteW(null_mut(), wide("runas").as_ptr(), wide(&terminal_target()).as_ptr(), null(), null(), SW_SHOWNORMAL);
}

/// Right-click menu of the Start button (Win+X): opens at screen x `cx`.
pub(super) unsafe fn start_menu(cx: i32) {
    let (mut items, mut targets, mut letters) = (Vec::new(), Vec::new(), Vec::new());
    let hibernate = winrust_common::power::can_hibernate();
    for ((i, (ru, en, ja, pt, zh, to)), k) in WINX_TOOLS.iter().chain(WINX_POWER.iter()).enumerate().zip(WINX_KEYS) {
        if *to == "!hibernate" && !hibernate {
            continue;
        }
        let it = fly::MItem::new(winrust_common::tables::extra(en, t!(*ru, *en, ja: *ja, pt: *pt, zh: *zh)));
        items.push(if i == WINX_TOOLS.len() { it.sep() } else { it });
        targets.push(*to);
        letters.push(k);
    }
    let head = (null_mut(), "\u{E700}", t!("Пуск", "Start", ar: "ابدأ", ja: "開始", pt: "Iniciar", zh: "启动", es: "Iniciar", fr: "Démarrer", tr: "Başlat", tw: "開始", uk: "Пуск", de: "Start", pl: "Start").to_string(), String::new());
    fly::menu(cx, Some(head), items, move |i| {
        let Some(&to) = targets.get(i) else { return };
        let quiet = |c: &mut Command| { let _ = c.creation_flags(NO_WINDOW).spawn(); };
        match to {
            "!term" => open_terminal(),
            "!term_admin" => open_terminal_admin(),
            "!run" => run_box(),
            "!desktop" => winrust_common::desktop::toggle(),
            "!taskview" => task_view(),
            "!lock" => if ask_power(0) { quiet(Command::new(winrust_common::launch::system_program("rundll32.exe")).args(["user32.dll,LockWorkStation"])) },
            "!signout" => if ask_power(5) { let _ = winrust_common::power::Action::SignOut.run(); },
            "!sleep" => if ask_power(1) { fly::sleep_now() },
            "!hibernate" => if ask_power(4) { let _ = winrust_common::power::shutdown_exe(&["/h"]); },
            "!restart" => if ask_power(2) { let _ = winrust_common::power::Action::Restart.run(); },
            "!shutdown" => if ask_power(3) { let _ = winrust_common::power::Action::ShutDown.run(); },
            _ => open(&wide(to)),
        }
    });
    fly::menu_keys(letters);
}

/// Opens the built-in bar settings window.
pub(crate) unsafe fn open_bar_settings() {
    bar_settings();
}

/// Route the files key through the same worker as the Win+X file browser entry.
pub(crate) unsafe fn open_files_shortcut() {
    open(&wide(winrust_common::THIS_PC));
}

/// Extracts the `APPCOMMAND_*` code from a `WM_APPCOMMAND` / `HSHELL_APPCOMMAND` `lParam`.
pub(super) fn appcommand_of(lp: LPARAM) -> u32 {
    (((lp as usize >> 16) & 0xFFFF) & !(FAPPCOMMAND_MASK as usize)) as u32
}

/// Dispatches shell-level media and launch `APPCOMMAND_*` keys.
pub(super) unsafe fn handle_appcommand(hwnd: HWND, cmd: u32) -> bool {
    match cmd {
        APPCOMMAND_VOLUME_UP => { crate::popups::request_vol_osd(); PostMessageW(hwnd, VOLKEY, 0, 0); true }
        APPCOMMAND_VOLUME_DOWN => { crate::popups::request_vol_osd(); PostMessageW(hwnd, VOLKEY, 1, 0); true }
        APPCOMMAND_VOLUME_MUTE => { crate::popups::request_vol_osd(); PostMessageW(hwnd, VOLKEY, 2, 0); true }
        APPCOMMAND_MEDIA_PREVIOUSTRACK => { quick::media(0); true }
        APPCOMMAND_MEDIA_PLAY_PAUSE => { quick::media(1); true }
        APPCOMMAND_MEDIA_NEXTTRACK => { quick::media(2); true }
        APPCOMMAND_MEDIA_STOP => { quick::media(3); true }
        APPCOMMAND_MEDIA_PLAY => { quick::media(4); true }
        APPCOMMAND_MEDIA_PAUSE => { quick::media(5); true }
        APPCOMMAND_LAUNCH_APP2 => { open(&wide("calc.exe")); true }
        APPCOMMAND_LAUNCH_APP1 => { open_files_shortcut(); true }
        APPCOMMAND_LAUNCH_MAIL => { open(&wide("mailto:")); true }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regular_file_is_rejected_as_app_exec_alias() {
        let dir = std::env::temp_dir().join(format!("topbar-wt-alias-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("wt.exe");
        std::fs::write(&fake, b"not an appx alias").unwrap();
        assert!(!is_app_exec_alias(&fake));
        assert!(!is_app_exec_alias(&dir));
        assert!(!is_app_exec_alias(&dir.join("*.exe")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
