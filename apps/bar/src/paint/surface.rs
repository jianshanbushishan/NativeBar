//! Bar background layers, fonts, offscreen frame buffer, alpha compositing, and layout metrics.

use super::*;

#[derive(Copy, Clone)]
pub(crate) struct FrameBuf {
    pub(super) dc: HDC,
    pub(super) bmp: HBITMAP,
    bits: *mut u32,
    w: i32,
    h: i32,
    dib: bool,
}

impl FrameBuf {
    pub(crate) unsafe fn release(self) {
        if !self.dc.is_null() { DeleteDC(self.dc); }
        if !self.bmp.is_null() { DeleteObject(self.bmp); }
    }

    pub(crate) const EMPTY: Self = Self { dc: null_mut(), bmp: null_mut(), bits: null_mut(), w: 0, h: 0, dib: false };
}

/// Keep sub-256 KiB surfaces hot. A 1080p bar at 100% already uses
/// 360 KiB per monitor, and a 4K bar at 200% uses 1.4 MiB.
pub(super) fn release_large_dib(slot: &Cell<FrameBuf>) -> bool {
    let f = slot.get();
    if !f.dib || f.w.saturating_mul(f.h) < 64 * 1024 { return false; }
    unsafe { slot.replace(FrameBuf::EMPTY).release(); }
    true
}

pub(crate) fn key_of(v: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    v.hash(&mut h);
    h.finish() | 1 // never 0, the "empty" key
}

/// Selects `next` into `dc` before deleting the previous cached bitmap; if `next` is null, keeps `old` intact.
pub(super) unsafe fn replace_dc_bitmap(dc: HDC, old: HBITMAP, next: HBITMAP) -> HBITMAP {
    if next.is_null() {
        return old;
    }
    let prev = SelectObject(dc, next);
    if !old.is_null() && prev == old {
        DeleteObject(old);
    }
    next
}

/// The bar's background for this size, side and style, redrawn only when one of them changes.
pub(super) unsafe fn bg_layer(wdc: HDC, cr: RECT) -> HDC {
    let h = cr.bottom;
    let p = pal();
    let key = key_of((cr.right, h, vert(), at_top(), i18n::style::side() == i18n::style::Side::Left, style().light(), style().name(), [p.bg, p.text, p.line, p.accent], SCALE.get().to_bits()));
    let (mut dc, mut bmp, k) = BG.get();
    if k == key && !dc.is_null() {
        return dc;
    }
    if dc.is_null() {
        dc = CreateCompatibleDC(wdc);
    }
    let next = CreateCompatibleBitmap(wdc, cr.right, h);
    if !next.is_null() {
        bmp = replace_dc_bitmap(dc, bmp, next);
        BG.set((dc, bmp, key));
    }
    super::frosted::frosted_layer(dc, cr, false);
    dc
}

pub(crate) fn bar_fonts_key(scale: f32, ui: &str, icon: &str, icon_size: u8) -> u64 {
    key_of((scale.to_bits(), ui, icon, icon_size))
}

/// The bar's four fonts, made again only when the scale, icon size or style's faces change.
pub(crate) unsafe fn bar_fonts() -> [HFONT; 4] {
    let icon_size = i18n::style::icon_size();
    let pct = match opt(Opt::FontPct) { 0 => 100, p => p as i32 }; // text only (#240)
    let kg = icon_size as f32 / 100.0;
    let key = bar_fonts_key(SCALE.get(), ui_face(), nativebar_common::style::icon_face(), icon_size) ^ pct as u64;
    let mut sets = FONTS.get();
    if let Some(i) = sets.iter().position(|s| s.1 == key) {
        sets[..=i].rotate_right(1); // another bar's set (its monitor's DPI): kept, not remade per paint
        FONTS.set(sets);
        return sets[0].0;
    }
    sets.rotate_right(1);
    sets[0].0.iter().filter(|f| !f.is_null()).for_each(|&f| {
        DeleteObject(f);
    });
    let (face, gface) = (wide(ui_face()), wide(nativebar_common::style::icon_face()));
    let font = |f: &[u16], px: f32, wt: i32| CreateFontW(-((px * SCALE.get()).round() as i32).max(1), 0, 0, 0, wt, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr());
    let (txt, small) = ((13 * pct / 100) as f32, (12 * pct / 100) as f32);
    let fonts = [font(&face, txt, 400), font(&face, small, 400), font(&gface, (16.0 * kg).round(), 400), font(&face, txt, 600)];
    sets[0] = (fonts, key);
    FONTS.set(sets);
    fonts
}

/// Whether `hwnd`'s WS_EX_LAYERED mode matches `per_pixel` (GetLayeredWindowAttributes succeeds only in LWA mode).
pub(super) unsafe fn layer_matches(hwnd: HWND, per_pixel: bool) -> bool {
    (GetLayeredWindowAttributes(hwnd, null_mut(), null_mut(), null_mut()) != 0) != per_pixel
}
unsafe fn reset_layered(hwnd: HWND) {
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
}
pub(super) fn should_reset_layered_on_ulw_err(err: u32) -> bool { err == ERROR_INVALID_PARAMETER }
/// Switches a layered window between SetLayeredWindowAttributes and UpdateLayeredWindow modes.
pub(crate) unsafe fn layer(hwnd: HWND, per_pixel: bool) {
    if !layer_matches(hwnd, per_pixel) { reset_layered(hwnd); }
    if !per_pixel { SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA); }
    InvalidateRect(hwnd, null(), 0);
}

/// The bar's back buffer. For per-pixel alpha it is a 32-bit DIB whose pixels `present` can read.
pub(crate) unsafe fn back_buffer(wdc: HDC, w: i32, h: i32, per_pixel: bool) -> (HBITMAP, *mut u32) {
    if !per_pixel {
        return (CreateCompatibleBitmap(wdc, w, h), null_mut());
    }
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    (bmi.bmiHeader.biWidth, bmi.bmiHeader.biHeight) = (w.max(1), -h.max(1));
    (bmi.bmiHeader.biPlanes, bmi.bmiHeader.biBitCount) = (1, 32);
    let mut bits = null_mut();
    let bmp = CreateDIBSection(wdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    (bmp, bits as *mut u32)
}

/// Reuses the bar's offscreen back buffer across paints, reallocating only when size or alpha mode changes.
pub(crate) unsafe fn frame_buffer(slot: &Cell<FrameBuf>, wdc: HDC, w: i32, h: i32, dib: bool) -> (HDC, *mut u32) {
    let (w, h) = (w.max(1), h.max(1));
    let mut f = slot.get();
    if !f.dc.is_null() && !f.bmp.is_null() && f.w == w && f.h == h && f.dib == dib {
        return (f.dc, f.bits);
    }
    if f.dc.is_null() {
        f.dc = CreateCompatibleDC(wdc);
        if f.dc.is_null() {
            return (null_mut(), null_mut());
        }
        slot.set(f);
    }
    let (next_bmp, next_bits) = back_buffer(wdc, w, h, dib);
    if next_bmp.is_null() {
        return (null_mut(), null_mut());
    }
    f.bmp = replace_dc_bitmap(f.dc, f.bmp, next_bmp);
    (f.bits, f.w, f.h, f.dib) = (next_bits, w, h, dib);
    slot.set(f);
    (f.dc, f.bits)
}

/// Normal bar gradients repeat one colour per row or column. Preserve every pixel
/// for other backgrounds and keep dimensions so nested resizes cannot reuse a stale strip.
#[derive(Default)]
pub(crate) struct Backdrop {
    size: (i32, i32),
    pub(crate) colors: Vec<u32>,
}

impl Backdrop {
    pub(crate) const EMPTY: Self = Self { size: (0, 0), colors: Vec::new() };

    pub(super) fn composite(&self, pixels: &mut [u32], alpha: u8) {
        let width = self.size.0 as usize;
        let blend = |row: &mut [u32]| {
            for (p, &b) in row.iter_mut().zip(&self.colors) { *p = composite_pixel(b, *p, alpha); }
        };
        if self.colors.len() == pixels.len() {
            blend(pixels);
        } else if self.size.0 >= self.size.1 {
            for (row, &b) in pixels.chunks_exact_mut(width).zip(&self.colors) {
                let base = composite_pixel(b, b, alpha);
                for p in row { *p = if *p == b { base } else { composite_pixel(b, *p, alpha) }; }
            }
        } else {
            pixels.chunks_exact_mut(width).for_each(blend);
        }
    }
}

pub(crate) unsafe fn background(bits: *mut u32, w: i32, h: i32, out: &mut Backdrop) {
    if bits.is_null() || w <= 0 || h <= 0 {
        *out = Backdrop::EMPTY;
        return;
    }
    GdiFlush();
    out.size = (w, h);
    let (width, height) = (w as usize, h as usize);
    let px = std::slice::from_raw_parts_mut(bits, width * height);
    px.iter_mut().for_each(|p| *p &= 0x00FF_FFFF);
    let colors = &mut out.colors;
    colors.clear();
    let mut rows = px.chunks_exact(width);
    if w >= h && rows.clone().all(|row| row.iter().all(|&p| p == row[0])) {
        colors.extend(rows.map(|row| row[0]));
    } else if w < h && rows.all(|row| row == &px[..width]) {
        colors.extend_from_slice(&px[..width]);
    } else {
        colors.extend_from_slice(px);
        return;
    }
    if colors.capacity() > colors.len().max(1024) * 4 { colors.shrink_to_fit(); }
}

/// The background of the frame being drawn, for `present`. The buffer kept in BG_SNAP is taken out while the frame is drawn:
/// asking a window for its icon lets another bar paint in between, and it must not change this bar's background.
pub(crate) unsafe fn take_background(bits: *mut u32, w: i32, h: i32) -> Backdrop {
    let mut bg = BG_SNAP.take();
    background(bits, w, h, &mut bg);
    bg
}

/// Whether `bits` still are the pixels of the bitmap in `dc` and hold `w` x `h` of them. A resize that arrives while the frame
/// is drawn replaces the bitmap and frees the old pixels.
unsafe fn buffer_is_current(dc: HDC, bits: *mut u32, w: i32, h: i32) -> bool {
    use windows_sys::Win32::Graphics::Gdi as g;
    let mut b: g::BITMAP = zeroed();
    g::GetObjectW(g::GetCurrentObject(dc as _, g::OBJ_BITMAP as _), size_of::<g::BITMAP>() as i32, &mut b as *mut _ as *mut _) != 0
        && b.bmBits as *mut u32 == bits && b.bmWidth >= w && b.bmHeight >= h
}

/// One premultiplied pixel: the background fades to `a`, whatever was drawn over it stays solid. GDI leaves alpha 0
/// on what it draws, so a pixel counts as drawn when its colour differs from the background's.
pub(crate) fn composite_pixel(bg: u32, fg: u32, a: u8) -> u32 {
    let (rgb, fa, a) = (fg & 0x00FF_FFFF, fg >> 24, a as u32);
    if fa == 0 {
        if rgb != bg {
            return 0xFF00_0000 | rgb;
        }
        let ch = |s: u32| (((bg >> s) & 255) * a / 255) << s;
        return (a << 24) | ch(16) | ch(8) | ch(0);
    }
    // drawn with alpha (icons): keep it, scaled-down background showing through the rest
    let out = fa + a * (255 - fa) / 255;
    let ch = |s: u32| {
        let less = ((bg >> s) & 255) * (255 - fa) * (255 - a) / (255 * 255);
        ((rgb >> s) & 255).saturating_sub(less).min(out) << s
    };
    (out << 24) | ch(16) | ch(8) | ch(0)
}

/// Puts the back buffer on screen (plain copy or per-pixel `alpha`).
pub(crate) unsafe fn present(hwnd: HWND, wdc: HDC, dc: HDC, bits: *mut u32, bg: &Backdrop, cr: RECT, alpha: u8, per_pixel: bool) -> bool {
    if !per_pixel || bits.is_null() {
        // Opaque bars no longer need the translucent backdrop.
        if !per_pixel { drop(BG_SNAP.take()); }
        if !layer_matches(hwnd, false) {
            reset_layered(hwnd);
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
        }
        return BitBlt(wdc, 0, 0, cr.right, cr.bottom, dc, 0, 0, SRCCOPY) != 0;
    }
    if cr.right <= 0 || cr.bottom <= 0 || bg.size != (cr.right, cr.bottom) || !buffer_is_current(dc, bits, cr.right, cr.bottom) {
        InvalidateRect(hwnd, null(), 0); // the bar changed under this frame: draw it again
        return false;
    }
    GdiFlush();
    let px = std::slice::from_raw_parts_mut(bits, cr.right as usize * cr.bottom as usize);
    bg.composite(px, alpha);
    let (size, from) = (SIZE { cx: cr.right, cy: cr.bottom }, POINT { x: 0, y: 0 });
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    let ulw = || UpdateLayeredWindow(hwnd, null_mut(), null(), &size, dc, &from, 0, &blend, ULW_ALPHA) != 0;
    if ulw() { return true; }
    if !should_reset_layered_on_ulw_err(GetLastError()) { return false; }
    reset_layered(hwnd); // silent opacity refresh or dropped style broadcast left hwnd in LWA mode (err 87)
    ulw()
}

/// Converts opacity percent (`0..=100`) to background alpha, floored at `1` so clicks still hit the bar.
pub(super) fn bar_alpha_of(opacity: u8) -> u8 { ((255 * opacity.min(100) as u32 / 100) as u8).max(1) }

/// The background's alpha for the chosen bar opacity (never 0 so the bar stays clickable).
pub(crate) fn bar_alpha() -> u8 { bar_alpha_of(i18n::style::bar_opacity()) }

/// Vertical inset of the bar's buttons from the bar's top and bottom edges.
pub(crate) fn bar_btn_inset() -> i32 { sc(4) }

/// Corner radius of the bar's app buttons.
pub(crate) fn bar_btn_rad() -> i32 { sc(8) }

/// Distance from a button's bottom edge to the running-app mark.
pub(crate) fn bar_mark_gap() -> i32 { sc(4) }

/// Left padding of a labeled button and the gap between its icon and its label.
pub(crate) fn bar_label_pad() -> (i32, i32) { (sc(8), sc(6)) }

/// Largest icon a compact (icon-only) bar button draws.
pub(crate) fn bar_compact_icon() -> i32 { icon_px() }


/// Restore alpha only inside a cell whose background was just repainted.
pub(super) unsafe fn paint_damage(hwnd: HWND, wdc: HDC, dc: HDC, bits: *mut u32, cr: RECT, d: RECT, alpha: u8, draw: impl FnOnce() -> bool) -> bool {
    let (x, y, w, h) = (d.left, d.top, d.right - d.left, d.bottom - d.top);
    if x < 0 || y < 0 || w <= 0 || h <= 0 || d.right > cr.right || d.bottom > cr.bottom { return false; }
    // The rest of the bitmap has already been composited. Snapshot only
    // the dirty cell and check the DIB again after drawing (icon lookup may reenter).
    let rows = || {
        GdiFlush();
        std::slice::from_raw_parts_mut(bits, cr.right as usize * cr.bottom as usize)
            .chunks_exact_mut(cr.right as usize).skip(y as usize).take(h as usize)
            .map(|row| &mut row[x as usize..d.right as usize])
    };
    let mut bg = Vec::new();
    if alpha < 255 {
        if bits.is_null() || !buffer_is_current(dc, bits, cr.right, cr.bottom) { return false; }
        bg.reserve((w * h) as usize);
        bg.extend(rows().flatten().map(|p| { *p &= 0x00ff_ffff; *p }));
    }
    if !draw() { return false; }
    if !bits.is_null() && alpha < 255 {
        if !buffer_is_current(dc, bits, cr.right, cr.bottom) { return false; }
        rows().flatten().zip(bg).for_each(|(p, b)| *p = composite_pixel(b, *p, alpha));
    }
    if alpha == 255 { return BitBlt(wdc, x, y, w, h, dc, x, y, SRCCOPY) != 0; }
    let size = SIZE { cx: cr.right, cy: cr.bottom };
    let from = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, BlendFlags: 0 };
    let info = UPDATELAYEREDWINDOWINFO {
        cbSize: size_of::<UPDATELAYEREDWINDOWINFO>() as u32, psize: &size, hdcSrc: dc, pptSrc: &from,
        pblend: &blend, dwFlags: ULW_ALPHA, prcDirty: &d, ..zeroed()
    };
    UpdateLayeredWindowIndirect(hwnd, &info) != 0
}

#[test]
fn compact_backdrop_matches_full_composition_on_both_axes_and_irregular_fills() {
    let mut bg = Backdrop::EMPTY;
    for (w, h) in [(3840, 96), (96, 2160), (3, 3), (1, 1), (1, 5), (8, 1)] {
        for reverse in [false, true] {
            let mut input: Vec<u32> = (0..w*h).map(|i| {
                let offset = if w >= h { i / w } else { i % w };
                0xff00_0000 | ((if reverse { w.min(h)-1-offset } else { offset }) * 32769)
            }).collect();
            unsafe { background(input.as_mut_ptr(), w as i32, h as i32, &mut bg); }
            assert_eq!(bg.colors.len(), w.min(h) as usize);
            for a in [1, 128, 254] {
                let mut fg = input.clone();
                for (n, p) in fg.iter_mut().enumerate().step_by(17) {
                    *p = if n % 2 == 0 { 0xffffff } else { 0x8010_2030 };
                }
                let expected: Vec<_> = input.iter().zip(&fg).map(|(&b,&p)| composite_pixel(b,p,a)).collect();
                bg.composite(&mut fg, a);
                assert!(fg == expected);
            }
            if w > 1 && h > 1 {
                input[0] ^= 1;
                unsafe { background(input.as_mut_ptr(), w as i32, h as i32, &mut bg); }
                assert!(bg.colors == input);
                let expected: Vec<_> = input.iter().map(|&b| composite_pixel(b,b,128)).collect();
                bg.composite(&mut input, 128);
                assert!(input == expected);
            }
        }
    }
}
