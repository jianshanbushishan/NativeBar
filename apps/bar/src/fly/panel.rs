//! topbar flyouts: window lifecycle, animation, and open/close triggers.

use super::*;

pub fn init(hi: HINSTANCE) {
    prefetch_pins();
    crate::start_prefs::refresh();
    crate::todo::load_once();
    preload_power();
    unsafe {
        let class = wide("NativeBar_fly");
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
    }
}

/// Starts the fade-out of the open flyout (it stays as a ghost window until the fade ends).
pub fn close() { close_with(false, nativebar_common::motion::enabled()); }

// A layered calendar needs its last bitmap throughout the short fade-out.
thread_local! {
    static CAL_FADE: RefCell<Option<crate::surface::Surface>> = const { RefCell::new(None) };
    static GHOST_ALPHA: Cell<u8> = const { Cell::new(245) };
}

fn detach_active() -> HWND {
    unsafe { unfocused_unwatch() };
    let h = FH.replace(null_mut());
    crate::panel_ime::forget(h);
    reset_start_wheel();
    unsafe { close_pin_group(h, true); cancel_pin_drag(true); }
    draw::release_canvas();
    if !h.is_null() { crate::login_trace::event("panel-close"); crate::paint::panel_closed(); }
    START_HW.store(0, Release);
    match FLY.replace(None) {
        Some(Kind::Start) => start_closed(),
        Some(Kind::Notes) => {
            if !h.is_null() { unsafe { KillTimer(h, notes_panel::UNDO_TIMER); } }
            // FH has already been detached. WM_NCDESTROY only handles external closes.
            notes_panel::on_close();
        }
        Some(Kind::Menu) => menus::release_menu(),
        _ => {}
    }
    FLY_HW.store(0, Release);
    READ_TARGET.store(0, Relaxed);
    RECLAIM_TRIES.set(0);
    h
}

pub(super) fn close_with(glass: bool, motion_enabled: bool) {
    let fade = should_fade_out(glass, motion_enabled);
    let prev_kind = FLY.get();
    let calendar = (fade && prev_kind == Some(Kind::Cal)).then(draw::take_canvas);
    let ghost_alpha = flyout_target_alpha(prev_kind);
    let h = detach_active();
    if h.is_null() {
        if !fade { unsafe { kill_ghost() }; }
        return;
    }
    unsafe {
        if let Some(bar) = crate::second::bars().into_iter().map(|(b, _)| b).find(|&b| MonitorFromWindow(b, MONITOR_DEFAULTTONEAREST) == MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) {
            crate::second::keep_bar_awake(bar);
        } else {
            crate::fullscreen::keep_bar_awake();
        }
        // closed mid-drag (it lost the focus with the button held): the release never comes here, so the slider (or the scrollbar)
        // would stay grabbed and the next click in a later flyout would end it (with the volume sound)
        if DRAG.replace(0) == 1 { end_volume_drag(); }
        if GetCapture() == h {
            ReleaseCapture();
        }
        repaint_bar(); // the search pill drops the typed text
        kill_ghost();
        if fade {
            CAL_FADE.set(calendar);
            GHOST_ALPHA.set(ghost_alpha);
            GHOST.set((h, now_ms(), FIN.get()));
            KillTimer(h, 1); KillTimer(h, 2); KillTimer(h, 6); KillTimer(h, RECLAIM_TIMER);
            nativebar_common::frames::next(h, 3);
        } else {
            DestroyWindow(h); // reduced-motion flyouts have no fade-out
        }
    }
}

pub(super) fn should_fade_out(immediate: bool, motion_enabled: bool) -> bool { !immediate && motion_enabled }

/// Detaches the current flyout for seamless replacement without destroying it yet, keeping foreground ownership on this thread.
pub(super) fn detach_for_replace() -> HWND {
    let h = detach_active();
    MPICK.take(); MCLOSE.take(); MHEAD_ACT.take();
    unsafe {
        kill_ghost();
        if h.is_null() || IsWindow(h) == 0 { return null_mut(); }
        if DRAG.replace(0) == 1 { end_volume_drag(); }
        if GetCapture() == h { ReleaseCapture(); }
        KillTimer(h, 1); KillTimer(h, 2); KillTimer(h, 3);
        REPLACING.set(h);
        h
    }
}

/// Closes without the fade (another flyout replaces it, an app is launched from Start, or a fullscreen app needs the screen).
pub fn close_now() {
    close_with(true, false);
}

const GHOST_MAX_AGE_MS: u64 = 500;

pub(super) fn ghost_overdue(started_ms: u64, now: u64) -> bool { started_ms != 0 && now.saturating_sub(started_ms) >= GHOST_MAX_AGE_MS }

/// Destroys a fading-out ghost flyout if its animation outlived `GHOST_MAX_AGE_MS` (e.g. a dropped frame tick).
pub(crate) unsafe fn sweep_ghost() {
    let (g, gt0, _) = GHOST.get();
    if !g.is_null() && ghost_overdue(gt0, now_ms()) { kill_ghost(); }
}

pub(super) unsafe fn kill_ghost() {
    let g = GHOST.get().0;
    forget_ghost();
    if !g.is_null() { DestroyWindow(g); }
}

pub(super) fn forget_ghost() {
    GHOST.set((null_mut(), 0, (0, 0)));
    // The calendar left CANVAS before detach_active could schedule cleanup.
    if CAL_FADE.take().is_some_and(|canvas| !canvas.dc.is_null()) {
        crate::residency::after_burst();
    }
}

const OPEN_MS: u64 = 150;
const CLOSE_MS: u64 = 100;

fn opening_progress(elapsed: u64, animated: bool) -> f32 {
    if !animated || elapsed >= OPEN_MS { return 1.0; }
    let remaining = (1.0 - elapsed as f32 / OPEN_MS as f32).powi(3);
    // Below half an alpha step both the rounded opacity and integer rise
    // have reached their targets. Stop requesting identical frames.
    if remaining < 0.5 / 255.0 { 1.0 } else { 1.0 - remaining }
}

pub(super) fn opening_opacity(now: u64) -> f32 {
    opening_progress(now.saturating_sub(T0.get()), nativebar_common::motion::enabled())
}

#[test]
fn opening_stops_on_the_final_visible_frame() {
    assert_eq!(opening_progress(0, false), 1.0);
    assert_eq!(opening_progress(0, true), 0.0);
    for ms in 1..=OPEN_MS {
        let p = opening_progress(ms, true);
        assert!(p >= opening_progress(ms - 1, true) && p <= 1.0);
        assert_eq!(p == 1.0, (255.0 * p).round() == 255.0);
    }
    assert_eq!(opening_progress(OPEN_MS - 1, true), 1.0);
    assert_eq!(opening_progress(u64::MAX, true), 1.0);
}

pub(super) fn flyout_target_alpha(k: Option<Kind>) -> u8 {
    let pct = match k {
        Some(Kind::Start) => crate::start_opacity(),
        Some(Kind::Cal) => crate::cal_opacity(),
        Some(Kind::Notes) => crate::notes_opacity(),
        _ => {
            let bar = nativebar_common::style::bar_opacity();
            if bar < 100 { bar.clamp(76, 98) } else { 96 }
        }
    };
    crate::opacity_alpha(pct)
}

fn fade_alpha(k: Option<Kind>, p: f32) -> u8 {
    (p.clamp(0.0, 1.0) * flyout_target_alpha(k) as f32).round() as u8
}

/// Apply the current opacity without restarting an in-progress opening animation.
pub(crate) unsafe fn refresh_open_opacity() {
    let hw = FH.get();
    if hw.is_null() || IsWindow(hw) == 0 { return; }
    let Some(k) = FLY.get() else { return };
    if k == Kind::Cal {
        InvalidateRect(hw, null(), 0);
    } else if matches!(k, Kind::Start | Kind::Notes) {
        let p = opening_opacity(now_ms());
        SetLayeredWindowAttributes(hw, 0, fade_alpha(Some(k), p), LWA_ALPHA);
    }
}

unsafe fn calendar_layer(hw: HWND, dc: HDC, at: POINT, size: *const SIZE, alpha: u8) -> bool {
    // The region supplies the rounded corners. GDI's unused alpha byte must be ignored.
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: 0 };
    UpdateLayeredWindow(hw, null_mut(), &at, size, dc, &POINT::default(), 0, &blend, ULW_ALPHA) != 0
}

/// Commit the bitmap and its anchored bounds in one operation. Moving the old bitmap
/// with SetWindowPos first briefly shifts the whole month down when notifications clear.
pub(super) unsafe fn present_calendar(hw: HWND, dc: HDC, current: RECT, next: RECT) -> bool {
    let (x, y) = FIN.get();
    let y = if FIN_TOP.get() { y } else { y + current.bottom - next.bottom };
    let p = opening_opacity(now_ms());
    let at = POINT { x, y: y + ((1.0 - p) * sc(14) as f32) as i32 };
    let size = SIZE { cx: next.right, cy: next.bottom };
    let alpha = fade_alpha(Some(Kind::Cal), p);
    if !calendar_layer(hw, dc, at, &size, alpha) {
        // Keep a conventional WM_PAINT path available if layered presentation fails.
        SetLayeredWindowAttributes(hw, 0, alpha, LWA_ALPHA);
        resize_state_panel(hw, Kind::Cal);
        return false;
    }
    if (current.right, current.bottom) != (size.cx, size.cy) {
        FIN.set((x, y));
        apply_flyout_corners(hw, Kind::Cal, size.cx, size.cy, 0);
        hover_calendar(hw);
    }
    true
}

unsafe fn move_and_fade(hw: HWND, x: i32, y: i32, alpha: u8) {
    let calendar = if hw == GHOST.get().0 {
        CAL_FADE.with_borrow(|s| s.as_ref().map(|s| s.dc))
    } else {
        (FLY.get() == Some(Kind::Cal)).then(draw::cached_canvas_dc)
    };
    if let Some(dc) = calendar {
        if dc.is_null() || calendar_layer(hw, dc, POINT { x, y }, null(), alpha) { return; }
    }
    SetLayeredWindowAttributes(hw, 0, alpha, LWA_ALPHA);
    SetWindowPos(hw, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
}

/// One frame of a flyout fade: opening rises up from the bar while fading in, closing fades out while sinking back down.
pub(super) unsafe fn anim_step(hw: HWND) {
    let now = now_ms();
    let (g, gt0, gpos) = GHOST.get();
    if !nativebar_common::motion::enabled() {
        // Windows' animation effects off: no fade or rise, a flyout is at its place opaque at once
        if hw == g {
            kill_ghost();
        } else if hw == FH.get() {
            let (x, y) = FIN.get();
            move_and_fade(hw, x, y, flyout_target_alpha(FLY.get()));
            KillTimer(hw, 3);
        } else {
            KillTimer(hw, 3);
        }
        return;
    }
    if hw == g {
        let t = (now.saturating_sub(gt0) as f32 / CLOSE_MS as f32).min(1.0);
        let q = t * t;
        let alpha = ((1.0 - q).clamp(0.0, 1.0) * GHOST_ALPHA.get() as f32).round() as u8;
        move_and_fade(hw, gpos.0, gpos.1 + (q * sc(10) as f32) as i32, alpha);
        if t >= 1.0 {
            kill_ghost();
        } else {
            nativebar_common::frames::next(hw, 3);
        }
    } else if hw == FH.get() {
        let p = opening_opacity(now);
        let (x, y) = FIN.get();
        move_and_fade(hw, x, y + ((1.0 - p) * sc(14) as f32) as i32, fade_alpha(FLY.get(), p));
        if p >= 1.0 {
            if is_open(Kind::Cal) { hover_calendar(hw); }
            KillTimer(hw, 3);
        } else {
            nativebar_common::frames::next(hw, 3);
        }
    } else {
        KillTimer(hw, 3);
    }
}

pub(super) fn should_suppress_toggle_click(
    open_kind: Option<Kind>,
    open_alive: bool,
    deact: (Option<Kind>, u64),
    target: Kind,
    now: u64,
) -> bool {
    if open_kind == Some(target) && open_alive {
        return false; // clicking the button of a live open panel must always close it
    }
    deact.0 == Some(target) && now.saturating_sub(deact.1) < 400
}

/// toggle() for a click on the panel's own bar button. The click can deactivate the panel first (closing it), and a
/// plain toggle then opened it again with its animation (#140): a panel of this kind closed that way just now stays closed.
pub fn toggle_click(k: Kind) {
    let deact = DEACT.replace((None, 0));
    let open_alive = !FH.get().is_null() && unsafe { IsWindow(FH.get()) } != 0;
    if should_suppress_toggle_click(FLY.get(), open_alive, deact, k, unsafe { now_ms() }) {
        return;
    }
    toggle(k);
}

pub(super) fn start_closed() {
    app_search::close_search();
    start_bento::invalidate_cache();
    close_start_icons();
    crate::residency::after_burst();
    start_changed();
}

pub(super) fn start_changed() {
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        unsafe { PostMessageW(bar, START_CHANGED, 0, 0) };
    }
}

pub(super) unsafe fn repaint_bar() {
    InvalidateRect(crate::BAR.load(Relaxed) as HWND, null(), 0);
    crate::second::invalidate();
}

pub fn toggle(k: Kind) {
    open_panel(k, None);
}

/// Use the regular background loader if the standalone scan was not started.
pub fn preview_start(catalog: Option<std::thread::JoinHandle<()>>) {
    open_panel(Kind::Start, catalog);
}

