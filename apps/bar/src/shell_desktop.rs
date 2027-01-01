//! Desktop for an independent, standard-user shell session. No Explorer window is
//! hidden or reparented. The window stays behind applications even when focused.
use super::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

mod catalog;
mod drag;
mod files;
mod input;
mod layout;
mod wallpaper;
use catalog::{Action, Catalog, Entry, Icon};
use files::Op;
use std::{collections::BTreeSet, os::windows::ffi::{OsStrExt, OsStringExt}};

pub(crate) const CLASS: &str = "NativeBarShellDesktop";
const UPDATED: u32 = WM_APP + 1;
const RELAYOUT: u32 = WM_APP + 2;

// Worker threads only. A temporary quota error must not strand the UI in
// "saving" or "renaming". Retry the wakeup, never the completed operation.
fn notify_worker_result(hwnd: HWND, msg: u32) -> bool {
    retry_notification(|| unsafe {
        if pid_of(hwnd) != std::process::id() { return Some(false); }
        if PostMessageW(hwnd, msg, 0, 0) != 0 { return Some(true); }
        (GetLastError() != ERROR_NOT_ENOUGH_QUOTA).then_some(false)
    }, |delay| thread::sleep(std::time::Duration::from_millis(delay)))
}

fn retry_notification(mut post: impl FnMut() -> Option<bool>, mut wait: impl FnMut(u64)) -> bool {
    let mut delay = 20;
    loop {
        if let Some(done) = post() { return done; }
        wait(delay);
        delay = (delay * 2).min(500);
    }
}

pub fn ready() -> bool {
    unsafe { IsWindowVisible(FindWindowW(wide(CLASS).as_ptr(), null())) != 0 }
}

pub fn run() -> bool {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    if i18n::proc::elevated() { return false; }
    i18n::dpi::per_monitor_aware_v2();
    unsafe {
        let name = wide(r"Local\NativeBarShellDesktop");
        let guard = CreateMutexW(null(), 0, name.as_ptr());
        if guard.is_null() { return false; }
        let ok = if GetLastError() == ERROR_ALREADY_EXISTS { ready() } else { message_loop() };
        CloseHandle(guard);
        ok
    }
}

unsafe fn message_loop() -> bool {
    let class = wide(CLASS);
    let module = GetModuleHandleW(null());
    let wc = WNDCLASSW {
        style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: module,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed()
    };
    if RegisterClassW(&wc) == 0 { return false; }
    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), null(), WS_POPUP | WS_CLIPCHILDREN,
        0, 0, 0, 0, null_mut(), null_mut(), module, null());
    if hwnd.is_null() { return false; }
    let Some(catalog) = Catalog::start(hwnd) else { DestroyWindow(hwnd); return false };
    let desktop = std::rc::Rc::new(RefCell::new(Desktop {
        catalog, wallpaper: Default::default(), relayout: Default::default(), entries: Vec::new(), slots: Vec::new(), images: HashMap::new(),
        generation: 0, first: 0, selected: BTreeSet::new(), cursor: None, anchor: None,
        map: Vec::new(), layout: layout::Layout::start(hwnd), pointer: None, drag: None,
        editor: None, notice: None, focus_path: None, closing: false, drop_at: None, ole: false,
    }));
    // The message loop owns the RefCell until after WM_NCDESTROY. Never hold a
    // mutable borrow through TrackPopupMenu or a window move (both pump messages).
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, std::rc::Rc::as_ptr(&desktop) as isize);
    if !layout(hwnd, &desktop) { DestroyWindow(hwnd); return false; }
    desktop.borrow_mut().wallpaper.refresh(hwnd);
    let registration = drag::Registration::new(hwnd, &desktop);
    desktop.borrow_mut().ole = registration.is_some();
    let mut msg: MSG = zeroed();
    let ok = loop {
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => break false,
            0 => break msg.wParam == 0,
            _ => {
                if input::editor_key(hwnd, &desktop, &msg) { continue; }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    };
    if IsWindow(hwnd) != 0 { DestroyWindow(hwnd); }
    ok
}

#[derive(Clone, Copy)]
struct Slot {
    rect: RECT,
    dpi: i32,
    rows: usize,
    monitor: u64,
    col: usize,
    row: usize,
    size: u8,
}

fn scaled(px: i32, dpi: i32) -> i32 { (px * dpi + 48) / 96 }

impl Slot {
    fn icon_px(self) -> i32 { scaled([32, 44, 64][self.size as usize], self.dpi) }

    fn position(self) -> (i32, i32, i32, usize, u64, u8) { (self.rect.left, self.rect.top, self.dpi, self.rows, self.monitor, self.size) }

    fn contains(self, pt: POINT) -> bool {
        let r = self.rect;
        (r.left..r.right).contains(&pt.x) && (r.top..r.bottom).contains(&pt.y)
    }
}

// The primary screen fills first. Every screen uses its own work area and DPI,
// translated from virtual-screen coordinates to this window's client area.
type Monitor = (bool, RECT, i32, u64);
fn slots(origin: POINT, mut monitors: Vec<Monitor>, size: u8) -> Vec<Slot> {
    monitors.sort_by_key(|(primary, work, ..)| (!*primary, work.left, work.top));
    let mut out = Vec::new();
    for (_, work, dpi, monitor) in monitors {
        let w = scaled([80, 92, 112][size as usize], dpi);
        let (h, gap) = (w, scaled(6, dpi));
        let cols = (work.right - work.left - gap * 2) / w;
        let rows = (work.bottom - work.top - gap * 2) / h;
        for col in 0..cols {
            for row in 0..rows {
                let left = work.left - origin.x + gap + col * w;
                let top = work.top - origin.y + gap + row * h;
                let rect = RECT { left, top, right: left + w - gap, bottom: top + h - gap };
                out.push(Slot { rect, dpi, rows: rows as usize, monitor, col: col as usize, row: row as usize, size });
            }
        }
    }
    out
}

unsafe fn layout(hwnd: HWND, state: &RefCell<Desktop>) -> bool {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
        let mut info: MONITORINFOEXW = zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut info.monitorInfo) != 0 {
            let (mut x, mut y) = (96, 96);
            GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let monitors = &mut *(lp as *mut Vec<Monitor>);
            monitors.push((info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0, info.monitorInfo.rcWork,
                x.clamp(96, 768) as i32, layout::monitor_id(&info.szDevice)));
        }
        1
    }
    let origin = POINT { x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    let mut monitors = Vec::new();
    EnumDisplayMonitors(null_mut(), null(), Some(each), &mut monitors as *mut _ as LPARAM);
    if w <= 0 || h <= 0 || monitors.is_empty() { return false; }
    let mut old = RECT::default();
    let move_window = IsWindowVisible(hwnd) == 0 || GetWindowRect(hwnd, &mut old) == 0
        || (old.left, old.top, old.right - old.left, old.bottom - old.top) != (origin.x, origin.y, w, h);
    if move_window && SetWindowPos(hwnd, HWND_BOTTOM, origin.x, origin.y, w, h, SWP_SHOWWINDOW | SWP_NOACTIVATE) == 0 {
        return false;
    }
    let grid = slots(origin, monitors, state.borrow().layout.prefs.size);
    // Unrelated settings broadcasts must not cancel a rename in progress.
    if same_grid(&state.borrow().slots, &grid) {
        InvalidateRect(hwnd, null(), 0);
    } else {
        input::end_edit(hwnd, state, false);
        let mut d = state.borrow_mut();
        d.slots = grid;
        d.arrange(hwnd, None);
    }
    true
}

fn same_grid(before: &[Slot], after: &[Slot]) -> bool {
    before.iter().map(|s| s.position()).eq(after.iter().map(|s| s.position()))
}

#[derive(Default)]
struct Relayout {
    posted: bool,
    monitors: bool,
}

impl Relayout {
    fn request(&mut self, monitors: bool, post: impl FnOnce() -> bool) {
        self.monitors |= monitors;
        self.posted = self.posted || post();
    }
}

struct Desktop {
    catalog: Catalog,
    wallpaper: wallpaper::Wallpaper,
    relayout: Relayout,
    entries: Vec<Entry>,
    slots: Vec<Slot>,
    images: HashMap<Vec<u16>, (i32, u64, Icon)>,
    ole: bool,
    generation: usize,
    first: usize,
    layout: layout::Layout,
    map: Vec<Option<usize>>,
    selected: BTreeSet<usize>,
    cursor: Option<usize>,
    anchor: Option<usize>,
    pointer: Option<input::Pointer>,
    drag: Option<usize>,
    drop_at: Option<usize>,
    editor: Option<(HWND, PathBuf)>,
    notice: Option<String>,
    focus_path: Option<PathBuf>,
    closing: bool,
}

fn page_first(index: usize, count: usize, capacity: usize) -> usize {
    let size = capacity.max(1);
    index.min(count.saturating_sub(1)) / size * size
}

impl Desktop {
    unsafe fn request_layout(&mut self, hwnd: HWND, monitors: bool) {
        self.relayout.request(monitors, || PostMessageW(hwnd, RELAYOUT, 0, 0) != 0);
    }

    fn entry(&self, at: usize) -> Option<&Entry> { self.entries.get(self.map.get(at).copied().flatten()?) }

    fn paths(&self) -> Vec<PathBuf> {
        self.selected.iter().filter_map(|&i| self.entry(i).filter(|e| !e.system).map(Entry::file)).collect()
    }

    // Keep the selection by full path. Both desktop folders may have the same leaf names.
    unsafe fn arrange(&mut self, hwnd: HWND, files: Option<Vec<Entry>>) {
        let selected: std::collections::HashSet<_> = self.selected.iter()
            .filter_map(|&i| self.entry(i).map(|e| e.path.clone())).collect();
        let cursor = self.cursor.and_then(|i| self.entry(i)).map(|e| e.path.clone());
        self.pointer = None;
        self.drop_at = None;
        if let Some(files) = files { self.entries = files; }
        self.entries.retain(|e| !e.system);
        let system = [("shell:ThisPCFolder", t!("This PC", "此电脑")), ("shell:RecycleBinFolder", t!("Recycle Bin", "回收站")),
            ("shell:UsersFilesFolder", t!("Personal folder", "个人文件夹"))];
        for (on, (path, label)) in self.layout.prefs.system.into_iter().zip(system).rev() {
            if on { self.entries.insert(0, Entry::new(wide(path), wide(label), true, true, 0)); }
        }
        self.map = self.layout.arrange(&self.entries, &self.slots);
        self.selected.clear();
        self.cursor = None;
        if !selected.is_empty() || cursor.is_some() {
            for (i, index) in self.map.iter().enumerate() {
                let Some(index) = *index else { continue };
                let e = &self.entries[index];
                if selected.contains(&e.path) { self.selected.insert(i); }
                if Some(&e.path) == cursor.as_ref() { self.cursor = Some(i); }
            }
        }
        if let Some(target) = self.focus_path.take() {
            let path: Vec<_> = target.as_os_str().encode_wide().chain([0]).collect();
            if let Some(i) = self.map.iter().position(|idx| idx.is_some_and(|i| self.entries[i].path == path)) {
                self.selected = BTreeSet::from([i]);
                self.cursor = Some(i);
            } else if self.layout.prefs.visible {
                self.focus_path = Some(target);
            }
        }
        self.anchor = self.cursor;
        self.reload(hwnd);
    }

    unsafe fn reload(&mut self, hwnd: HWND) {
        self.first = page_first(self.cursor.unwrap_or(self.first), self.map.len(), self.slots.len());
        // Keep only visible icons. Rearranging a desktop or creating one file
        // should not re-extract every other icon or flash placeholder glyphs.
        let mut previous = std::mem::take(&mut self.images);
        let mut requests = Vec::new();
        for (i, slot) in self.slots.iter().enumerate() {
            let Some(e) = self.entry(self.first + i) else { continue };
            let px = slot.icon_px();
            if let Some((path, value)) = previous.remove_entry(&e.path)
                && (value.0, value.1) == (px, e.modified) {
                self.images.insert(path, value);
            } else {
                requests.push((i, e.path.clone(), px));
            }
        }
        self.generation = self.catalog.images(requests);
        InvalidateRect(hwnd, null(), 0);
    }

    unsafe fn drain(&mut self, hwnd: HWND) {
        let mut updates = self.catalog.take_updates();
        let latest = updates.changed_files(&self.entries);
        for (generation, index, icon) in updates.images {
            if generation != self.generation { continue; }
            let Some(e) = self.entry(self.first + index) else { continue };
            self.images.insert(e.path.clone(), (self.slots[index].icon_px(), e.modified, icon));
            InvalidateRect(hwnd, &self.slots[index].rect, 0);
        }
        let changed = self.layout.drain();
        if self.layout.take_error() {
            self.message(hwnd, t!("Could not save desktop layout. Changes are temporary.", "桌面布局无法保存，改动仅在本次会话生效。").into());
        }
        if changed { self.request_layout(hwnd, false); }
        if latest.is_some() || changed { self.arrange(hwnd, latest); }
    }

    unsafe fn message(&mut self, hwnd: HWND, message: String) {
        self.notice = Some(message);
        SetTimer(hwnd, 1, 3200, None);
        InvalidateRect(hwnd, null(), 0);
    }

    unsafe fn paint(&self, hwnd: HWND) {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        self.wallpaper.paint(dc, &ps.rcPaint);
        SetBkMode(dc, TRANSPARENT as i32);
        let mut fonts = HashMap::new();
        for (i, slot) in self.slots.iter().enumerate() {
            let r = slot.rect;
            if RectVisible(dc, &r) == 0 { continue; }
            if self.drop_at == Some(self.first + i) { FrameRect(dc, &r, GetSysColorBrush(COLOR_HIGHLIGHT)); }
            let Some(entry) = self.entry(self.first + i) else { continue };
            let selected = self.selected.contains(&(self.first + i));
            if selected { FillRect(dc, &r, GetSysColorBrush(COLOR_HIGHLIGHT)); }
            let icon = self.images.get(&entry.path).map_or(null_mut(), |v| v.2.handle());
            let handle = if icon.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { icon };
            let px = slot.icon_px();
            let y = r.top + scaled(3, slot.dpi);
            DrawIconEx(dc, (r.left + r.right - px) / 2, y, handle, px, px, 0, null_mut(), DI_NORMAL);
            let font = *fonts.entry(slot.dpi).or_insert_with(|| CreateFontW(
                -scaled(13, slot.dpi), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0,
                CLEARTYPE_QUALITY as u32, 0, wide("Segoe UI").as_ptr(),
            ));
            let old = SelectObject(dc, font);
            let mut text = RECT { top: y + px + scaled(3, slot.dpi), ..r };
            let flags = DT_CENTER | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS | DT_EDITCONTROL;
            if !selected {
                SetTextColor(dc, 0);
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let mut shadow = text;
                    OffsetRect(&mut shadow, dx, dy);
                    DrawTextW(dc, entry.label.as_ptr(), -1, &mut shadow, flags);
                }
            }
            SetTextColor(dc, if selected { GetSysColor(COLOR_HIGHLIGHTTEXT) } else { 0xffffff });
            DrawTextW(dc, entry.label.as_ptr(), -1, &mut text, flags);
            SelectObject(dc, old);
        }
        if let Some(rect) = self.pointer.as_ref().and_then(input::Pointer::rubber_band) {
            DrawFocusRect(dc, &rect);
        }
        if let Some(text) = &self.notice && let Some(slot) = self.slots.first() {
            let mut r = slot.rect;
            let w = scaled(420, slot.dpi);
            r.right = r.left + w;
            r.bottom = r.top + scaled(56, slot.dpi);
            FillRect(dc, &r, GetSysColorBrush(COLOR_INFOBK));
            SetTextColor(dc, GetSysColor(COLOR_INFOTEXT));
            InflateRect(&mut r, -8, -6);
            DrawTextW(dc, wide(text).as_ptr(), -1, &mut r, DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS);
        }
        for font in fonts.into_values() { DeleteObject(font); }
        EndPaint(hwnd, &ps);
    }
}

// Keep the actual entry, including a shortcut's own filename. The merged grid
// can contain identically named files in the personal and public directories.
fn reveal_target(path: &[u16]) -> Option<String> {
    String::from_utf16(path.strip_suffix(&[0])?).ok()
}

impl Entry {
    fn file(&self) -> PathBuf {
        PathBuf::from(std::ffi::OsString::from_wide(self.path.strip_suffix(&[0]).unwrap_or(&self.path)))
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_WINDOWPOSCHANGING {
        if let Some(pos) = (lp as *mut WINDOWPOS).as_mut() { pos.hwndInsertAfter = HWND_BOTTOM; }
        return 0;
    }
    if msg == WM_NCDESTROY { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0); }
    let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<Desktop>).as_ref() else {
        return DefWindowProcW(hwnd, msg, wp, lp);
    };
    let point = || POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => state.borrow().paint(hwnd),
        UPDATED => state.borrow_mut().drain(hwnd),
        wallpaper::READY => state.borrow_mut().wallpaper.drain(hwnd),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            let mut d = state.borrow_mut();
            if msg == WM_DISPLAYCHANGE || (msg == WM_SETTINGCHANGE &&
                matches!(wp as u32, 0 | SPI_SETDESKWALLPAPER | SPI_SETHIGHCONTRAST)) {
                d.wallpaper.refresh(hwnd);
            }
            d.request_layout(hwnd, msg == WM_DISPLAYCHANGE);
        }
        RELAYOUT => {
            let request = std::mem::take(&mut state.borrow_mut().relayout);
            if request.monitors { state.borrow_mut().layout.refresh_monitors(); }
            layout(hwnd, state);
        }
        WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            state.borrow_mut().wallpaper.refresh(hwnd);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE | WM_CAPTURECHANGED => {
            input::mouse(hwnd, state, msg, point());
        }
        WM_KEYDOWN => input::key(hwnd, state, wp as u16, lp & (1 << 30) != 0),
        WM_COMMAND if lp != 0 && (wp >> 16) as u16 == 0x200 => {
            if state.borrow().editor.as_ref().is_some_and(|(edit, _)| *edit == lp as HWND) {
                input::end_edit(hwnd, state, false);
            }
        }
        WM_MOUSEWHEEL => {
            input::wheel(hwnd, state, (wp >> 16) as i16);
        }
        WM_CONTEXTMENU => input::menu(hwnd, state, point()),
        files::FINISHED => {
            if let Some((status, path)) = files::take_result() {
                let mut d = state.borrow_mut();
                d.message(hwnd, status);
                let renamed = d.layout.finish_rename(path.as_deref());
                d.focus_path = path;
                if renamed || d.focus_path.is_some() { d.catalog.refresh(); }
                if d.closing {
                    drop(d);
                    DestroyWindow(hwnd);
                }
            }
        }
        WM_TIMER if wp == 1 => {
            KillTimer(hwnd, 1);
            let mut d = state.borrow_mut();
            d.notice = None;
            d.focus_path = None;
            InvalidateRect(hwnd, null(), 0);
        }
        // An accidental Alt+F4 must not tear down the desktop. The supervisor
        // requests a normal exit with WM_CLOSE, including during a popup menu.
        WM_SYSCOMMAND if wp as u32 & 0xfff0 == SC_CLOSE => {}
        WM_ENDSESSION if wp != 0 => i18n::shell_mode::notify_logoff(),
        WM_CLOSE => {
            EndMenu();
            state.borrow_mut().closing = true;
            if !files::busy() { DestroyWindow(hwnd); }
        }
        WM_DESTROY => {
            if state.borrow().ole { drag::revoke(hwnd); }
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_wakeup_backs_off_during_saturation_and_stops_on_window_loss() {
        let mut waits = Vec::new();
        let mut results = [None, None, None, None, None, None, None, Some(true)].into_iter();
        assert!(retry_notification(|| results.next().unwrap(), |ms| waits.push(ms)));
        assert_eq!(waits, [20, 40, 80, 160, 320, 500, 500]);
        assert!(!retry_notification(|| Some(false), |_| panic!("window already gone")));
    }

    #[test]
    fn display_burst_preserves_monitor_refresh_and_unrelated_settings_keep_the_grid() {
        let mut queue = Relayout::default();
        queue.request(true, || false);
        queue.request(false, || true);
        for _ in 0..100 { queue.request(false, || panic!("duplicate layout")); }
        let pending = std::mem::take(&mut queue);
        assert!(pending.posted && pending.monitors);
        assert!(!queue.posted && !queue.monitors);
        let grid = |dpi, size| slots(POINT::default(), vec![(true, RECT { right: 1920, bottom: 1040,
            ..Default::default() }, dpi, 1)], size);
        assert!(same_grid(&grid(96, 1), &grid(96, 1)));
        assert!(!same_grid(&grid(96, 1), &grid(120, 1)));
        assert!(!same_grid(&grid(96, 1), &grid(96, 2)));
    }

    #[test]
    fn reveal_uses_the_selected_desktop_path_without_following_shortcuts() {
        for path in [r"C:\Users\Public\Desktop\文档.lnk", r"D:\OneDrive\Desktop\文档.lnk"] {
            assert_eq!(reveal_target(&wide(path)).as_deref(), Some(path));
        }
        assert!(reveal_target(&[0xd800, 0]).is_none()); // never select a different file by lossy conversion
    }

    #[test]
    fn primary_first_and_each_screen_keeps_its_work_area_and_scale() {
        let primary = RECT { left: 0, top: 48, right: 400, bottom: 460 };
        let left = RECT { left: -600, top: -100, right: -50, bottom: 400 };
        let grid = slots(POINT { x: -600, y: -100 }, vec![(false, left, 192, 2), (true, primary, 96, 1)], 1);
        assert_eq!(grid.len(), 4 * 4 + 2 * 2);
        assert_eq!((grid[0].rect.left, grid[0].rect.top), (606, 154));
        assert_eq!((grid[0].icon_px(), grid[16].icon_px()), (44, 88));
        for (i, s) in grid.iter().enumerate() {
            let r = s.rect;
            let work = if i < 16 { primary } else { left };
            assert!(r.left - 600 >= work.left && r.right - 600 <= work.right);
            assert!(r.top - 100 >= work.top && r.bottom - 100 <= work.bottom);
            assert!(s.contains(POINT { x: r.left, y: r.top }));
            assert!(!s.contains(POINT { x: r.right, y: r.bottom - 1 }));
            for other in &grid[..i] {
                let b = other.rect;
                assert!(r.left >= b.right || r.right <= b.left || r.top >= b.bottom || r.bottom <= b.top);
            }
        }
    }

    #[test]
    fn overflow_and_deleted_last_page_stay_reachable() {
        assert_eq!(page_first(20, 21, 10), 20);
        assert_eq!(page_first(20, 20, 10), 10);
        assert_eq!(page_first(20, 0, 0), 0);
        assert_eq!(page_first(31, 33, 24), 24);
    }
}
