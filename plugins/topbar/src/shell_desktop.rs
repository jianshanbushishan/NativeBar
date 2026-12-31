//! Desktop for an independent, standard-user shell session. No Explorer window is
//! hidden or reparented. The window stays behind applications even when focused.
use super::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

mod catalog;
use catalog::{Action, Catalog, Entry, Icon, Update};

const CLASS: &str = "WinRustShellDesktop";
const UPDATED: u32 = WM_APP + 1;
const RELAYOUT: u32 = WM_APP + 2;

pub fn ready() -> bool {
    unsafe { IsWindowVisible(FindWindowW(wide(CLASS).as_ptr(), null())) != 0 }
}

pub fn run() -> bool {
    use windows_sys::Win32::System::Threading::CreateMutexW;
    if i18n::proc::elevated() { return false; }
    i18n::dpi::per_monitor_aware_v2();
    unsafe {
        let name = wide(r"Local\WinRustShellDesktop");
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
    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), null(), WS_POPUP,
        0, 0, 0, 0, null_mut(), null_mut(), module, null());
    if hwnd.is_null() { return false; }
    let Some(catalog) = Catalog::start(hwnd) else { DestroyWindow(hwnd); return false };
    let desktop = RefCell::new(Desktop {
        catalog, entries: Vec::new(), slots: Vec::new(), images: HashMap::new(),
        generation: 0, first: 0, selected: None,
    });
    // The message loop owns the RefCell until after WM_NCDESTROY. Never hold a
    // mutable borrow through TrackPopupMenu or a window move (both pump messages).
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, &desktop as *const _ as isize);
    if !layout(hwnd, &desktop) { DestroyWindow(hwnd); return false; }
    let mut msg: MSG = zeroed();
    let ok = loop {
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => break false,
            0 => break msg.wParam == 0,
            _ => {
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
}

fn scaled(px: i32, dpi: i32) -> i32 { (px * dpi + 48) / 96 }

impl Slot {
    fn icon_px(self) -> i32 { scaled(44, self.dpi) }

    fn position(self) -> (i32, i32, i32, usize) { (self.rect.left, self.rect.top, self.dpi, self.rows) }

    fn contains(self, pt: POINT) -> bool {
        let r = self.rect;
        (r.left..r.right).contains(&pt.x) && (r.top..r.bottom).contains(&pt.y)
    }
}

// The primary screen fills first. Every screen uses its own work area and DPI,
// translated from virtual-screen coordinates to this window's client area.
fn slots(origin: POINT, mut monitors: Vec<(bool, RECT, i32)>) -> Vec<Slot> {
    monitors.sort_by_key(|(primary, work, _)| (!*primary, work.left, work.top));
    let mut out = Vec::new();
    for (_, work, dpi) in monitors {
        let (w, h, gap) = (scaled(92, dpi), scaled(92, dpi), scaled(6, dpi));
        let cols = (work.right - work.left - gap * 2) / w;
        let rows = (work.bottom - work.top - gap * 2) / h;
        for col in 0..cols {
            for row in 0..rows {
                let left = work.left - origin.x + gap + col * w;
                let top = work.top - origin.y + gap + row * h;
                let rect = RECT { left, top, right: left + w - gap, bottom: top + h - gap };
                out.push(Slot { rect, dpi, rows: rows as usize });
            }
        }
    }
    out
}

unsafe fn layout(hwnd: HWND, state: &RefCell<Desktop>) -> bool {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> i32 {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
        if GetMonitorInfoW(m, &mut info) != 0 {
            let (mut x, mut y) = (96, 96);
            GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let monitors = &mut *(lp as *mut Vec<(bool, RECT, i32)>);
            monitors.push((info.dwFlags & MONITORINFOF_PRIMARY != 0, info.rcWork, x.clamp(96, 768) as i32));
        }
        1
    }
    let origin = POINT { x: GetSystemMetrics(SM_XVIRTUALSCREEN), y: GetSystemMetrics(SM_YVIRTUALSCREEN) };
    let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
    let mut monitors = Vec::new();
    EnumDisplayMonitors(null_mut(), null(), Some(each), &mut monitors as *mut _ as LPARAM);
    if w <= 0 || h <= 0 || monitors.is_empty() { return false; }
    if SetWindowPos(hwnd, HWND_BOTTOM, origin.x, origin.y, w, h, SWP_SHOWWINDOW | SWP_NOACTIVATE) == 0 { return false; }
    let mut d = state.borrow_mut();
    let grid = slots(origin, monitors);
    // Windows broadcasts settings changes for unrelated preferences, too.
    // Repaint the wallpaper but keep the icon cache when geometry didn't move.
    if d.slots.iter().map(|s| s.position()).eq(grid.iter().map(|s| s.position())) {
        InvalidateRect(hwnd, null(), 0);
    } else {
        d.slots = grid;
        d.reload(hwnd);
    }
    true
}

struct Desktop {
    catalog: Catalog,
    entries: Vec<Entry>,
    slots: Vec<Slot>,
    images: HashMap<usize, Icon>,
    generation: usize,
    first: usize,
    selected: Option<usize>,
}

fn page_first(index: usize, count: usize, capacity: usize) -> usize {
    let size = capacity.max(1);
    index.min(count.saturating_sub(1)) / size * size
}

impl Desktop {
    unsafe fn reload(&mut self, hwnd: HWND) {
        self.first = page_first(self.selected.unwrap_or(self.first), self.entries.len(), self.slots.len());
        self.images.clear();
        let requests = self.entries[self.first..].iter().zip(&self.slots)
            .map(|(e, slot)| (e.path.clone(), slot.icon_px())).collect();
        self.generation = self.catalog.images(requests);
        InvalidateRect(hwnd, null(), 0);
    }

    unsafe fn drain(&mut self, hwnd: HWND) {
        let mut latest = None;
        for update in self.catalog.updates.try_iter() {
            match update {
                Update::Files(entries) => latest = Some(entries),
                Update::Image(generation, index, icon) if generation == self.generation => {
                    self.images.insert(index, icon);
                    InvalidateRect(hwnd, &self.slots[index].rect, 0);
                }
                _ => {}
            }
        }
        if let Some(entries) = latest {
            self.selected = self.path().and_then(|p| entries.iter().position(|e| e.path == p));
            self.entries = entries;
            self.reload(hwnd);
        }
    }

    fn path(&self) -> Option<Vec<u16>> { Some(self.entries.get(self.selected?)?.path.clone()) }

    fn open(&self) {
        if let Some(path) = self.path() { Action::Open(path).submit(); }
    }

    unsafe fn select(&mut self, hwnd: HWND, index: Option<usize>) {
        let next = index.filter(|&i| i < self.entries.len());
        if next == self.selected { return; }
        let old = std::mem::replace(&mut self.selected, next);
        if let Some(i) = next && page_first(i, self.entries.len(), self.slots.len()) != self.first {
            self.reload(hwnd);
        } else {
            for i in [old, next].into_iter().flatten() {
                if let Some(s) = self.slots.get(i.wrapping_sub(self.first)) { InvalidateRect(hwnd, &s.rect, 0); }
            }
        }
    }

    unsafe fn click(&mut self, hwnd: HWND, pt: POINT) {
        self.select(hwnd, self.slots.iter().position(|s| s.contains(pt)).map(|i| self.first + i));
    }

    unsafe fn key(&mut self, hwnd: HWND, key: u16) {
        let i = self.selected.unwrap_or(self.first);
        let end = self.entries.len().saturating_sub(1);
        let rows = self.slots.get(i - self.first).map_or(1, |s| s.rows);
        match key {
            VK_F5 => { self.catalog.refresh(); InvalidateRect(hwnd, null(), 0); }
            VK_ESCAPE => self.select(hwnd, None),
            VK_RETURN => self.open(),
            VK_HOME => self.select(hwnd, Some(0)),
            VK_END => self.select(hwnd, Some(end)),
            VK_NEXT => self.select(hwnd, Some((i + self.slots.len()).min(end))),
            VK_PRIOR => self.select(hwnd, Some(i.saturating_sub(self.slots.len()))),
            VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT => {
                let step = if self.selected.is_none() { 0 } else if matches!(key, VK_LEFT | VK_RIGHT) { rows } else { 1 };
                self.select(hwnd, Some(if matches!(key, VK_LEFT | VK_UP) { i.saturating_sub(step) } else { (i + step).min(end) }));
            }
            _ => {}
        }
    }

    unsafe fn paint(&self, hwnd: HWND) {
        let mut ps: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        if PaintDesktop(dc) == 0 { FillRect(dc, &ps.rcPaint, GetSysColorBrush(COLOR_BACKGROUND)); }
        SetBkMode(dc, TRANSPARENT as i32);
        let mut fonts = HashMap::new();
        for (i, (entry, slot)) in self.entries[self.first..].iter().zip(&self.slots).enumerate() {
            let r = slot.rect;
            if RectVisible(dc, &r) == 0 { continue; }
            let selected = self.selected == Some(self.first + i);
            if selected { FillRect(dc, &r, GetSysColorBrush(COLOR_HIGHLIGHT)); }
            let icon = self.images.get(&i).map_or(null_mut(), Icon::handle);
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
        for font in fonts.into_values() { DeleteObject(font); }
        EndPaint(hwnd, &ps);
    }
}

unsafe fn menu(hwnd: HWND, state: &RefCell<Desktop>, mut pt: POINT) {
    // Snapshot the path, not the index: a file notification may reorder the
    // desktop while the native menu runs its nested message loop.
    let path = {
        let mut d = state.borrow_mut();
        if pt.x == -1 && pt.y == -1 {
            pt = d.selected.and_then(|i| d.slots.get(i - d.first)).or_else(|| d.slots.first())
                .map_or(POINT { x: 0, y: 0 }, |s| POINT { x: s.rect.left, y: s.rect.bottom });
            ClientToScreen(hwnd, &mut pt);
        } else {
            let mut local = pt;
            ScreenToClient(hwnd, &mut local);
            d.click(hwnd, local);
        }
        d.path()
    };
    let menu = CreatePopupMenu();
    if menu.is_null() { return; }
    let add = |id, title: &str| { AppendMenuW(menu, MF_STRING, id, wide(title).as_ptr()); };
    if path.is_some() {
        add(1, t!("Открыть", "Open", zh: "打开"));
        add(2, t!("Копировать как путь", "Copy as path", zh: "复制文件路径"));
        add(3, t!("Свойства", "Properties", zh: "属性"));
    } else {
        add(4, t!("Обновить\tF5", "Refresh\tF5", zh: "刷新\tF5"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(5, t!("Папка рабочего стола", "Open Desktop folder", zh: "打开桌面文件夹"));
        add(6, t!("Этот компьютер", "This PC", zh: "此电脑"));
        add(7, t!("Корзина", "Recycle Bin", zh: "回收站"));
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        add(8, t!("Параметры экрана", "Display settings", zh: "显示设置"));
        add(9, t!("Персонализация", "Personalize", zh: "个性化"));
    }
    let command = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
    DestroyMenu(menu);
    if IsWindow(hwnd) == 0 { return; }
    match (command, path) {
        (1, Some(p)) => Action::Open(p).submit(),
        (2, Some(p)) => { shared::set_clip_text(hwnd, &format!("\"{}\"", wstr_of(&p))); }
        (3, Some(p)) => Action::Properties(p).submit(),
        (4, _) => state.borrow_mut().key(hwnd, VK_F5),
        (5, _) => Action::Open(wide("shell:Desktop")).submit(),
        (6, _) => Action::Open(wide(i18n::THIS_PC)).submit(),
        (7, _) => Action::Open(wide("shell:RecycleBinFolder")).submit(),
        (8, _) => Action::Open(wide("ms-settings:display")).submit(),
        (9, _) => Action::Open(wide("ms-settings:personalization")).submit(),
        _ => {}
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
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => { PostMessageW(hwnd, RELAYOUT, 0, 0); }
        RELAYOUT => { layout(hwnd, state); }
        WM_SYSCOLORCHANGE | WM_THEMECHANGED => { InvalidateRect(hwnd, null(), 0); }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => {
            let mut d = state.borrow_mut();
            d.click(hwnd, point());
            if msg == WM_LBUTTONDBLCLK { d.open(); }
        }
        WM_KEYDOWN => state.borrow_mut().key(hwnd, wp as u16),
        WM_MOUSEWHEEL => {
            let mut d = state.borrow_mut();
            if d.entries.len() > d.slots.len() { d.key(hwnd, if (wp >> 16) as i16 > 0 { VK_PRIOR } else { VK_NEXT }); }
        }
        WM_CONTEXTMENU => menu(hwnd, state, point()),
        // An accidental Alt+F4 must not tear down the desktop. The supervisor
        // requests a normal exit with WM_CLOSE, including during a popup menu.
        WM_SYSCOMMAND if wp as u32 & 0xfff0 == SC_CLOSE => {}
        WM_ENDSESSION if wp != 0 => i18n::shell_mode::notify_logoff(),
        WM_CLOSE => { EndMenu(); DestroyWindow(hwnd); }
        WM_DESTROY => PostQuitMessage(0),
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_first_and_each_screen_keeps_its_work_area_and_scale() {
        let primary = RECT { left: 0, top: 48, right: 400, bottom: 460 };
        let left = RECT { left: -600, top: -100, right: -50, bottom: 400 };
        let grid = slots(POINT { x: -600, y: -100 }, vec![(false, left, 192), (true, primary, 96)]);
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
