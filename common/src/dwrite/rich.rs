//! Rich text layout, hit-testing, range rectangles, and drawing helpers on top of DirectWrite.
//! Keeps `nativebar-common` strictly zero-HWND so both the taskbar flyout and desktop sticky notes
//! share identical glyph shaping, caret positioning, selection highlights, and inline styles.

use windows::Win32::Foundation::RECT as WRECT;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STYLE_ITALIC, DWRITE_FONT_WEIGHT, DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, IDWriteTextLayout,
};
use windows::Win32::Graphics::Gdi::HDC as WHDC;
use windows::core::w;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::HDC;

use super::engine::{is_premultiplied, with_engine};
use super::{FontSpec, FormatKey, colorref_to_rgb, parse_flags};

const FLAG_SINGLELINE: u32 = 0x0020;
const FLAG_WORDBREAK: u32 = 0x0010;
const FLAG_NOPREFIX: u32 = 0x0800;

/// One UTF-16 range inside a block with resolved inline formatting flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RichStyleRun {
    pub start_utf16: u32,
    pub len_utf16: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
}

/// A filled rounded background pill drawn behind text (selection highlight, mark highlight, code pill).
#[derive(Clone, Copy)]
pub struct BgPill {
    pub rect: RECT,
    pub color: u32,
    pub alpha: u8,
    pub radius: f32,
}

/// Builds a wrapped `IDWriteTextLayout` and applies all inline formatting runs.
pub fn build_rich_layout(
    text: &str,
    face: &str,
    px: i32,
    base_weight: i32,
    width: i32,
    runs: &[RichStyleRun],
) -> Option<IDWriteTextLayout> {
    let px = px.max(8);
    let width = width.max(1);
    let spec = FontSpec { face: face.into(), px, weight: base_weight.clamp(1, 999), italic: false };
    let key = FormatKey::new(spec, parse_flags(FLAG_WORDBREAK | FLAG_NOPREFIX));
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let total_u16 = utf16.len() as u32;
    let layout = with_engine(|slot| {
        let eng = slot.as_mut()?;
        let fmt = unsafe { eng.format(key) }?.clone();
        let layout = unsafe { eng.dw.CreateTextLayout(&utf16, &fmt, width as f32, 1_000_000.0) }.ok()?;
        let _ = unsafe { layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP) };
        Some(layout)
    })?;

    for run in runs {
        if run.len_utf16 == 0 || run.start_utf16 >= total_u16 {
            continue;
        }
        let len = run.len_utf16.min(total_u16 - run.start_utf16);
        let range = DWRITE_TEXT_RANGE { startPosition: run.start_utf16, length: len };
        unsafe {
            if run.bold {
                let _ = layout.SetFontWeight(DWRITE_FONT_WEIGHT(700), range);
            }
            if run.italic {
                let _ = layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range);
            }
            if run.underline {
                let _ = layout.SetUnderline(true, range);
            }
            if run.strike {
                let _ = layout.SetStrikethrough(true, range);
            }
            if run.code {
                let _ = layout.SetFontFamilyName(w!("Consolas"), range);
                let _ = layout.SetFontSize((px.max(10) - 1) as f32, range);
            }
        }
    }
    Some(layout)
}

/// Returns total `(width, height)` in pixels of a layout (including trailing spaces).
pub fn layout_size(layout: &IDWriteTextLayout) -> Option<(f32, f32)> {
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe { layout.GetMetrics(&mut m) }.ok()?;
    Some((m.widthIncludingTrailingWhitespace, m.height))
}

/// Returns visual rectangles `(left, top, width, height)` for a UTF-16 range inside `layout`.
pub fn layout_range_rects(
    layout: &IDWriteTextLayout,
    start_u16: u32,
    len_u16: u32,
) -> Vec<(f32, f32, f32, f32)> {
    if len_u16 == 0 {
        return Vec::new();
    }
    let mut count = 0u32;
    let _ = unsafe { layout.HitTestTextRange(start_u16, len_u16, 0.0, 0.0, None, &mut count) };
    if count == 0 {
        return Vec::new();
    }
    let mut buf = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
    if unsafe { layout.HitTestTextRange(start_u16, len_u16, 0.0, 0.0, Some(&mut buf), &mut count) }.is_err() {
        return Vec::new();
    }
    buf.truncate(count as usize);
    buf.into_iter()
        .filter(|m| m.height > 0.0)
        .map(|m| (m.left, m.top, m.width, m.height))
        .collect()
}

/// Maps a point `(x, y)` relative to the layout origin to the nearest UTF-16 caret offset.
pub fn layout_hit_point(layout: &IDWriteTextLayout, x: f32, y: f32) -> u32 {
    let mut trailing = windows::core::BOOL(0);
    let mut inside = windows::core::BOOL(0);
    let mut hit = DWRITE_HIT_TEST_METRICS::default();
    if unsafe { layout.HitTestPoint(x, y, &mut trailing, &mut inside, &mut hit) }.is_err() {
        return 0;
    }
    hit.textPosition + if trailing.as_bool() { hit.length } else { 0 }
}

/// Maps a UTF-16 caret offset to `(x, y, line_height)` relative to the layout origin.
pub fn layout_caret_pos(layout: &IDWriteTextLayout, u16_pos: u32) -> Option<(f32, f32, f32)> {
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let mut hit = DWRITE_HIT_TEST_METRICS::default();
    unsafe { layout.HitTestTextPosition(u16_pos, false, &mut x, &mut y, &mut hit) }.ok()?;
    Some((x, y, hit.height.max(1.0)))
}

/// Draws background pills and a pre-built `IDWriteTextLayout` clipped strictly to `clip`.
/// Inline code ranges receive `code_fg` via a temporary drawing-effect brush on the active target.
///
/// # Safety
/// `dc` must be a valid Win32 device context for the duration of the call.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_rich_layout(
    dc: HDC,
    layout: &IDWriteTextLayout,
    origin: (i32, i32),
    clip: RECT,
    ink: u32,
    code_fg: u32,
    code_ranges: &[(u32, u32)],
    bg_pills: &[BgPill],
) -> bool {
    if clip.right <= clip.left || clip.bottom <= clip.top {
        return true;
    }
    let premul = is_premultiplied();
    let (ir, ig, ib) = colorref_to_rgb(ink);
    let ink_col = D2D1_COLOR_F { r: ir, g: ig, b: ib, a: 1.0 };
    let (cr, cg, cb) = colorref_to_rgb(code_fg);
    let code_col = D2D1_COLOR_F { r: cr, g: cg, b: cb, a: 1.0 };
    let wrc = WRECT { left: clip.left, top: clip.top, right: clip.right, bottom: clip.bottom };
    let clip_f = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: (clip.right - clip.left) as f32,
        bottom: (clip.bottom - clip.top) as f32,
    };
    let ox = (origin.0 - clip.left) as f32;
    let oy = (origin.1 - clip.top) as f32;
    let opts = D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP;

    with_engine(|slot| {
        let Some(eng) = slot.as_mut() else {
            return false;
        };
        let (rt, brush) = if premul {
            match (&eng.rt_alpha, &eng.brush_alpha) {
                (Some(rt), Some(br)) => (rt, br),
                _ => return false,
            }
        } else {
            (&eng.rt_opaque, &eng.brush_opaque)
        };
        if unsafe { rt.BindDC(WHDC(dc as _), &wrc) }.is_err() {
            *slot = None;
            return false;
        }
        let code_brush = if code_ranges.is_empty() {
            None
        } else {
            unsafe { rt.CreateSolidColorBrush(&code_col, None) }.ok()
        };
        if let Some(ref cb_brush) = code_brush {
            for &(start, len) in code_ranges {
                if len > 0 {
                    let range = DWRITE_TEXT_RANGE { startPosition: start, length: len };
                    let _ = unsafe { layout.SetDrawingEffect(cb_brush, range) };
                }
            }
        }
        unsafe {
            rt.BeginDraw();
            rt.PushAxisAlignedClip(&clip_f, D2D1_ANTIALIAS_MODE_ALIASED);
            for pill in bg_pills {
                let (pr, pg, pb) = colorref_to_rgb(pill.color);
                brush.SetColor(&D2D1_COLOR_F { r: pr, g: pg, b: pb, a: pill.alpha as f32 / 255.0 });
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: (pill.rect.left - clip.left) as f32,
                        top: (pill.rect.top - clip.top) as f32,
                        right: (pill.rect.right - clip.left) as f32,
                        bottom: (pill.rect.bottom - clip.top) as f32,
                    },
                    radiusX: pill.radius,
                    radiusY: pill.radius,
                };
                rt.FillRoundedRectangle(&rr, brush);
            }
            brush.SetColor(&ink_col);
            // DrawTextLayout's origin parameter is a 2-float `{ X, Y }` struct (`windows_numerics::Vector2`);
            // invoke the vtable slot directly to avoid pulling in an extra crate dependency.
            #[repr(C)]
            #[derive(Clone, Copy)]
            struct Point2F { x: f32, y: f32 }
            let draw_tl: unsafe extern "system" fn(
                *mut core::ffi::c_void,
                Point2F,
                *mut core::ffi::c_void,
                *mut core::ffi::c_void,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS,
            ) = std::mem::transmute(windows::core::Interface::vtable(&**rt).DrawTextLayout);
            if let Ok(base_brush) = windows::core::Interface::cast::<windows::Win32::Graphics::Direct2D::ID2D1Brush>(brush) {
                draw_tl(
                    windows::core::Interface::as_raw(&**rt),
                    Point2F { x: ox, y: oy },
                    windows::core::Interface::as_raw(layout),
                    windows::core::Interface::as_raw(&base_brush),
                    opts,
                );
            }
            rt.PopAxisAlignedClip();
        }
        let ok = unsafe { rt.EndDraw(None, None) }.is_ok();
        if code_brush.is_some() {
            for &(start, len) in code_ranges {
                if len > 0 {
                    let range = DWRITE_TEXT_RANGE { startPosition: start, length: len };
                    let _ = unsafe { layout.SetDrawingEffect(None, range) };
                }
            }
        }
        if !ok {
            *slot = None;
        }
        ok
    })
}

fn single_line_layout(text: &str, face: &str, px: i32, weight: i32) -> Option<IDWriteTextLayout> {
    let spec = FontSpec { face: face.into(), px: px.max(8), weight: weight.clamp(1, 999), italic: false };
    let key = FormatKey::new(spec, parse_flags(FLAG_SINGLELINE | FLAG_NOPREFIX));
    let utf16: Vec<u16> = text.encode_utf16().collect();
    with_engine(|slot| {
        let eng = slot.as_mut()?;
        let fmt = unsafe { eng.format(key) }?.clone();
        let layout = unsafe { eng.dw.CreateTextLayout(&utf16, &fmt, 100_000.0, 10_000.0) }.ok()?;
        let _ = unsafe { layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP) };
        Some(layout)
    })
}

fn utf16_to_char(text: &str, u16_pos: u32) -> usize {
    let mut acc = 0u32;
    let mut ch_idx = 0usize;
    for ch in text.chars() {
        let len = ch.len_utf16() as u32;
        if acc + len > u16_pos {
            return ch_idx;
        }
        acc += len;
        ch_idx += 1;
    }
    ch_idx
}

fn char_to_utf16(text: &str, char_idx: usize) -> u32 {
    text.chars().take(char_idx).map(|c| c.len_utf16() as u32).sum()
}

/// Maps a horizontal pixel offset inside a single-line input to a char index.
pub fn single_line_hit(text: &str, face: &str, px: i32, weight: i32, rel_x: i32) -> usize {
    if text.is_empty() || rel_x <= 0 {
        return 0;
    }
    if let Some(layout) = single_line_layout(text, face, px, weight) {
        let u16_pos = layout_hit_point(&layout, rel_x as f32, (px.max(8) as f32) * 0.5);
        return utf16_to_char(text, u16_pos);
    }
    // Rough fallback if DirectWrite is unavailable.
    let est = (rel_x / (px.max(8) / 2).max(1)).max(0) as usize;
    est.min(text.chars().count())
}

/// Returns the pixel X offset of `char_idx` inside a single-line input.
pub fn single_line_x(text: &str, face: &str, px: i32, weight: i32, char_idx: usize) -> i32 {
    if text.is_empty() || char_idx == 0 {
        return 0;
    }
    let clamped = char_idx.min(text.chars().count());
    if let Some(layout) = single_line_layout(text, face, px, weight) {
        let u16_pos = char_to_utf16(text, clamped);
        if let Some((x, _, _)) = layout_caret_pos(&layout, u16_pos) {
            return x.round().max(0.0) as i32;
        }
    }
    (clamped as i32) * (px.max(8) / 2).max(1)
}

/// Returns pixel X offsets for multiple char indices using at most one DirectWrite layout.
pub fn single_line_xs(text: &str, face: &str, px: i32, weight: i32, indices: &[usize]) -> Vec<i32> {
    if text.is_empty() || indices.is_empty() {
        return vec![0; indices.len()];
    }
    let char_len = text.chars().count();
    let fallback_step = (px.max(8) / 2).max(1);
    let layout = indices.iter().any(|&i| i > 0).then(|| single_line_layout(text, face, px, weight)).flatten();
    indices
        .iter()
        .map(|&idx| {
            let clamped = idx.min(char_len);
            if clamped == 0 {
                return 0;
            }
            if let Some(ref l) = layout {
                let u16_pos = char_to_utf16(text, clamped);
                if let Some((x, _, _)) = layout_caret_pos(l, u16_pos) {
                    return x.round().max(0.0) as i32;
                }
            }
            (clamped as i32) * fallback_step
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_layout_hit_tests_and_reports_range_rects_for_ascii_and_cjk() {
        let text = "Hello 你好世界 world";
        let runs = [
            RichStyleRun { start_utf16: 0, len_utf16: 5, bold: true, italic: false, underline: false, strike: false, code: false },
            RichStyleRun { start_utf16: 6, len_utf16: 4, bold: false, italic: true, underline: true, strike: false, code: false },
            RichStyleRun { start_utf16: 11, len_utf16: 5, bold: false, italic: false, underline: false, strike: true, code: true },
        ];
        let Some(layout) = build_rich_layout(text, "Segoe UI", 14, 400, 300, &runs) else {
            return; // skip cleanly if DirectWrite is unavailable in environment
        };
        let (x0, y0, h0) = layout_caret_pos(&layout, 0).unwrap();
        let (x5, _, _) = layout_caret_pos(&layout, 5).unwrap();
        assert!((x0).abs() < 1.0 && y0 >= 0.0 && h0 >= 12.0);
        assert!(x5 > x0);
        let hit_end = layout_hit_point(&layout, 999.0, 2.0);
        assert_eq!(hit_end as usize, text.encode_utf16().count());
        let rects = layout_range_rects(&layout, 6, 4);
        assert!(!rects.is_empty());
        assert!(rects[0].2 > 0.0 && rects[0].3 > 0.0);
    }

    #[test]
    fn single_line_hit_and_x_round_trip() {
        let text = "便笺 Title 123";
        let x0 = single_line_x(text, "Segoe UI", 13, 600, 0);
        let x2 = single_line_x(text, "Segoe UI", 13, 600, 2);
        let x_end = single_line_x(text, "Segoe UI", 13, 600, text.chars().count());
        assert_eq!(x0, 0);
        assert!(x2 > x0 && x_end > x2);
        assert_eq!(single_line_hit(text, "Segoe UI", 13, 600, -10), 0);
        assert_eq!(single_line_hit(text, "Segoe UI", 13, 600, x_end + 100), text.chars().count());
        let mid = (x0 + x2) / 2;
        assert!(single_line_hit(text, "Segoe UI", 13, 600, mid) <= 2);
    }

    #[test]
    fn single_line_xs_matches_single_line_x_across_ascii_and_cjk() {
        let text = "Hello 便笺 123";
        let indices = [0, 1, 5, 7, 8, text.chars().count(), 99];
        let batch = single_line_xs(text, "Segoe UI", 13, 600, &indices);
        assert_eq!(batch.len(), indices.len());
        for (&idx, &got) in indices.iter().zip(batch.iter()) {
            assert_eq!(got, single_line_x(text, "Segoe UI", 13, 600, idx));
        }
        assert_eq!(single_line_xs("", "Segoe UI", 13, 600, &[0, 3]), vec![0, 0]);
    }
}
