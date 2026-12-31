//! Shared vector painters for the Pomodoro tomato-clock icon, taskbar Sticky Notes button,
//! and taskbar Pomodoro countdown pill (icon + remaining `MM:SS` time).
#![allow(unsafe_op_in_unsafe_fn)]

use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{
    CombineModeReplace, GdipAddPathLine, GdipCreateLineBrushFromRectWithAngle,
    GdipDrawPath, GdipFillPolygon, GdipFillRectangle, GdipResetClip,
    GdipSetClipPath, GpLineGradient, PointF, RectF, WrapModeTileFlipXY,
};

fn argb(c: u32, a: u8) -> u32 {
    ((a as u32) << 24) | ((c & 255) << 16) | (c & 0xFF00) | ((c >> 16) & 255)
}

/// Builds a rounded note silhouette with rounded TL/TR/BL corners and a diagonal bottom-right dog-ear cut.
unsafe fn build_note_body_path(x0: f32, y0: f32, x1: f32, y1: f32, rad: f32, fold: f32) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != 0 || path.is_null() {
        return null_mut();
    }
    let d = (rad * 2.0).min((x1 - x0) * 0.5).min((y1 - y0) * 0.5).max(1.0);
    // Top-left corner
    GdipAddPathArc(path, x0, y0, d, d, 180.0, 90.0);
    // Top-right corner
    GdipAddPathArc(path, x1 - d, y0, d, d, 270.0, 90.0);
    // Right edge down to dog-ear cut, diagonal cut to bottom edge
    GdipAddPathLine(path, x1, y1 - fold, x1 - fold, y1);
    // Bottom-left corner
    GdipAddPathArc(path, x0, y1 - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

/// Crisp antialiased vector Pomodoro tomato-clock icon shared between the taskbar pill and Start Menu.
pub(crate) unsafe fn draw_pomo_tomato_icon(dc: HDC, rc: RECT, scale: f32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let cx = (rc.left + rc.right) as f32 * 0.5;
    let cy = (rc.top + rc.bottom) as f32 * 0.5;
    let s = scale.max(0.5);
    let dim = (rc.right - rc.left).min(rc.bottom - rc.top) as f32;
    let k = (dim / (18.0 * s)).clamp(0.65, 1.15) * s;
    let rx = 7.2 * k;
    let ry = 6.0 * k;
    let by = cy + 1.4 * k;

    // Tomato body
    let mut br: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(argb(rgb(232, 76, 65), 255), &mut br) == 0 && !br.is_null() {
        GdipFillEllipse(g, br as *mut GpBrush, cx - rx, by - ry, rx * 2.0, ry * 2.0);
        GdipDeleteBrush(br as *mut GpBrush);
    }
    // Stem & calyx leaves
    let mut lpen: *mut GpPen = null_mut();
    if GdipCreatePen1(argb(rgb(68, 178, 86), 255), (1.45 * k).max(1.15), UnitPixel, &mut lpen) == 0 && !lpen.is_null() {
        GdipSetPenStartCap(lpen, LineCapRound);
        GdipSetPenEndCap(lpen, LineCapRound);
        let crown_y = by - ry + 0.6 * k;
        GdipDrawLine(g, lpen, cx, crown_y + 0.2 * k, cx + 0.6 * k, crown_y - 2.5 * k);
        GdipDrawLine(g, lpen, cx, crown_y + 0.8 * k, cx - 3.4 * k, crown_y - 0.8 * k);
        GdipDrawLine(g, lpen, cx, crown_y + 0.8 * k, cx + 3.4 * k, crown_y - 0.8 * k);
        GdipDeletePen(lpen);
    }
    // Clock hands inside tomato face
    let mut hpen: *mut GpPen = null_mut();
    if GdipCreatePen1(argb(rgb(255, 255, 255), 245), (1.4 * k).max(1.1), UnitPixel, &mut hpen) == 0 && !hpen.is_null() {
        GdipSetPenStartCap(hpen, LineCapRound);
        GdipSetPenEndCap(hpen, LineCapRound);
        GdipDrawLine(g, hpen, cx, by + 0.4 * k, cx, by - 2.7 * k);
        GdipDrawLine(g, hpen, cx, by + 0.4 * k, cx + 2.6 * k, by + 1.4 * k);
        GdipDeletePen(hpen);
    }
    GdipDeleteGraphics(g);
}

/// Paints a Fluent-style Sticky Note icon inside `rc`, switching to clean high-contrast outline
/// mode automatically when Windows High Contrast is enabled.
pub(crate) unsafe fn paint_notes_glyph(dc: HDC, rc: RECT, hot: bool, open: bool, pinned_dot: bool) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

    let cx = (rc.left + rc.right) as f32 * 0.5;
    let cy = (rc.top + rc.bottom) as f32 * 0.5;
    let s = display_scale().max(0.5);
    let dim = (rc.right - rc.left).min(rc.bottom - rc.top) as f32;
    let k = (dim / (30.0 * s)).clamp(0.75, 1.15) * s;
    let half = 7.75 * k;
    let x0 = cx - half;
    let y0 = cy - half;
    let x1 = cx + half;
    let y1 = cy + half;
    let rad = 2.8 * k;
    let fold = 4.9 * k;

    let body = build_note_body_path(x0, y0, x1, y1, rad, fold);
    if body.is_null() {
        GdipDeleteGraphics(g);
        return;
    }

    if winrust_common::style::high_contrast() {
        let ink = if open { pal().accent } else { icon_ink() };
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(ink, 255), (1.5 * k).max(1.2), UnitPixel, &mut pen) == 0 && !pen.is_null() {
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawPath(g, pen, body);
            // Dog-ear crease
            GdipDrawLine(g, pen, x1 - fold, y1 - fold, x1, y1 - fold);
            GdipDrawLine(g, pen, x1 - fold, y1 - fold, x1 - fold, y1);
            // Two short writing lines
            GdipDrawLine(g, pen, x0 + 3.4 * k, y0 + 6.4 * k, x1 - 3.6 * k, y0 + 6.4 * k);
            GdipDrawLine(g, pen, x0 + 3.4 * k, y0 + 9.8 * k, x1 - 6.0 * k, y0 + 9.8 * k);
            GdipDeletePen(pen);
        }
    } else {
        // Warm Fluent canary-gold paper gradient (slightly lifted when open/hovered)
        let top_c = if open { rgb(255, 238, 168) } else if hot { rgb(255, 234, 156) } else { rgb(255, 229, 143) };
        let bot_c = if open { rgb(250, 210, 88) } else if hot { rgb(249, 206, 80) } else { rgb(247, 201, 72) };
        let head_c = if open { rgb(247, 186, 48) } else { rgb(245, 176, 37) };
        let flap_c = rgb(229, 154, 20);
        let rim_c = if style().light() { argb(rgb(161, 98, 7), 115) } else { argb(rgb(255, 255, 255), 64) };

        let rf = RectF { X: x0, Y: y0, Width: x1 - x0, Height: y1 - y0 };
        let mut grad: *mut GpLineGradient = null_mut();
        if GdipCreateLineBrushFromRectWithAngle(&rf, argb(top_c, 255), argb(bot_c, 255), 90.0, 0, WrapModeTileFlipXY, &mut grad) == 0 && !grad.is_null() {
            GdipFillPath(g, grad as *mut GpBrush, body);
            GdipDeleteBrush(grad as *mut GpBrush);
        }

        // Clipped warm adhesive header band
        GdipSetClipPath(g, body, CombineModeReplace);
        let mut hbr: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(argb(head_c, 255), &mut hbr) == 0 && !hbr.is_null() {
            GdipFillRectangle(g, hbr as *mut GpBrush, x0, y0, x1 - x0, 3.3 * k);
            GdipDeleteBrush(hbr as *mut GpBrush);
        }
        GdipResetClip(g);

        // Two subtle rounded-cap writing lines on the paper
        let mut lpen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(rgb(120, 53, 15), 165), (1.35 * k).max(1.1), UnitPixel, &mut lpen) == 0 && !lpen.is_null() {
            GdipSetPenStartCap(lpen, LineCapRound);
            GdipSetPenEndCap(lpen, LineCapRound);
            GdipDrawLine(g, lpen, x0 + 3.2 * k, y0 + 6.9 * k, x1 - 3.3 * k, y0 + 6.9 * k);
            GdipDrawLine(g, lpen, x0 + 3.2 * k, y0 + 10.2 * k, x1 - 6.0 * k, y0 + 10.2 * k);
            GdipDeletePen(lpen);
        }

        // Subtle fold shadow + folded bottom-right dog-ear flap triangle
        let fx = x1 - fold;
        let fy = y1 - fold;
        let shadow_pts = [
            PointF { X: fx - 1.1 * k, Y: y1 },
            PointF { X: fx, Y: fy - 0.9 * k },
            PointF { X: x1, Y: fy },
            PointF { X: fx, Y: y1 },
        ];
        let mut sbr: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(argb(rgb(120, 53, 15), 42), &mut sbr) == 0 && !sbr.is_null() {
            GdipFillPolygon(g, sbr as *mut GpBrush, shadow_pts.as_ptr(), 4, FillModeAlternate);
            GdipDeleteBrush(sbr as *mut GpBrush);
        }

        let flap_pts = [
            PointF { X: fx, Y: fy },
            PointF { X: x1, Y: fy },
            PointF { X: fx, Y: y1 },
        ];
        let mut fbr: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(argb(flap_c, 255), &mut fbr) == 0 && !fbr.is_null() {
            GdipFillPolygon(g, fbr as *mut GpBrush, flap_pts.as_ptr(), 3, FillModeAlternate);
            GdipDeleteBrush(fbr as *mut GpBrush);
        }

        // Crisp 1px outer rim for sharp separation on both light and dark taskbars
        let mut rpen: *mut GpPen = null_mut();
        if GdipCreatePen1(rim_c, (0.9 * k).max(0.8), UnitPixel, &mut rpen) == 0 && !rpen.is_null() {
            GdipDrawPath(g, rpen, body);
            GdipDeletePen(rpen);
        }
    }
    GdipDeletePath(body);

    // Pinned-desktop emerald indicator dot with crisp taskbar-bg cutout ring
    if pinned_dot {
        let dr = (2.6 * k).max(2.3);
        let dx = x1 - 0.4 * k;
        let dy = y0 + 0.4 * k;
        let mut ring_br: *mut GpSolidFill = null_mut();
        let rr = dr + (1.25 * k).max(1.0);
        if GdipCreateSolidFill(argb(pal().bg, 255), &mut ring_br) == 0 && !ring_br.is_null() {
            GdipFillEllipse(g, ring_br as *mut GpBrush, dx - rr, dy - rr, rr * 2.0, rr * 2.0);
            GdipDeleteBrush(ring_br as *mut GpBrush);
        }
        let mut dot_br: *mut GpSolidFill = null_mut();
        let dot_c = if winrust_common::style::high_contrast() { pal().accent } else { rgb(16, 185, 129) };
        if GdipCreateSolidFill(argb(dot_c, 255), &mut dot_br) == 0 && !dot_br.is_null() {
            GdipFillEllipse(g, dot_br as *mut GpBrush, dx - dr, dy - dr, dr * 2.0, dr * 2.0);
            GdipDeleteBrush(dot_br as *mut GpBrush);
        }
    }
    GdipDeleteGraphics(g);
}

/// Paints the resident taskbar Sticky Notes button with the redesigned Fluent sticky-note icon,
/// an open-state accent pill, and a subtle emerald dot when desktop notes are visible.
pub(crate) unsafe fn paint_bar_notes(dc: HDC, rc: RECT, hot: bool) {
    let open = fly::is_open(fly::Kind::Notes);
    let active_bg = mix(pal().bg, pal().accent, 0.16);
    if open {
        fill(dc, rc, active_bg, sc(8));
    } else {
        glow(dc, NOTES_I, hot, rc, pal().bg, pal().hover, sc(8));
    }
    let pinned_dot = notes::pinned_count() > 0 && notes::desktop_visible();
    paint_notes_glyph(dc, rc, hot, open, pinned_dot);
    if open {
        let pw = sc(14).min(rc.right - rc.left - sc(8)).max(sc(6));
        let cx = (rc.left + rc.right) / 2;
        fill(dc, RECT { left: cx - pw / 2, top: rc.bottom - sc(3), right: cx + pw / 2, bottom: rc.bottom }, pal().accent, sc(3));
    }
}

/// Paints the taskbar Pomodoro countdown pill showing the vector tomato-clock icon and remaining `MM:SS`.
pub(crate) unsafe fn paint_bar_pomo(dc: HDC, rc: RECT, hot: bool, vertical: bool, f_bold: HFONT, f_small: HFONT) {
    let snap = pomodoro::bar_snapshot();
    let is_break = snap.mode == pomodoro::PomoMode::Break;
    let paused = !snap.running && snap.remaining < snap.total;
    let accent = if is_break { GOOD } else if paused { WARN } else { pal().accent };
    let base_bg = if snap.running {
        mix(pal().bg, accent, if is_break { 0.16 } else { 0.14 })
    } else if paused {
        mix(pal().bg, WARN, 0.13)
    } else {
        pal().bg
    };
    if snap.running || paused || hot {
        let col = if hot { mix(base_bg, pal().hover, 0.65) } else { base_bg };
        fill(dc, rc, col, sc(8));
    }
    if snap.running || paused {
        let span = (rc.right - rc.left - sc(12)).max(4);
        let fill_w = ((span as f32) * snap.progress()).round().clamp(3.0, span as f32) as i32;
        let py = rc.bottom - sc(3);
        fill(dc, RECT { left: rc.left + sc(6), top: py, right: rc.left + sc(6) + fill_w, bottom: rc.bottom - sc(1) }, accent, sc(2));
    }

    let time_str = snap.mmss();
    let fg = if snap.running || paused || hot { pal().text } else { mix(pal().text, pal().dim, 0.28) };
    if vertical {
        let cx = (rc.left + rc.right) / 2;
        let icon_sz = sc(16).max(12);
        let icon_rc = RECT { left: cx - icon_sz / 2, top: rc.top + sc(4), right: cx + icon_sz / 2, bottom: rc.top + sc(4) + icon_sz };
        draw_pomo_tomato_icon(dc, icon_rc, display_scale());
        SelectObject(dc, f_small);
        text(dc, &time_str, RECT { left: rc.left, top: icon_rc.bottom + sc(1), right: rc.right, bottom: rc.bottom - sc(3) }, fg, DT_CENTER);
    } else {
        let mid = (rc.top + rc.bottom) / 2;
        let icon_sz = sc(16).max(12);
        let icon_rc = RECT { left: rc.left + sc(7), top: mid - icon_sz / 2, right: rc.left + sc(7) + icon_sz, bottom: mid + icon_sz / 2 };
        draw_pomo_tomato_icon(dc, icon_rc, display_scale());
        SelectObject(dc, f_bold);
        text(dc, &time_str, RECT { left: icon_rc.right + sc(3), top: rc.top, right: rc.right - sc(5), bottom: rc.bottom - sc(1) }, fg, DT_CENTER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::GdiPlus::{GdiplusStartup, GdiplusStartupInput};

    #[test]
    fn bar_notes_and_pomo_icons_render_non_empty_pixels_across_scales() {
        unsafe {
            let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, zeroed());
            inp.GdiplusVersion = 1;
            let _ = GdiplusStartup(&mut tok, &inp, null_mut());
            let prev_scale = SCALE.replace(1.0);
            let slot = Cell::new(FrameBuf::EMPTY);
            for scale in [1.0_f32, 2.0] {
                SCALE.set(scale);
                let nw = sc(NOTES_BAR_W);
                let pw = sc(POMO_BAR_W);
                let h = sc(40);
                let w = nw + pw + 8;
                let (dc, bits) = frame_buffer(&slot, null_mut(), w, h, true);
                assert!(!dc.is_null() && !bits.is_null());
                let bg = 0x0018_2028u32;
                let count = (w * h) as usize;
                std::slice::from_raw_parts_mut(bits, count).fill(bg);
                paint_notes_glyph(dc, RECT { left: 0, top: 0, right: nw, bottom: h }, false, false, true);
                let [_, f_small, _, f_bold] = bar_fonts();
                paint_bar_pomo(dc, RECT { left: nw + 8, top: 0, right: w, bottom: h }, false, false, f_bold, f_small);
                GdiFlush();
                let pixels = std::slice::from_raw_parts(bits, count);
                let notes_changed = (0..h as usize).flat_map(|y| &pixels[y * w as usize..y * w as usize + nw as usize])
                    .filter(|&&p| (p & 0x00FF_FFFF) != bg).count();
                let pomo_changed = (0..h as usize).flat_map(|y| &pixels[y * w as usize + (nw + 8) as usize..(y + 1) * w as usize])
                    .filter(|&&p| (p & 0x00FF_FFFF) != bg).count();
                assert!(notes_changed > 30, "scale={scale}: notes icon drew too few pixels ({notes_changed})");
                assert!(pomo_changed > 30, "scale={scale}: pomo icon drew too few pixels ({pomo_changed})");
            }
            slot.get().release();
            SCALE.set(prev_scale);
        }
    }
}
