//! Native Win32 floating desktop Sticky Notes (`CLASS = "WinRustStickyNote"`).
//! Supports smart header drag-or-edit, bottom-right resize, double-click fold,
//! always-on-top pin, inline 12-preset color picker (matching topbar's `COLOR_PRESETS`),
//! plain text and interactive checklist editing, full CJK IME, copy feedback, and zero idle timers.
#![allow(unsafe_op_in_unsafe_fn)]

#[path = "desktop_paint.rs"]
mod desktop_paint;
#[path = "desktop_input.rs"]
mod desktop_input;
#[path = "desktop_placement.rs"]
mod placement;
use desktop_input::{
    body_focus_for_note, body_top, drag_crossed, handle_char, hit_test,
    max_scroll_for_note, mode_toggle_focus, swatch_rect,
};
use desktop_paint::paint_note;

use super::{StickyNote, full_copy_text, note_palette, parse_checklist, store};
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
    UI::{
        HiDpi::GetDpiForWindow,
        Input::{Ime::*, KeyboardAndMouse::*},
        WindowsAndMessaging::*,
    },
};
use winrust_common::style::style;

pub(crate) const CLASS: &str = "WinRustStickyNote";
const ACCENT_H: i32 = 3;
const HEAD_H: i32 = 35;
const PALETTE_H: i32 = 48;
const FOOT_H: i32 = 28;
const CHECK_ROW_H: i32 = 26;
const MIN_W: i32 = 210;
const MIN_H: i32 = 140;
const MAX_W: i32 = 480;
const MAX_H: i32 = 520;
const TIMER_COPIED: usize = 91;
const WM_ORPHAN_DESTROY: u32 = WM_APP + 187;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    None,
    Title,
    Body,
    Check(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DragKind {
    None,
    Header { start_cur: (i32, i32), start_win: (i32, i32), moved: bool, allow_title_focus: bool },
    Resize { start_cur: (i32, i32), start_size: (i32, i32) },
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
    CheckToggle(usize),
    CheckText(usize),
    ModeToggle,
    Copy,
    Delete,
    Resize,
}

struct WinState {
    hwnd: HWND,
    scale: f32,
    focus: Focus,
    preedit: String,
    composing: Option<Focus>,
    first_surr: Option<u16>,
    too_long: bool,
    color_open: bool,
    scroll_y: i32,
    hover: Hit,
    drag: DragKind,
    copied: bool,
}

impl WinState {
    fn new(hwnd: HWND, scale: f32) -> Self {
        Self {
            hwnd, scale, focus: Focus::None, preedit: String::new(),
            composing: None, first_surr: None, too_long: false,
            color_open: false, scroll_y: 0, hover: Hit::None, drag: DragKind::None, copied: false,
        }
    }

    fn sc(&self, v: i32) -> i32 { ((v as f32) * self.scale).round() as i32 }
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

/// Keep the normal opaque window at 100%. Only a transition into or out of
/// transparency requires a new backing surface. Slider steps just update alpha.
unsafe fn apply_opacity(hw: HWND, alpha: u8) {
    let ex = GetWindowLongPtrW(hw, GWL_EXSTYLE);
    let layer = WS_EX_LAYERED as isize;
    let layered = ex & layer != 0;
    if alpha == 255 && !layered { return; }
    if !layered { SetWindowLongPtrW(hw, GWL_EXSTYLE, ex | layer); }
    let ok = SetLayeredWindowAttributes(hw, 0, alpha, LWA_ALPHA) != 0;
    if alpha == 255 || !ok {
        // A newly layered window with no valid alpha would stay invisible.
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
    // A standalone Notes preview has a flyout but no taskbar window.
    let target = if bar.is_null() { crate::fly::current_hwnd().unwrap_or_default() } else { bar };
    if !target.is_null() && !SYNC_POSTED.replace(true) && PostMessageW(target, crate::NOTES_SYNC, 0, 0) == 0 {
        SYNC_POSTED.set(false);
    }
}

/// Runs a deferred `sync()` posted from inside a sticky note window procedure.
pub(crate) unsafe fn flush_deferred_sync() {
    SYNC_POSTED.set(false);
    sync();
}

/// Synchronizes live floating desktop windows with the current store state.
/// Never recurses and defers window creation/destruction when invoked from inside `wndproc`.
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
                let open_pal = WINS.with_borrow(|m| m.get(&note.id).is_some_and(|w| w.color_open));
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
            // Drop dead handle mappings before creating a replacement window.
            WINS.with_borrow_mut(|m| { m.remove(&note.id); });
            BY_HWND.with_borrow_mut(|b| { b.remove(&(hw as isize)); });
        }
        // New notes are prepended to the store. Restore saved positions first
        // so the free space calculation also sees them after "Show desktop".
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
    let corner: i32 = if style().square() { 1 } else { 2 };
    let ok = DwmSetWindowAttribute(hw, 33, &corner as *const i32 as _, 4) == 0;
    if ok {
        SetWindowRgn(hw, null_mut(), 0);
        let bd = note_palette(color).border;
        let _ = DwmSetWindowAttribute(hw, 34, &bd as *const u32 as _, 4);
    } else {
        let d = if style().square() { 0 } else { ((18.0 * window_scale(hw)).round() as i32).max(2) };
        SetWindowRgn(hw, CreateRoundRectRgn(0, 0, rc.right + 1, rc.bottom + 1, d, d), 1);
    }
}

unsafe fn initial_work_area(note: &StickyNote) -> RECT {
    let hmon = if placement::needs_position(note) { crate::barmon::hmon() } else {
        // Saved origins are physical screen coordinates, sizes are logical.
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
    // Create hidden on the destination monitor. Its actual window DPI drives
    // both the initial bounds and the first paint, including folded headers.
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
    WINS.with_borrow_mut(|m| { m.insert(note.id, WinState::new(hw, real_s)); });
    BY_HWND.with_borrow_mut(|b| { b.insert(hw as isize, note.id); });
    apply_opacity(hw, target_alpha());
    apply_frame(hw, note.color);
    ShowWindow(hw, SW_SHOWNOACTIVATE);
    UpdateWindow(hw);
    Some(rc)
}

unsafe fn set_palette_open(hw: HWND, id: u64, open: bool) {
    WINS.with_borrow_mut(|m| {
        if let Some(w) = m.get_mut(&id) { w.color_open = open; }
    });
    request_deferred_sync();
    InvalidateRect(hw, null(), 0);
}

unsafe fn adjust_scroll(hw: HWND, id: u64, follow: bool) {
    let Some(note) = store::get(id) else { return };
    let mut cr: RECT = zeroed();
    GetClientRect(hw, &mut cr);
    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
        w.adjust_scroll(&note, cr.right, cr.bottom, follow);
    });
}

unsafe fn toggle_fold(note: &StickyNote) {
    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&note.id) { w.change_fold(); });
    store::set_folded(note.id, !note.folded);
    crate::fly::notes_changed();
}

unsafe extern "system" fn wndproc(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let _proc = ProcGuard::enter();

    // WM_PAINT must ALWAYS call BeginPaint/EndPaint unconditionally so an orphan
    // or deleted window can never leave its update region dirty and starve the UI thread.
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
                    WINS.with_borrow(|m| match m.get(&id).filter(|w| w.hwnd == hw) {
                        None => PaintOutcome::Orphan,
                        Some(w) => match note.as_ref() {
                            Some(n) => { paint_note(hw, wdc, cr, w, n); PaintOutcome::Ok }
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
        if !owned && IsWindow(hw) != 0 {
            DestroyWindow(hw);
        }
        return 0;
    }

    let Some(id) = BY_HWND.with_borrow(|b| b.get(&(hw as isize)).copied()) else {
        return DefWindowProcW(hw, msg, wp, lp);
    };
    let is_owner = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.hwnd == hw));
    if !is_owner {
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
            adjust_scroll(hw, id, false);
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
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hw, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            let drag = WINS.with_borrow(|m| m.get(&id).map(|w| w.drag)).unwrap_or(DragKind::None);
            match drag {
                DragKind::Header { start_cur, start_win, mut moved, allow_title_focus } => {
                    let mut pt: POINT = zeroed();
                    GetCursorPos(&mut pt);
                    let s = WINS.with_borrow(|m| m.get(&id).map_or(1.0, |w| w.scale));
                    if !moved && drag_crossed(start_cur, (pt.x, pt.y), (4.0 * s).round() as i32) {
                        moved = true;
                        WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                            w.drag = DragKind::Header { start_cur, start_win, moved: true, allow_title_focus };
                        });
                    }
                    if moved {
                        let mut wr: RECT = zeroed();
                        GetWindowRect(hw, &mut wr);
                        let (nx, ny) = clamp_to_workarea(start_win.0 + pt.x - start_cur.0, start_win.1 + pt.y - start_cur.1, wr.right - wr.left, wr.bottom - wr.top);
                        SetWindowPos(hw, null_mut(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                    return 0;
                }
                DragKind::Resize { start_cur, start_size } => {
                    let mut pt: POINT = zeroed();
                    GetCursorPos(&mut pt);
                    let s = WINS.with_borrow(|m| m.get(&id).map(|w| w.scale)).unwrap_or(1.0);
                    let nw = (start_size.0 + (((pt.x - start_cur.0) as f32) / s.max(0.5)).round() as i32).clamp(MIN_W, MAX_W);
                    let nh = (start_size.1 + (((pt.y - start_cur.1) as f32) / s.max(0.5)).round() as i32).clamp(MIN_H, MAX_H);
                    let open_pal = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
                    let pw = ((nw as f32) * s).round() as i32;
                    let ph = (((nh + if open_pal { PALETTE_H } else { 0 }) as f32) * s).round() as i32;
                    let mut wr: RECT = zeroed();
                    GetWindowRect(hw, &mut wr);
                    SetWindowPos(hw, null_mut(), wr.left, wr.top, pw, ph, SWP_NOZORDER | SWP_NOACTIVATE);
                    apply_frame(hw, store::get(id).map_or(0, |n| n.color));
                    InvalidateRect(hw, null(), 0);
                    return 0;
                }
                DragKind::None => {
                    let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
                    let mut cr: RECT = zeroed();
                    GetClientRect(hw, &mut cr);
                    if let Some(note) = store::get(id) {
                        let next = WINS.with_borrow_mut(|m| {
                            let w = m.get_mut(&id)?;
                            let h = hit_test(w, &note, cr.right, cr.bottom, x, y);
                            (w.hover != h).then(|| { w.hover = h; h })
                        });
                        if let Some(hit) = next {
                            let cur = match hit {
                                Hit::Resize => IDC_SIZENWSE,
                                Hit::Body | Hit::CheckText(_) => IDC_IBEAM,
                                Hit::Title | Hit::HeaderDrag => IDC_SIZEALL,
                                _ => IDC_HAND,
                            };
                            SetCursor(LoadCursorW(null_mut(), cur));
                            InvalidateRect(hw, null(), 0);
                        }
                    }
                }
            }
            0
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.hover = Hit::None; });
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_LBUTTONDBLCLK => {
            let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            if let Some(note) = store::get(id) {
                let hit = WINS.with_borrow(|m| m.get(&id).map_or(Hit::None, |w| hit_test(w, &note, cr.right, cr.bottom, x, y)));
                if matches!(hit, Hit::HeaderDrag | Hit::Title) {
                    toggle_fold(&note);
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            SetForegroundWindow(hw);
            SetFocus(hw);
            let (x, y) = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            let Some(note) = store::get(id) else { return 0 };
            let hit = WINS.with_borrow(|m| m.get(&id).map_or(Hit::None, |w| hit_test(w, &note, cr.right, cr.bottom, x, y)));
            match hit {
                Hit::New => if store::create(true).is_some() { crate::fly::notes_changed(); },
                Hit::Title | Hit::HeaderDrag => {
                    let (mut pt, mut wr): (POINT, RECT) = (zeroed(), zeroed());
                    GetCursorPos(&mut pt);
                    GetWindowRect(hw, &mut wr);
                    let allow_title_focus = hit == Hit::Title;
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                        w.drag = DragKind::Header { start_cur: (pt.x, pt.y), start_win: (wr.left, wr.top), moved: false, allow_title_focus };
                    });
                    SetCapture(hw);
                }
                Hit::ColorBtn => {
                    let cur = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
                    set_palette_open(hw, id, !cur);
                }
                Hit::ColorSwatch(c) => {
                    store::set_color(id, c);
                    set_palette_open(hw, id, false);
                    crate::fly::notes_changed();
                }
                Hit::PinTop => { store::set_always_on_top(id, !note.always_on_top); }
                Hit::Fold => {
                    toggle_fold(&note);
                }
                Hit::Tuck => {
                    store::set_pinned(id, false);
                    crate::fly::notes_changed();
                    crate::notes_bar_repaint();
                }
                Hit::Body => {
                    let next = body_focus_for_note(&note);
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.set_focus(next); });
                    InvalidateRect(hw, null(), 0);
                }
                Hit::CheckToggle(idx) => {
                    let ok = store::toggle_check_item(id, idx);
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.too_long = !ok; });
                    InvalidateRect(hw, null(), 0);
                    crate::fly::notes_changed();
                }
                Hit::CheckText(idx) => {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.set_focus(Focus::Check(idx)); });
                    InvalidateRect(hw, null(), 0);
                }
                Hit::ModeToggle => {
                    if !store::toggle_checklist(id) {
                        WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.too_long = true; });
                        InvalidateRect(hw, null(), 0);
                        return 0;
                    }
                    let next = store::get(id).map_or(Focus::Body, |n| mode_toggle_focus(&n));
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.scroll_y = 0; w.too_long = false; w.set_focus(next); });
                    InvalidateRect(hw, null(), 0);
                    crate::fly::notes_changed();
                }
                Hit::Copy => {
                    if crate::shared::set_clip_text(hw, &full_copy_text(&note)) {
                        WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.copied = true; });
                        SetTimer(hw, TIMER_COPIED, 1500, None);
                        InvalidateRect(hw, null(), 0);
                    }
                }
                Hit::Delete => {
                    let _ = store::delete(id);
                    crate::fly::notes_changed();
                    crate::notes_bar_repaint();
                }
                Hit::Resize => {
                    let mut pt: POINT = zeroed();
                    GetCursorPos(&mut pt);
                    let mut wr: RECT = zeroed();
                    GetWindowRect(hw, &mut wr);
                    let s = WINS.with_borrow(|m| m.get(&id).map(|w| w.scale)).unwrap_or(1.0);
                    let open_pal = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
                    let lw = (((wr.right - wr.left) as f32) / s.max(0.5)).round() as i32;
                    let lh = (((wr.bottom - wr.top) as f32) / s.max(0.5)).round() as i32 - if open_pal { PALETTE_H } else { 0 };
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.drag = DragKind::Resize { start_cur: (pt.x, pt.y), start_size: (lw, lh) }; });
                    SetCapture(hw);
                }
                Hit::None => {}
            }
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let drag = WINS.with_borrow_mut(|m| m.get_mut(&id).map(|w| std::mem::replace(&mut w.drag, DragKind::None))).unwrap_or(DragKind::None);
            match drag {
                DragKind::Header { moved: false, allow_title_focus: true, .. } if msg == WM_LBUTTONUP => {
                    ReleaseCapture();
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.set_focus(Focus::Title); });
                    InvalidateRect(hw, null(), 0);
                }
                DragKind::Header { moved: false, .. } => {
                    if msg == WM_LBUTTONUP { ReleaseCapture(); }
                }
                DragKind::Header { moved: true, .. } | DragKind::Resize { .. } => {
                    if msg == WM_LBUTTONUP { ReleaseCapture(); }
                    let mut wr: RECT = zeroed();
                    GetWindowRect(hw, &mut wr);
                    let s = WINS.with_borrow(|m| m.get(&id).map(|w| w.scale)).unwrap_or(1.0);
                    let open_pal = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
                    let lw = (((wr.right - wr.left) as f32) / s.max(0.5)).round() as i32;
                    let prev_h = store::get(id).map_or(store::DEFAULT_H, |n| n.h);
                    let folded = store::get(id).is_some_and(|n| n.folded);
                    let lh = if folded { prev_h } else {
                        (((wr.bottom - wr.top) as f32) / s.max(0.5)).round() as i32 - if open_pal { PALETTE_H } else { 0 }
                    };
                    store::set_bounds_quiet(id, wr.left, wr.top, lw.clamp(MIN_W, MAX_W), lh.clamp(MIN_H, MAX_H));
                }
                DragKind::None => {}
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as i16 as i32;
            let mut cr: RECT = zeroed();
            GetClientRect(hw, &mut cr);
            if let Some(note) = store::get(id) && !note.folded {
                WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) {
                    let body_h = (cr.bottom - body_top(w) - w.sc(FOOT_H)).max(1);
                    let max_s = max_scroll_for_note(w, &note, cr.right, body_h);
                    w.scroll_y = (w.scroll_y - delta / 4).clamp(0, max_s);
                });
            }
            InvalidateRect(hw, null(), 0);
            0
        }
        WM_KEYDOWN => {
            if wp as u16 == VK_ESCAPE {
                let open_pal = WINS.with_borrow(|m| m.get(&id).is_some_and(|w| w.color_open));
                if open_pal {
                    set_palette_open(hw, id, false);
                } else {
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.set_focus(Focus::None); });
                    InvalidateRect(hw, null(), 0);
                }
                return 0;
            }
            if matches!(wp as u16, VK_UP | VK_DOWN) {
                let focus = WINS.with_borrow(|m| m.get(&id).map_or(Focus::None, |w| w.focus));
                if let Focus::Check(idx) = focus && let Some(note) = store::get(id) && !note.folded {
                    let count = parse_checklist(&note.content).len();
                    let next = if wp as u16 == VK_UP { idx.saturating_sub(1) } else { (idx + 1).min(count.saturating_sub(1)) };
                    WINS.with_borrow_mut(|m| if let Some(w) = m.get_mut(&id) { w.set_focus(Focus::Check(next)); });
                    adjust_scroll(hw, id, true);
                    InvalidateRect(hw, null(), 0);
                }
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
                if c >= 32 || matches!(c, 8 | 13 | 22) { adjust_scroll(hw, id, true); }
                InvalidateRect(hw, null(), 0);
            }
            0
        }
        WM_NCDESTROY => {
            BY_HWND.with_borrow_mut(|b| b.remove(&(hw as isize)));
            WINS.with_borrow_mut(|m| {
                if m.get(&id).is_some_and(|w| w.hwnd == hw) {
                    m.remove(&id);
                }
            });
            DefWindowProcW(hw, msg, wp, lp)
        }
        _ => DefWindowProcW(hw, msg, wp, lp),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::desktop_input::ime_anchor;
    use crate::notes::sample_note;

    #[test]
    fn wm_paint_always_validates_even_without_state() {
        unsafe {
            let hi = GetModuleHandleW(null());
            init(hi);
            let cls = wide(CLASS);
            let hw = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                cls.as_ptr(),
                null(),
                WS_POPUP,
                0, 0, 220, 160,
                null_mut(), null_mut(), hi, null(),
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
    fn desktop_opacity_updates_a_hidden_window_in_place_and_restores_opaque_style() {
        unsafe {
            // Never show the window or register it with the live note store.
            let hw = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                wide("STATIC").as_ptr(), null(), WS_POPUP,
                12, 16, 240, ACCENT_H + HEAD_H, null_mut(), null_mut(), GetModuleHandleW(null()), null(),
            );
            assert!(!hw.is_null());
            let initial = GetWindowLongW(hw, GWL_EXSTYLE) as u32;
            let mut before = RECT::default();
            GetWindowRect(hw, &mut before);
            for alpha in [255, 140, 215, 255] {
                apply_opacity(hw, alpha);
                let ex = GetWindowLongW(hw, GWL_EXSTYLE) as u32;
                assert_eq!(ex & !WS_EX_LAYERED, initial);
                assert_eq!(ex & WS_EX_LAYERED != 0, alpha < 255);
                if alpha < 255 {
                    let mut actual = 0;
                    assert_ne!(GetLayeredWindowAttributes(hw, null_mut(), &mut actual, null_mut()), 0);
                    assert_eq!(actual, alpha);
                }
                let mut rect = RECT::default();
                GetWindowRect(hw, &mut rect);
                assert_eq!((rect.left, rect.top, rect.right, rect.bottom),
                           (before.left, before.top, before.right, before.bottom));
                assert_eq!(IsWindowVisible(hw), 0);
            }
            DestroyWindow(hw);
        }
    }

    #[test]
    fn folded_notes_drop_body_and_checklist_input_including_pending_ime() {
        let mut w = WinState::new(null_mut(), 1.0);
        for (content, focus) in [("hello", Focus::Body), ("- [ ] row", Focus::Check(0))] {
            let mut note = sample_note(content);
            note.folded = true;
            w.focus = focus;
            w.preedit = "汉".into();
            w.composing = Some(focus);
            w.first_surr = Some(0xd800);
            w.color_open = true;
            assert_eq!(w.input_focus(&note), Focus::None);
            assert_eq!(body_focus_for_note(&note), Focus::None);
            w.change_fold();
            assert_eq!(w.focus, Focus::None);
            assert!(w.preedit.is_empty() && w.composing.is_none() && w.first_surr.is_none());
            assert!(!w.color_open);
            w.set_focus(Focus::Title);
            assert_eq!(w.input_focus(&note), Focus::Title);
        }
    }

    #[test]
    fn wrapped_paragraph_scroll_and_ime_follow_the_visible_last_line() {
        let n = sample_note(&"待办事项 weekly review ".repeat(100));
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut s = WinState::new(null_mut(), scale);
            s.focus = Focus::Body;
            let (w, h) = (s.sc(MIN_W), s.sc(MIN_H));
            s.adjust_scroll(&n, w, h, true);
            let limit = s.scroll_y;
            assert!(limit > 0);
            let anchor = ime_anchor(&s, &n, w, h);
            assert!(anchor.y < h - s.sc(FOOT_H) && anchor.y > body_top(&s));
            assert!(anchor.x >= s.sc(12) && anchor.x < w - s.sc(12));
            s.adjust_scroll(&n, s.sc(MAX_W), h, false);
            assert!(s.scroll_y < limit);
            s.adjust_scroll(&sample_note("short"), w, h, false);
            assert_eq!(s.scroll_y, 0);
        }
    }

    #[test]
    fn header_drag_threshold_distinguishes_click_from_drag() {
        assert!(!drag_crossed((100, 100), (104, 103), 4));
        assert!(drag_crossed((100, 100), (105, 100), 4));
        assert!(drag_crossed((100, 100), (100, 95), 4));
    }

    #[test]
    fn checklist_body_click_targets_last_item_and_mode_toggle_focuses_first() {
        let plain = sample_note("hello");
        assert_eq!(body_focus_for_note(&plain), Focus::Body);
        assert_eq!(mode_toggle_focus(&plain), Focus::Body);
        let cl = sample_note("- [ ] one\n- [x] two\n- [ ] three");
        assert_eq!(body_focus_for_note(&cl), Focus::Check(2));
        assert_eq!(mode_toggle_focus(&cl), Focus::Check(0));
    }
}
