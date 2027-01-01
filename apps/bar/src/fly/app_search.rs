//! Keyboard and pointer share the displayed rows of one immutable application catalogue.
use super::*;
use std::sync::Arc;
use windows_sys::Win32::UI::Input::Ime::*;

const TOP: i32 = 66;
const ROW: i32 = 46;
#[derive(Default)]
struct Search {
    apps: Arc<Vec<AppEntry>>,
    query: String,
    preedit: String,
    matches: Vec<usize>,
    at: Option<usize>,
    first: usize,
    composing: bool,
}
thread_local! { static SEARCH: RefCell<Option<Search>> = const { RefCell::new(None) }; }

fn capacity(h: i32) -> usize { ((h - TOP - 12) / ROW).max(1) as usize }
fn row(w: i32, n: usize) -> RECT {
    let y = TOP + n as i32 * ROW;
    r(14, y, w - 14, y + ROW)
}
fn back() -> RECT { r(14, 14, 58, 56) }

impl Search {
    fn path(&self, at: usize) -> Option<&str> { Some(&self.apps[*self.matches.get(at)?].path_str) }
    fn update(&mut self, apps: Arc<Vec<AppEntry>>, edited: bool) {
        if !edited && Arc::ptr_eq(&apps, &self.apps) { return; }
        let old = self.at.and_then(|i| self.path(i)).map(str::to_owned);
        self.apps = apps;
        let q = self.query.trim().to_lowercase();
        self.matches.clear();
        for (i, app) in self.apps.iter().enumerate() {
            if app.lower.contains(&q) { self.matches.push(i); }
        }
        if !q.is_empty() {
            self.matches.sort_by_key(|&i| !self.apps[i].lower.starts_with(&q));
        }
        self.at = if !edited && let Some(path) = old {
            self.matches.iter().position(|&i| self.apps[i].path_str == path)
        } else { (!self.matches.is_empty()).then_some(0) };
        if edited { self.first = 0; }
    }
    fn can_activate(&self, current: &Arc<Vec<AppEntry>>) -> bool {
        !self.composing && Arc::ptr_eq(current, &self.apps)
    }
    fn reveal(&mut self, rows: usize) {
        self.first = self.first.min(self.matches.len().saturating_sub(rows));
        if let Some(i) = self.at { self.first = self.first.clamp((i + 1).saturating_sub(rows), i); }
    }
    fn edit(&mut self, s: &str) {
        self.query.extend(s.chars().filter(|ch| !ch.is_control()).take(128usize.saturating_sub(self.query.chars().count())));
        self.update(apps_arc(), true);
    }
}
pub(super) fn showing() -> bool { SEARCH.with_borrow(Option::is_some) }
pub(super) fn close_search() { SEARCH.set(None); OVER.set(None); }
pub(super) fn available() -> bool {
    !asks_power() && start_keys_available()
}
pub(super) fn start_keys_available() -> bool {
    !cal_todo_input::focused() && !start_popovers::city_open()
        && !start_bento::theme_open() && cal_todo_input::pending_rem().is_none()
        && OPEN_PIN_GROUP.get().is_none() && PIN_DRAG.get().is_none()
        && GROUP_RENAME.with_borrow(Option::is_none) && CTX.with_borrow(Option::is_none)
}
pub(super) fn open_search() {
    let hw = start_hwnd();
    if !hw.is_null() {
        request_catalog();
        unsafe { crate::panel_ime::editing(hw); }
    }
    panel_keys::clear();
    OVER.set(None);
    let mut search = Search::default();
    search.update(apps_arc(), true);
    SEARCH.set(Some(search));
}
fn shift(delta: i32) {
    let h = start_bento::bento_compute().h;
    SEARCH.with_borrow_mut(|s| {
        let Some(s) = s else { return };
        if s.matches.is_empty() { return; }
        s.at = Some(s.at.map_or(0, |n| n.saturating_add_signed(delta as isize)).min(s.matches.len() - 1));
        s.reveal(capacity(h));
    });
}
unsafe fn activate(at: Option<usize>) {
    // Never interpret a previously painted row number against a replacement catalogue.
    let path = SEARCH.with_borrow(|s| {
        let s = s.as_ref()?;
        if !s.can_activate(&apps_arc()) { return None; }
        s.path(at.or(s.at)?).map(str::to_owned)
    });
    if let Some(path) = path { launch_path(&path); }
}
pub(super) unsafe fn keyboard(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> bool {
    if !showing() { return false; }
    if SEARCH.with_borrow(|s| s.as_ref().is_some_and(|s| s.composing)) { return msg == WM_KEYDOWN; }
    if msg == WM_KEYDOWN {
        let page = capacity(start_bento::bento_compute().h) as i32;
        match wp as u16 {
            VK_ESCAPE => close_search(),
            VK_UP => shift(-1),
            VK_DOWN => shift(1),
            VK_PRIOR => shift(-page),
            VK_NEXT => shift(page),
            VK_HOME => shift(-i32::MAX),
            VK_END => shift(i32::MAX),
            VK_TAB => shift(if GetKeyState(VK_SHIFT as i32) < 0 { -1 } else { 1 }),
            VK_RETURN if lp & (1 << 30) == 0 => activate(None),
            _ => return true,
        }
    } else { return false; }
    if is_open(Kind::Start) { InvalidateRect(hw, null(), 0); }
    true
}
pub(super) fn input(c: u32) {
    if !showing() {
        if c <= 32 { return; }
        open_search();
    }
    SEARCH.with_borrow_mut(|s| {
        let Some(s) = s else { return };
        if s.composing { return; }
        if c == 8 { s.query.pop(); s.update(apps_arc(), true); }
        else if c >= 32 && let Some(ch) = char::from_u32(c) { s.edit(&ch.to_string()); }
    });
}
pub(super) unsafe fn ime(hw: HWND, msg: u32, lp: LPARAM) -> bool {
    if !matches!(msg, WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION | WM_IME_ENDCOMPOSITION) { return false; }
    if !showing() {
        if msg == WM_IME_ENDCOMPOSITION { return false; }
        open_search();
    }
    let ctx = ImmGetContext(hw);
    if ctx.is_null() { return false; }
    if msg == WM_IME_STARTCOMPOSITION {
        let pt = POINT { x: sc(78), y: sc(54) };
        let area = r(66, 14, start_w() - 16, 56);
        ImmSetCandidateWindow(ctx, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: pt, rcArea: area });
    }
    let flags = if msg == WM_IME_COMPOSITION { lp as u32 } else { 0 };
    let result = (flags & GCS_RESULTSTR != 0).then(|| notes_panel::read_ime(ctx, GCS_RESULTSTR)).flatten();
    let pre = (flags & GCS_COMPSTR != 0).then(|| notes_panel::read_ime(ctx, GCS_COMPSTR)).flatten();
    ImmReleaseContext(hw, ctx);
    SEARCH.with_borrow_mut(|s| {
        let Some(s) = s else { return };
        s.composing = msg != WM_IME_ENDCOMPOSITION;
        s.preedit = pre.unwrap_or_default();
        if let Some(suffix) = result { s.edit(&suffix); }
    });
    InvalidateRect(hw, null(), 0);
    true
}

pub(super) unsafe fn mouse(hw: HWND, msg: u32, wp: WPARAM, x: i32, y: i32) {
    let b = start_bento::bento_compute();
    let inside = |rc: RECT| x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom;
    match msg {
        WM_LBUTTONDOWN if inside(back()) => close_search(),
        WM_MOUSEWHEEL => shift(-3 * ((wp >> 16) as i16 as i32).signum()),
        WM_LBUTTONDOWN | WM_MOUSEMOVE => {
            let Some(n) = (0..capacity(b.h)).find(|&n| inside(row(b.w, n))) else { return };
            let Some(i) = SEARCH.with_borrow_mut(|s| {
                let s = s.as_mut()?;
                let i = s.first + n;
                if i >= s.matches.len() || (s.at == Some(i) && msg == WM_MOUSEMOVE) { return None; }
                s.at = Some(i);
                Some(i)
            }) else { return };
            if msg == WM_LBUTTONDOWN { activate(Some(i)); }
        }
        _ => return,
    }
    if is_open(Kind::Start) { InvalidateRect(hw, null(), 0); }
}

pub(super) unsafe fn paint(dc: HDC, w: i32, h: i32, title: HFONT, small: HFONT) {
    let p = pal();
    let rows = capacity(h);
    SEARCH.with_borrow_mut(|s| {
        let Some(s) = s else { return };
        s.update(apps_arc(), false);
        s.reveal(rows);
        SelectObject(dc, title);
        text(dc, "‹", back(), p.text, DT_CENTER);
        fill(dc, r(64, 14, w - 14, 56), mix(p.bg, p.text, 0.08), sc(16));
        let label = if s.query.is_empty() && s.preedit.is_empty() {
            t!("Search apps", "搜索应用").to_string()
        } else { format!("{}{}│", s.query, s.preedit) };
        text(dc, &label, r(78, 14, w - 80, 56), p.text, DT_LEFT);
        SelectObject(dc, small);
        let count = format!("{}/{}", s.at.map_or(0, |i| i + 1), s.matches.len());
        text(dc, &count, r(w - 88, 14, w - 24, 56), p.text, DT_RIGHT);
        if s.matches.is_empty() {
            let msg = if APPS_LOADING.load(Relaxed) { t!("Loading…", "正在加载应用…") }
                else { t!("No matching apps", "没有匹配的应用") };
            text(dc, msg, row(w, 0), p.text, DT_CENTER);
        }
        for (n, &idx) in s.matches.iter().skip(s.first).take(rows).enumerate() {
            let app = &s.apps[idx];
            let rc = row(w, n);
            if Some(s.first + n) == s.at { fill(dc, rc, mix(p.bg, p.text, 0.13), sc(12)); }
            let line = RECT { left: rc.left + sc(14), right: rc.right - sc(14), ..rc };
            SelectObject(dc, title);
            text(dc, &app.name, RECT { bottom: rc.top + sc(25), ..line }, p.text, DT_LEFT);
            SelectObject(dc, small);
            text(dc, &app.path_str, RECT { top: rc.top + sc(24), ..line }, mix(p.bg, p.text, 0.76), DT_LEFT | DT_PATH_ELLIPSIS);
        }
    });
}

#[test]
fn selection_tracks_identity_across_refresh() {
    let app = |path: &str| AppEntry::new("编辑器".into(), path.into());
    let mut s = Search { query: "编辑".into(), ..Default::default() };
    s.update(Arc::new(vec![app("a"), app("b")]), true);
    s.at = Some(1);
    let displayed = Arc::clone(&s.apps);
    s.composing = true;
    assert!(!s.can_activate(&displayed));
    s.composing = false;
    assert!(s.can_activate(&displayed));
    assert!(!s.can_activate(&Arc::new(vec![app("c")])));
    s.update(Arc::new(vec![app("b"), app("c")]), false);
    assert_eq!(s.at, Some(0));
    s.update(Arc::new(vec![app("c")]), false);
    assert_eq!(s.at, None);
}
