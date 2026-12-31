//! Damage tracking for app buttons. The painter owns physical coordinates and publishes
//! them only after a successful, settled frame. Mirrored bars can have different slots.
use super::*;
use super::surface::{bg_layer, layer_matches, paint_damage};
use buttons::model::{self, Target};

// The clock shares the same per-window backing bitmap and region validation
// as app buttons, but is outside the model's button index range.
const CLOCK_SLOT: usize = usize::MAX;

thread_local! {
    static FRAMES: RefCell<HashMap<HWND, AppFrame>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy)]
struct Slot {
    index: usize,
    button: RECT,
    damage: RECT,
    labeled: bool,
}

#[derive(Default)]
struct AppFrame {
    ready: bool,
    overlaps: bool,
    revision: u64,
    key: u64,
    slots: HashMap<usize, Slot>,
    pending: Vec<Slot>,
    moving: Vec<Slot>,
}

impl AppFrame {
    fn queue(&mut self, index: usize, revision: u64) -> Option<RECT> {
        if !self.ready || revision != self.revision { return None; }
        let slot = *self.slots.get(&index)?;
        if !self.pending.iter().any(|s| s.index == index) { self.pending.push(slot); }
        Some(slot.damage)
    }

    fn matches(&self, revision: u64, key: u64, d: RECT) -> bool {
        if !self.ready || self.revision != revision || self.key != key { return false; }
        let Some(r) = self.pending.iter().map(|s| s.damage).reduce(|a, b| RECT {
            left: a.left.min(b.left), top: a.top.min(b.top),
            right: a.right.max(b.right), bottom: a.bottom.max(b.bottom),
        }) else { return false };
        (r.left, r.top, r.right, r.bottom) == (d.left, d.top, d.right, d.bottom)
    }
}

pub(crate) fn forget(hwnd: HWND) { FRAMES.with_borrow_mut(|frames| frames.remove(&hwnd)); }

struct Region(HRGN);

impl Drop for Region {
    fn drop(&mut self) { unsafe { DeleteObject(self.0); } }
}

impl Region {
    fn new(r: RECT) -> Option<Self> {
        let handle = unsafe { CreateRectRgn(r.left, r.top, r.right, r.bottom) };
        if handle.is_null() { None } else { Some(Self(handle)) }
    }

    fn covers_exactly(&self, pending: &[Slot]) -> bool {
        let Some((first, rest)) = pending.split_first() else { return false };
        let Some(expected) = Self::new(first.damage) else { return false };
        let Some(cell) = Self::new(RECT::default()) else { return false };
        unsafe {
            for s in rest {
                let r = s.damage;
                if SetRectRgn(cell.0, r.left, r.top, r.right, r.bottom) == 0
                    || CombineRgn(expected.0, expected.0, cell.0, RGN_OR) == 0 { return false; }
            }
            EqualRgn(self.0, expected.0) != 0
        }
    }
}

pub(super) fn only_clock_pending(hwnd: HWND) -> bool {
    FRAMES.with_borrow(|frames| frames.get(&hwnd).is_some_and(|f| {
        f.ready && matches!(f.pending.as_slice(), [slot] if slot.index == CLOCK_SLOT)
    }))
}

/// BeginPaint validates the whole update region and retains only its bounding
/// box. For one cell the later rcPaint check suffices. For separated cells an
/// unrelated invalidation in the gap would disappear without this check.
pub(crate) unsafe fn check_update(hwnd: HWND) -> bool {
    FRAMES.with_borrow(|frames| {
        let Some(f) = frames.get(&hwnd).filter(|f| f.ready) else { return false };
        if f.pending.len() <= 1 { return !f.pending.is_empty(); }
        let Some(actual) = Region::new(RECT::default()) else { return false };
        matches!(GetUpdateRgn(hwnd, actual.0, 0), SIMPLEREGION | COMPLEXREGION)
            && actual.covers_exactly(&f.pending)
    })
}

fn key(_hwnd: HWND, cr: RECT, alpha: u8) -> u64 {
    key_of((super::strip::frame_key(cr, alpha), uncombine(), opt(Opt::OwnMonitor)))
}

pub(crate) fn begin(hwnd: HWND, cr: RECT, alpha: u8) {
    let key = key(hwnd, cr, alpha);
    FRAMES.with_borrow_mut(|frames| {
        let f = frames.entry(hwnd).or_default();
        f.ready = false;
        f.overlaps = false;
        f.revision = model::revision();
        f.key = key;
        f.slots.clear();
        f.pending.clear();
        f.moving.clear();
    });
}

pub(crate) fn finish(hwnd: HWND, ready: bool) {
    FRAMES.with_borrow_mut(|frames| {
        if let Some(f) = frames.get_mut(&hwnd) { f.ready = ready && !f.overlaps; }
    });
}

/// Running indicators may be wider than a compressed slot. At most half the gap
/// belongs to this cell. If a grouped indicator spills further, both it and a
/// neighbouring button could erase each other, so the row needs a full repaint.
fn damaged_span(start: i32, end: i32, mark: i32, gap: i32) -> Option<(i32, i32)> {
    let pad = (mark - (end - start) + 1).max(0) / 2;
    (end > start && 2 * pad <= gap).then_some((start - pad, end + pad))
}

pub(crate) fn remember(hwnd: HWND, index: usize, grouped: bool, button: RECT, labeled: bool, cr: RECT, limit: i32) {
    if index == 0 { return; }
    let vertical = vert();
    let (start, end) = if vertical { (button.top, button.bottom) } else { (button.left, button.right) };
    let mark = match (vertical, labeled, grouped) {
        (false, true, _) => sc(8) + sc(16),
        (false, false, true) => sc(6) + sc(12) + 2 * sc(5),
        _ => sc(6) + sc(12),
    };
    let span = damaged_span(start, end, mark, sc(2)); // smallest gap on either bar
    FRAMES.with_borrow_mut(|frames| {
        let Some(f) = frames.get_mut(&hwnd) else { return };
        let Some((start, end)) = span else { f.overlaps = true; return };
        if start < 0 || end > limit { return; }
        // Vertical marks sit outside the button background. Include the full cross-axis.
        let damage = if vertical { RECT { top: start, bottom: end, ..cr } } else { RECT { left: start, right: end, ..cr } };
        f.slots.insert(index, Slot { index, button, damage, labeled });
    });
}

unsafe fn invalidate(hwnd: HWND, index: usize) {
    let damage = FRAMES.with_borrow_mut(|frames| frames.get_mut(&hwnd)?.queue(index, model::revision()));
    InvalidateRect(hwnd, damage.as_ref().map_or(null(), |r| r), 0);
}

fn same_extent(r: RECT, vertical: bool, extent: i32) -> bool {
    let previous = if vertical { r.bottom - r.top } else { r.right - r.left };
    extent > 0 && previous == extent
}

/// Omit the primary when a simultaneous status change already dirtied the whole bar.
pub(crate) unsafe fn invalidate_clocks(primary: Option<HWND>) {
    let mark = |bar| {
        let extent = if vert() { super::vert_clock_h() } else { clock_width_for() };
        let same = FRAMES.with_borrow(|frames| frames.get(&bar)
            .and_then(|f| f.slots.get(&CLOCK_SLOT))
            .is_some_and(|s| same_extent(s.button, vert(), extent)));
        if same { invalidate(bar, CLOCK_SLOT); }
        else { InvalidateRect(bar, null(), 0); }
    };
    if let Some(hwnd) = primary && opt(Opt::NoClock) == 0 { mark(hwnd); }
    if opt(Opt::SecondNoClock) == 0 {
        for (bar, _) in second::bars() { second::at_monitor(bar, || mark(bar)); }
    }
}

pub(crate) unsafe fn clock(hwnd: HWND, dc: HDC, r: RECT, hot: i32, secondary: bool, bold: HFONT, small: HFONT) {
    FRAMES.with_borrow_mut(|frames| {
        if let Some(frame) = frames.get_mut(&hwnd) {
            frame.slots.insert(CLOCK_SLOT, Slot { index: CLOCK_SLOT, button: r, damage: r, labeled: false });
        }
    });
    draw_clock(dc, r, hot, secondary, bold, small);
}

pub(super) unsafe fn draw_clock(dc: HDC, r: RECT, hot: i32, secondary: bool, bold: HFONT, small: HFONT) {
    let hover = if secondary { tray::hover::color() } else { pal().hover };
    glow(dc, CLOCK, hot == CLOCK || (!secondary && fly::is_open(fly::Kind::Cal)), r, pal().bg, hover, sc(8));
    if vert() { return super::paint_vert_clock(dc, r, bold, small); }
    let (tm, dt) = clock_texts();
    let mid = (r.top + r.bottom) / 2;
    SelectObject(dc, bold);
    text(dc, &tm, RECT { bottom: if dt.is_empty() { r.bottom } else { mid + sc(1) }, ..r }, pal().text, DT_CENTER);
    SelectObject(dc, small);
    text(dc, &dt, RECT { top: mid - sc(1), ..r }, mix(pal().dim, pal().text, 0.35), DT_CENTER);
}

fn shown_on(target: Target, mon: isize, own: bool) -> bool {
    !own || target.mon == mon
}

pub(crate) unsafe fn invalidate_apps(hwnd: HWND, dirty: &[Target]) {
    if dirty.is_empty() { return; }
    let own = opt(Opt::OwnMonitor) != 0;
    let others = second::bars();
    for &target in dirty {
        if shown_on(target, 0, own) { invalidate(hwnd, target.index); }
        for &(bar, monitor) in &others {
            if shown_on(target, second::monitor_key(monitor), own) { invalidate(bar, target.index); }
        }
    }
}

/// Only a fade started on an otherwise settled primary frame can use local animation.
/// Hover, drag and layout transitions keep the original whole-frame animation path.
pub(crate) unsafe fn invalidate_animation(hwnd: HWND) {
    let moving = FRAMES.with_borrow_mut(|frames| frames.get_mut(&hwnd).map(|f| std::mem::take(&mut f.moving)));
    if let Some(slots) = moving.filter(|s| !s.is_empty()) {
        for s in slots { invalidate(hwnd, s.index); }
    } else {
        InvalidateRect(hwnd, null(), 0);
    }
}

pub(crate) unsafe fn repaint(hwnd: HWND, wdc: HDC, dc: HDC, bits: *mut u32, cr: RECT, d: RECT, alpha: u8, secondary: bool) -> bool {
    if !FRAMES.with_borrow(|frames| frames.get(&hwnd).is_some_and(|f| !f.pending.is_empty())) { return false; }
    let key = key(hwnd, cr, alpha);
    let Some(slots) = FRAMES.with_borrow_mut(|frames| {
        let frame = frames.get_mut(&hwnd)?;
        frame.matches(model::revision(), key, d).then(|| std::mem::take(&mut frame.pending))
    }) else { return false };
    if (!secondary && BUTTON_DRAG.with_borrow(|d| d.is_some())) || !layer_matches(hwnd, alpha < 255) {
        return false;
    }
    let _pm = nativebar_common::dwrite::premultiplied_scope(alpha < 255);
    let font = bar_fonts()[0];
    let hot = if secondary {
        let (wnd, h) = second::hovered();
        if wnd == hwnd { h } else { NONE }
    } else { HOT.get() };
    for s in slots {
        let saved = SaveDC(dc);
        if saved == 0 { return false; }
        let busy = BUSY.replace(false);
        let ok = paint_slot(hwnd, wdc, dc, bits, cr, alpha, secondary, s, font, hot);
        let moving = BUSY.replace(busy);
        RestoreDC(dc, saved);
        if !ok { return false; }
        if !secondary && moving {
            FRAMES.with_borrow_mut(|frames| {
                if let Some(f) = frames.get_mut(&hwnd) && !f.moving.iter().any(|m| m.index == s.index) {
                    f.moving.push(s);
                }
            });
        }
    }
    if !secondary {
        if FRAMES.with_borrow(|frames| frames.get(&hwnd).is_some_and(|f| !f.moving.is_empty())) {
            nativebar_common::frames::next(hwnd, 4);
        } else {
            KillTimer(hwnd, 4);
        }
    }
    true
}

unsafe fn paint_slot(hwnd: HWND, wdc: HDC, dc: HDC, bits: *mut u32, cr: RECT, alpha: u8, secondary: bool, s: Slot, font: HFONT, hot: i32) -> bool {
    let (r, i, d) = (s.button, s.index, s.damage);
    let (x, y, w, h) = (d.left, d.top, d.right - d.left, d.bottom - d.top);
    if x < 0 || y < 0 || w <= 0 || h <= 0 || d.right > cr.right || d.bottom > cr.bottom { return false; }
    if IntersectClipRect(dc, x, y, d.right, d.bottom) <= 1 { return false; }
    if secondary {
        second::draw_background(dc, cr);
    } else if BitBlt(dc, x, y, w, h, bg_layer(wdc, cr), x, y, SRCCOPY) == 0 { return false; }

    paint_damage(hwnd, wdc, dc, bits, cr, d, alpha, || {
        SetBkMode(dc, TRANSPARENT as i32);
        if i == CLOCK_SLOT {
            let [_, small, _, bold] = bar_fonts();
            draw_clock(dc, r, hot, secondary, bold, small);
            return true;
        }
        SelectObject(dc, font);
        BTNS.with_borrow(|buttons| {
            let Some(b) = buttons.get(i) else { return false };
            match (secondary, vert()) {
                (false, false) => super::bar::button(dc, i, b, r, s.labeled, hot, false),
                (false, true) => super::vertical::button(dc, cr, i, b, r, font, hot),
                (true, false) => second::draw_button(dc, i, b, r, s.labeled, hot),
                (true, true) => second::draw_vertical_button(dc, cr, i, b, r, font, hot),
            }
            true
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_reuses_only_its_settled_cell_until_the_text_changes_size() {
        let button = RECT { left: 100, top: 8, right: 200, bottom: 52 };
        assert!(same_extent(button, false, 100));
        assert!(same_extent(button, true, 44));
        for extent in [0, 99, 101] { assert!(!same_extent(button, false, extent)); }
        let mut f = AppFrame { ready: true, ..Default::default() };
        assert!(f.queue(CLOCK_SLOT, 0).is_none());
        f.slots.insert(CLOCK_SLOT, Slot { index: CLOCK_SLOT, button, damage: button, labeled: false });
        assert!(f.queue(CLOCK_SLOT, 0).is_some());
        assert!(f.matches(0, 0, button));
        assert!(!f.matches(0, 1, button));
    }

    #[test]
    fn focus_pair_can_repaint_locally_unless_the_gap_is_dirty_too() {
        for vertical in [false, true] {
            let cell = |index: usize| {
                let p = index as i32 * 48;
                let damage = if vertical { RECT { left: 0, right: 40, top: p, bottom: p + 44 } }
                    else { RECT { left: p, right: p + 44, top: 0, bottom: 40 } };
                Slot { index, button: damage, damage, labeled: false }
            };
            let pending = [cell(1), cell(3)];
            let actual = Region::new(pending[0].damage).unwrap();
            let add = |index| {
                let other = Region::new(cell(index).damage).unwrap();
                assert_eq!(unsafe { CombineRgn(actual.0, actual.0, other.0, RGN_OR) }, COMPLEXREGION);
            };
            add(3);
            assert!(actual.covers_exactly(&pending));
            add(2);
            assert!(!actual.covers_exactly(&pending));
        }
    }

    #[test]
    fn compressed_single_windows_use_the_gap_and_overlapping_groups_fall_back() {
        assert_eq!(damaged_span(32, 48, 18, 2), Some((31, 49)));
        assert_eq!(damaged_span(50, 66, 18, 2), Some((49, 67)));
        assert_eq!(damaged_span(32, 48, 28, 2), None);
        assert_eq!(damaged_span(32, 76, 28, 2), Some((32, 76)));
    }

    #[test]
    fn opaque_button_paint_leaves_other_dib_pixels_untouched() {
        unsafe {
            let source = Cell::new(FrameBuf::EMPTY);
            let target = Cell::new(FrameBuf::EMPTY);
            let (dc, bits) = frame_buffer(&source, null_mut(), 128, 48, true);
            let (wdc, out) = frame_buffer(&target, null_mut(), 128, 48, true);
            assert!(!bits.is_null() && !out.is_null());
            let cr = RECT { left: 0, top: 0, right: 128, bottom: 48 };
            let slot = Slot {
                index: 1, labeled: false,
                button: RECT { left: 40, top: 4, right: 84, bottom: 44 },
                damage: RECT { left: 40, right: 84, ..cr },
            };
            let empty = Btn { wins: Vec::new(), pin: None, title: String::new(), mon: 0 };
            let previous = BTNS.replace(vec![empty.clone(), empty]);
            let sentinel = 0x12ab_cdef;
            for ptr in [bits, out] { std::slice::from_raw_parts_mut(ptr, 128 * 48).fill(sentinel); }
            let saved = SaveDC(dc);
            let painted = paint_slot(null_mut(), wdc, dc, bits, cr, 255, true, slot, bar_fonts()[0], NONE);
            RestoreDC(dc, saved);
            BTNS.set(previous);
            GdiFlush();
            for ptr in [bits, out] {
                let pixels = std::slice::from_raw_parts(ptr, 128 * 48);
                for row in pixels.chunks_exact(128) {
                    assert!(row[..40].iter().chain(&row[84..]).all(|&p| p == sentinel));
                    assert!(row[40..84].iter().all(|&p| p != sentinel));
                }
            }
            source.get().release();
            target.get().release();
            assert!(painted);
        }
    }

    #[test]
    fn only_the_owning_bar_or_all_mirrors_receive_damage() {
        let primary = Target { index: 1, mon: 0 };
        let other = Target { index: 3, mon: -8 };
        for target in [primary, other] {
            for mon in [0, -8, 27] {
                assert!(shown_on(target, mon, false));
                assert_eq!(shown_on(target, mon, true), mon == target.mon);
            }
        }
    }

    #[test]
    fn only_exact_damage_on_a_valid_settled_frame_can_reuse_slots() {
        let mut frame = AppFrame { ready: true, revision: 5, key: 2, ..Default::default() };
        let rect = |left| RECT { left, top: 0, right: left + 44, bottom: 40 };
        for (index, x) in [(1, 100), (2, 240)] {
            frame.slots.insert(index, Slot { index, button: rect(x), damage: rect(x), labeled: false });
        }
        assert!(frame.queue(1, 4).is_none());
        assert!(frame.queue(3, 5).is_none());
        for i in [1, 2, 1] { assert!(frame.queue(i, 5).is_some()); }
        assert_eq!(frame.pending.len(), 2);
        let d = RECT { right: 284, ..rect(100) };
        assert!(frame.matches(5, 2, d));
        assert!(!frame.matches(6, 2, d));
        assert!(!frame.matches(5, 3, d));
        assert!(!frame.matches(5, 2, RECT { right: 900, ..d }));
        frame.ready = false;
        assert!(frame.queue(1, 5).is_none());
    }
}

#[test]
fn one_quiet_minute_tick_can_release_early_but_activity_keeps_buffers_hot() {
    use super::{FRAME_DUE, FRAME_QUIET_MS, PaintGuard};
    let w = null_mut();
    let slot = Slot { index: CLOCK_SLOT, button: RECT::default(), damage: RECT::default(), labeled: false };
    let pending = |items: Vec<Slot>| FRAMES.with_borrow_mut(|f| {
        f.insert(w, AppFrame { ready: true, pending: items, ..Default::default() });
    });
    pending(vec![slot]);
    assert!(only_clock_pending(w));
    FRAME_DUE.set(None);
    drop(PaintGuard { outer: true, minute_only: true });
    let early = FRAME_DUE.get().unwrap();
    assert!(early <= unsafe { now_ms() });
    // Even a second clock request before the sweep is treated as a burst.
    drop(PaintGuard::enter(w));
    assert!(FRAME_DUE.get().unwrap() >= early + FRAME_QUIET_MS);
    pending(vec![slot, Slot { index: 1, ..slot }]);
    assert!(!only_clock_pending(w));
    pending(Vec::new());
    assert!(!only_clock_pending(w));
    FRAMES.with_borrow_mut(|f| f.remove(&w));
    FRAME_DUE.set(None);
}
