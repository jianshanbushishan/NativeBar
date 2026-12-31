//! During a mouse move, listen for location changes on that application's
//! thread only. No timer, raw input hook or global location subscription.
use super::*;
use manage::{dpi, edges, eligible, half, monitor_info};
use std::rc::Rc;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};

// A move can deliver hundreds of location notifications on the same
// display. Query DPI once per display crossing and work area only at an
// edge. Release always rechecks the live display and its reservations.
#[derive(Clone, Copy)]
struct Display {
    monitor: HMONITOR,
    screen: RECT,
    threshold: i32,
    work: Option<RECT>,
}

impl Display {
    fn at(cached: Option<Self>, p: POINT, read: impl FnOnce() -> Option<Self>) -> Option<Self> {
        cached.filter(|d| contains(d.screen, p)).or_else(read)
    }

    fn tile(&mut self, p: POINT, read: impl FnOnce() -> Option<RECT>) -> Option<(RECT, bool)> {
        zone(self.screen, self.screen, p, self.threshold)?;
        if self.work.is_none() { self.work = read(); }
        zone(self.screen, self.work?, p, self.threshold)
    }
}

struct Drag {
    w: HWND,
    pid: u32,
    initial: RECT,
    hook: HWINEVENTHOOK,
    display: Cell<Option<Display>>,
    overlay: Cell<HWND>,
    shown: Cell<Option<[i32; 4]>>,
    updating: Cell<bool>,
}

thread_local! {
    // The middle-click hook also watches moves without an edge preview.
    static MOVING: Cell<HWND> = const { Cell::new(null_mut()) };
    static DRAG: RefCell<Option<Rc<Drag>>> = const { RefCell::new(None) };
}

impl Drop for Drag {
    fn drop(&mut self) {
        unsafe {
            UnhookWinEvent(self.hook);
            if !self.overlay.get().is_null() { DestroyWindow(self.overlay.get()); }
        }
    }
}

fn contains(r: RECT, p: POINT) -> bool {
    p.x >= r.left && p.y >= r.top && p.x < r.right && p.y < r.bottom
}

// A corner takes priority over both of its edges. Detect edges on the
// physical display, then build the preview inside its reserved work area.
fn zone(screen: RECT, work: RECT, p: POINT, threshold: i32) -> Option<(RECT, bool)> {
    if !contains(screen, p) { return None; }
    let top = p.y - screen.top < threshold;
    let bottom = screen.bottom - p.y <= threshold;
    let right = screen.right - p.x <= threshold;
    if !right && p.x - screen.left >= threshold { return top.then_some((work, true)); }
    let mut r = half(work, right);
    let mid = work.top + (work.bottom - work.top) / 2;
    if top { r.bottom = mid; }
    if bottom { r.top = mid; }
    Some((r, false))
}

fn moved(initial: RECT, now: RECT) -> bool {
    now.right - now.left == initial.right - initial.left && now.bottom - now.top == initial.bottom - initial.top
        && (now.left != initial.left || now.top != initial.top)
}

unsafe fn primary_down() -> bool {
    let button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
    GetAsyncKeyState(button as i32) < 0
}

impl Drag {
    unsafe fn target(&self, release: bool) -> Option<(RECT, bool)> {
        let mut current: RECT = zeroed();
        let mut cursor: POINT = zeroed();
        if EXPLORER_UP.load(Relaxed) || CLOSING.load(Relaxed) || GetForegroundWindow() != self.w
            || IsZoomed(self.w) != 0 || GetAsyncKeyState(VK_ESCAPE as i32) < 0
            || GetWindowRect(self.w, &mut current) == 0 || !moved(self.initial, current)
            || GetCursorPos(&mut cursor) == 0
        { return None; }
        let cached = if release { None } else { self.display.get() };
        let mut display = Display::at(cached, cursor, || {
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONULL);
            let screen = monitor_info(monitor)?.rcMonitor;
            Some(Display { monitor, screen, threshold: (dpi(monitor) * 10 + 48) / 96, work: None })
        })?;
        let monitor = display.monitor;
        let tile = display.tile(cursor, || work_area(monitor));
        self.display.set(Some(display));
        let (target, full) = tile?;
        if !release { return Some((target, false)); }
        if !eligible(self.w, self.pid, WS_THICKFRAME) { return None; }
        let maximize = full && GetWindowLongW(self.w, GWL_STYLE) as u32 & WS_MAXIMIZEBOX != 0
            && MonitorFromWindow(self.w, MONITOR_DEFAULTTONULL) == monitor;
        Some((target, maximize))
    }

    unsafe fn update(&self) {
        let target = if primary_down() { self.target(false).map(|(r, _)| edges(r)) } else { None };
        if target == self.shown.replace(target) { return; }
        let Some([l, t, r, b]) = target else {
            if !self.overlay.get().is_null() { ShowWindow(self.overlay.get(), SW_HIDE); }
            return;
        };
        if self.overlay.get().is_null() {
            let class = wide("NativeBarSnapPreview");
            let instance = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW), hInstance: instance, lpszClassName: class.as_ptr(),
                hbrBackground: GetSysColorBrush(COLOR_HIGHLIGHT), ..zeroed()
            };
            if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS { return; }
            let overlay = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                class.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), instance, null(),
            );
            if overlay.is_null() { return; }
            if SetLayeredWindowAttributes(overlay, 0, 62, LWA_ALPHA) == 0 {
                DestroyWindow(overlay);
                return;
            }
            self.overlay.set(overlay);
        }
        SetWindowPos(self.overlay.get(), HWND_TOPMOST, l, t, r - l, b - t, SWP_SHOWWINDOW | SWP_NOACTIVATE);
    }
}

unsafe extern "system" fn location(hook: HWINEVENTHOOK, _: u32, w: HWND, id: i32, child: i32, _: u32, _: u32) {
    if id != 0 || child != 0 { return; }
    // Creating/showing an overlay can dispatch end, destroy or another
    // start. Never put the old drag back after a nested callback cancelled it.
    let Some(drag) = DRAG.with_borrow(|d| d.as_ref().filter(|d| d.w == w && d.hook == hook).cloned()) else { return };
    if drag.updating.replace(true) { return; }
    drag.update();
    drag.updating.set(false);
}

fn end_move(moving: &Cell<HWND>, w: HWND) -> bool {
    if w.is_null() || moving.get() != w { return false; }
    moving.set(null_mut());
    true
}

pub(super) fn forget(w: HWND) {
    // A process exiting mid-drag can omit EVENT_SYSTEM_MOVESIZEEND. Don't
    // leave its middle-click mouse hook active on the rest of the desktop.
    if MOVING.with(|m| end_move(m, w)) { unsafe { drag_watch(false); } }
    if DRAG.with_borrow(|d| d.as_ref().is_some_and(|d| d.w == w)) { DRAG.take(); }
}

pub(super) unsafe fn watch(w: HWND, start: bool) {
    if !start {
        if !MOVING.with(|m| end_move(m, w)) { return; }
        drag_watch(false);
        if DRAG.with_borrow(|d| d.as_ref().is_some_and(|d| d.w == w))
            && let Some(drag) = DRAG.take() && !primary_down()
            && let Some((rect, maximize)) = drag.target(true)
        {
            if maximize { ShowWindowAsync(w, SW_MAXIMIZE); }
            else { place(w, drag.pid, rect); }
        }
        return;
    }
    MOVING.set(w);
    drag_watch(true);
    DRAG.take();
    let mut pid = 0;
    let tid = GetWindowThreadProcessId(w, &mut pid);
    let mut initial: RECT = zeroed();
    if tid == 0 || EXPLORER_UP.load(Relaxed) || !primary_down() || !eligible(w, pid, WS_THICKFRAME)
        || GetWindowRect(w, &mut initial) == 0 { return; }
    manage::cancel(w, pid);
    let hook = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, null_mut(),
        Some(location), pid, tid, WINEVENT_OUTOFCONTEXT);
    if !hook.is_null() && MOVING.get() != w {
        UnhookWinEvent(hook);
    } else if !hook.is_null() {
        DRAG.set(Some(Rc::new(Drag {
            w, pid, initial, hook, display: Cell::new(None), overlay: Cell::new(null_mut()),
            shown: Cell::new(None), updating: Cell::new(false),
        })));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destruction_ends_the_matching_move_once_without_stopping_a_newer_drag() {
        let old = 84 as HWND;
        let new = 85 as HWND;
        let moving = Cell::new(old);
        assert!(!end_move(&moving, new));
        assert!(end_move(&moving, old));
        assert!(!end_move(&moving, old));
        moving.set(new);
        assert!(!end_move(&moving, old));
        assert!(end_move(&moving, new));
    }

    #[test]
    fn drag_reuses_monitor_and_edge_reservations_but_refreshes_on_crossing_and_release() {
        let screen = RECT { left: -1200, top: 0, right: 0, bottom: 800 };
        let work = RECT { bottom: 752, ..screen };
        let left = Display { monitor: null_mut(), screen, threshold: 10, work: None };
        let center = POINT { x: -500, y: 200 };
        let edge = POINT { x: -1, y: 200 };
        let mut d = Display::at(None, center, || Some(left)).unwrap();
        assert!(d.tile(center, || panic!("not near an edge")).is_none());
        for _ in 0..100 {
            d = Display::at(Some(d), edge, || panic!("same display")).unwrap();
            if d.work.is_none() { d.tile(edge, || Some(work)).unwrap(); }
            let preview = d.tile(edge, || panic!("cached work area")).unwrap();
            assert_eq!(edges(preview.0), [-600, 0, 0, 752]);
        }
        let across = Display { threshold: 20, screen: RECT { left: 0, right: 1600, ..screen }, ..left };
        let d = Display::at(Some(d), POINT { x: 0, y: 210 }, || Some(across)).unwrap();
        assert_eq!(d.threshold, 20);
        assert!(d.work.is_none());
        let mut fresh = Display::at(None, edge, || Some(left)).unwrap();
        assert_eq!(fresh.tile(edge, || Some(screen)).unwrap().0.bottom, 800);
    }

    #[test]
    fn only_translations_snap_not_resizes_or_cancelled_moves() {
        let initial = RECT { left: 5, top: 5, right: 305, bottom: 205 };
        assert!(!moved(initial, initial));
        assert!(!moved(initial, RECT { left: 0, ..initial }));
        assert!(!moved(initial, RECT { bottom: 300, ..initial }));
        assert!(moved(initial, RECT { left: -5, right: 295, ..initial }));
    }

    #[test]
    fn edge_hits_follow_the_display_but_tiles_respect_the_work_area() {
        let screen = RECT { left: -1920, top: -200, right: 0, bottom: 880 };
        let work = RECT { left: -1860, top: -200, right: 0, bottom: 840 };
        let hit = |x, y| zone(screen, work, POINT { x, y }, 15).map(|(r, max)| (edges(r), max));
        assert_eq!(hit(-1920, 300), Some(([-1860, -200, -930, 840], false)));
        assert_eq!(hit(-1, -200), Some(([-930, -200, 0, 320], false)));
        assert_eq!(hit(-1910, 870), Some(([-1860, 320, -930, 840], false)));
        assert_eq!(hit(-780, -190), Some((edges(work), true)));
        assert_eq!(hit(-780, 879), None);
        assert_eq!(hit(-16, 300), None);
        assert_eq!(hit(0, 300), None);
    }
}
