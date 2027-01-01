use super::*;

pub(crate) unsafe fn win_meta(w: HWND) -> String {
    icon_service::app_id(w)
}

/// A minimized window that Windows left as a caption stub on the desktop (it sits at the bottom left with its restore /
/// maximize / close buttons) goes off screen, as explorer's taskbar would have done. Restoring it is unaffected.
unsafe fn hide_stub(w: HWND) {
    let mut r: RECT = zeroed();
    if IsIconic(w) != 0 && GetWindowRect(w, &mut r) != 0 && r.left > -30000 {
        SetWindowPos(w, null_mut(), -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

const LAST_STARTUP_ANNOUNCEMENT: u32 = 58;

/// Whether this status tick should broadcast TaskbarCreated so apps re-register their tray icons. A tray that already
/// has some icons is not complete: at logon the system's own icons arrive at once while the apps started before the bar
/// kept theirs in Explorer's hidden tray, so the ask must not stop at the first icon (#552).
pub(crate) fn announce_due(tick: u32, icons: usize) -> bool {
    matches!(tick, 2 | 6 | 14 | 26 | 42 | LAST_STARTUP_ANNOUNCEMENT) || (tick >= 60 && icons == 0 && tick % 60 == 2)
}

pub(crate) fn refresh() {
    refresh_windows();
    refresh_status();
}

/// The buttons: on window events (win_event) and every few seconds as a safety net.
pub(crate) fn refresh_windows() {
    refresh_buttons();
    BTNS.with_borrow(|b| b.iter().flat_map(|b| &b.wins).for_each(|&w| unsafe { hide_stub(w); fit_normal(w); fit_restored(w) }));
}

/// Revalidate each affected window with the same visibility, owner, desktop and skip
/// rules as EnumWindows. If grouping or monitor membership might have changed, rebuild.
pub(crate) unsafe fn update_known(wins: &std::collections::HashSet<HWND>, focus: Option<HWND>) -> Option<Vec<model::Target>> {
    let mut updates = Vec::with_capacity(wins.len());
    let mut listed = Vec::<HWND>::with_capacity(1);
    for &w in wins {
        let pid = tray::window_pid(w);
        // The window model validates PID and membership even when the icon cache was evicted.
        if pid == 0 { return None; }
        listed.clear();
        collect(w, &mut listed as *mut _ as LPARAM);
        if listed.is_empty() { return None; }
        let mon = if opt(Opt::OwnMonitor) != 0 {
            let id = mon_id(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST));
            if id == 0 { return None; }
            if second::has_bar(id) { id } else { 0 }
        } else { 0 };
        let title = uncombine().then(|| win_title(w));
        updates.push(model::Sample { w, pid, mon, iconic: IsIconic(w) != 0, title });
    }
    let dirty = model::apply(updates, focus)?;
    for &w in wins { hide_stub(w); fit_normal(w); fit_restored(w); }
    Some(dirty)
}

/// Keep a 3 s fallback during interaction and for drivers without callbacks.
/// With both notification registrations live, a slower check repairs missed events.
fn should_poll_volume(tick: u32, hidden: bool, fly_open: bool, push_ready: bool) -> bool {
    let interval = if push_ready && !fly_open { 15 } else { 3 };
    tick == 0 || ((!hidden || fly_open) && tick.is_multiple_of(interval))
}

/// Whether this 1 s status tick should poll Wi-Fi/network state (always at startup, every 6 s while visible/active).
pub(crate) fn should_poll_wifi(tick: u32, hidden: bool, fly_open: bool) -> bool {
    tick == 0 || ((!hidden || fly_open) && tick.is_multiple_of(6))
}

/// Whether this 1 s status tick should query the power overlay scheme (only on battery-equipped machines, every 5 s).
pub(crate) fn should_poll_power_overlay(tick: u32, has_battery: bool, battery_saver_flag: bool) -> bool {
    has_battery && !battery_saver_flag && tick.is_multiple_of(5)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PowerAction { None, Battery, Resume }

pub(crate) fn power_broadcast_action(wp: WPARAM) -> PowerAction {
    match wp {
        0x000A => PowerAction::Battery, // PBT_APMPOWERSTATUSCHANGE
        0x0007 | 0x0012 => PowerAction::Resume, // PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC
        _ => PowerAction::None,
    }
}

/// Handles `WM_POWERBROADCAST` on the bar window: refreshes battery immediately and re-syncs fullscreen/work-area on resume.
pub(crate) unsafe fn on_power_broadcast(hwnd: HWND, wp: WPARAM) -> bool {
    let act = power_broadcast_action(wp);
    if act == PowerAction::None { return false; }
    refresh_battery(true);
    repaint_if_changed(hwnd, false);
    if matches!(fly::open_kind(), Some(fly::Kind::Quick)) { fly::invalidate(); }
    if act == PowerAction::Resume { reset_drift_gate(); fs_update(hwnd); }
    true
}

/// Reads current battery percentage, AC status, charging flag, and battery saver state from Windows.
pub(crate) unsafe fn refresh_battery(poll_overlay: bool) {
    let mut p: SYSTEM_POWER_STATUS = zeroed();
    let ok = GetSystemPowerStatus(&mut p) != 0 && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100;
    BAT.set(if ok { (p.BatteryLifePercent as i32, p.ACLineStatus == 1) } else { (-1, false) });
    CHARGING.store(ok && p.BatteryFlag & 8 != 0, Relaxed);
    let os_saver = ok && p.SystemStatusFlag == 1;
    if os_saver {
        SAVER.store(true, Relaxed);
    } else if !ok {
        SAVER.store(false, Relaxed);
    } else if poll_overlay {
        SAVER.store(nativebar_common::power_mode::chosen() == Some(nativebar_common::power_mode::Mode::Efficiency), Relaxed);
    }
}

/// Poll by elapsed seconds rather than message count. Crossing a periodic boundary
/// fires its job once even after an idle interval or a long sleep, never a burst.
fn elapsed_ticks(first: u32, last: u32) -> std::ops::RangeInclusive<u32> {
    first.max(last.saturating_sub(59))..=last
}

pub(crate) fn refresh_status() {
    thread_local! { static START: std::time::Instant = std::time::Instant::now(); }
    let n = START.with(|start| start.elapsed().as_secs() as u32);
    let ticks = elapsed_ticks(TICK.get(), n);
    TICK.set(n.wrapping_add(1));
    unsafe {
        refresh_battery(ticks.clone().any(|t| should_poll_power_overlay(t, true, false)));
        let fly_open = fly::any_open();
        let push_ready = volume_push_ready();
        if ticks.clone().any(|t| should_poll_volume(t, false, fly_open, push_ready)) {
            poll_volume();
        }
        let up = !find_other("Shell_TrayWnd").is_null();
        // asked again only for a new shell window: it walks the process list
        thread_local!(static SHELL: Cell<usize> = const { Cell::new(usize::MAX) });
        let shell = GetShellWindow() as usize;
        if SHELL.replace(shell) != shell {
            SHELL_EXPLORER.store(nativebar_common::settings::explorer_shell(), Relaxed);
        }
        if EXPLORER_UP.swap(up, Relaxed) && !up {
            place(BAR.load(Relaxed) as HWND); // Explorer (started for Settings) is gone and took the reserved strip with it
            // icons that apps put into Explorer's (hidden) tray went with it: ask every app to register again, now with us.
            // The empty-tray check below misses this when some icons already reached the bar.
            announce();
        }
        if ticks.clone().any(|t| t % 4 == 1) {
            let pop = !up; // Explorer shows the pop-ups itself when it is there (#223)
            if pop {
                notif::poll(pop);
            }
        }
        lowbat::check(up);
        // Back off during startup, then retry once a minute only if the tray is empty.
        if TAPPS.with_borrow(|icons| ticks.clone().any(|t| announce_due(t, icons.len()))) {
            announce();
        }
        // The early startup reclaim can precede the last three registration
        // bursts. Coalesce their cleanup once, never on periodic empty-tray retries.
        if ticks.contains(&LAST_STARTUP_ANNOUNCEMENT) { residency::after_burst(); }
        if ticks.clone().any(|t| should_poll_wifi(t, false, fly_open)) { read_wifi() } else { show_wifi() }
    }
    unsafe {
        // icons of apps that died without NIM_DELETE
        let gone = TAPPS.with_borrow_mut(|t| {
            let n = t.len();
            t.retain(|x| {
                let alive = IsWindow(x.hwnd) != 0;
                if !alive {
                    icon_contrast::destroy_tray_icon(x.icon);
                }
                alive
            });
            t.len() != n
        });
        if gone {
            settings::tray_changed();
            fly_refresh(); // the open overflow flyout kept drawing the dead icon until the pointer moved over it (#737)
        }
        sync_host(); // kept in front of explorer's Shell_TrayWnd, over the bar
    }
    finish_eject_scan();
    if ticks.clone().any(|t| t % 15 == 7) {
        prune_eject_icons(); // sweep leftovers from missed NIM_DELETE / pre-startup unplug events
    }
}

/// Present devices Windows shows a Safely Remove Hardware icon for, by hotplug.dll's own rule: removable, not
/// surprise-removal-ok, not a dock device; started unless eject-supported. None when the list cannot be read, so
/// callers leave the icon alone.
fn has_hotplug_device() -> Option<bool> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_DRP_CAPABILITIES, CM_Get_DevNode_Registry_PropertyW, CM_Get_DevNode_Status, DIGCF_ALLCLASSES, DIGCF_PRESENT,
        DN_STARTED, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    };
    unsafe {
        let set = SetupDiGetClassDevsW(std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT);
        if set == 0 || set == -1 {
            return None;
        }
        let mut found = Some(false);
        let mut idx = 0u32;
        loop {
            let mut info: SP_DEVINFO_DATA = std::mem::zeroed();
            info.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
            if SetupDiEnumDeviceInfo(set, idx, &mut info) == 0 {
                if GetLastError() != ERROR_NO_MORE_ITEMS { found = None; }
                break;
            }
            idx += 1;
            let mut caps = 0u32;
            let mut caps_len = size_of::<u32>() as u32;
            let caps_ok = CM_Get_DevNode_Registry_PropertyW(info.DevInst, CM_DRP_CAPABILITIES, std::ptr::null_mut(), &mut caps as *mut _ as *mut _, &mut caps_len, 0) == 0;
            if !caps_ok {
                continue;
            }
            // Most nodes can be ruled out by capabilities alone. Only a
            // removable, non-ejectable candidate needs the second CM call.
            if is_hotplug_device(caps, || {
                let (mut status, mut problem): (u32, u32) = (0, 0);
                CM_Get_DevNode_Status(&mut status, &mut problem, info.DevInst, 0) == 0 && status & DN_STARTED != 0
            }) {
                found = Some(true);
                break;
            }
        }
        SetupDiDestroyDeviceInfoList(set);
        found
    }
}

/// hotplug.dll's rule for a device that belongs under the Safely Remove Hardware icon.
fn is_hotplug_device(capabilities: u32, started: impl FnOnce() -> bool) -> bool {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{CM_DEVCAP_DOCKDEVICE, CM_DEVCAP_EJECTSUPPORTED, CM_DEVCAP_REMOVABLE, CM_DEVCAP_SURPRISEREMOVALOK};
    capabilities & CM_DEVCAP_REMOVABLE != 0
        && capabilities & (CM_DEVCAP_DOCKDEVICE | CM_DEVCAP_SURPRISEREMOVALOK) == 0
        && (capabilities & CM_DEVCAP_EJECTSUPPORTED != 0 || started())
}

/// Whether this tray icon is Windows' Safely Remove Hardware icon: hotplug.dll registers it from a window of class
/// "HotPlugClass", which is the same in every language, unlike its tooltip.
fn is_hotplug_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = if hwnd.is_null() { 0 } else { unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) } };
    n > 0 && is_hotplug_class(&String::from_utf16_lossy(&buf[..n as usize]))
}

fn is_hotplug_class(class: &str) -> bool {
    class.eq_ignore_ascii_case("HotPlugClass")
}

type EjectIdentity = (usize, u32, u32, [u8; 16], usize);

struct EjectScan {
    version: u64,
    icons: Vec<EjectIdentity>,
    result: std::sync::mpsc::Receiver<Option<bool>>,
    repeat: bool,
}

thread_local! {
    static DEVICE_VERSION: Cell<u64> = const { Cell::new(0) };
    static SCAN: RefCell<Option<EjectScan>> = const { RefCell::new(None) };
}

pub(crate) fn note_device_change() {
    DEVICE_VERSION.set(DEVICE_VERSION.get().wrapping_add(1));
}

fn identity(x: &TIcon) -> EjectIdentity {
    (x.hwnd as usize, x.pid, x.uid, x.guid, x.icon as usize)
}

/// One enumeration at a time. The existing status tick collects the reply, so shutdown
/// can simply drop the channel and no worker ever handles UI objects or sends a pointer.
pub(crate) fn prune_eject_icons() {
    if SCAN.with_borrow_mut(|scan| scan.as_mut().is_some_and(|scan| { scan.repeat = true; true })) { return; }
    let icons: Vec<_> = TAPPS.with_borrow(|t| t.iter().filter(|x| is_hotplug_window(x.hwnd)).map(identity).collect());
    if icons.is_empty() { return; }
    let version = DEVICE_VERSION.get();
    let (tx, result) = std::sync::mpsc::channel();
    if shared::spawn(move || { let _ = tx.send(has_hotplug_device()); }) {
        SCAN.set(Some(EjectScan { version, icons, result, repeat: false }));
    }
}

fn may_remove(version: u64, current: u64, found: Option<bool>, icons: &[EjectIdentity], key: EjectIdentity) -> bool {
    version == current && found == Some(false) && icons.contains(&key)
}

fn finish_eject_scan() {
    let Some(scan) = SCAN.take() else { return };
    let found = match scan.result.try_recv() {
        Ok(v) => v,
        Err(std::sync::mpsc::TryRecvError::Empty) => return SCAN.set(Some(scan)),
        Err(_) => None,
    };
    if scan.repeat { prune_eject_icons(); }
    if found != Some(false) || scan.version != DEVICE_VERSION.get() { return; }
    unsafe {
        let removed = TAPPS.with_borrow_mut(|t| {
            let n = t.len();
            t.retain(|x| {
                if may_remove(scan.version, DEVICE_VERSION.get(), found, &scan.icons, identity(x))
                    && x.pid != 0 && tray::window_pid(x.hwnd) == x.pid && is_hotplug_window(x.hwnd) {
                    icon_contrast::destroy_tray_icon(x.icon);
                    false
                } else {
                    true
                }
            });
            t.len() != n
        });
        if removed {
            settings::tray_changed();
            fly_refresh();
            second::invalidate();
            InvalidateRect(BAR.load(Relaxed) as HWND, std::ptr::null(), 0);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn idle_stride_preserves_status_jobs_without_replaying_sleep() {
        let due = super::elapsed_ticks(5, 7);
        assert!(due.clone().any(|t| super::should_poll_wifi(t, false, false)));
        assert!(due.clone().any(|t| super::should_poll_power_overlay(t, true, false)));
        assert!(due.clone().any(|t| super::announce_due(t, 1)));
        assert_eq!(super::elapsed_ticks(10, 9).count(), 0);
        assert_eq!(super::elapsed_ticks(2, 86_400).count(), 60);
    }

    use super::*;

    #[test]
    fn only_the_hotplug_class_is_removed_not_any_tooltip_text() {
        assert!(is_hotplug_class("HotPlugClass"));
        assert!(is_hotplug_class("hotplugclass"));
        assert!(!is_hotplug_class("Safely Remove Hardware and Eject Media"));
        assert!(!is_hotplug_class(""));
        assert!(!is_hotplug_window(std::ptr::null_mut()));
    }

    #[test]
    fn hotplug_device_enumeration_succeeds_read_only() {
        assert!(has_hotplug_device().is_some());
    }

    #[test]
    fn hotplug_devices_follow_windows_own_rule() {
        const REMOVABLE: u32 = 4;
        const EJECT: u32 = 2;
        const DOCK: u32 = 8;
        const SURPRISE: u32 = 128;
        let unnecessary = || -> bool { panic!("capabilities alone decide this device") };
        assert!(is_hotplug_device(REMOVABLE, || true), "USB disk: removable and started");
        assert!(is_hotplug_device(REMOVABLE | EJECT, unnecessary), "eject-supported counts before it has started");
        assert!(!is_hotplug_device(EJECT, unnecessary), "ejectable but not removable");
        assert!(!is_hotplug_device(REMOVABLE | SURPRISE, unnecessary), "surprise-removal device such as a USB mouse: no icon");
        assert!(!is_hotplug_device(REMOVABLE | DOCK, unnecessary), "dock device");
        assert!(!is_hotplug_device(REMOVABLE, || false), "not started and not eject-supported");
    }

    #[test]
    fn status_polling_gates_respect_hidden_widgets_and_cadence() {
        // Volume: tick 0 seeds state; hidden widgets skip idle polls unless a flyout is active.
        let polls = |open, ready| (1..=60).filter(|&t| should_poll_volume(t, false, open, ready)).count();
        assert_eq!(polls(false, true), 4);
        assert_eq!(polls(true, true), 20);
        assert_eq!(polls(false, false), 20);
        assert!(elapsed_ticks(14, 16).any(|t| should_poll_volume(t, false, false, true)));
        assert!(should_poll_volume(0, true, false, false));
        assert!(!should_poll_volume(3, true, false, false));
        assert!(should_poll_volume(3, true, true, false));
        assert!(should_poll_volume(3, false, false, false));
        assert!(!should_poll_volume(1, false, false, false));
        assert!(!should_poll_volume(2, false, false, false));
        assert!(should_poll_volume(6, false, false, false));

        // Wi-Fi: tick 0 seeds state; polls every 6 s when visible or flyout open, skipped when hidden & idle.
        assert!(should_poll_wifi(0, true, false));
        assert!(!should_poll_wifi(6, true, false));
        assert!(should_poll_wifi(6, true, true));
        assert!(should_poll_wifi(6, false, false));
        assert!(!should_poll_wifi(3, false, false));

        // Power overlay: skipped on desktops without a battery or when OS battery saver is already active.
        assert!(!should_poll_power_overlay(0, false, false));
        assert!(!should_poll_power_overlay(5, false, false));
        assert!(!should_poll_power_overlay(0, true, true));
        assert!(!should_poll_power_overlay(5, true, true));
        assert!(should_poll_power_overlay(0, true, false));
        assert!(!should_poll_power_overlay(1, true, false));
        assert!(should_poll_power_overlay(5, true, false));
    }

    #[test]
    fn power_broadcast_refreshes_battery_and_handles_resume() {
        assert_eq!(power_broadcast_action(0x000A), PowerAction::Battery); // PBT_APMPOWERSTATUSCHANGE
        assert_eq!(power_broadcast_action(0x0007), PowerAction::Resume); // PBT_APMRESUMESUSPEND
        assert_eq!(power_broadcast_action(0x0012), PowerAction::Resume); // PBT_APMRESUMEAUTOMATIC
        assert_eq!(power_broadcast_action(0x0004), PowerAction::None); // PBT_APMSUSPEND
        assert_eq!(power_broadcast_action(0x8013), PowerAction::None); // PBT_POWERSETTINGCHANGE
    }

    #[test]
    fn unplug_result_requires_same_device_generation_and_icon() {
        let icon = (1, 2, 3, [4; 16], 5);
        assert!(may_remove(1, 1, Some(false), &[icon], icon));
        assert!(!may_remove(1, 2, Some(false), &[icon], icon));
        assert!(!may_remove(1, 1, None, &[icon], icon));
        assert!(!may_remove(1, 1, Some(true), &[icon], icon));
        assert!(!may_remove(1, 1, Some(false), &[icon], (1, 2, 3, [4; 16], 6)));
    }
}
