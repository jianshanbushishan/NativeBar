//! topbar: a bar on every other monitor (#124), like Windows 11's: Start, the same pins and windows, the clock, and the
//! tray icons chosen for that monitor (#305). The system group stays on the main bar. On the Left and Right edges it
//! stands vertically along the monitor's height. A button with windows shows their previews on hover, and a click on one
//! with several steps through them. A right click opens the same menus as on the primary bar (app menu, the bar menu,
//! Start, the clock), next to this bar at the click.
use super::*;
use super::workarea::{bar_rect_edge, work_edge};
#[cfg(test)]
use super::workarea::{bar_rect, work};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HMONITOR, MONITORINFOEXW, MonitorFromPoint};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext};

thread_local! {
    pub(super) static FRAMES: RefCell<HashMap<HWND, Cell<FrameBuf>>> = RefCell::new(HashMap::new());
    pub(super) static BARS: RefCell<Vec<(HWND, [i32; 4])>> = const { RefCell::new(Vec::new()) }; // window and its monitor (l, t, r, b)
    pub(super) static HOT: Cell<(HWND, i32)> = const { Cell::new((null_mut(), NONE)) };
}

/// Explorer's taskbar `t` sits on the monitor that hosts the main bar: our bar replaces it there.
pub(crate) unsafe fn on_bar_monitor(t: HWND) -> bool {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(t, MONITOR_DEFAULTTONEAREST), &mut mi) != 0
        && [mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom] == crate::barmon::rect()
}

/// The monitor of `id` (`mon_id`) has a bar of its own. False for one without a taskbar: its windows go on the main bar.
pub(crate) fn has_bar(id: isize) -> bool {
    BARS.with_borrow(|bars| bars.iter().any(|(_, m)| monitor_key(*m) == id))
}

pub(crate) fn monitor_key(m: [i32; 4]) -> isize {
    let raw = ((m[0] as i64) << 32 | (m[1] as i64 & 0xffff_ffff)) as isize;
    if raw == 0 { isize::MIN + 1 } else { raw } // as mon_id: 0 is the main bar's mark
}

fn off_marker() -> PathBuf {
    appdata_file("nativebar-primary-only.txt")
}

pub(crate) fn enabled() -> bool {
    !off_marker().exists()
}

/// Tracks the secondary-monitor switch (`nativebar-primary-only.txt`), which lives outside `OPTS`. True when
/// NativeBar Settings changed it; explorer's taskbars come back where our bars go.
pub(crate) fn follow_settings() -> bool {
    static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
    let on = enabled();
    let now = u32::from(on);
    let old = LAST.swap(now, Relaxed);
    if !on && old & 1 != 0 {
        for &t in unsafe { tray() }.iter().skip(1).filter(|&&t| !unsafe { on_bar_monitor(t) }) {
            unsafe { give_back(t, OLD_STATE.get()) }; // our bars go: explorer's own come back on those monitors (not under the main bar)
        }
    }
    old != now
}

pub(crate) fn any_bar() -> bool { BARS.with_borrow(|bars| !bars.is_empty()) }

pub(crate) fn bars() -> Vec<(HWND, [i32; 4])> {
    BARS.with_borrow(|b| b.clone())
}

/// Whether `w` is the bar window of one of the other monitors.
pub(crate) fn is_bar(w: HWND) -> bool {
    BARS.with_borrow(|b| b.iter().any(|&(h, _)| h == w))
}

/// A mirrored pin can borrow a primary button's slot without owning any of its windows.
/// Recheck the actual monitor in case a window just moved and the model is still pending.
pub(crate) unsafe fn retain_local_windows(bar: HWND, wins: &mut Vec<HWND>) {
    filter_windows(wins, bar, opt(Opt::OwnMonitor) != 0, |w| MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST));
}

fn filter_windows(wins: &mut Vec<HWND>, bar: HWND, own: bool, monitor: impl Fn(HWND) -> HMONITOR) {
    if !own { return; }
    let here = monitor(bar);
    wins.retain(|&w| !here.is_null() && monitor(w) == here);
}

pub(super) fn rect([left, top, right, bottom]: [i32; 4]) -> RECT {
    RECT { left, top, right, bottom }
}

pub(super) const PER_MONITOR_V2: isize = -4; // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2

/// Runs `f` as the bar window `hwnd` of one monitor: per-monitor aware, so a pixel is a real pixel and `sc` scales by that
/// monitor's own DPI. The window used to be drawn at the primary monitor's scale and stretched by Windows, which made a
/// portrait monitor at 175 % soft and its icons and spacing differ from the main bar; drawn natively it is as sharp as that.
pub(super) unsafe fn at_monitor<R>(hwnd: HWND, f: impl FnOnce() -> R) -> R {
    let ctx = SetThreadDpiAwarenessContext(PER_MONITOR_V2 as _);
    let dpi = GetDpiForWindow(hwnd);
    let scale = SCALE.replace(if dpi == 0 { SCALE.get() } else { dpi as f32 / 96.0 });
    let out = f();
    SCALE.set(scale);
    SetThreadDpiAwarenessContext(ctx);
    out
}

pub(crate) fn clear_icons() { clock_width::forget(); }

/// The screen edge the bars currently stand on.
pub(crate) fn current_edge() -> workarea::Edge {
    match i18n::style::side() {
        i18n::style::Side::Left => workarea::Edge::Left,
        i18n::style::Side::Right => workarea::Edge::Right,
        _ if at_top() => workarea::Edge::Top,
        _ => workarea::Edge::Bottom,
    }
}

mod draw;
pub(crate) use draw::{button as draw_button, background as draw_background};
pub(crate) use vertical::button as draw_vertical_button;
mod layout;
mod monitors;
mod vertical;
mod wnd;
#[cfg(test)]
mod second_tests;

pub use monitors::others;
pub(crate) use layout::{button_at_cursor, tray_icon_rects};
pub(crate) use monitors::{drifted, invalidate, invalidate_opacity, keep_bar_awake, own_work_area, release, repair_work_areas, reserved_work_area, restore_work_areas, sync, update};

/// Where button `i` is on the bar of `w`'s monitor, on screen: a window there minimizes into it. None on the main bar's monitor.
pub(crate) unsafe fn button_rect(w: HWND, i: i32) -> Option<RECT> {
    let on = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
    let (bar, _) = bars().into_iter().find(|b| MonitorFromWindow(b.0, MONITOR_DEFAULTTONEAREST) == on)?;
    let c = at_monitor(bar, || wnd::button_cx(bar, i))?;
    let mut b: RECT = zeroed();
    GetWindowRect(bar, &mut b);
    let half = (b.right - b.left).min(b.bottom - b.top) / 2; // as long as the bar is thick
    Some(if vert() { RECT { top: c - half, bottom: c + half, ..b } } else { RECT { left: c - half, right: c + half, ..b } })
}

pub(crate) unsafe fn raise() {
    for (w, _) in bars() {
        if IsWindowVisible(w) != 0 {
            SetWindowPos(w, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}
pub(crate) use vertical::{menu_pos, panel_pos, panel_room, preview_pos, start_y};

/// The rectangle of the bar `hwnd` on the screen and that of its monitor, None for a window that is not one of these bars.
pub(crate) unsafe fn bar_and_monitor(hwnd: HWND) -> Option<(RECT, [i32; 4])> {
    let m = bars().into_iter().find(|b| b.0 == hwnd)?.1;
    let mut r: RECT = zeroed();
    (GetWindowRect(hwnd, &mut r) != 0).then_some((r, m))
}

/// The monitor a secondary bar belongs to (from its stored monitor rect, even while sliding off-screen).
pub(crate) unsafe fn monitor_of(hwnd: HWND) -> Option<HMONITOR> {
    let m = bars().into_iter().find(|b| b.0 == hwnd)?.1;
    Some(MonitorFromPoint(POINT { x: (m[0] + m[2]) / 2, y: (m[1] + m[3]) / 2 }, MONITOR_DEFAULTTONEAREST))
}

/// The bar and the button the pointer is on.
pub(crate) fn hovered() -> (HWND, i32) {
    HOT.get()
}
