use super::*;

/// Validates a path before allowing elevated `runas` from topbar: only paths that topbar itself discovered in the
/// Start menu catalog are eligible. A user-writable pin list (`nativebar-start.txt`) is never trusted for elevation,
/// so a tampered pin cannot launch an arbitrary planted executable with the bar's high token.
fn safe_admin_target(path: &str) -> Option<(Vec<u16>, String)> {
    if lock_apps().iter().any(|a| a.path_str.eq_ignore_ascii_case(path)) {
        return Some((wide(path), path.to_string()));
    }
    None
}

/// A cold menu can appear before the catalog or the removable-package list.
/// Only refresh the live watched menu. Never keep its handle in a worker.
pub(in crate::fly) unsafe fn refresh_app_menu(menu: HMENU, path: &str, verb: bool, probe: impl FnOnce()) {
    if GetMenuState(menu, 2, MF_BYCOMMAND) & MF_GRAYED != 0 && safe_admin_target(path).is_some() {
        if path.starts_with("shell:") && !verb { probe(); }
        else { EnableMenuItem(menu, 2, MF_BYCOMMAND | MF_ENABLED); }
    }
    if uninstall::removable(path) && GetMenuState(menu, 5, MF_BYCOMMAND) == u32::MAX {
        AppendMenuW(menu, MF_STRING, 5, wide(uninstall::label()).as_ptr());
    }
}

/// Right-click menu for any Start app path (Pinned Start Apps or Pinned Group members).
pub(in crate::fly) unsafe fn app_menu_path(hw: HWND, path: &str, x: i32, y: i32) {
    let m = CreatePopupMenu();
    if m.is_null() {
        return;
    }
    request_catalog();
    let file = !path.starts_with("shell:");
    let check = PinMenu::new(path);
    let menu = [
        (1, t!("Open", "打开")),
        (2, admin_label()),
        (3, t!("Open file location", "打开文件所在位置")),
        (4, check.label()),
        (5, uninstall::label()),
    ];
    let removable = uninstall::removable(path);
    for (id, label) in menu {
        if (file || id != 3) && (removable || id != 5) {
            let flags = if id == 2 || (id == 4 && check.pending()) { MF_GRAYED } else { MF_STRING };
            AppendMenuW(m, flags, id, wide(label).as_ptr());
        }
    }
    let mut pt = POINT { x, y };
    ClientToScreen(hw, &mut pt);
    i18n::style::menus();
    check.watch_popup(m);
    catalog_ready(hw, None);
    let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hw, null());
    check.stop();
    DestroyMenu(m);
    match cmd {
        1 => {
            launch_path(path);
            return;
        }
        2 => {
            // The catalog can change in the modal loop. Revalidate against
            // the published entries, including a command enabled while open.
            if let Some((w, s)) = safe_admin_target(path)
                && let Some(launcher) = admin::Launcher::for_app(w, &s)
            {
                launcher.launch();
            }
            return;
        }
        3 => {
            // Explorer activation can block. Keep it off the menu thread and
            // independent of the worker that launches pinned apps.
            static REVEAL: crate::shared::StaWorker<String, ()> = crate::shared::StaWorker::new(
                std::time::Duration::from_secs(2), || (), |_, path, _| nativebar_common::reveal(&path));
            REVEAL.submit(path.to_owned());
        }
        4 => {
            check.pick();
            return; // stay open, the list just changed
        }
        5 if uninstall::removable(path) => {
            close();
            uninstall::ask(path);
            return;
        }
        _ => return,
    }
    close();
}

pub(in crate::fly) fn output_title() -> &'static str {
    t!("Audio output", "音频输出")
}

pub(in crate::fly) fn output_items(devices: &[nativebar_common::audio::Dev]) -> Vec<MItem> {
    devices.iter().enumerate().map(|(i, dev)| {
        // Prefix duplicates so the number survives truncation on a narrow menu.
        let same = |d: &&nativebar_common::audio::Dev| d.name == dev.name;
        let label = if devices.iter().filter(same).nth(1).is_some() {
            format!("{}. {}", devices[..i].iter().filter(same).count() + 1, dev.name)
        } else {
            dev.name.clone()
        };
        MItem::new(label).on(dev.default)
    }).collect()
}

/// The sound outputs to pick from. `back`: opened from the quick settings, which return once a device is picked.
pub(crate) unsafe fn output_menu(back: bool) {
    use nativebar_common::audio;
    let devices = audio::devices(false);
    if devices.is_empty() {
        let msg = t!("No audio outputs available", "没有可用的音频输出设备");
        MessageBoxW(FH.get(), wide(msg).as_ptr(), wide(output_title()).as_ptr(), MB_OK | MB_ICONINFORMATION);
        return;
    }
    let bar = if back { second_bar() } else { None };
    let back_kind = Kind::Quick;
    MENU_ADD.set((if devices.iter().any(|d| d.name.chars().count() > 26) { 80 } else { 0 }, 0));
    let head = (null_mut(), "\u{E767}", output_title().into(), String::new());
    let rows = output_items(&devices);
    // Keep the original IDs even if a headset disconnects while the menu is open.
    let pick = move |i: usize| {
        let Some(dev) = devices.get(i) else { return };
        let current = audio::default_device(false).and_then(|d| audio::dev_id(&d));
        if current.as_ref() != Some(&dev.id) && !audio::set_default(&dev.id) {
            let msg = t!("Could not switch audio output", "切换音频输出失败，请检查设备连接");
            MessageBoxW(null_mut(), wide(msg).as_ptr(), wide(output_title()).as_ptr(), MB_OK | MB_ICONWARNING);
        }
        if back {
            toggle_on(back_kind, bar);
        }
    };
    if back {
        return tile_menu(Some(head), rows, pick);
    }
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    menu(if vert() { pt.y } else { pt.x }, Some(head), rows, pick);
}

/// SndVol can leave an existing mixer minimized when launched again.
pub(in crate::fly) unsafe fn open_mixer() {
    let mixer = nativebar_common::launch::system_program("SndVol.exe");
    let existing = BTNS.with_borrow(|buttons| buttons.iter().flat_map(|b| &b.wins).copied().find(|&w| {
        IsWindowVisible(w) != 0 && GetWindow(w, GW_OWNER).is_null() && exe_of(w).eq_ignore_ascii_case(&mixer)
    }));
    if let Some(w) = existing {
        bring(w);
        return;
    }
    match Command::new(mixer).creation_flags(NO_WINDOW).spawn() {
        Ok(child) => _ = crate::shared::spawn(move || unsafe { place_mixer(child) }),
        Err(_) => open(&wide("ms-settings:apps-volume")),
    }
}

/// SndVol opens at the screen's top left corner whatever position its command line names (#2737): its window is moved
/// to the pointer, which has just clicked the button. Waits for the window, so not on the bar's thread.
unsafe fn place_mixer(mut child: std::process::Child) {
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
    use windows_sys::Win32::UI::HiDpi::SetThreadDpiAwarenessContext;
    SetThreadDpiAwarenessContext(-4isize as _); // PER_MONITOR_AWARE_V2: real pixels on every monitor
    let mut pt: POINT = zeroed();
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetCursorPos(&mut pt) == 0 || GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 { return; }
    for _ in 0..400 {
        if !matches!(child.try_wait(), Ok(None)) { return; } // it handed over to a mixer that was already open
        let mut w = null_mut();
        loop {
            w = FindWindowExW(null_mut(), w, null(), null());
            if w.is_null() { break; }
            if crate::pid_of(w) != child.id() || IsWindowVisible(w) == 0 { continue; }
            let mut r: RECT = zeroed();
            if GetWindowRect(w, &mut r) == 0 { return; }
            let (x, y) = mixer_origin(pt, r.right - r.left, r.bottom - r.top, mi.rcWork);
            SetWindowPos(w, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Over the pointer and centered on it, inside the work area: next to the bar on whichever side it is.
fn mixer_origin(pt: POINT, w: i32, h: i32, work: RECT) -> (i32, i32) {
    let margin = 8;
    let x = (pt.x - w / 2).min(work.right - w - margin).max(work.left + margin);
    let y = (pt.y - h).min(work.bottom - h - margin).max(work.top + margin);
    (x, y)
}

#[test]
fn the_mixer_opens_by_the_pointer_and_clear_of_the_bar() {
    let at = |x, y, work| mixer_origin(POINT { x, y }, 500, 350, work);
    let bottom = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
    assert_eq!(at(1000, 900, bottom), (750, 550));
    assert_eq!(at(1850, 1060, bottom), (1412, 682)); // the tray of a bar at the bottom
    assert_eq!(at(1850, 20, RECT { left: 0, top: 40, right: 1920, bottom: 1080 }), (1412, 48)); // a bar at the top
    assert_eq!(at(-50, 1060, RECT { left: -1920, top: 0, right: 0, bottom: 1040 }), (-508, 682)); // a monitor on the left
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpeakerAction { Mixer, Output, Settings }

fn speaker_items() -> [(SpeakerAction, &'static str); 3] {
    [
        (SpeakerAction::Mixer, t!("Volume mixer", "音量合成器")),
        (SpeakerAction::Output, output_title()),
        (SpeakerAction::Settings, t!("Sound settings", "声音设置")),
    ]
}

pub(crate) unsafe fn speaker_menu(cx: i32) {
    let entries = speaker_items();
    let rows = entries.iter().map(|&(_, label)| MItem::new(label)).collect();
    menu(cx, None, rows, move |i| match entries[i].0 {
        SpeakerAction::Mixer => open_mixer(),
        SpeakerAction::Output => output_menu(false),
        SpeakerAction::Settings => open(&wide("ms-settings:sound")),
    });
}

#[test]
fn speaker_menu_keeps_mixer_first_and_links_the_output_picker() {
    let rows = speaker_items();
    assert_eq!(rows.map(|(action, _)| action), [SpeakerAction::Mixer, SpeakerAction::Output, SpeakerAction::Settings]);
    assert_eq!(rows[1].1, output_title());
    assert!(rows.iter().all(|(_, label)| !label.is_empty()));
}
