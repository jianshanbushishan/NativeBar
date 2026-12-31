//! topbar: core bar constants, option table, and shared thread-local/atomic state.
//! (split out of main.rs; shares its items through `super::*`).
use super::*;
pub(crate) const GOOD: u32 = nativebar_common::style::GOOD;
pub(crate) const BAD: u32 = nativebar_common::style::BAD;
pub(crate) const WARN: u32 = nativebar_common::style::WARN;
pub(crate) const CALLBACK: u32 = WM_APP + 1;
pub(crate) const WM_MOUSELEAVE: u32 = 0x02A3;
pub(crate) const NO_WINDOW: u32 = 0x0800_0000;
pub(crate) const BAR_H: i32 = 48;
// hit-test results. Buttons (Start, pins, windows) are >= 0 in left-to-right order; tray apps are TAPP + index.
pub(crate) const NONE: i32 = -1;
pub(crate) const TASKVIEW: i32 = -14;
pub(crate) const NOTES_I: i32 = -15;
pub(crate) const POMO_I: i32 = -16;
pub(crate) const CLOCK: i32 = -4;
pub(crate) const LANG: i32 = -6;
pub(crate) const WIFI_I: i32 = -7;
pub(crate) const VOL_I: i32 = -8;
pub(crate) const BAT_I: i32 = -9;
pub(crate) const TAPP: i32 = -1000;
pub(crate) const SHOWDESK: i32 = -13;
pub(crate) const GEAR: i32 = -12;
/// Registers shell and Settings IPC messages on the main bar window and allows them through UIPI.
pub(crate) unsafe fn register_bar_msgs(hwnd: HWND) {
    TB_MSG.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    OPEN_BAR_SETTINGS_MSG.set(nativebar_common::ipc::open_studio_msg());
    RELOAD_OPTS_MSG.set(nativebar_common::ipc::reload_opts_msg());
    SANDBOX_STOP_MSG.set(nativebar_common::ipc::sandbox_stop_msg());
    ChangeWindowMessageFilterEx(hwnd, TB_MSG.get(), MSGFLT_ALLOW, null_mut());
    ChangeWindowMessageFilterEx(hwnd, OPEN_BAR_SETTINGS_MSG.get(), MSGFLT_ALLOW, null_mut());
    ChangeWindowMessageFilterEx(hwnd, RELOAD_OPTS_MSG.get(), MSGFLT_ALLOW, null_mut());
    ChangeWindowMessageFilterEx(hwnd, SANDBOX_STOP_MSG.get(), MSGFLT_ALLOW, null_mut());
}
pub(crate) const GEAR_X: (i32, i32) = (6, 36);
pub(crate) const NOTES_BAR_W: i32 = 36;
pub(crate) const POMO_BAR_W: i32 = 76;
pub(crate) const POMO_VERT_H: i32 = 44;
// The right group: language label, then one pill with wifi, volume and (on a laptop) battery with percentage.
pub(crate) const SYS_LANG: i32 = 42;
pub(crate) const SYS_WIFI: i32 = 32;
pub(crate) const SYS_VOL: i32 = 22;
pub(crate) const SYS_BAT_W: i32 = 22;
pub(crate) const SYS_BAT_PCT: i32 = 40;
pub(crate) const SYS_BAT: i32 = SYS_BAT_W + 8 + SYS_BAT_PCT;
pub(crate) const SYS_END: i32 = 2;
pub(crate) const CLOCK_PAD: i32 = 6;
pub(crate) const CLOCK_MIN: i32 = 72;
pub(crate) const SYS_GRP: i32 = -11;
pub(crate) const START_CHANGED: u32 = WM_APP + 22;
pub(crate) const WIN_START: u32 = WM_APP + 10;
pub(crate) const WIN_TAB: u32 = WM_APP + 90;
pub(crate) const BAR_TOGGLE: u32 = WM_APP + 91;
pub(crate) const BAR_NOTES: u32 = WM_APP + 92;
pub(crate) const NOTES_READY: u32 = WM_APP + 185;
pub(crate) const NOTES_SYNC: u32 = WM_APP + 186;
pub(crate) const NOTES_STATUS: u32 = WM_APP + 188;
pub(crate) static HOT_TASKVIEW: AtomicBool = AtomicBool::new(false);
pub(crate) static FULLSCREEN: AtomicBool = AtomicBool::new(false);
pub(crate) static DESK_HIDE: AtomicBool = AtomicBool::new(false);
pub(crate) static BAR: AtomicIsize = AtomicIsize::new(0);
pub(crate) static HOST_HWND: AtomicIsize = AtomicIsize::new(0);
pub(crate) static CLOSING: AtomicBool = AtomicBool::new(false);
pub(crate) const WIN_NUM: u32 = WM_APP + 15;
pub(crate) const WIN_X: u32 = WM_APP + 17;
pub(crate) const TOAST: u32 = WM_APP + 20;
pub(crate) const VOLUME_READ: u32 = WM_APP + 29;
pub(crate) const BRIGHTNESS_READ: u32 = WM_APP + 30;
pub(crate) const DESKTOP_CHANGED: u32 = WM_APP + 31;
pub(crate) const BRIGHTNESS_SET: u32 = WM_APP + 32;
pub(crate) const NEXT_LANG: u32 = WM_APP + 16;
pub(crate) const FLASH_TIMER: usize = 47;
pub(crate) const LANG_TIMER: usize = 10;
pub(crate) const LANG_READY: u32 = WM_APP + 21;
pub(crate) const HDR_DONE: u32 = WM_APP + 45;
pub(crate) const VOLKEY: u32 = WM_APP + 14;
pub(crate) const WIN_PANEL: u32 = WM_APP + 39;
pub(crate) const EXPLORER_GONE: u32 = WM_APP + 24;
pub(crate) const CLOSE_HOST: u32 = WM_APP + 27;
pub(crate) const HOST_TIMER: usize = 48;
pub(crate) const EJECT_TIMER: usize = 60;
pub(crate) static EXPLORER_UP: AtomicBool = AtomicBool::new(true);
pub(crate) fn system_switcher() -> bool {
    EXPLORER_UP.load(Relaxed) || SHELL_EXPLORER.load(Relaxed)
}
pub(crate) struct Pin {
    pub(crate) lnk: Vec<u16>,
    pub(crate) target: String,
    pub(crate) args: String,
    pub(crate) aumid: String,
    pub(crate) revision: u64, // immutable shortcut instance, survives pin reorder
}
#[derive(Clone)]
pub(crate) struct Btn {
    pub(crate) pin: Option<usize>,
    pub(crate) wins: Vec<HWND>,
    pub(crate) mon: isize,
    pub(crate) title: String,
}
/// One notification-area icon, as an app registered it through Shell_NotifyIcon.
pub(crate) struct TIcon {
    pub(crate) hwnd: HWND,
    pub(crate) uid: u32,
    pub(crate) guid: [u8; 16],
    pub(crate) pid: u32,
    pub(crate) icon: HICON,
    pub(crate) blink: tray_icon::Blink,
    pub(crate) cb: u32,
    pub(crate) ver: u32,
    pub(crate) hidden: bool,
    pub(crate) standard_tip: bool,
    pub(crate) tip: String,
    pub(crate) overflow_key: String,
    pub(crate) key: String,
}
impl TIcon {
    pub(crate) fn visible_icon(&self) -> HICON {
        if self.blink.off() { null_mut() } else { self.icon }
    }
}
#[repr(C)]
pub(crate) struct Cds {
    pub(crate) dw: usize,
    pub(crate) cb: u32,
    pub(crate) p: *const u8,
}
pub(crate) use nativebar_common::profile::bar_options::{Opt, OPTS};
thread_local! {
    pub(crate) static HOST: Cell<HWND> = const { Cell::new(null_mut()) };
    pub(crate) static SKIP: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    pub(crate) static PINS: RefCell<Vec<Pin>> = const { RefCell::new(Vec::new()) };
    pub(crate) static BTNS: RefCell<Vec<Btn>> = const { RefCell::new(Vec::new()) };
    pub(crate) static BUTTON_ORDER: RefCell<Vec<DragButton>> = const { RefCell::new(Vec::new()) };
    pub(crate) static TAPPS: RefCell<Vec<TIcon>> = const { RefCell::new(Vec::new()) };
    pub(crate) static SHOWN: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
    pub(crate) static TRAYFLY: Cell<HWND> = const { Cell::new(null_mut()) };
    pub(crate) static HOT: Cell<i32> = const { Cell::new(NONE) };
    pub(crate) static ORDER: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    pub(crate) static BG_SNAP: RefCell<crate::paint::Backdrop> = const { RefCell::new(crate::paint::Backdrop::EMPTY) };
    pub(crate) static HV: RefCell<HashMap<i32, (f32, u64)>> = RefCell::new(HashMap::new());
    pub(crate) static BUSY: Cell<bool> = const { Cell::new(false) };
    pub(crate) static BAR_P: Cell<f32> = const { Cell::new(0.0) };
    pub(crate) static SCALE: Cell<f32> = const { Cell::new(0.0) };
    pub(crate) static FS_WND: Cell<isize> = const { Cell::new(0) };
    pub(crate) static OLD_STATE: Cell<Option<usize>> = const { Cell::new(None) };
    pub(crate) static BAT: Cell<(i32, bool)> = const { Cell::new((-1, false)) };
    pub(crate) static VOL: Cell<(i32, bool)> = const { Cell::new((-1, false)) };
    pub(crate) static WIFI: Cell<i32> = const { Cell::new(-1) };
    pub(crate) static INET: Cell<bool> = const { Cell::new(true) };
    pub(crate) static TB_MSG: Cell<u32> = const { Cell::new(0) };
    pub(crate) static OPEN_BAR_SETTINGS_MSG: Cell<u32> = const { Cell::new(0) };
    pub(crate) static RELOAD_OPTS_MSG: Cell<u32> = const { Cell::new(0) };
    pub(crate) static SANDBOX_STOP_MSG: Cell<u32> = const { Cell::new(0) };
    pub(crate) static EXP_TRAY: Cell<HWND> = const { Cell::new(null_mut()) };
    pub(crate) static OVERLAYS: RefCell<Vec<(HWND, HICON)>> = const { RefCell::new(Vec::new()) };
    pub(crate) static FLASH: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
    pub(crate) static FLASH_ON: Cell<bool> = const { Cell::new(true) };
}
pub(crate) static SCALE_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3F80_0000);
pub(crate) const FCELL: i32 = 38;

#[test]
fn named_bar_timers_do_not_reuse_a_number_of_bar_timer() {
    let used: Vec<usize> = include_str!("bar_timer.rs").split("wp == ").skip(1)
        .filter_map(|s| s.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).collect();
    assert!(used.contains(&45));
    let named = [HOST_TIMER, FLASH_TIMER, LANG_TIMER, UNLOCK_TIMER, tray::hover::TIMER, EJECT_TIMER];
    for (i, t) in named.iter().enumerate() { assert!(!used.contains(t) && !named[..i].contains(t), "{t}"); }
}
