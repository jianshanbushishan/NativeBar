//! Standalone Shell window commands. Only the bar thread reads the taskbar's
//! projection and work area caches. No application has to answer a message
//! synchronously for the hook or the bar to keep processing input.
use super::*;
use i18n::shortcuts::{self as sc, Action::*};
use std::sync::{Arc, OnceLock, Weak};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

pub(crate) const WINDOW_COMMAND: u32 = WM_APP + 194;
const MOVED: usize = u32::MAX as usize;
const ACTIONS: [sc::Action; 9] = [
    ShellSnapLeft, ShellSnapRight, ShellMaximize, ShellRestore, ShellMonitorLeft,
    ShellMonitorRight, ShellMinimizeAll, ShellMinimizeOthers, ShellLayouts,
];

pub(crate) fn shortcut(table: &sc::Table, mods: u32, vk: u32, standalone: bool) -> Option<usize> {
    if !standalone || sc::is_modifier_vk(vk) { return None; }
    ACTIONS.into_iter().find_map(|a| {
        let key = table[a as usize];
        // An existing remap in shortcuts.txt takes precedence over a newly
        // introduced default, including another window action's default.
        (key.matches(mods, vk) && (key != a.default() || !sc::ALL.iter().any(|&other|
            other.global() && table[other as usize] == key && other.default() != key))).then_some(a as usize)
    })
}

type Window = (HWND, u32);
type Tile = (Arc<OnceLock<RECT>>, RECT);

struct Entry {
    pid: u32,
    tile: Option<Tile>,
    // Removing or replacing the token cancels any delayed DPI correction.
    pending: Option<Arc<()>>,
}

impl Entry {
    fn new(pid: u32) -> Self { Self { pid, tile: None, pending: None } }
}

#[derive(Default)]
struct History {
    // A second Win+Home on the same foreground restores only this batch.
    anchor: Option<Window>,
    others: Vec<(Window, bool)>,
    // Destroy notifications only carry an HWND and also arrive for unrelated
    // windows. Index directly by handle, but never reuse a previous PID's state.
    windows: HashMap<HWND, Entry>,
}

impl History {
    fn entry(&mut self, (w, pid): Window) -> &mut Entry {
        let e = self.windows.entry(w).or_insert_with(|| Entry::new(pid));
        if e.pid != pid { *e = Entry::new(pid); }
        e
    }

    fn take_tile(&mut self, (w, pid): Window) -> Option<Tile> {
        self.windows.get_mut(&w).filter(|e| e.pid == pid)?.tile.take()
    }

    fn cancel(&mut self, (w, pid): Window) {
        if let Some(e) = self.windows.get_mut(&w).filter(|e| e.pid == pid) {
            e.pending = None;
            if e.tile.is_none() { self.windows.remove(&w); }
        }
    }

    // Completion can sit behind a newer request in the bar queue. Release
    // only a token whose worker has already dropped its weak reference.
    fn finished(&mut self, key: Window) {
        if self.windows.get(&key.0).and_then(|e| e.pending.as_ref()).is_some_and(|t| Arc::weak_count(t) == 0) {
            self.cancel(key);
        }
    }

    fn begin(&mut self, key: Window) -> Weak<()> {
        let token = Arc::new(());
        let current = Arc::downgrade(&token);
        self.entry(key).pending = Some(token);
        current
    }

    fn forget(&mut self, w: HWND) {
        self.windows.remove(&w);
        self.others.retain(|&((hw, _), _)| hw != w);
        if self.anchor.is_some_and(|(hw, _)| hw == w) {
            self.anchor = None;
            self.others.clear();
        }
    }

    fn take_batch(&mut self, anchor: Option<Window>) -> Option<Vec<(Window, bool)>> {
        let same = self.anchor.take() == anchor && anchor.is_some();
        let previous = std::mem::take(&mut self.others);
        same.then_some(previous)
    }

    fn remember(&mut self, key: Window, current: RECT, zoomed: bool, rect: RECT) {
        let e = self.entry(key);
        let previous = e.tile.take().filter(|(_, tile)| zoomed || close(current, *tile));
        let normal = previous.map(|(normal, _)| normal).unwrap_or_default();
        if !zoomed { let _ = normal.set(current); }
        e.tile = Some((normal, rect));
    }
}

thread_local! {
    static HISTORY: RefCell<History> = RefCell::new(History::default());
}

pub(crate) fn forget(w: HWND) {
    HISTORY.with_borrow_mut(|h| h.forget(w));
    drag::forget(w);
}

pub(super) fn cancel(w: HWND, pid: u32) {
    HISTORY.with_borrow_mut(|h| h.cancel((w, pid)));
}

fn app_frame(style: u32, ex: u32) -> bool {
    style & (WS_CHILD | WS_DISABLED) == 0 && !bare(style)
        && ex & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0
}

unsafe fn valid((w, pid): Window) -> bool {
    if pid == 0 || pid == std::process::id() || pid_of(w) != pid || IsWindowVisible(w) == 0
        || GetAncestor(w, GA_ROOT) != w || !app_frame(GetWindowLongW(w, GWL_STYLE) as u32, GetWindowLongW(w, GWL_EXSTYLE) as u32)
    { return false; }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(w, 14, &mut cloaked as *mut _ as _, 4);
    cloaked == 0
}

// The taskbar already excludes shell surfaces, hidden helpers, dialogs and
// parked workspaces. Recheck live styles and process identity even for a hit.
pub(super) unsafe fn eligible(w: HWND, pid: u32, required: u32) -> bool {
    workspaces::visible((w, pid)) && IsIconic(w) == 0 && valid((w, pid))
        && GetWindowLongW(w, GWL_STYLE) as u32 & required == required
}

pub(super) unsafe fn monitor_info(m: HMONITOR) -> Option<MONITORINFO> {
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    (GetMonitorInfoW(m, &mut info) != 0).then_some(info)
}

pub(crate) unsafe fn work_area(m: HMONITOR) -> Option<RECT> {
    let info = monitor_info(m)?;
    let screen = edges(info.rcMonitor);
    let reserved = if screen == BAR_SCREEN.get() {
        let (l, t, r, b) = BAR_WORK.get();
        (l < r && t < b).then_some([l, t, r, b])
    } else {
        second::reserved_work_area(screen)
    };
    let mut area = info.rcWork;
    if let Some([l, t, r, b]) = reserved {
        area.left = area.left.max(l);
        area.top = area.top.max(t);
        area.right = area.right.min(r);
        area.bottom = area.bottom.min(b);
    }
    (area.right > area.left && area.bottom > area.top).then_some(area)
}

pub(super) unsafe fn dpi(m: HMONITOR) -> i32 {
    let (mut x, mut y) = (0, 0);
    if GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) == 0 && x > 0 { x as i32 } else { 96 }
}

pub(super) fn edges(r: RECT) -> [i32; 4] { [r.left, r.top, r.right, r.bottom] }

pub(super) fn half(work: RECT, right: bool) -> RECT {
    let mid = work.left + (work.right - work.left) / 2;
    if right { RECT { left: mid, ..work } } else { RECT { right: mid, ..work } }
}

fn close(a: RECT, b: RECT) -> bool {
    edges(a).into_iter().zip(edges(b)).all(|(x, y)| x.abs_diff(y) <= 2)
}

// After an asynchronous restore, DWM can still report the old maximized
// frame. Reject the whole sample if it cannot belong to this outer rectangle.
fn visible_frame(outer: RECT, visible: RECT) -> RECT {
    let inset = |a: i32, b: i32| (0..=64).contains(&a.saturating_sub(b));
    if visible.left < visible.right && visible.top < visible.bottom
        && inset(visible.left, outer.left) && inset(visible.top, outer.top)
        && inset(outer.right, visible.right) && inset(outer.bottom, visible.bottom)
    { visible } else { outer }
}

/// DWMWA_EXTENDED_FRAME_BOUNDS omits the invisible resize margins that
/// SetWindowPos expects.
fn with_borders(target: RECT, outer: RECT, visible: RECT) -> RECT {
    RECT {
        left: target.left - (visible.left - outer.left),
        top: target.top - (visible.top - outer.top),
        right: target.right + (outer.right - visible.right),
        bottom: target.bottom + (outer.bottom - visible.bottom),
    }
}

/// Preserve logical size, then map the remaining space proportionally so
/// edge-aligned windows stay aligned even on a smaller or higher-DPI screen.
fn transfer(r: RECT, from: RECT, to: RECT, src: i32, dest: i32) -> RECT {
    let axis = |start: i32, end: i32, a: i32, b: i32, c: i32, d: i32| {
        let len = end - start;
        let room = d - c;
        let scaled = ((len as i64 * dest as i64 + (src / 2) as i64) / src as i64).clamp(1, room as i64) as i32;
        let free = (b - a - len).max(1);
        let pos = c + ((start - a).clamp(0, free) as i64 * (room - scaled) as i64 / free as i64) as i32;
        (pos, pos + scaled)
    };
    let (left, right) = axis(r.left, r.right, from.left, from.right, to.left, to.right);
    let (top, bottom) = axis(r.top, r.bottom, from.top, from.bottom, to.top, to.bottom);
    RECT { left, top, right, bottom }
}

unsafe fn measure(w: HWND) -> Option<(RECT, RECT)> {
    let mut outer: RECT = zeroed();
    if GetWindowRect(w, &mut outer) == 0 || outer.right <= outer.left || outer.bottom <= outer.top { return None; }
    Some((outer, visible_frame(outer, frame(w))))
}

unsafe fn position(w: HWND, target: RECT, outer: RECT, visible: RECT) -> bool {
    let r = with_borders(target, outer, visible);
    // A fixed-size app can still change displays. Let it decide whether
    // to change its size in response to WM_DPICHANGED.
    let size = if GetWindowLongW(w, GWL_STYLE) as u32 & WS_THICKFRAME == 0 { SWP_NOSIZE } else { 0 };
    SetWindowPos(w, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top,
        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS | size) != 0
}

#[derive(Clone, Copy)]
enum Placement {
    Tile(RECT),
    Display { from: RECT, to: RECT, src: i32, dest: i32 },
}

// Keep fast responses fast, then back off for a slow app. Poll only the
// condition and cancellation, never styles or DWM on every retry.
fn wait_for(live: impl Fn() -> bool, ready: impl Fn() -> bool, sleep: impl Fn(u64)) -> bool {
    for delay in [4, 8, 12, 16, 24, 32, 40, 48, 56] {
        if !live() { return false; }
        if ready() { return true; }
        sleep(delay);
    }
    live() && ready()
}

/// A maximized window must reach its normal frame before measuring its
/// borders. For monitor changes remeasure once after the app handles DPI.
/// Only the worker waits, only for a bounded interval, never at idle.
unsafe fn move_window((w, pid): Window, placement: Placement) {
    let raw = w as usize;
    let (token, normal) = HISTORY.with_borrow_mut(|h| {
        let token = h.begin((w, pid));
        (token, h.windows[&w].tile.as_ref().map(|(normal, _)| normal.clone()))
    });
    if !shared::spawn(move || unsafe {
        let w = raw as HWND;
        apply_move((w, pid), placement, &token, normal.as_deref());
        if token.strong_count() == 0 || CLOSING.load(Relaxed) { return; }
        drop(token);
        PostMessageW(BAR.load(Relaxed) as HWND, WINDOW_COMMAND, ((pid as usize) << 32) | MOVED, w as LPARAM);
    }) { cancel(w, pid); }
}

unsafe fn apply_move((w, pid): Window, placement: Placement, token: &Weak<()>, normal: Option<&OnceLock<RECT>>) {
    let current = || token.strong_count() != 0 && !CLOSING.load(Relaxed) && pid_of(w) == pid;
    let live = || current() && IsIconic(w) == 0 && valid((w, pid));
    let sleep = |ms| thread::sleep(std::time::Duration::from_millis(ms));
    if !live() { return; }
    let zoomed = IsZoomed(w) != 0;
    if zoomed && (ShowWindowAsync(w, SW_RESTORE) == 0 || !wait_for(current, || IsZoomed(w) == 0, sleep)) { return; }
    let Some((outer, visible)) = measure(w) else { return };
    if !live() || IsZoomed(w) != 0 { return; }
    // Capture the first restored frame before placing the tile for Win+Down.
    if let Some(normal) = normal { let _ = normal.set(visible); }
    let target = match placement {
        Placement::Tile(r) => r,
        Placement::Display { from, to, src, dest } => transfer(visible, from, to, src, dest),
    };
    let mon = MonitorFromRect(&target, MONITOR_DEFAULTTONULL);
    if mon.is_null() || !current() || !position(w, target, outer, visible) { return; }
    let display = matches!(placement, Placement::Display { .. });
    if !display && !zoomed { return; }
    let arrived = || MonitorFromWindow(w, MONITOR_DEFAULTTONULL) == mon;
    if !wait_for(current, arrived, sleep) { return; }
    sleep(24);
    if !live() || IsZoomed(w) != 0 || !arrived() { return; }
    let Some((outer, visible)) = measure(w) else { return };
    if !close(visible, target) && current() { position(w, target, outer, visible); }
    if zoomed && display && live() { ShowWindowAsync(w, SW_MAXIMIZE); }
}

/// The picker and drag preview both supply visible frame coordinates.
pub(crate) unsafe fn place(w: HWND, pid: u32, rect: RECT) {
    if !startup::standalone() || !eligible(w, pid, WS_THICKFRAME) || rect.left >= rect.right || rect.top >= rect.bottom { return; }
    let key = (w, pid);
    let current = frame(w);
    let zoomed = IsZoomed(w) != 0;
    HISTORY.with_borrow_mut(|h| h.remember(key, current, zoomed, rect));
    move_window(key, Placement::Tile(rect));
}

unsafe fn adjacent(key: Window, right: bool) {
    let m = MonitorFromWindow(key.0, MONITOR_DEFAULTTONEAREST);
    let Some(from) = work_area(m) else { return };
    let displays = barmon::all();
    if displays.len() < 2 { return; }
    let Some(info) = monitor_info(m) else { return };
    let Some(i) = displays.iter().position(|d| d.1 == edges(info.rcMonitor)) else { return };
    let n = displays.len();
    let [left, top, right, bottom] = displays[if right { (i + 1) % n } else { (i + n - 1) % n }].1;
    let next = MonitorFromRect(&RECT { left, top, right, bottom }, MONITOR_DEFAULTTONULL);
    let Some(to) = work_area(next) else { return };
    HISTORY.with_borrow_mut(|h| h.take_tile(key));
    move_window(key, Placement::Display { from, to, src: dpi(m), dest: dpi(next) });
}

unsafe fn minimize_group(anchor: Option<Window>) {
    let previous = HISTORY.with_borrow_mut(|h| h.take_batch(anchor));
    if let Some(batch) = previous {
        for (key @ (w, _), zoomed) in batch {
            if workspaces::visible(key) && valid(key) && IsIconic(w) != 0 {
                ShowWindowAsync(w, if zoomed { SW_SHOWMAXIMIZED } else { SW_SHOWNOACTIVATE });
            }
        }
        return;
    }
    let windows: Vec<_> = BTNS.with_borrow(|b| b.iter().flat_map(|b| b.wins.iter().copied()).collect());
    let mut others = Vec::new();
    for w in windows {
        let pid = pid_of(w);
        if Some((w, pid)) == anchor || !eligible(w, pid, WS_MINIMIZEBOX) { continue; }
        cancel(w, pid);
        let zoomed = IsZoomed(w) != 0;
        if ShowWindowAsync(w, SW_SHOWMINNOACTIVE) != 0 && anchor.is_some() { others.push(((w, pid), zoomed)); }
    }
    if !others.is_empty() {
        HISTORY.with_borrow_mut(|h| { h.anchor = anchor; h.others = others; });
    }
}

pub(crate) unsafe fn dispatch(command: WPARAM, window: LPARAM) {
    if !startup::standalone() || CLOSING.load(Relaxed) { return; }
    let (w, pid) = (window as HWND, (command >> 32) as u32);
    let id = command & u32::MAX as usize;
    if id == MOVED {
        HISTORY.with_borrow_mut(|h| h.finished((w, pid)));
        if pid != 0 && pid_of(w) == pid { events::window_move_ended(w); }
        return;
    }
    let Some(&action) = ACTIONS.iter().find(|&&a| a as usize == id) else { return };
    if action == ShellMinimizeAll { return minimize_group(None); }
    if GetForegroundWindow() != w { return; }
    if action == ShellLayouts && pid == std::process::id() && window_picker::is_layout(w) {
        return window_picker::close();
    }
    if !eligible(w, pid, 0) { return; }
    if matches!(action, ShellRestore | ShellMaximize) { cancel(w, pid); }
    let key = (w, pid);
    let style = GetWindowLongW(w, GWL_STYLE) as u32;
    match action {
        ShellSnapLeft | ShellSnapRight => {
            if let Some(work) = work_area(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST)) {
                place(w, pid, half(work, action == ShellSnapRight));
            }
        }
        ShellMaximize if style & WS_MAXIMIZEBOX != 0 => { ShowWindowAsync(w, SW_MAXIMIZE); }
        ShellRestore if IsZoomed(w) != 0 => { ShowWindowAsync(w, SW_RESTORE); }
        ShellRestore => {
            let current = frame(w);
            let remembered = HISTORY.with_borrow_mut(|h| h.take_tile(key));
            if let Some((normal, tile)) = remembered && let Some(&normal) = normal.get()
                && close(current, tile) && !close(normal, tile) && style & WS_THICKFRAME != 0
                && !MonitorFromRect(&normal, MONITOR_DEFAULTTONULL).is_null()
            {
                move_window(key, Placement::Tile(normal));
            } else if style & WS_MINIMIZEBOX != 0 { minimize(w); }
        }
        ShellMonitorLeft | ShellMonitorRight => adjacent(key, action == ShellMonitorRight),
        ShellMinimizeOthers => minimize_group(Some(key)),
        ShellLayouts if style & WS_THICKFRAME != 0 => crate::window_picker::show(w, pid),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT { left: -1450, top: 32, right: -9, bottom: 1000 };

    #[test]
    fn slow_moves_back_off_and_stop_as_soon_as_cancelled() {
        let elapsed = Cell::new(0u64);
        let polls = Cell::new(0);
        let sleep = |ms| elapsed.set(elapsed.get() + ms);
        assert!(wait_for(|| true, || true, sleep));
        assert_eq!(elapsed.get(), 0);
        assert!(!wait_for(|| elapsed.get() < 12, || false, sleep));
        assert_eq!(elapsed.get(), 12);
        elapsed.set(0);
        assert!(!wait_for(|| true, || { polls.set(polls.get() + 1); false }, sleep));
        assert_eq!((elapsed.get(), polls.get()), (240, 10));
    }

    #[test]
    fn completing_old_move_keeps_newer_worker_and_releases_finished_tokens() {
        let mut h = History::default();
        let key = (15 as HWND, 111);
        drop(h.begin(key));
        let current = h.begin(key);
        h.finished(key);
        assert!(current.upgrade().is_some());
        drop(current);
        h.finished(key);
        assert!(h.windows.is_empty());
        h.remember(key, WORK, false, half(WORK, true));
        drop(h.begin(key));
        h.finished(key);
        assert!(h.windows[&key.0].pending.is_none());
        assert!(h.take_tile(key).is_some());
    }

    #[test]
    fn delayed_dpi_corrections_only_apply_to_the_latest_move_of_a_live_window() {
        let mut h = History::default();
        let first = h.begin((7 as HWND, 91));
        let other = h.begin((8 as HWND, 91));
        let latest = h.begin((7 as HWND, 91));
        assert!(first.upgrade().is_none());
        assert!(latest.upgrade().is_some());
        h.forget(7 as HWND);
        assert!(latest.upgrade().is_none());
        assert!(other.upgrade().is_some());
    }

    #[test]
    fn recycled_handles_cannot_inherit_old_tiles_or_delayed_corrections() {
        let mut h = History::default();
        let old = (71 as HWND, 35);
        let new = (old.0, 36);
        h.remember(old, WORK, false, half(WORK, true));
        let original = h.begin(old);
        assert!(h.take_tile(new).is_none());
        let replacement = h.begin(new);
        assert!(original.upgrade().is_none());
        assert!(h.take_tile(new).is_none());
        h.cancel(old);
        assert!(replacement.upgrade().is_some());
        h.cancel(new);
        assert!(replacement.upgrade().is_none());
        assert!(h.windows.is_empty());
    }

    #[test]
    fn omit_noninteractive_and_borderless_windows() {
        assert!(app_frame(WS_OVERLAPPEDWINDOW, 0));
        assert!(app_frame(WS_POPUP | WS_THICKFRAME, WS_EX_APPWINDOW));
        assert!(!app_frame(WS_POPUP, 0));
        assert!(!app_frame(WS_CHILD | WS_OVERLAPPEDWINDOW, 0));
        assert!(!app_frame(WS_DISABLED | WS_OVERLAPPEDWINDOW, 0));
        assert!(!app_frame(WS_OVERLAPPEDWINDOW, WS_EX_TOOLWINDOW));
        assert!(!app_frame(WS_OVERLAPPEDWINDOW, WS_EX_NOACTIVATE));
    }

    #[test]
    fn halves_cover_odd_width_work_area_with_no_gap_and_correct_invisible_borders() {
        let left = half(WORK, false);
        let right = half(WORK, true);
        assert_eq!(edges(left), [-1450, 32, -730, 1000]);
        assert_eq!(edges(right), [-730, 32, -9, 1000]);
        let outer = RECT { left: 10, top: 15, right: 520, bottom: 471 };
        let visible = RECT { left: 18, top: 15, right: 512, bottom: 463 };
        assert_eq!(edges(visible_frame(outer, visible)), edges(visible));
        assert_eq!(edges(visible_frame(outer, RECT { right: 1920, ..visible })), edges(outer));
        assert_eq!(edges(visible_frame(outer, RECT { bottom: 12, ..visible })), edges(outer));
        assert_eq!(edges(with_borders(left, outer, visible)), [-1458, 32, -722, 1008]);
        assert_eq!(edges(with_borders(left, outer, outer)), edges(left));
    }

    #[test]
    fn moving_across_displays_scales_then_clamps_to_the_destination_work_area() {
        let from = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let docked = RECT { left: 1520, top: 840, ..from };
        assert_eq!(edges(transfer(docked, from, WORK, 96, 144)), [-609, 700, -9, 1000]);
        assert_eq!(edges(transfer(from, from, WORK, 96, 144)), edges(WORK));
        let outside = RECT { left: -400, top: -20, right: 200, bottom: 100 };
        assert_eq!(edges(transfer(outside, from, WORK, 144, 96)), [-1450, 32, -1050, 112]);
    }

    #[test]
    fn repeated_tiling_keeps_original_geometry_until_a_manual_move_or_destroy() {
        let key = (7 as HWND, 102);
        let mut h = History::default();
        let original = RECT { left: -1024, top: 200, right: -512, bottom: 750 };
        let (left, right) = (half(WORK, false), half(WORK, true));
        h.remember(key, original, false, left);
        h.remember(key, left, false, right);
        let normal = |h: &History| h.windows[&key.0].tile.as_ref().unwrap().0.clone();
        assert_eq!(edges(*normal(&h).get().unwrap()), edges(original));
        let manual = RECT { left: -1150, ..original };
        h.remember(key, manual, false, left);
        assert_eq!(edges(*normal(&h).get().unwrap()), edges(manual));
        h.forget(key.0);
        h.remember(key, WORK, true, left);
        assert!(normal(&h).get().is_none());
        assert!(normal(&h).set(original).is_ok());
        h.remember(key, left, false, right);
        assert_eq!(edges(*normal(&h).get().unwrap()), edges(original));
        h.forget(key.0);
        assert!(h.windows.is_empty());
    }

    #[test]
    fn restore_others_checks_anchor_identity_and_forgets_destroyed_members() {
        let anchor = (13 as HWND, 156);
        let normal = (17 as HWND, 156);
        let zoomed = (19 as HWND, 188);
        let batch = || History { anchor: Some(anchor), others: vec![(normal, false), (zoomed, true)], ..History::default() };
        let mut h = batch();
        h.forget(normal.0);
        assert_eq!(h.take_batch(Some(anchor)), Some(vec![(zoomed, true)]));
        assert_eq!(h.take_batch(Some(anchor)), None);
        assert_eq!(batch().take_batch(Some((anchor.0, 157))), None);
        assert_eq!(batch().take_batch(None), None);
        let mut h = batch();
        h.forget(anchor.0);
        assert_eq!(h.take_batch(Some(anchor)), None);
    }
}
