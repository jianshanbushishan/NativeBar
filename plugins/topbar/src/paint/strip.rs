//! Restore changed widgets and tray frames without redrawing unrelated controls.

use super::*;
use super::surface::{bg_layer, composite_pixel};

thread_local! {
    static TRAY: RefCell<HashMap<HWND, TrayLayout>> = RefCell::new(HashMap::new());
    // Both horizontal layouts reserve Argus after the widgets.
    static SLOT: Cell<(i32, i32, i32)> = const { Cell::new((0, 0, 0)) }; // left, right, inset
    // Key of the style, palette, opacity and geometry rendered in the last full frame.
    static FRAME_KEY: Cell<u64> = const { Cell::new(0) };
}

impl FrameBuf {
    pub(crate) fn bitmap(self) -> HBITMAP { self.bmp }
}

struct TrayLayout {
    key: u64,
    slots: HashMap<usize, (RECT, bool)>,
}

pub(crate) fn reset_tray(hwnd: HWND) { TRAY.with_borrow_mut(|bars| bars.remove(&hwnd)); }

/// Remember the exact physical rectangles that were painted, including per-monitor DPI.
/// A hidden overflow icon has no entry, so a blink cannot wake a bar where it is absent.
pub(crate) fn remember_tray(hwnd: HWND, index: usize, rect: RECT, hot: bool, cr: RECT, alpha: u8) {
    TRAY.with_borrow_mut(|bars| {
        let bar = bars.entry(hwnd).or_insert_with(|| TrayLayout { key: frame_key(cr, alpha), slots: HashMap::new() });
        bar.slots.insert(index, (rect, hot));
    });
}

pub(crate) unsafe fn invalidate_tray_frame(index: usize) {
    TRAY.with_borrow(|bars| {
        for (&wnd, bar) in bars {
            if let Some((rect, hot)) = bar.slots.get(&index) {
                // Hover tint and attention badges can extend past the exact bounds of the icon.
                let full = *hot || (flash_phase() && tray_flashing(index));
                InvalidateRect(wnd, if full { null() } else { rect }, 0);
            }
        }
    });
}

fn damaged_icon(slots: &HashMap<usize, (RECT, bool)>, d: RECT, cr: RECT) -> Option<usize> {
    if d.left < 0 || d.top < 0 || d.right > cr.right || d.bottom > cr.bottom || d.left >= d.right || d.top >= d.bottom { return None; }
    slots.iter().find_map(|(&i, &(r, hot))| {
        (!hot && (r.left, r.top, r.right, r.bottom) == (d.left, d.top, d.right, d.bottom)).then_some(i)
    })
}

/// Only a single matching icon cell is safe to update in place. Coalesced layout damage,
/// display or theme changes and device failures fall through to the regular full painter.
pub(crate) unsafe fn repaint_tray(hwnd: HWND, wdc: HDC, dc: HDC, bits: *mut u32, cr: RECT, d: RECT, alpha: u8, secondary: bool) -> bool {
    if d.right - d.left != d.bottom - d.top || d.right <= d.left { return false; }
    let Some(index) = TRAY.with_borrow(|bars| {
        let bar = bars.get(&hwnd)?;
        damaged_icon(&bar.slots, d, cr).filter(|_| bar.key == frame_key(cr, alpha))
    }) else { return false };
    if !super::surface::layer_matches(hwnd, alpha < 255) || (flash_phase() && tray_flashing(index)) { return false; }
    let Some(icon) = TAPPS.with_borrow(|icons| icons.get(index).filter(|t| !t.hidden).map(|t| t.icon)) else { return false };
    let (x, y, size) = (d.left, d.top, d.right - d.left);
    if secondary {
        fill(dc, d, pal().bg, 0);
    } else if BitBlt(dc, x, y, size, size, bg_layer(wdc, cr), x, y, SRCCOPY) == 0 { return false; }
    let dim = crate::dim::amount(hwnd);
    let rows = || {
        GdiFlush();
        std::slice::from_raw_parts_mut(bits, cr.right as usize * cr.bottom as usize)
            .chunks_exact_mut(cr.right as usize).skip(y as usize).take(size as usize)
            .map(|row| &mut row[x as usize..d.right as usize])
    };
    let mut bg = Vec::new();
    if alpha < 255 {
        if bits.is_null() { return false; }
        bg.extend(rows().flatten().map(|p| { *p &= 0x00ff_ffff; *p }));
    }
    if !icon.is_null() { icon_contrast::draw_tray(dc, x, y, icon, size); }
    if alpha < 255 {
        rows().flatten().zip(bg).for_each(|(p, b)| *p = composite_pixel(b, *p, alpha));
    }
    if dim != 0 && !bits.is_null() {
        for row in rows() { crate::dim::darken_pixels(row, dim); }
    }
    if alpha == 255 { return BitBlt(wdc, x, y, size, size, dc, x, y, SRCCOPY) != 0; }
    let size = SIZE { cx: cr.right, cy: cr.bottom };
    let from = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, BlendFlags: 0 };
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, psize: &size, hdcSrc: dc, pptSrc: &from,
        pblend: &blend, dwFlags: ULW_ALPHA, prcDirty: &d, ..zeroed()
    };
    UpdateLayeredWindowIndirect(hwnd, &info) != 0
}

#[cfg(test)]
#[test]
fn only_exact_visible_frames_reuse_the_back_buffer() {
    let cr = RECT { left: 0, right: 640, top: 0, bottom: 42 };
    let r = RECT { left: 500, right: 524, top: 9, bottom: 33 };
    let mut slots = HashMap::from([(8, (r, false))]);
    assert_eq!(damaged_icon(&slots, r, cr), Some(8));
    assert_eq!(damaged_icon(&slots, cr, cr), None);
    assert_eq!(damaged_icon(&slots, RECT { left: 499, ..r }, cr), None);
    assert_eq!(damaged_icon(&slots, r, RECT { right: 520, ..cr }), None);
    slots.insert(8, (r, true));
    assert_eq!(damaged_icon(&slots, r, cr), None);
}

fn frame_key(cr: RECT, alpha: u8) -> u64 {
    let p = pal();
    let s = style();
    super::surface::key_of((cr.right, cr.bottom, vert(), at_top(), i18n::style::side() == i18n::style::Side::Left, s.light(), s.name(), [p.bg, p.text, p.line, p.accent, p.hover], SCALE.get().to_bits(), crate::opt(Opt::FlatBar) != 0, alpha))
}

pub(super) unsafe fn note_frame(cr: RECT, alpha: u8) {
    FRAME_KEY.set(frame_key(cr, alpha));
}

// Leave the tray's attention dot in the leading gap before the first pill or CPU meter.
fn strip_left(x: i32) -> i32 { x + sc(2) }

pub(crate) unsafe fn draw_widgets(dc: HDC, l: &Layout, top: i32, bot: i32) {
    SLOT.set((l.wid.0, l.wid.1, top));
    widgets::paint(dc, l.wid.0, top, bot);
}

pub(crate) unsafe fn invalidate_widgets(hwnd: HWND) {
    if hwnd.is_null() || vert() { return; }
    let (left, right, _) = SLOT.get();
    if widgets::width() != right - left {
        InvalidateRect(hwnd, null(), 0); // a mod added, removed or widened a pill: the tray moves too
    } else if left < right {
        let mut cr: RECT = zeroed();
        GetClientRect(hwnd, &mut cr);
        InvalidateRect(hwnd, &RECT { left: strip_left(left), right, ..cr }, 0);
    }
}

pub(super) unsafe fn repaint(hwnd: HWND, wdc: HDC, dc: HDC, bits: *mut u32, cr: RECT, d: RECT, alpha: u8) -> bool {
    let (w, h) = (cr.right, cr.bottom);
    let (x, end, inset) = SLOT.get();
    let (left, right) = super::scope::paint_span((w, h), [d.left, d.top, d.right, d.bottom], (strip_left(x), end));
    if (left, right) == (0, w) { return false; }
    let dim_amount = crate::dim::amount(hwnd);

    if !super::scope::strip_matches(FRAME_KEY.get(), frame_key(cr, alpha)) {
        if alpha == 255 { InvalidateRect(hwnd, null(), 0); }
        return false; // theme, palette, opacity or layout changed since the last full frame
    }
    let strip = RECT { left, right, ..cr };
    let draw = || {
        let _pm = winrust_common::dwrite::premultiplied_scope(alpha < 255);
        SetBkMode(dc, TRANSPARENT as i32);
        let old = SelectObject(dc, bar_fonts()[0]);
        widgets::paint(dc, x, inset, h - inset);
        SelectObject(dc, old);
    };
    if BitBlt(dc, left, 0, right - left, h, bg_layer(wdc, cr), left, 0, SRCCOPY) == 0 { return false; }
    if alpha == 255 {
        draw();
        if dim_amount > 0 && !bits.is_null() {
            GdiFlush();
            for row in std::slice::from_raw_parts_mut(bits, (w * h) as usize).chunks_exact_mut(w as usize) {
                crate::dim::darken_pixels(&mut row[left as usize..right as usize], dim_amount);
            }
        }
        return BitBlt(wdc, left, 0, right - left, h, dc, left, 0, SRCCOPY) != 0;
    }
    if bits.is_null() { return false; }
    // The rest of the DIB is already premultiplied. Only snapshot and composite these columns.
    let pixels = || {
        GdiFlush();
        std::slice::from_raw_parts_mut(bits, (w * h) as usize).chunks_exact_mut(w as usize)
            .flat_map(|row| &mut row[left as usize..right as usize])
    };
    let mut bg = BG_SNAP.take();
    bg.clear();
    bg.reserve(((right - left) * h) as usize);
    bg.extend(pixels().map(|p| { *p &= 0x00FF_FFFF; *p }));
    draw();
    pixels().zip(&bg).for_each(|(p, &b)| *p = composite_pixel(b, *p, alpha));
    BG_SNAP.set(bg);
    if dim_amount > 0 {
        for row in std::slice::from_raw_parts_mut(bits, (w * h) as usize).chunks_exact_mut(w as usize) {
            crate::dim::darken_pixels(&mut row[left as usize..right as usize], dim_amount);
        }
    }
    let size = SIZE { cx: w, cy: h };
    let from = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, psize: &size, hdcSrc: dc, pptSrc: &from,
        pblend: &blend, dwFlags: ULW_ALPHA, prcDirty: &strip, ..zeroed()
    };
    UpdateLayeredWindowIndirect(hwnd, &info) != 0
}
