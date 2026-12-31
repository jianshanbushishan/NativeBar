//! A single transient top-level window. DWM owns the live images. We hold
//! registrations only for the displayed page and never poll for frames.
use super::*;
use nativebar_ui::{D2dCanvas, FocusTree, RectI as R, Tokens, widgets::UiCtx};
use std::rc::Rc;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use workspaces::Edit;
mod scene;
mod commands;
#[cfg(test)]
mod tests;
use scene::{Board, Hit, Scene, Task};

type Window = (HWND, u32);
type State = RefCell<Picker>;
const CLASS: &str = "NativeBarWindowPicker";
const UPDATE: u32 = WM_APP + 1;
const END_EDIT: u32 = WM_APP + 2;
// Accessed only on the bar thread. Don't search the desktop by class or accept
// window identities from posted messages.
static OPEN: AtomicIsize = AtomicIsize::new(0);
static LAYOUT: AtomicBool = AtomicBool::new(false);
thread_local!(static POSTED: Cell<bool> = const { Cell::new(false) });

pub(crate) fn is_layout(h: HWND) -> bool {
    !h.is_null() && OPEN.load(Relaxed) == h as isize && LAYOUT.load(Relaxed)
}

fn rect(r: RECT) -> R { R::new(r.left, r.top, r.right, r.bottom) }

unsafe fn present((w, pid): Window) -> bool {
    pid != 0 && !w.is_null() && IsWindowVisible(w) != 0 && pid_of(w) == pid
}

fn board() -> Board {
    let desks = workspaces::overview();
    let mut tasks = vec![];
    for (key, desk, all, rule) in desks.windows {
        if all || desk == desks.active { tasks.push(Task { key, all, rule }); }
    }
    Board { generation: desks.generation, active: desks.active, names: desks.names, colors: desks.colors, tasks }
}

fn caption(key: Window) -> String {
    let mut title = [0u16; 256];
    let n = unsafe {
        if !present(key) { return String::new(); }
        GetWindowTextW(key.0, title.as_mut_ptr(), title.len() as i32)
    };
    String::from_utf16_lossy(&title[..n.max(0) as usize])
}

// The destination depends on the page geometry. A different owner or
// destination needs a new registration, a title or tab change does not.
fn sync_previews<T>(cache: &mut HashMap<Window, (R, T)>, scene: &Scene,
    mut valid: impl FnMut(Window, R, &T) -> bool, mut create: impl FnMut(Window, R) -> Option<T>) -> bool {
    let before = cache.len();
    cache.retain(|&key, (area, thumb)| {
        scene.tile(Hit::Card(key)).and_then(|t| t.preview) == Some(*area) && valid(key, *area, thumb)
    });
    let retained = cache.len();
    for tile in &scene.tiles {
        if let (Hit::Card(key), Some(area)) = (tile.hit, tile.preview)
            && let std::collections::hash_map::Entry::Vacant(entry) = cache.entry(key)
            && let Some(thumb) = create(key, area) {
            entry.insert((area, thumb));
        }
    }
    retained != before || retained != cache.len()
}

struct Picker {
    target: Option<Window>,
    board: Option<Board>,
    work: R,
    bounds: R,
    tokens: Tokens,
    scene: Scene,
    focus: Hit,
    hot: Option<Hit>,
    down: Option<(Hit, POINT)>,
    dragging: bool,
    editor: HWND,
    in_menu: bool,
    deferred: bool,
    previews: HashMap<Window, (R, thumbs::Thumbnail)>,
}

impl Picker {
    unsafe fn register(&mut self, h: HWND) {
        if sync_previews(&mut self.previews, &self.scene,
            |key, area, thumb| present(key) && thumb.fits(key.0, area.to_win32()),
            |key, area| if present(key) { thumbs::register_one_thumb(h, key.0, area.to_win32()) } else { None }) {
            InvalidateRect(h, null(), 0);
        }
    }

    unsafe fn rebuild(&mut self, h: HWND, page: usize) {
        self.scene = Scene::build(self.bounds, self.tokens.metrics, self.board.as_ref(), page, caption);
        if self.scene.tile(self.focus).is_none() { self.focus = self.scene.first(); }
        self.hot = None;
        self.register(h);
        InvalidateRect(h, null(), 0);
    }

    unsafe fn paint(&self, dc: HDC) {
        let mut cv = D2dCanvas::new(dc, self.bounds);
        let mut focus = FocusTree::new();
        let mut draw = |cv: &mut D2dCanvas| {
            focus.begin_frame();
            let mut ctx = UiCtx { cv, tok: &self.tokens, focus: &mut focus, hover_id: None, pressed_id: None };
            self.scene.draw(&mut ctx, self.focus, self.hot, self.down.map(|d| d.0), |key| self.previews.contains_key(&key));
        };
        if !cv.paint_batch(&mut draw) { draw(&mut cv); }
    }

    fn locked(&self) -> bool { self.in_menu || !self.editor.is_null() || self.down.is_some() }

    unsafe fn titles(&mut self, h: HWND, selected: impl Fn(Window) -> bool) {
        if let Some(board) = &self.board && self.scene.titles(board, selected, caption) {
            InvalidateRect(h, null(), 0);
        }
    }

    unsafe fn resume(&mut self, h: HWND) {
        if self.deferred && !self.locked() {
            self.deferred = false;
            queue(h);
        }
    }
}

pub(crate) unsafe fn close() {
    let h = OPEN.load(Relaxed) as HWND;
    if !h.is_null() { DestroyWindow(h); }
}

unsafe fn queue(h: HWND) {
    if !POSTED.replace(true) && PostMessageW(h, UPDATE, 0, 0) == 0 { POSTED.set(false); }
}

pub(crate) unsafe fn refresh() {
    let h = OPEN.load(Relaxed) as HWND;
    if !h.is_null() { queue(h); }
}

pub(crate) unsafe fn shows(w: HWND) -> bool {
    let h = OPEN.load(Relaxed) as HWND;
    !h.is_null() && state(h).is_some_and(|s| s.try_borrow().is_ok_and(|p|
        p.scene.tiles.iter().any(|t| matches!(t.hit, Hit::Card((hw, _)) if hw == w))))
}

pub(crate) unsafe fn titles(windows: &std::collections::HashSet<HWND>) {
    let h = OPEN.load(Relaxed) as HWND;
    if h.is_null() || windows.is_empty() || POSTED.get() { return; }
    if let Some(s) = state(h) && let Ok(mut p) = s.try_borrow_mut() {
        if p.locked() { p.deferred = true; }
        else { p.titles(h, |key| windows.contains(&key.0)); }
    }
}

pub(crate) unsafe fn removed(w: HWND) {
    let h = OPEN.load(Relaxed) as HWND;
    if h.is_null() { return; }
    if let Some(s) = state(h) && let Ok(mut p) = s.try_borrow_mut() {
        if p.target.is_some_and(|k| k.0 == w) {
            p.target = None;
            PostMessageW(h, WM_CLOSE, 0, 0);
        } else {
            // Retire even a same-PID HWND reuse before the next structural update.
            p.previews.retain(|&(hw, _), _| hw != w);
        }
    }
}

pub(crate) unsafe fn tasks() -> bool { open_picker(None) }

pub(crate) unsafe fn show(w: HWND, pid: u32) {
    if present((w, pid)) { open_picker(Some((w, pid))); }
}

unsafe fn open_picker(target: Option<Window>) -> bool {
    if !startup::standalone() || CLOSING.load(Relaxed) { return false; }
    let old = OPEN.load(Relaxed) as HWND;
    if !old.is_null() {
        let toggle = state(old).is_some_and(|s| s.borrow().target.is_some() == target.is_some());
        DestroyWindow(old);
        if toggle { return true; }
    }
    let monitor = match target {
        Some((w, _)) => MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST),
        None => {
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY)
        }
    };
    let Some(work) = snap::work_area(monitor).map(rect) else { return false };
    let (mut x, mut y) = (96u32, 96u32);
    GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    let scale = (x as f32 / 96.0).clamp(1.0, 4.0)
        .min(work.w() as f32 / 490.0).min(work.h() as f32 / 360.0);
    if scale < 0.75 { return false; }
    let tokens = Tokens::active(scale, opt(Opt::FontPct));
    let px = |v| tokens.metrics.px(v);
    let (w, h) = if target.is_some() { (px(670), px(404)) } else { (px(960), px(604)) };
    let (w, h) = (w.min(work.w() - px(24)), h.min(work.h() - px(24)));
    let bounds = R::from_xywh(0, 0, w, h);
    let board = target.is_none().then(board);
    let scene = Scene::build(bounds, tokens.metrics, board.as_ref(), 0, caption);
    let focus = scene.first();
    let picker = Rc::new(RefCell::new(Picker {
        target, board, work, bounds, scene, tokens, focus, hot: None, down: None, dragging: false,
        editor: null_mut(), in_menu: false, deferred: false, previews: HashMap::new(),
    }));
    let class = wide(CLASS);
    let instance = GetModuleHandleW(null());
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class.as_ptr(), ..zeroed() };
    if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS { return false; }
    let title = wide(&picker.borrow().scene.title);
    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, class.as_ptr(), title.as_ptr(),
        WS_POPUP | WS_CLIPCHILDREN, work.left + (work.w() - w) / 2, work.top + (work.h() - h) / 2, w, h,
        null_mut(), null_mut(), instance, null());
    if hwnd.is_null() { return false; }
    let data = Rc::into_raw(picker.clone());
    SetLastError(0);
    if SetWindowLongPtrW(hwnd, GWLP_USERDATA, data as isize) == 0 && GetLastError() != 0 {
        drop(Rc::from_raw(data));
        DestroyWindow(hwnd);
        return false;
    }
    LAYOUT.store(target.is_some(), Relaxed);
    OPEN.store(hwnd as isize, Relaxed);
    picker.borrow_mut().register(hwnd);
    ShowWindow(hwnd, SW_SHOW);
    i18n::fg::take_foreground(hwnd);
    true
}

// Keep a reference across modal menu loops, focus changes and nested destruction.
unsafe fn state(h: HWND) -> Option<Rc<State>> {
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *const State;
    if ptr.is_null() { return None; }
    Rc::increment_strong_count(ptr);
    Some(Rc::from_raw(ptr))
}

unsafe fn activate(h: HWND, s: &State, hit: Hit) {
    match hit {
        Hit::Close => { DestroyWindow(h); }
        Hit::Page(page) => s.borrow_mut().rebuild(h, page),
        Hit::Manage => commands::menu(h, s, hit, None),
        Hit::Zone(layout, part) => {
            let Some(key) = s.borrow().target else { return };
            let work = s.borrow().work;
            DestroyWindow(h);
            if present(key) && let Some(area) = scene::zones(work, layout).get(part) {
                snap::place(key.0, key.1, area.to_win32());
                if present(key) { SetForegroundWindow(key.0); }
            }
        }
        Hit::Card(key) => {
            let Some(generation) = s.borrow().board.as_ref().map(|b| b.generation) else { return };
            DestroyWindow(h);
            if present(key) && workspaces::visible_at(key, generation) { bring(key.0); }
        }
        Hit::Desk(_) | Hit::New => {
            DestroyWindow(h);
            workspaces::perform(if let Hit::Desk(i) = hit { Edit::Go(i) } else { Edit::New });
        }
    }
}

unsafe fn key(h: HWND, state: &State, vk: u16, repeat: bool) {
    let mut s = state.borrow_mut();
    if vk == VK_ESCAPE && s.down.is_some() {
        s.down = None;
        s.dragging = false;
        s.resume(h);
        drop(s);
        if GetCapture() == h { ReleaseCapture(); }
        InvalidateRect(h, null(), 0);
        return;
    }
    if s.locked() { return; }
    let first = s.scene.first();
    let focus = s.focus;
    let next = match vk {
        VK_LEFT => s.scene.arrow(focus, -1, 0),
        VK_RIGHT => s.scene.arrow(focus, 1, 0),
        VK_UP => s.scene.arrow(focus, 0, -1),
        VK_DOWN => s.scene.arrow(focus, 0, 1),
        VK_TAB => s.scene.step(focus, GetKeyState(VK_SHIFT as i32) >= 0),
        VK_HOME => first,
        VK_PRIOR | VK_NEXT => {
            let page = s.scene.page.saturating_add_signed(if vk == VK_NEXT { 1 } else { -1 });
            if page < s.scene.pages && page != s.scene.page { s.rebuild(h, page); }
            return;
        }
        0x31..=0x39 if s.board.is_some() => {
            let desk = Hit::Desk(usize::from(vk - 0x31));
            if s.scene.tile(desk).is_none() { return; }
            desk
        }
        0x31..=0x36 => Hit::Zone(usize::from(vk - 0x31), 0),
        VK_RETURN | VK_SPACE | VK_ESCAPE if !repeat => {
            drop(s);
            activate(h, state, if vk == VK_ESCAPE { Hit::Close } else { focus });
            return;
        }
        VK_F2 if !repeat && s.board.is_some() => { drop(s); commands::rename(h, state); return; }
        VK_F10 if !repeat && GetKeyState(VK_SHIFT as i32) < 0 => {
            drop(s);
            commands::menu(h, state, focus, None);
            return;
        }
        _ => return,
    };
    s.focus = next;
    s.hot = None;
    InvalidateRect(h, null(), 0);
}

unsafe fn pointer(h: HWND, state: &State, msg: u32, pt: POINT) {
    let mut s = state.borrow_mut();
    if s.in_menu || !s.editor.is_null() { return; }
    let hit = s.scene.at(pt.x, pt.y);
    if msg == WM_LBUTTONDOWN {
        if let Some(hit) = hit {
            s.focus = hit;
            s.down = Some((hit, pt));
            drop(s);
            SetCapture(h);
            InvalidateRect(h, null(), 0);
        }
        return;
    }
    if msg == WM_MOUSEMOVE {
        if let Some((Hit::Card(_), start)) = s.down {
            s.dragging |= (pt.x - start.x).abs() >= GetSystemMetrics(SM_CXDRAG).max(4)
                || (pt.y - start.y).abs() >= GetSystemMetrics(SM_CYDRAG).max(4);
        }
        if s.dragging {
            SetCursor(LoadCursorW(null_mut(), if matches!(hit, Some(Hit::Desk(_) | Hit::New)) { IDC_HAND } else { IDC_NO }));
        }
        if hit != s.hot {
            s.hot = hit;
            InvalidateRect(h, null(), 0);
        }
        return;
    }
    let Some((pressed, _)) = s.down.take() else { return };
    let drag = std::mem::take(&mut s.dragging);
    let board = s.board.as_ref().map(|b| (b.names.len(), b.generation));
    s.resume(h);
    drop(s);
    ReleaseCapture();
    if OPEN.load(Relaxed) != h as isize { return; }
    InvalidateRect(h, null(), 0);
    if drag {
        if let Hit::Card(key) = pressed && let Some(target @ (Hit::Desk(_) | Hit::New)) = hit
            && let Some((count, generation)) = board && present(key) && workspaces::visible_at(key, generation) {
            let index = if let Hit::Desk(i) = target { i } else { count };
            DestroyWindow(h);
            workspaces::perform(Edit::Move(key, index));
        }
    } else if hit == Some(pressed) { activate(h, state, pressed); }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_NCDESTROY {
        let raw = SetWindowLongPtrW(h, GWLP_USERDATA, 0) as *const State;
        if OPEN.compare_exchange(h as isize, 0, Relaxed, Relaxed).is_ok() { POSTED.set(false); }
        if !raw.is_null() { drop(Rc::from_raw(raw)); }
    }
    let Some(s) = state(h) else { return DefWindowProcW(h, msg, wp, lp) };
    let point = || POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
    match msg {
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut ps = zeroed();
            let dc = BeginPaint(h, &mut ps);
            if let Ok(p) = s.try_borrow() { p.paint(dc); }
            EndPaint(h, &ps);
        }
        WM_ACTIVATE if wp as u16 == WA_INACTIVE as u16 => { PostMessageW(h, WM_CLOSE, 0, 0); }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_CLOSE => { DestroyWindow(h); }
        WM_SETTINGCHANGE if wp == SPI_SETWORKAREA as usize => { DestroyWindow(h); }
        UPDATE => {
            POSTED.set(false);
            if s.borrow().locked() { s.borrow_mut().deferred = true; }
            else if let Some(target) = s.borrow().target {
                if !present(target) { DestroyWindow(h); }
            } else {
                let board = board();
                let mut p = s.borrow_mut();
                let page = p.scene.page;
                if p.board.as_ref() != Some(&board) {
                    p.board = Some(board);
                    p.rebuild(h, page);
                } else {
                    p.titles(h, |_| true);
                    p.register(h);
                }
            }
        }
        WM_KEYDOWN => key(h, &s, wp as u16, lp & (1 << 30) != 0),
        WM_MOUSEWHEEL => {
            let up = (wp >> 16) as i16 > 0;
            key(h, &s, if up { VK_PRIOR } else { VK_NEXT }, false);
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => pointer(h, &s, msg, point()),
        WM_CAPTURECHANGED => {
            let mut p = s.borrow_mut();
            p.down = None;
            p.dragging = false;
            p.resume(h);
            InvalidateRect(h, null(), 0);
        }
        WM_CONTEXTMENU => {
            let pt = point();
            let keyboard = pt.x == -1 && pt.y == -1;
            let mut local = pt;
            ScreenToClient(h, &mut local);
            let hit = if keyboard { s.borrow().focus } else { s.borrow().scene.at(local.x, local.y).unwrap_or(Hit::Manage) };
            commands::menu(h, &s, hit, (!keyboard).then_some(pt));
        }
        END_EDIT => commands::finish(h, &s, wp != 0, lp as HWND),
        WM_COMMAND if (wp >> 16) == 0x200 && lp != 0 => { PostMessageW(h, END_EDIT, 0, lp); }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}
