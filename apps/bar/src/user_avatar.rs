//! Cached Windows username and circular illustrated user portrait for the Start Menu footer.

use std::{ptr::null_mut, sync::OnceLock};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::{
        Gdi::HDC,
        GdiPlus::{
            FillModeAlternate, GdipAddPathEllipse, GdipClosePathFigure, GdipCreateFromHDC,
            GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
            GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDrawEllipse, GdipDrawLine,
            GdipFillEllipse, GdipFillPie, GdipSetClipPath, GdipSetPenEndCap, GdipSetPenStartCap,
            GdipSetSmoothingMode, GpBrush, GpGraphics, GpPath, GpPen, GpSolidFill, LineCapRound,
            SmoothingModeAntiAlias, UnitPixel,
        },
    },
};
use nativebar_common::style::{mix, pal, rgb, style};

pub(crate) fn display_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        std::env::var("USERNAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "User".to_string())
    })
}

fn to_argb(c: u32, a: u32) -> u32 {
    (a << 24) | ((c & 255) << 16) | (c & 0xFF00) | ((c >> 16) & 255)
}

/// Paints a crisp illustrated circular user portrait matching the Start Menu footer design:
/// warm soft backdrop, shoulders with collar accent, head, hair cap, eyes, and subtle outer ring.
pub(crate) unsafe fn draw_avatar(dc: HDC, rc: RECT) {
    let w = (rc.right - rc.left).max(16);
    let h = (rc.bottom - rc.top).max(16);
    let d = w.min(h) as f32;
    let x = rc.left as f32 + (w as f32 - d) * 0.5;
    let y = rc.top as f32 + (h as f32 - d) * 0.5;

    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);

    let p = pal();
    let ring = if style().light() { mix(p.line, p.accent, 0.28) } else { mix(p.line, p.text, 0.24) };

    let fill_oval = |g: *mut GpGraphics, ox: f32, oy: f32, ow: f32, oh: f32, col: u32, a: u32| {
        let mut br: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(to_argb(col, a), &mut br) == 0 && !br.is_null() {
            GdipFillEllipse(g, br as *mut GpBrush, ox, oy, ow, oh);
            GdipDeleteBrush(br as *mut GpBrush);
        }
    };

    // Clip portrait interior cleanly to the circular disc
    let mut clip: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut clip) == 0 && !clip.is_null() {
        GdipAddPathEllipse(clip, x + 0.5, y + 0.5, d - 1.0, d - 1.0);
        GdipClosePathFigure(clip);
        GdipSetClipPath(g, clip, 0);

        // Warm sunset backdrop disc
        fill_oval(g, x, y, d, d, rgb(184, 134, 108), 255);
        fill_oval(g, x - d * 0.14, y - d * 0.18, d * 0.92, d * 0.84, rgb(224, 174, 134), 220);

        // Dark slate shirt shoulders
        fill_oval(g, x + d * 0.13, y + d * 0.67, d * 0.74, d * 0.52, rgb(42, 49, 66), 255);

        // Neck + warm skin face
        fill_oval(g, x + d * 0.41, y + d * 0.55, d * 0.18, d * 0.20, rgb(242, 201, 168), 255);
        fill_oval(g, x + d * 0.31, y + d * 0.23, d * 0.38, d * 0.39, rgb(245, 208, 178), 255);

        // Hair cap (upper hemisphere)
        let mut hbr: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(to_argb(rgb(37, 40, 54), 255), &mut hbr) == 0 && !hbr.is_null() {
            GdipFillPie(g, hbr as *mut GpBrush, x + d * 0.295, y + d * 0.195, d * 0.41, d * 0.39, 175.0, 190.0);
            GdipDeleteBrush(hbr as *mut GpBrush);
        }

        // Subtle collar V-line
        let mut col_pen: *mut GpPen = null_mut();
        if GdipCreatePen1(to_argb(rgb(234, 236, 239), 215), (d * 0.045).max(1.0), UnitPixel, &mut col_pen) == 0 && !col_pen.is_null() {
            GdipSetPenStartCap(col_pen, LineCapRound);
            GdipSetPenEndCap(col_pen, LineCapRound);
            GdipDrawLine(g, col_pen, x + d * 0.40, y + d * 0.68, x + d * 0.50, y + d * 0.78);
            GdipDrawLine(g, col_pen, x + d * 0.50, y + d * 0.78, x + d * 0.60, y + d * 0.68);
            GdipDeletePen(col_pen);
        }

        // Crisp subtle eyes
        let eye = (d * 0.055).max(1.6);
        fill_oval(g, x + d * 0.41, y + d * 0.40, eye, eye, rgb(37, 40, 54), 240);
        fill_oval(g, x + d * 0.535, y + d * 0.40, eye, eye, rgb(37, 40, 54), 240);

        GdipDeletePath(clip);
    }

    // Crisp outer ring
    let mut pen: *mut GpPen = null_mut();
    if GdipCreatePen1(to_argb(ring, 190), (d * 0.045).max(1.1), UnitPixel, &mut pen) == 0 && !pen.is_null() {
        GdipDrawEllipse(g, pen, x + 0.5, y + 0.5, d - 1.0, d - 1.0);
        GdipDeletePen(pen);
    }
    GdipDeleteGraphics(g);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_name_is_non_empty() {
        assert!(!display_name().is_empty());
    }
}
