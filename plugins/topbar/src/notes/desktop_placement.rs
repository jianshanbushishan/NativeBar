//! Desktop note sizes are logical. Monitor work areas, saved origins and live
//! window rectangles are physical pixels, including on negative-coordinate displays.

use super::{ACCENT_H, HEAD_H, MAX_H, MAX_W, MIN_H, MIN_W, PALETTE_H, StickyNote};
use windows_sys::Win32::Foundation::RECT;

pub(super) fn needs_position(note: &StickyNote) -> bool {
    (note.x, note.y) == (0, 0)
}

pub(super) fn size_px(note: &StickyNote, scale: f32, palette_open: bool) -> (i32, i32) {
    let w = note.w.clamp(MIN_W, MAX_W);
    let h = if note.folded { ACCENT_H + HEAD_H } else {
        note.h.clamp(MIN_H, MAX_H) + if palette_open { PALETTE_H } else { 0 }
    };
    ((w as f32 * scale).round() as i32, (h as f32 * scale).round() as i32)
}

pub(super) fn clamp_origin(area: RECT, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    (x.clamp(area.left, (area.right - w).max(area.left)),
     y.clamp(area.top, (area.bottom - h).max(area.top)))
}

pub(super) fn initial_bounds(note: &StickyNote, area: RECT, scale: f32, occupied: &[RECT]) -> RECT {
    let (w, h) = size_px(note, scale, false);
    let bounds = |x, y| {
        let (left, top) = clamp_origin(area, x, y, w, h);
        RECT { left, top, right: left + w, bottom: top + h }
    };
    if !needs_position(note) {
        return bounds(note.x, note.y);
    }

    // Try the top right, then the space beside each existing note. Walk
    // down each column in top order so a manually moved note cannot hide
    // an available slot. Retry without gaps on crowded screens.
    let gap = (12.0 * scale).round() as i32;
    let start = bounds(area.right - w - 24, area.top + 32);
    let mut rows: Vec<_> = occupied.iter().filter(|r| {
        r.left < area.right && r.right > area.left && r.top < area.bottom && r.bottom > area.top
    }).collect();
    rows.sort_unstable_by_key(|r| (r.top, r.left));
    for (first, pad) in [(start, gap), (bounds(area.right - w, area.top), 0)] {
        for x in std::iter::once(first.left).chain(rows.iter().map(|r| r.left - w - pad)) {
            if x < area.left { continue; }
            let mut y = first.top;
            for r in &rows {
                if y + h + pad <= r.top { break; }
                if x + w + pad > r.left && x < r.right + pad {
                    y = y.max(r.bottom + pad);
                }
            }
            if y + h <= area.bottom { return bounds(x, y); }
        }
    }

    // A crowded desktop still needs distinct, draggable headers.
    let step = 2 * gap;
    for i in 0..=rows.len() {
        let offset = step * i as i32;
        let rc = bounds(start.left - offset, start.top + offset);
        if rows.iter().all(|r| (r.left, r.top) != (rc.left, rc.top)) { return rc; }
        if rc.left == area.left && rc.bottom >= area.bottom { break; }
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::sample_note;

    #[test]
    fn first_show_uses_destination_dpi_before_clamping_and_preserves_expanded_height() {
        let area = RECT { left: -1920, top: -80, right: 0, bottom: 960 };
        let mut note = StickyNote { x: -300, y: 900, ..sample_note("") };
        let r = initial_bounds(&note, area, 2.0, &[]);
        assert_eq!((r.left, r.top, r.right, r.bottom), (-528, 552, 0, 960));
        note.folded = true;
        let folded = initial_bounds(&note, area, 2.0, &[]);
        assert_eq!((folded.left, folded.top, folded.right, folded.bottom), (-528, 884, 0, 960));
        assert_eq!(size_px(&note, 2.0, true), (528, 76));
        note.folded = false;
        assert_eq!(size_px(&note, 2.0, false), (528, 408));
    }

    #[test]
    fn consecutive_new_notes_avoid_live_bounds_but_saved_origins_win() {
        let area = RECT { left: 1920, top: 40, right: 3840, bottom: 1080 };
        let note = StickyNote { x: 0, y: 0, ..sample_note("") };
        let mut occupied: Vec<RECT> = Vec::new();
        for _ in 0..7 {
            let r = initial_bounds(&note, area, 1.5, &occupied);
            assert!(r.left >= area.left && r.right <= area.right && r.top >= area.top && r.bottom <= area.bottom);
            for old in &occupied {
                assert!(r.right <= old.left || old.right <= r.left || r.bottom <= old.top || old.bottom <= r.top);
            }
            occupied.push(r);
        }
        let saved = StickyNote { x: occupied[0].left, y: occupied[0].top, ..note };
        let r = initial_bounds(&saved, area, 1.5, &occupied);
        assert_eq!((r.left, r.top), (saved.x, saved.y));
    }

    #[test]
    fn a_moved_note_leaves_an_exact_fit_against_the_work_area_edge() {
        let area = RECT { left: 0, top: 40, right: 552, bottom: 340 };
        let existing = RECT { left: 264, top: 75, right: 528, bottom: 279 };
        let note = StickyNote { x: 0, y: 0, ..sample_note("") };
        let next = initial_bounds(&note, area, 1.0, &[existing]);
        assert_eq!((next.left, next.right), (area.left, existing.left));
    }

    #[test]
    fn tight_work_area_keeps_cascaded_notes_on_screen() {
        let area = RECT { left: 0, top: 0, right: 360, bottom: 280 };
        let note = StickyNote { x: 0, y: 0, ..sample_note("") };
        let first = initial_bounds(&note, area, 1.0, &[]);
        let next = initial_bounds(&note, area, 1.0, &[first]);
        assert_ne!((first.left, first.top), (next.left, next.top));
        assert!(next.left >= 0 && next.top >= 0 && next.right <= area.right && next.bottom <= area.bottom);
    }
}
