//! topbar flyouts: the scrollbar of Start's list, for a pen or a mouse without a wheel (#3169). The macOS layout scrolls by
//! rows, the other two by logical px; an open pinned group covers the list, so there is no bar then.

use super::*;
use winrust_common::scrollbar::{Bar, Press};

const STRIP_W: i32 = 14; // what takes the press, logical px

thread_local!(static GRAB: Cell<Option<i32>> = const { Cell::new(None) }); // the thumb is held: px below its top

/// Use the same document as the rows when building hit targets.
fn bar() -> Option<(Bar, i32)> {
    let w = size(Kind::Start).0;
    bar_for(w, start_layout(w).content_h)
}

fn bar_for(w: i32, content_h: i32) -> Option<(Bar, i32)> {
    if OPEN_PIN_GROUP.get().is_some() && QUERY.with_borrow(|q| q.is_empty()) {
        return None;
    }
    let view = start_vp_bottom() - list_y();
    let max = max_scroll_y(content_h);
    let bar = Bar { top: sc(list_y() + 2), len: sc(view - 4), page: view, max, min_thumb: sc(32) };
    bar.thumb(0).map(|_| (bar, w))
}

fn scroll() -> i32 {
    SCROLL_Y.get()
}

unsafe fn go(hw: HWND, to: i32) {
    if scroll() == to {
        return;
    }
    SCROLL_Y.set(to);
    clear_tile_glide();
    InvalidateRect(hw, null(), 0);
}

/// Where a press scrolls; None when everything fits.
pub(super) fn strip(w: i32, content_h: i32) -> Option<RECT> {
    bar_for(w, content_h).map(|(b, right)| RECT { left: sc(right - STRIP_W), top: b.top, right: sc(right), bottom: b.top + b.len })
}

/// The thumb: thin at rest, wider while it is pointed at or held.
pub(super) unsafe fn paint(dc: HDC) {
    let Some((b, right)) = bar() else { return };
    let Some((top, bottom)) = b.thumb(scroll()) else { return };
    let (held, lit) = (GRAB.get().is_some(), OVER.get() == Some(Act::StartScroll));
    let w = sc(if held || lit { 8 } else { 4 });
    let right = sc(right - 3);
    fill(dc, RECT { left: right - w, top, right, bottom }, mix(pal().bg, pal().text, if held { 0.55 } else if lit { 0.42 } else { 0.28 }), w);
}

pub(super) unsafe fn press(hw: HWND, y: i32) {
    let Some((b, _)) = bar() else { return };
    match b.press(scroll(), y) {
        Some(Press::Grab(at)) => {
            GRAB.set(Some(at));
            SetCapture(hw);
        }
        Some(Press::Page(to)) => go(hw, to),
        None => {}
    }
}

/// The pointer moved to height `y`: true while it holds the thumb.
pub(super) unsafe fn drag(hw: HWND, y: i32) -> bool {
    let Some(at) = GRAB.get() else { return false };
    if let Some((b, _)) = bar() {
        go(hw, b.drag(at, y));
    }
    true
}

/// The pointer came onto the strip: it is at the panel's edge, so leaving the panel must be noticed too.
pub(super) unsafe fn entered(hw: HWND) {
    let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hw, dwHoverTime: 0 };
    TrackMouseEvent(&mut track);
}

/// The pointer left the panel: the thumb is thin again.
pub(super) unsafe fn left(hw: HWND) {
    if OVER.get() == Some(Act::StartScroll) {
        OVER.set(None);
        InvalidateRect(hw, null(), 0);
    }
}

/// The button came up: true when it held the thumb.
pub(super) unsafe fn release(hw: HWND) -> bool {
    let held = forget();
    if held {
        ReleaseCapture();
        InvalidateRect(hw, null(), 0);
    }
    held
}

/// The capture went elsewhere or Start closed: true when the thumb was held.
pub(super) fn forget() -> bool {
    GRAB.take().is_some()
}
