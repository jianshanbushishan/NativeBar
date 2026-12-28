//! topbar: core bar constants, option table, and shared thread-local/atomic state.
//! (split out of main.rs; shares its items through `super::*`).
use super::*;
pub(crate) const GOOD: u32 = winrust_common::style::GOOD;
pub(crate) const BAD: u32 = winrust_common::style::BAD;
pub(crate) const WARN: u32 = winrust_common::style::WARN;
pub(crate) const CALLBACK: u32 = WM_APP + 1;
pub(crate) const WM_MOUSELEAVE: u32 = 0x02A3;
pub(crate) const NO_WINDOW: u32 = 0x0800_0000;
pub(crate) const BAR_H: i32 = 48;
// hit-test results. Buttons (Start, pins, windows) are >= 0 in left-to-right order; tray apps are TAPP + index.
pub(crate) const NONE: i32 = -1;
pub(crate) const SEARCH: i32 = -10;
pub(crate) const TRASH: i32 = -40;
pub(crate) const TASKVIEW: i32 = -14;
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
    OPEN_BAR_SETTINGS_MSG.set(winrust_common::ipc::open_studio_msg());
    RELOAD_OPTS_MSG.set(winrust_common::ipc::reload_opts_msg());
    SANDBOX_STOP_MSG.set(winrust_common::ipc::sandbox_stop_msg());
    ChangeWindowMessageFilterEx(hwnd, TB_MSG.get(), MSGFLT_ALLOW, null_mut());
    ChangeWindowMessageFilterEx(hwnd, OPEN_BAR_SETTINGS_MSG.get(), MSGFLT_ALLOW, null_mut());
    ChangeWindowMessageFilterEx(hwnd, RELOAD_OPTS_MSG.get(), MSGFLT_ALLOW, null_mut());
    ChangeWindowMessageFilterEx(hwnd, SANDBOX_STOP_MSG.get(), MSGFLT_ALLOW, null_mut());
}
pub(crate) const GEAR_X: (i32, i32) = (6, 36);
pub(crate) const POW_R: i32 = -15;
pub(crate) const POW_S: i32 = -16;
pub(crate) const POW_H: i32 = -19;
pub(crate) const CPU_METER: i32 = -18;
pub(crate) const KEYB: i32 = -17;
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
pub(crate) const ALT_TAB: u32 = WM_APP + 11;
pub(crate) const WIN_TAB: u32 = WM_APP + 90;
pub(crate) const BAR_TOGGLE: u32 = WM_APP + 91;
pub(crate) const ALT_UP: u32 = WM_APP + 12;
pub(crate) static SWITCHING: AtomicBool = AtomicBool::new(false);
pub(crate) static HOT_TASKVIEW: AtomicBool = AtomicBool::new(false);
pub(crate) static FULLSCREEN: AtomicBool = AtomicBool::new(false);
pub(crate) static DESK_HIDE: AtomicBool = AtomicBool::new(false);
pub(crate) static BAR: AtomicIsize = AtomicIsize::new(0);
pub(crate) static HOST_HWND: AtomicIsize = AtomicIsize::new(0);
pub(crate) static CLOSING: AtomicBool = AtomicBool::new(false);
pub(crate) const WIN_NUM: u32 = WM_APP + 15;
pub(crate) const WIN_X: u32 = WM_APP + 17;
pub(crate) const FOCUS_WIN: u32 = WM_APP + 44;
pub(crate) const TOAST: u32 = WM_APP + 20;
pub(crate) const VOLUME_READ: u32 = WM_APP + 29;
pub(crate) const BRIGHTNESS_READ: u32 = WM_APP + 30;
pub(crate) const DESKTOP_CHANGED: u32 = WM_APP + 31;
pub(crate) const BRIGHTNESS_SET: u32 = WM_APP + 32;
pub(crate) const NEXT_LANG: u32 = WM_APP + 16;
pub(crate) const FLASH_TIMER: usize = 47;
pub(crate) const DIM_TIMER: usize = 49;
pub(crate) const DIM_CHANGED: u32 = WM_APP + 28;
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
    pub(crate) icon: HICON,
}
#[derive(Clone)]
pub(crate) struct Btn {
    pub(crate) pin: Option<usize>,
    pub(crate) wins: Vec<HWND>,
    pub(crate) icon: HICON,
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
    pub(crate) cb: u32,
    pub(crate) ver: u32,
    pub(crate) hidden: bool,
    pub(crate) standard_tip: bool,
    pub(crate) tip: String,
    pub(crate) overflow_key: String,
    pub(crate) key: String,
}
#[repr(C)]
pub(crate) struct Cds {
    pub(crate) dw: usize,
    pub(crate) cb: u32,
    pub(crate) p: *const u8,
}
/// The bar's small settings: a number in a file of its own, 0 = the default.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Opt {
    NoSearch, NoTaskView, NoGear, StartFirst, Keyboard, BigAltTab, HideDelay, SearchPill, FontPct, NoToasts,
    CpuWidget, MemWidget, NoAltHover, MenuClick, OwnMonitor, NoKill, NeverCombine, PreviewGlass, AppIconPx,
    NetWidget, FitContent, IndicatorStyle, StartGrid, StartAll, GroupClick, TrayIconPx, GpuWidget, RecycleBin,
    NoLang, NoStartPins, NoIconContrast, Spacing, PowerOrder, MidNew, CompactStats, FloatDock, StartRecent,
    NoMenuHints, DragCancel, NavigationIconPx, SecondNoStart, SecondNoPins, SecondNoTray, SecondNoClock,
    SecondNoWidgets, HideTrayIcons, Attention, NoStartSearch, DimIdle, DimStrength, DimDelay, NoNet, NoSound,
    NoClock, WheelWindow, NoChargeAnim, StartProgram, PreviewDelay, DockSpace, SideTitles, NoLowBattery,
    AltTabPointer, FlatBar, SystemIcons, HideStartPower, NoVolKeys, WheelVolIcon, HideSlide, SecondNoSearch,
    NoPowerConfirm, StartLogo, ClassicFlyouts, CalClock, CalNoNotifs, NoBarHibernate, OpenHere, JoinCopies,
    NoWinNum, CalJump, WheelBright,
}
pub(crate) const OPTS: [(Opt, &str); 80] = [
    (Opt::NoSearch, "topbar-no-search.txt"),
    (Opt::NoTaskView, "topbar-no-taskview.txt"),
    (Opt::NoGear, "topbar-no-gear.txt"),
    (Opt::StartFirst, "topbar-start-first.txt"),
    (Opt::Keyboard, "topbar-keyboard.txt"),
    (Opt::BigAltTab, "topbar-big-alttab.txt"),
    (Opt::HideDelay, "topbar-hide-delay.txt"),
    (Opt::SearchPill, "topbar-search-pill.txt"),
    (Opt::FontPct, "topbar-font-percent.txt"),
    (Opt::NoToasts, "topbar-no-toasts.txt"),
    (Opt::CpuWidget, "topbar-widget-cpu.txt"),
    (Opt::MemWidget, "topbar-widget-memory.txt"),
    (Opt::NoAltHover, "topbar-no-alttab-hover.txt"),
    (Opt::MenuClick, "topbar-menu-click.txt"),
    (Opt::OwnMonitor, "topbar-own-monitor.txt"),
    (Opt::NoKill, "topbar-no-kill.txt"),
    (Opt::NeverCombine, "topbar-never-combine.txt"),
    (Opt::PreviewGlass, "topbar-preview-glass.txt"),
    (Opt::AppIconPx, "topbar-app-icon-px.txt"),
    (Opt::NetWidget, "topbar-widget-network.txt"),
    (Opt::FitContent, "topbar-fit-content.txt"),
    (Opt::IndicatorStyle, "topbar-indicator-style.txt"),
    (Opt::StartGrid, "topbar-start-grid.txt"),
    (Opt::StartAll, "topbar-start-all-shortcuts.txt"),
    (Opt::GroupClick, "topbar-group-click.txt"),
    (Opt::TrayIconPx, "topbar-tray-icon-px.txt"),
    (Opt::GpuWidget, "topbar-widget-gpu.txt"),
    (Opt::RecycleBin, "topbar-recycle-bin.txt"),
    (Opt::NoLang, "topbar-no-lang.txt"),
    (Opt::NoStartPins, "topbar-no-start-pins.txt"),
    (Opt::NoIconContrast, "topbar-no-icon-contrast.txt"),
    (Opt::Spacing, "topbar-spacing.txt"),
    (Opt::PowerOrder, "topbar-power-order.txt"),
    (Opt::MidNew, "topbar-mid-click.txt"),
    (Opt::CompactStats, "topbar-compact-stats.txt"),
    (Opt::FloatDock, "topbar-float-dock.txt"),
    (Opt::StartRecent, "topbar-start-recent.txt"),
    (Opt::NoMenuHints, "topbar-no-menu-hints.txt"),
    (Opt::DragCancel, "topbar-drag-cancel.txt"),
    (Opt::NavigationIconPx, "topbar-navigation-icon-px.txt"),
    (Opt::SecondNoStart, "topbar-second-no-start.txt"),
    (Opt::SecondNoPins, "topbar-second-no-pins.txt"),
    (Opt::SecondNoTray, "topbar-second-no-tray.txt"),
    (Opt::SecondNoClock, "topbar-second-no-clock.txt"),
    (Opt::SecondNoWidgets, "topbar-second-no-widgets.txt"),
    (Opt::HideTrayIcons, "topbar-hide-tray-icons.txt"),
    (Opt::Attention, "topbar-attention.txt"),
    (Opt::NoStartSearch, "topbar-no-start-search.txt"),
    (Opt::DimIdle, "topbar-dim-idle.txt"),
    (Opt::DimStrength, "topbar-dim-strength.txt"),
    (Opt::DimDelay, "topbar-dim-delay.txt"),
    (Opt::NoNet, "topbar-no-network.txt"),
    (Opt::NoSound, "topbar-no-sound.txt"),
    (Opt::NoClock, "topbar-no-clock.txt"),
    (Opt::WheelWindow, "topbar-wheel-window.txt"),
    (Opt::NoChargeAnim, "topbar-no-charge-animation.txt"),
    (Opt::StartProgram, "topbar-start-program.txt"),
    (Opt::PreviewDelay, "topbar-preview-delay.txt"),
    (Opt::DockSpace, "topbar-dock-space.txt"),
    (Opt::SideTitles, "topbar-side-titles.txt"),
    (Opt::NoLowBattery, "topbar-no-low-battery.txt"),
    (Opt::AltTabPointer, "topbar-alttab-pointer.txt"),
    (Opt::FlatBar, "topbar-flat.txt"),
    (Opt::SystemIcons, "topbar-system-icons.txt"),
    (Opt::HideStartPower, "topbar-hide-start-power.txt"),
    (Opt::NoVolKeys, "topbar-no-volume-keys.txt"),
    (Opt::WheelVolIcon, "topbar-wheel-volume-icon.txt"),
    (Opt::HideSlide, "topbar-hide-slide.txt"),
    (Opt::SecondNoSearch, "topbar-second-no-search.txt"),
    (Opt::NoPowerConfirm, "topbar-no-power-confirm.txt"),
    (Opt::StartLogo, "topbar-start-icon.txt"),
    (Opt::ClassicFlyouts, "topbar-classic-flyouts.txt"),
    (Opt::CalClock, "topbar-cal-clock.txt"),
    (Opt::CalNoNotifs, "topbar-cal-no-notifs.txt"),
    (Opt::NoBarHibernate, "topbar-no-bar-hibernate.txt"),
    (Opt::OpenHere, "topbar-open-here.txt"),
    (Opt::JoinCopies, "topbar-join-copies.txt"),
    (Opt::NoWinNum, "topbar-no-win-num.txt"),
    (Opt::CalJump, "topbar-cal-jump.txt"),
    (Opt::WheelBright, "topbar-wheel-brightness.txt"),
];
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
    pub(crate) static BG_SNAP: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    pub(crate) static HV: RefCell<HashMap<i32, (f32, u64)>> = RefCell::new(HashMap::new());
    pub(crate) static BUSY: Cell<bool> = const { Cell::new(false) };
    pub(crate) static BAR_P: Cell<f32> = const { Cell::new(0.0) };
    pub(crate) static SCALE: Cell<f32> = const { Cell::new(0.0) };
    pub(crate) static FS_WND: Cell<isize> = const { Cell::new(0) };
    pub(crate) static OLD_STATE: Cell<usize> = const { Cell::new(ABS_ALWAYSONTOP as usize) };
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
    let named = [HOST_TIMER, FLASH_TIMER, DIM_TIMER, LANG_TIMER, UNLOCK_TIMER, tray::hover::TIMER, EJECT_TIMER];
    for (i, t) in named.iter().enumerate() { assert!(!used.contains(t) && !named[..i].contains(t), "{t}"); }
}
