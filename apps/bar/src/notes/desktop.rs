//! Native Win32 floating desktop Sticky Notes (`CLASS = "NativeBarStickyNote"`).
//! Supports smart header drag-or-edit, bottom-right resize, double-click fold,
//! always-on-top pin, inline 12-preset color picker, full mouse selection & caret,
//! live Markdown rendering, floating selection popover, context menu, and CJK IME.
#![allow(unsafe_op_in_unsafe_fn)]

#[path = "desktop_paint.rs"]
mod desktop_paint;
#[path = "desktop_input.rs"]
mod desktop_input;
#[path = "desktop_mouse.rs"]
mod desktop_mouse;
#[path = "desktop_placement.rs"]
mod placement;
use desktop_input::{adjust_scroll_to_caret, body_layout, body_rect, handle_char, handle_key_down};
use desktop_paint::paint_note;

use super::{StickyNote, editor::{LineEditor, RichEditor}, note_palette, rich_view::{CtxAct, EditorCtxMenu, PopAct, RichLayoutCache}, store};
use crate::wide;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    mem::{size_of, zeroed},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, Input::{Ime::*, KeyboardAndMouse::*}, WindowsAndMessaging::*},
};

pub(crate) const CLASS: &str = "NativeBarStickyNote";
const ACCENT_H: i32 = 3;
const HEAD_H: i32 = 35;
const PALETTE_H: i32 = 48;
const FOOT_H: i32 = 30;
const MIN_W: i32 = 224;
const MIN_H: i32 = 152;
const MAX_W: i32 = 520;
const MAX_H: i32 = 560;
const TIMER_COPIED: usize = 91;
const WM_ORPHAN_DESTROY: u32 = WM_APP + 187;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    None,
    Title,
    Body,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragKind {
    None,
    Header { start_cur: (i32, i32), start_win: (i32, i32), moved: bool, allow_title_focus: bool },
    Resize { start_cur: (i32, i32), start_size: (i32, i32) },
    SelectTitle,
    SelectBody,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    None,
    New,
    Title,
    HeaderDrag,
    ColorBtn,
    PinTop,
    Fold,
    Tuck,
    ColorSwatch(u8),
    Body,
    Help,
    Copy,
    Delete,
    Resize,
}

struct WinState {
    hwnd: HWND,
    scale: f32,
    focus: Focus,
    composing: Option<Focus>,
    first_surr: Option<u16>,
    too_long: bool,
    color_open: bool,
    help_open: bool,
    scroll_y: i32,
    hover: Hit,
    drag: DragKind,
    copied: bool,
    title_ed: LineEditor,
    body_ed: RichEditor,
    layout_cache: RichLayoutCache,
    ctx_menu: Option<EditorCtxMenu>,
    ctx_hover: Option<CtxAct>,
    ctx_for_focus: Focus,
    pop_hover: Option<PopAct>,
}

impl WinState {
    fn new(hwnd: HWND, scale: f32) -> Self {
        Self {
            hwnd,
            scale,
            focus: Focus::None,
            composing: None,
            first_surr: None,
            too_long: false,
            color_open: false,
            help_open: false,
            scroll_y: 0,
            hover: Hit::None,
            drag: DragKind::None,
            copied: false,
            title_ed: LineEditor::default(),
            body_ed: RichEditor::new(),
            layout_cache: RichLayoutCache::default(),
            ctx_menu: None,
            ctx_hover: None,
            ctx_for_focus: Focus::None,
            pop_hover: None,
        }
    }

    fn sc(&self, v: i32) -> i32 {
        ((v as f32) * self.scale).round() as i32
    }
}

struct ProcGuard;
impl ProcGuard {
    fn enter() -> Self {
        IN_PROC.set(IN_PROC.get() + 1);
        Self
    }
}
impl Drop for ProcGuard {
    fn drop(&mut self) {
        IN_PROC.set(IN_PROC.get().saturating_sub(1));
    }
}

struct SyncGuard;
impl Drop for SyncGuard {
    fn drop(&mut self) {
        SYNCING.set(false);
    }
}

thread_local! {
    static WINS: RefCell<HashMap<u64, WinState>> = RefCell::new(HashMap::new());
    static BY_HWND: RefCell<HashMap<isize, u64>> = RefCell::new(HashMap::new());
    static CLASS_READY: Cell<bool> = const { Cell::new(false) };
    static SYNCING: Cell<bool> = const { Cell::new(false) };
    static SYNC_AGAIN: Cell<bool> = const { Cell::new(false) };
    static IN_PROC: Cell<u32> = const { Cell::new(0) };
    static SYNC_POSTED: Cell<bool> = const { Cell::new(false) };
}

pub(crate) unsafe fn init(hi: HINSTANCE) {
    if CLASS_READY.replace(true) { return; }
    let cls = wide(CLASS);
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(wndproc),
        hInstance: hi,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: cls.as_ptr(),
        ..zeroed()
    };
    RegisterClassW(&wc);
}

fn target_alpha() -> u8 {
    crate::opacity_alpha(crate::desktop_notes_opacity())
}

unsafe fn apply_opacity(hw: HWND, alpha: u8) {
    let ex = GetWindowLongPtrW(hw, GWL_EXSTYLE);
    let layer = WS_EX_LAYERED as isize;
    let layered = ex & layer != 0;
    if alpha == 255 && !layered { return; }
    if !layered { SetWindowLongPtrW(hw, GWL_EXSTYLE, ex | layer); }
    let ok = SetLayeredWindowAttributes(hw, 0, alpha, LWA_ALPHA) != 0;
    if alpha == 255 || !ok {
        SetWindowLongPtrW(hw, GWL_EXSTYLE, ex & !layer);
        InvalidateRect(hw, null(), 0);
    } else if !layered {
        InvalidateRect(hw, null(), 0);
    }
}

pub(crate) unsafe fn refresh_opacity() {
    let hwnds: Vec<HWND> = WINS.with_borrow(|m| m.values().map(|w| w.hwnd).collect());
    if hwnds.is_empty() { return; }
    let alpha = target_alpha();
    for hw in hwnds {
        if IsWindow(hw) != 0 { apply_opacity(hw, alpha); }
    }
}

pub(crate) unsafe fn retheme() {
    let hwnds: Vec<(u64, HWND)> = WINS.with_borrow(|m| m.iter().map(|(&id, w)| (id, w.hwnd)).collect());
    let alpha = target_alpha();
    for (id, hw) in hwnds {
        if IsWindow(hw) != 0 && let Some(note) = store::get(id) {
            apply_opacity(hw, alpha);
            apply_frame(hw, note.color);
            InvalidateRect(hw, null(), 0);
        }
    }
}

pub(crate) unsafe fn close_all() {
    let hwnds: Vec<HWND> = WINS.with_borrow(|m| m.values().map(|w| w.hwnd).collect());
    WINS.with_borrow_mut(HashMap::clear);
    BY_HWND.with_borrow_mut(HashMap::clear);
    for hw in hwnds {
        if IsWindow(hw) != 0 { DestroyWindow(hw); }
    }
}

unsafe fn request_deferred_sync() {
    let bar = crate::BAR.load(std::sync::atomic::Ordering::Relaxed) as HWND;
    let target = if bar.is_null() { crate::fly::current_hwnd().unwrap_or_default() } else { bar };
    if !target.is_null() && !SYNC_POSTED.replace(true) && PostMessageW(target, crate::NOTES_SYNC, 0, 0) == 0 {
        SYNC_POSTED.set(false);
    }
}

pub(crate) unsafe fn flush_deferred_sync() {
    SYNC_POSTED.set(false);
    sync();
}

pub(crate) unsafe fn sync() {
    if cfg!(test) { return; }
    if IN_PROC.get() > 0 {
        request_deferred_sync();
        return;
    }
    if SYNCING.get() {
        SYNC_AGAIN.set(true);
        return;
    }
    SYNCING.set(true);
    let _guard = SyncGuard;
    loop {
        SYNC_AGAIN.set(false);
        sync_once();
        if !SYNC_AGAIN.replace(false) { break; }
    }
}

unsafe fn sync_once() {
    if !CLASS_READY.get() { init(GetModuleHandleW(null())); }
    let visible = store::desktop_visible();
    let want: Vec<StickyNote> = if visible {
        store::list().into_iter().filter(|n| n.pinned).collect()
    } else {
        Vec::new()
    };
    let want_ids: Vec<u64> = want.iter().map(|n| n.id).collect();
    let stale: Vec<HWND> = WINS.with_borrow_mut(|m| {
        let keys: Vec<u64> = m.keys().copied().filter(|id| !want_ids.contains(id)).collect();
        keys.into_iter().filter_map(|id| m.remove(&id).map(|w| w.hwnd)).collect()
    });
    for hw in stale {
        BY_HWND.with_borrow_mut(|b| b.remove(&(hw as isize)));
        if IsWindow(hw) != 0 { DestroyWindow(hw); }
    }
    let mut unplaced = Vec::new();
    for note in &want {
        if let Some(hw) = WINS.with_borrow(|m| m.get(&note.id).map(|w| w.hwnd)) {
            if IsWindow(hw) != 0 {
                let top_flag = if note.always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
                let open_pal = WINS.with_borrow_mut(|m| {
                    let w = m.get_mut(&note.id)?;
                    w.body_ed.sync_from_note(note.id, &note.content);
                    Some(w.color_open)
                }).unwrap_or(false);
                let (pw, ph) = placement::size_px(note, window_scale(hw), open_pal);
                let ex = GetWindowLongW(hw, GWL_EXSTYLE) as u32;
                let is_top = (ex & WS_EX_TOPMOST) != 0;
                if is_top != note.always_on_top {
                    SetWindowPos(hw, top_flag, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                let mut wr: RECT = zeroed();
                GetWindowRect(hw, &mut wr);
                if wr.right - wr.left != pw || wr.bottom - wr.top != ph {
                    SetWindowPos(hw, null_mut(), wr.left, wr.top, pw, ph, SWP_NOZORDER | SWP_NOACTIVATE);
                }
                apply_frame(hw, note.color);
                InvalidateRect(hw, null(), 0);
                continue;
            }
            WINS.with_borrow_mut(|m| { m.remove(&note.id); });
            BY_HWND.with_borrow_mut(|b| { b.remove(&(hw as isize)); });
        }
        if placement::needs_position(note) { unplaced.push(note); }
        else { let _ = create_window(note, &[]); }
    }
    if !unplaced.is_empty() {
        let hwnds: Vec<HWND> = WINS.with_borrow(|m| m.values().map(|s| s.hwnd).collect());
        let mut occupied: Vec<RECT> = hwnds.into_iter().filter_map(|hw| {
            let mut rc = RECT::default();
            (GetWindowRect(hw, &mut rc) != 0).then_some(rc)
        }).collect();
        for note in unplaced {
            if let Some(rc) = create_window(note, &occupied) { occupied.push(rc); }
        }
    }
}

unsafe fn window_scale(hw: HWND) -> f32 {
    let dpi = GetDpiForWindow(hw);
    if dpi > 0 { dpi as f32 / 96.0 } else { crate::main_bar_scale() }
}

unsafe fn apply_frame(hw: HWND, color: u8) {
    let mut rc: RECT = zeroed();
    GetClientRect(hw, &mut rc);
    let corner: i32 = if nativebar_common::style::style().square() { 1 } else { 2 };
    let ok = DwmSetWindowAttribute(hw, 33, &corner as *const i32 as _, 4) == 0;
    if ok {
        SetWindowRgn(hw, null_mut(), 0);
        let bd = note_palette(color).border;
        let _ = DwmSetWindowAttribute(hw, 34, &bd as *const u32 as _, 4);
    } else {
        let d = if nativebar_common::style::style().square() { 0 } else { ((18.0 * window_scale(hw)).round() as i32).max(2) };
        SetWindowRgn(hw, CreateRoundRectRgn(0, 0, rc.right + 1, rc.bottom + 1, d, d), 1);
    }
}

unsafe fn initial_work_area(note: &StickyNote) -> RECT {
    let hmon = if placement::needs_position(note) {
        crate::barmon::hmon()
    } else {
        MonitorFromPoint(POINT { x: note.x, y: note.y }, MONITOR_DEFAULTTONEAREST)
    };
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) != 0 { return mi.rcWork; }
    let [left, top, right, bottom] = crate::barmon::rect();
    RECT { left, top, right, bottom }
}

unsafe fn clamp_to_workarea(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    let probe = RECT { left: x, top: y, right: x + w, bottom: y + h };
    let mon = MonitorFromRect(&probe, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut mi) == 0 { return (x, y); }
    placement::clamp_origin(mi.rcWork, x, y, w, h)
}

unsafe fn create_window(note: &StickyNote, occupied: &[RECT]) -> Option<RECT> {
    if WINS.with_borrow(|m| m.get(&note.id).is_some_and(|w| IsWindow(w.hwnd) != 0)) {
        return None;
    }
    let area = initial_work_area(note);
    let ex = WS_EX_TOOLWINDOW | if note.always_on_top { WS_EX_TOPMOST } else { 0 };
    let cls = wide(CLASS);
    let hw = CreateWindowExW(ex, cls.as_ptr(), null(), WS_POPUP | WS_CLIPCHILDREN, area.left, area.top, 1, 1, null_mut(), null_mut(), GetModuleHandleW(null()), null());
    if hw.is_null() { return None; }
    let real_s = window_scale(hw);
    let rc = placement::initial_bounds(note, area, real_s, occupied);
    if SetWindowPos(hw, null_mut(), rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, SWP_NOZORDER | SWP_NOACTIVATE) == 0 {
        DestroyWindow(hw);
        return None;
    }
    if (note.x, note.y) != (rc.left, rc.top) {
        store::set_bounds_quiet(note.id, rc.left, rc.top, note.w.clamp(MIN_W, MAX_W), note.h.clamp(MIN_H, MAX_H));
    }
    let mut ws = WinState::new(hw, real_s);
    ws.body_ed.sync_from_note(note.id, &note.content);
    WINS.with_borrow_mut(|m| { m.insert(note.id, ws); });
    BY_HWND.with_borrow_mut(|b| { b.insert(hw as isize, note.id); });
    apply_opacity(hw, target_alpha());
    apply_frame(hw, note.color);
    ShowWindow(hw, SW_SHOWNOACTIVATE);
    UpdateWindow(hw);
    Some(rc)
}

unsafe fn set_palette_open(hw: HWND, id: u64, open: bool) {
    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.color_open = open; });
    request_deferred_sync();
    InvalidateRect(hw, null(), 0);
}

unsafe fn toggle_fold(note: &StickyNote) {
    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&note.id) { w.change_fold(); });
    store::set_folded(note.id, !note.folded);
    crate::fly::notes_changed();
}

fn clear_focus_state(id: u64) {
    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
        w.set_focus(Focus::None);
        w.help_open = false;
        w.ctx_menu = None;
        w.ctx_hover = None;
        w.pop_hover = None;
        w.body_ed.end_drag();
        w.title_ed.end_drag();
        w.drag = DragKind::None;
    });
}

unsafe extern "system" fn wndproc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let _proc = ProcGuard::enter();

    if msg == WM_PAINT {
        let mut ps: PAINTSTRUCT = zeroed();
        let wdc = BeginPaint(hw, &mut ps);
        let mut cr: RECT = zeroed();
        GetClientRect(hw, &mut cr);
        enum PaintOutcome { Ok, Deleted, Orphan }
        let outcome = if wdc.is_null() || cr.right <= 0 || cr.bottom <= 0 {
            PaintOutcome::Ok
        } else {
            let opt_id = BY_HWND.with_borrow(|b| b.get(&(hw as isize)).copied());
            match opt_id {
                None => PaintOutcome::Orphan,
                Some(id) => {
                    let note = store::get(id);
                    WINS.with_borrow_mut(|m| match m.get_mut(&id).filter(|w| w.hwnd == hw) {
                        None => PaintOutcome::Orphan,
                        Some(w) => match note.as_ref() {
                            Some(n) => {
                                w.body_ed.sync_from_note(n.id, &n.content);
                                paint_note(hw, wdc, cr, w, n);
                                PaintOutcome::Ok
                            }
                            None => PaintOutcome::Deleted,
                        },
                    })
                }
            }
        };
        EndPaint(hw, &ps);
        match outcome {
            PaintOutcome::Ok => {}
            PaintOutcome::Deleted => request_deferred_sync(),
            PaintOutcome::Orphan => { PostMessageW(hw, WM_ORPHAN_DESTROY, 0, 0); }
        }
        return 0;
    }

    if msg == WM_ORPHAN_DESTROY {
        let owned = BY_HWND.with_borrow(|b| b.get(&(hw as isize)).copied())
            .is_some_and(|id| WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.hwnd == hw)));
        if !owned && IsWindow(hw) != 0 { DestroyWindow(hw); }
        return 0;
    }

    let Some(id) = BY_HWND.with_borrow(|b| b.get(&(hw as isize)).copied()) else {
        return DefWindowProcW(hw, msg, wp, lp);
    };
    if !WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.hwnd == hw)) {
        return DefWindowProcW(hw, msg, wp, lp);
    }

    let dpi = GetDpiForWindow(hw);
    if dpi > 0 {
        WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.scale = dpi as f32 / 96.0; });
    }
    match msg {
        WM_ERASEBKGND => 1,
        WM_CLOSE => {
            store::set_pinned(id, false);
            crate::fly::notes_changed();
            crate::notes_bar_repaint();
            0
        }
        WM_SIZE => {
            adjust_scroll_to_caret(hw, id);
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_DPICHANGED => {
            let new_dpi = (wp & 0xFFFF) as u32;
            let new_s = if new_dpi > 0 { new_dpi } else { GetDpiForWindow(hw) } as f32 / 96.0;
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.scale = new_s.clamp(0.75, 4.0); });
            if lp != 0 {
                let r = &*(lp as *const RECT);
                SetWindowPos(hw, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                if let Some(note) = store::get(id) {
                    apply_frame(hw, note.color);
                    let lw = (((r.right - r.left) as f32) / new_s.max(0.5)).round() as i32;
                    let open_pal = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
                    let lh = if note.folded { note.h } else {
                        (((r.bottom - r.top) as f32) / new_s.max(0.5)).round() as i32 - if open_pal { PALETTE_H } else { 0 }
                    };
                    store::set_bounds_quiet(id, r.left, r.top, lw.clamp(MIN_W, MAX_W), lh.clamp(MIN_H, MAX_H));
                }
            }
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_KILLFOCUS => {
            clear_focus_state(id);
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_ACTIVATE if wp & 0xffff == 0 => {
            clear_focus_state(id);
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_TIMER if wp == TIMER_COPIED => {
            KillTimer(hw, TIMER_COPIED);
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.copied = false; });
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_IME_SETCONTEXT => DefWindowProcW(hw, msg, wp, lp & !(ISC_SHOWUICOMPOSITIONWINDOW as isize)),
        WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION | WM_IME_ENDCOMPOSITION => {
            desktop_input::ime_message(hw, id, msg, lp)
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            desktop_mouse::on_mouse_move(hw, id, x, y, cr);
            0
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.hover = Hit::None; w.pop_hover = None; });
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_RBUTTONUP => {
            let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            desktop_mouse::on_rbutton_up(hw, id, x, y, cr);
            0
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            desktop_mouse::on_lbutton_dblclk(hw, id, x, y, cr);
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            desktop_mouse::on_lbutton_down(hw, id, x, y, cr);
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            desktop_mouse::on_lbutton_up(hw, id, msg, lp);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as i16 as i32;
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            if let Some(note) = store::get(id) && !note.folded {
                WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                    w.body_ed.sync_from_note(note.id, &note.content);
                    let brc = body_rect(w, cr.right, cr.bottom);
                    let rl = body_layout(w, brc.right - brc.left);
                    let max_s = rl.max_scroll((brc.bottom - brc.top).max(1));
                    w.scroll_y = (w.scroll_y - delta / 4).clamp(0, max_s);
                });
            }
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_KEYDOWN => {
            if wp as u16 == VK_ESCAPE {
                let open_pal = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
                if WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.help_open)) {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.help_open = false; });
                    InvalidateRect(hw, null(), 0);
                } else if WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.ctx_menu.is_some())) {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.ctx_menu = None; w.ctx_hover = None; });
                    InvalidateRect(hw, null(), 0);
                } else if open_pal {
                    set_palette_open(hw, id, false);
                } else if WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.body_ed.has_sel())) {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.body_ed.set_caret(w.body_ed.cursor, false); });
                    InvalidateRect(hw, null(), 0);
                } else {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.set_focus(Focus::None); });
                    InvalidateRect(hw, null(), 0);
                }
                return 0;
            }
            if handle_key_down(hw, id, wp) {
                return 0;
            }
            0
        }
        WM_CHAR => {
            let unit = wp as u16;
            let first = WINS.with_borrow_mut(|m| m.get_mut(&id).and_then(|w| w.first_surr.take()));
            let code = match unit {
                0xD800..=0xDBFF => { WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.first_surr = Some(unit); }); None }
                0xDC00..=0xDFFF => first.and_then(|f| char::decode_utf16([f, unit]).next()?.ok().map(u32::from)),
                _ => Some(unit.into()),
            };
            if let Some(c) = code {
                let focus = WINS.with_borrow(|m| m.get(&id).map_or(Focus::None, |w| w.focus));
                handle_char(hw, id, focus, c);
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        WM_NCDESTROY => {
            BY_HWND.with_borrow_mut(|b| b.remove(&(hw as isize)));
            WINS.with_borrow_mut(|m| { if m.get(&id).is_some_and(|w| w.hwnd == hw) { m.remove(&id); } });
            DefWindowProcW(hw, msg, wp, lp)
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wm_paint_always_validates_even_without_state() {
        unsafe {
            let hi = GetModuleHandleW(null());
            init(hi);
            let cls = wide(CLASS);
            let hw = CreateWindowExW(
                WS_EX_TOOLWINDOW, cls.as_ptr(), null(), WS_POPUP,
                0, 0, 220, 160, null_mut(), null_mut(), hi, null(),
            );
            assert!(!hw.is_null());
            InvalidateRect(hw, null(), 0);
            SendMessageW(hw, WM_PAINT, 0, 0);
            let mut rc: RECT = zeroed();
            assert_eq!(GetUpdateRect(hw, &mut rc, 0), 0, "WM_PAINT must validate orphan windows");
            DestroyWindow(hw);
        }
    }

    #[test]
    fn wm_killfocus_clears_editor_focus() {
        unsafe {
            let hi = GetModuleHandleW(null());
            init(hi);
            let cls = wide(CLASS);
            let hw = CreateWindowExW(
                WS_EX_TOOLWINDOW, cls.as_ptr(), null(), WS_POPUP,
                0, 0, 220, 160, null_mut(), null_mut(), hi, null(),
            );
            assert!(!hw.is_null());
            let id = 9_900_001;
            let mut ws = WinState::new(hw, 1.0);
            ws.focus = Focus::Body;
            WINS.with_borrow_mut(|m| { m.insert(id, ws); });
            BY_HWND.with_borrow_mut(|b| { b.insert(hw as isize, id); });
            SendMessageW(hw, WM_KILLFOCUS, 0, 0);
            assert_eq!(WINS.with_borrow(|m| m.get(&id).map(|w| w.focus)), Some(Focus::None));
            DestroyWindow(hw);
        }
    }

    #[test]
    fn desktop_opacity_updates_a_hidden_window_in_place_and_restores_opaque_style() {
        unsafe {
            let hi = GetModuleHandleW(null());
            init(hi);
            let cls = wide(CLASS);
            let hw = CreateWindowExW(
                WS_EX_TOOLWINDOW, cls.as_ptr(), null(), WS_POPUP,
                0, 0, 220, 160, null_mut(), null_mut(), hi, null(),
            );
            assert!(!hw.is_null());
            apply_opacity(hw, 180);
            assert_ne!(GetWindowLongPtrW(hw, GWL_EXSTYLE) & WS_EX_LAYERED as isize, 0);
            apply_opacity(hw, 255);
            assert_eq!(GetWindowLongPtrW(hw, GWL_EXSTYLE) & WS_EX_LAYERED as isize, 0);
            DestroyWindow(hw);
        }
    }
}
