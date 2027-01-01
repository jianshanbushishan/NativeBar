//! topbar: drawing the bar.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

mod bar;
pub(crate) mod apps_damage;
mod frosted;
mod icons;
mod logo;
mod side_clock;
mod side_clock_rot;
mod strip;
mod surface;
mod vertical;
mod widgets;
#[cfg(test)]
mod paint_tests;

thread_local! {
    // the running-app mark's own colour per app, by exe path (lower case): "path\tRRGGBB" lines
    pub(super) static MARK_COLORS: RefCell<Option<HashMap<String, u32>>> = const { RefCell::new(None) };
    pub(super) static BG: Cell<(HDC, HBITMAP, u64)> = const { Cell::new((null_mut(), null_mut(), 0)) }; // cached background layer and its key
    // None after release, zero while painting, otherwise the earliest release time.
    static FRAME_DUE: Cell<Option<u64>> = const { Cell::new(None) };
    static FRAME: Cell<surface::FrameBuf> = const { Cell::new(surface::FrameBuf::EMPTY) }; // reusable offscreen back buffer
}

pub(crate) use apps_damage::{invalidate_animation, invalidate_apps};
pub(crate) use bar::paint;
#[cfg(test)]
pub(crate) use bar::render_bar_bgra;
pub(crate) use icons::{
    CHARGING, SAVER, app_mark, app_pill, battery_color, fill, mark_colors,
    task_icon, text, tray_attention,
};
pub(crate) use logo::{ResolvedStartLogo, resolve_start_logo, start_logo};
pub(crate) use side_clock::{NARROW_PAD_X, paint_vert_clock, side_clock_rect, vert_clock_h};
pub(crate) use widgets::{draw_pomo_tomato_icon, paint_bar_notes, paint_bar_pomo};
pub(crate) use strip::{invalidate_tray_frame, remember_tray, reset_tray, repaint_tray};
pub(crate) use surface::{
    Backdrop, FrameBuf, back_buffer, bar_alpha, bar_btn_inset, bar_btn_rad,
    bar_compact_icon, bar_fonts, bar_label_pad, bar_mark_gap, frame_buffer, key_of, layer, present, take_background,
};
#[cfg(test)]
pub(crate) use icons::parse_mark_colors;
#[cfg(test)]
pub(crate) use surface::{background, bar_fonts_key, composite_pixel};

/// Icon retrieval may dispatch a nested paint or even a status tick. Only the
/// outermost EndPaint starts the quiet interval for this UI thread.
pub(crate) struct PaintGuard {
    outer: bool,
    minute_only: bool,
}

impl PaintGuard {
    pub(crate) fn enter(hwnd: HWND) -> Self {
        let previous = FRAME_DUE.replace(Some(0));
        // A minute tick on a dormant bar is isolated. Don't retain a newly
        // allocated 4K bitmap for another 12 seconds on each wall minute.
        let minute_only = previous.is_none() && !settings::clock_format::seconds()
            && apps_damage::only_clock_pending(hwnd);
        Self { outer: previous != Some(0), minute_only }
    }
}

impl Drop for PaintGuard {
    fn drop(&mut self) {
        if self.outer {
            FRAME_DUE.set(Some(if self.minute_only { CLOCK_READY } else { unsafe { now_ms() + FRAME_QUIET_MS } }));
        }
    }
}

const FRAME_QUIET_MS: u64 = 12_000;
const CLOCK_READY: u64 = 1; // already due, distinct from an active paint

/// A dormant bar rebuilds its entire translucent bitmap to change the minute.
/// Once DispatchMessage returns the desktop owns the pixels. Avoid holding that
/// one-off frame until the next status sweep. Multiple bars share text resources
/// and may still be painting the same minute, so leave them on the normal path.
pub(crate) fn after_paint_dispatch() {
    if FRAME_DUE.get() == Some(CLOCK_READY) && !second::any_bar()
        && !fly::any_open() && settings::can_release_frames()
    {
        release_through(CLOCK_READY);
    }
}

/// A panel can recreate the thread's text engine while all bars are dormant.
/// Never overwrite the sentinel of an active paint or delay a pending release.
pub(crate) fn panel_closed() {
    if FRAME_DUE.get().is_none() {
        FRAME_DUE.set(Some(unsafe { now_ms() } + FRAME_QUIET_MS));
    }
}

/// A heap sweep is already rate limited. Give it any idle graphics allocations
/// first, even when the last tray registration delayed the ordinary deadline.
/// Leave four quiet seconds for follow-up paints and keep the live-paint guard.
pub(crate) fn before_heap_sweep(now: u64) -> bool {
    const MIN_QUIET_MS: u64 = 4_000;
    if FRAME_DUE.get() == Some(0) { return false; }
    release_through(now.saturating_add(FRAME_QUIET_MS - MIN_QUIET_MS));
    true
}

/// Layered windows keep their presented pixels. Release the scratch DIB after
/// a quiet spell, without invalidating anything. The next paint sees an empty
/// slot and must rebuild the full frame before it may resume cell updates.
pub(crate) fn release_idle_frames(now: u64) {
    release_through(now);
}

fn release_through(deadline: u64) {
    let Some(due) = FRAME_DUE.get() else { return };
    if due == 0 || deadline < due { return; }
    FRAME_DUE.set(None);
    let mut released = FRAME.with(surface::release_large_dib);
    second::FRAMES.with_borrow(|bars| {
        for slot in bars.values() { released |= surface::release_large_dib(slot); }
    });
    if released { drop(BG_SNAP.take()); }
    // Opaque bars and small DIBs keep their back buffer, but share the same
    // text targets as large translucent bars and the last open flyout.
    nativebar_common::dwrite::release_idle_resources();
}
