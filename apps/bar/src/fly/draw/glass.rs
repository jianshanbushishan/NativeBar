#![allow(unsafe_op_in_unsafe_fn)]
//! Curated frosted-glass material tokens, linear gradients, and multi-pass feathered shadows
//! matching the NativeBar V2 design specification across all 12 MyMusic themes and 4 built-in styles.

use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{
    CombineModeReplace, GdipAddPathEllipse, GdipCreateLineBrush,
    GdipCreateLineBrushFromRectWithAngle, GdipCreatePathGradientFromPath, GdipFillPath,
    GdipFillRectangle, GdipSetClipPath, GdipSetLinePresetBlend, GdipSetPathGradientCenterColor,
    GdipSetPathGradientSurroundColorsWithCount, GpLineGradient, GpPathGradient, PointF, RectF,
    WrapModeTileFlipXY,
};

/// Complete semantic glass-surface color table for the active theme.
#[derive(Clone, Copy, Debug)]
pub(in crate::fly::draw) struct GlassTokens {
    pub(in crate::fly::draw) dark: bool,
    pub(in crate::fly::draw) accent: u32,
    pub(in crate::fly::draw) hot: u32,
    pub(in crate::fly::draw) on_accent: u32,
    pub(in crate::fly::draw) ink: u32,
    pub(in crate::fly::draw) sec: u32,
    pub(in crate::fly::draw) rail: u32,
    pub(in crate::fly::draw) shell_top: u32,
    pub(in crate::fly::draw) shell_bot: u32,
    pub(in crate::fly::draw) shell_dwm_border: u32,
    pub(in crate::fly::draw) shell_rim_argb: u32,
    pub(in crate::fly::draw) shell_spec_argb: u32,
    pub(in crate::fly::draw) cabin_bg: u32,
    pub(in crate::fly::draw) footer_bg: u32,
    pub(in crate::fly::draw) divider: u32,
    pub(in crate::fly::draw) card_bg: u32,
    pub(in crate::fly::draw) card_border: u32,
    pub(in crate::fly::draw) card_spec_argb: u32,
    pub(in crate::fly::draw) weather_from: u32,
    pub(in crate::fly::draw) weather_to: u32,
    pub(in crate::fly::draw) poem_from: u32,
    pub(in crate::fly::draw) poem_to: u32,
    pub(in crate::fly::draw) poem_footer_bg: u32,
    pub(in crate::fly::draw) poem_divider: u32,
    pub(in crate::fly::draw) seal_bg: u32,
    pub(in crate::fly::draw) seal_ink: u32,
    pub(in crate::fly::draw) seal_border: u32,
    pub(in crate::fly::draw) seal_inner: u32,
    pub(in crate::fly::draw) hover_shell: u32,
    pub(in crate::fly::draw) hover_card: u32,
    pub(in crate::fly::draw) pill_bg: u32,
    pub(in crate::fly::draw) pill_accent_bg: u32,
    pub(in crate::fly::draw) pill_accent_border: u32,
    pub(in crate::fly::draw) row_linked_bg: u32,
    pub(in crate::fly::draw) row_linked_border: u32,
    pub(in crate::fly::draw) time_chip_bg: u32,
}

pub(in crate::fly::draw) fn argb(c: u32, alpha: u8) -> u32 {
    ((alpha as u32) << 24) | ((c & 255) << 16) | (c & 0xFF00) | ((c >> 16) & 255)
}

/// Computes the full V2 frosted-glass token set from the active MyMusic preset (or built-in style).
pub(in crate::fly::draw) fn glass_tokens() -> GlassTokens {
    let p = pal();
    let light = style().light();
    let (dark, accent, hot, light_tint, top, bot, paper, ink, sec, rail, hover) =
        match nativebar_common::style::active_preset() {
            Some(pr) => (
                pr.dark, pr.accent, pr.hot, pr.light, pr.top, pr.bottom, pr.paper,
                pr.ink, pr.sec, pr.rail, pr.hover,
            ),
            None => {
                let [r, g, b, _] = p.bg.to_le_bytes().map(u32::from);
                let dark = !light || (r * 299 + g * 587 + b * 114 < 128_000);
                let paper = if !dark { rgb(255, 255, 255) } else { mix(p.bg, rgb(0, 0, 0), 0.24) };
                let bot = if !dark { mix(p.bg, paper, 0.55) } else { mix(p.bg, rgb(0, 0, 0), 0.14) };
                let lt = mix(p.bg, p.accent, if !dark { 0.12 } else { 0.22 });
                let hot = mix(p.accent, if dark { rgb(255, 255, 255) } else { rgb(0, 0, 0) }, 0.14);
                (dark, p.accent, hot, lt, p.bg, bot, paper, p.text, p.dim, p.line, p.hover)
            }
        };

    let shell_mid = mix(top, bot, 0.45);
    let on_acc = if dark { paper } else { rgb(255, 255, 255) };

    if !dark {
        let cabin_bg = mix(shell_mid, paper, 0.58);
        let footer_bg = mix(shell_mid, paper, 0.64);
        let card_bg = mix(shell_mid, paper, 0.90);
        let card_border = mix(card_bg, rail, 0.72);
        let divider = mix(shell_mid, rail, 0.75);
        let weather_from = mix(paper, light_tint, 0.92);
        let weather_to = mix(shell_mid, paper, 0.92);
        let poem_from = mix(shell_mid, paper, 0.95);
        let poem_to = mix(shell_mid, bot, 0.88);
        let seal_base = rgb(184, 52, 44);
        let seal_ink = rgb(178, 51, 43);
        GlassTokens {
            dark: false,
            accent,
            hot,
            on_accent: on_acc,
            ink,
            sec,
            rail,
            shell_top: top,
            shell_bot: bot,
            shell_dwm_border: mix(top, rail, 0.52),
            shell_rim_argb: argb(rgb(255, 255, 255), 184),
            shell_spec_argb: argb(rgb(255, 255, 255), 225),
            cabin_bg,
            footer_bg,
            divider,
            card_bg,
            card_border,
            card_spec_argb: argb(rgb(255, 255, 255), 190),
            weather_from,
            weather_to,
            poem_from,
            poem_to,
            poem_footer_bg: mix(poem_to, top, 0.42),
            poem_divider: mix(poem_to, rail, 0.65),
            seal_bg: mix(poem_from, seal_base, 0.085),
            seal_ink,
            seal_border: mix(poem_from, seal_ink, 0.42),
            seal_inner: mix(poem_from, seal_ink, 0.16),
            hover_shell: mix(cabin_bg, hover, 0.82),
            hover_card: mix(card_bg, top, 0.52),
            pill_bg: mix(cabin_bg, paper, 0.68),
            pill_accent_bg: mix(card_bg, accent, 0.12),
            pill_accent_border: mix(card_bg, accent, 0.28),
            row_linked_bg: mix(card_bg, accent, 0.11),
            row_linked_border: mix(card_bg, accent, 0.27),
            time_chip_bg: mix(card_bg, top, 0.62),
        }
    } else {
        // Dark themes: obsidian recessed cards & delicate white luminous hairlines (exact V2 CSS)
        let cabin_bg = mix(shell_mid, paper, 0.44);
        let footer_bg = mix(shell_mid, paper, 0.54);
        let card_bg = mix(top, paper, 0.68);
        let card_border = mix(card_bg, rgb(255, 255, 255), 0.085);
        let divider = mix(shell_mid, rgb(255, 255, 255), 0.085);
        let weather_from = mix(card_bg, accent, 0.16);
        let weather_to = card_bg;
        let poem_from = card_bg;
        let poem_to = mix(top, paper, 0.28);
        let seal_base = rgb(186, 62, 54);
        let seal_ink = rgb(234, 133, 125);
        GlassTokens {
            dark: true,
            accent,
            hot,
            on_accent: on_acc,
            ink,
            sec,
            rail,
            shell_top: top,
            shell_bot: bot,
            shell_dwm_border: mix(top, rgb(255, 255, 255), 0.14),
            shell_rim_argb: argb(rgb(255, 255, 255), 28),
            shell_spec_argb: argb(rgb(255, 255, 255), 42),
            cabin_bg,
            footer_bg,
            divider,
            card_bg,
            card_border,
            card_spec_argb: argb(rgb(255, 255, 255), 24),
            weather_from,
            weather_to,
            poem_from,
            poem_to,
            poem_footer_bg: mix(poem_to, rgb(255, 255, 255), 0.03),
            poem_divider: mix(poem_to, rgb(255, 255, 255), 0.085),
            seal_bg: mix(poem_from, seal_base, 0.19),
            seal_ink,
            seal_border: mix(poem_from, seal_ink, 0.45),
            seal_inner: mix(poem_from, seal_ink, 0.18),
            hover_shell: mix(cabin_bg, rgb(255, 255, 255), 0.075),
            hover_card: mix(card_bg, rgb(255, 255, 255), 0.07),
            pill_bg: mix(card_bg, rgb(255, 255, 255), 0.065),
            pill_accent_bg: mix(card_bg, accent, 0.15),
            pill_accent_border: mix(card_bg, accent, 0.32),
            row_linked_bg: mix(card_bg, accent, 0.13),
            row_linked_border: mix(card_bg, accent, 0.30),
            time_chip_bg: mix(card_bg, rgb(255, 255, 255), 0.075),
        }
    }
}

unsafe fn build_round_path(x: f32, y: f32, w: f32, h: f32, diam: f32) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != 0 || path.is_null() {
        return null_mut();
    }
    if diam <= 0.5 {
        windows_sys::Win32::Graphics::GdiPlus::GdipAddPathRectangle(path, x, y, w, h);
    } else {
        let d = diam.min(w).min(h).max(1.0);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
    }
    path
}

/// Draws a true multi-pass feathered drop shadow (replacing the old harsh opaque bottom bar).
pub(in crate::fly::draw) unsafe fn draw_soft_shadow(dc: HDC, rc: RECT, diam: i32, dark: bool, popover: bool) {
    let (w, h) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
    if w <= 2.0 || h <= 2.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

    let s = SCALE.get().max(0.5);
    let d0 = if style().square() { 0.0 } else { diam as f32 };
    let tint = if dark { rgb(0, 0, 0) } else { rgb(30, 24, 18) };

    // Concentric feathered layers: cards cast a tight downward ambient lift (CSS `0 4px 16px -8px`)
    // without fuzzy horizontal halo bleed; popovers cast a wider floating elevation shadow.
    let layers: &[(f32, f32, u8)] = match (popover, dark) {
        (false, false) => &[
            (0.8, 3.8, 2),
            (0.4, 2.8, 3),
            (0.0, 1.8, 5),
            (-0.4, 1.0, 7),
        ],
        (false, true) => &[
            (1.2, 4.2, 6),
            (0.6, 3.0, 12),
            (0.0, 1.9, 18),
            (-0.4, 1.0, 26),
        ],
        (true, false) => &[
            (7.0, 10.5, 3),
            (5.0, 8.0, 5),
            (3.2, 5.5, 8),
            (1.8, 3.6, 11),
            (0.6, 2.0, 15),
            (0.0, 1.0, 16),
        ],
        (true, true) => &[
            (8.0, 11.5, 9),
            (5.8, 8.5, 15),
            (3.8, 6.0, 22),
            (2.0, 3.8, 32),
            (0.8, 2.0, 42),
            (0.0, 1.0, 50),
        ],
    };

    for &(spread, dy, a) in layers {
        let sp = spread * s;
        let oy = dy * s;
        let sx = rc.left as f32 - sp;
        let sy = rc.top as f32 + oy - sp * 0.35;
        let sw = w + sp * 2.0;
        let sh = h + sp * 1.15;
        let sd = if d0 > 0.0 { d0 + sp * 1.4 } else { 0.0 };
        let path = build_round_path(sx, sy, sw, sh, sd);
        if !path.is_null() {
            let mut br: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb(tint, a), &mut br) == 0 && !br.is_null() {
                GdipFillPath(g, br as *mut GpBrush, path);
                GdipDeleteBrush(br as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }
    GdipDeleteGraphics(g);
}

/// Draws a smooth horizontal 1px specular catchlight (`transparent -> color -> transparent`).
pub(in crate::fly::draw) unsafe fn draw_top_catchlight(dc: HDC, left: i32, right: i32, y: i32, spec_argb: u32) {
    if right - left < 8 || (spec_argb >> 24) == 0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    let p1 = PointF { X: left as f32, Y: y as f32 };
    let p2 = PointF { X: right as f32, Y: y as f32 };
    let clear = spec_argb & 0x00FF_FFFF;
    let mut br: *mut GpLineGradient = null_mut();
    if GdipCreateLineBrush(&p1, &p2, clear, clear, WrapModeTileFlipXY, &mut br) == 0 && !br.is_null() {
        let cols = [clear, spec_argb, spec_argb, clear];
        let pos = [0.0f32, 0.22, 0.78, 1.0];
        GdipSetLinePresetBlend(br, cols.as_ptr(), pos.as_ptr(), 4);
        windows_sys::Win32::Graphics::GdiPlus::GdipFillRectangle(
            g,
            br as *mut GpBrush,
            left as f32,
            y as f32,
            (right - left) as f32,
            1.0,
        );
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
}

/// Fills a rounded (or square when `diam == 0`) rectangle with a linear gradient at `angle_deg`
/// (CSS degrees converted: GDI+ 0° = left->right, 90° = top->bottom).
pub(in crate::fly::draw) unsafe fn fill_gradient_round(
    dc: HDC,
    rc: RECT,
    c1: u32,
    c2: u32,
    angle_deg: f32,
    diam: i32,
) {
    let (w, h) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        fill(dc, rc, c1, diam);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let rf = RectF { X: rc.left as f32 - 0.5, Y: rc.top as f32 - 0.5, Width: w + 1.0, Height: h + 1.0 };
    let mut br: *mut GpLineGradient = null_mut();
    if GdipCreateLineBrushFromRectWithAngle(
        &rf,
        argb(c1, 255),
        argb(c2, 255),
        angle_deg,
        0,
        WrapModeTileFlipXY,
        &mut br,
    ) == 0 && !br.is_null()
    {
        let d = if style().square() { 0.0 } else { diam as f32 };
        let path = build_round_path(rc.left as f32, rc.top as f32, w, h, d);
        if !path.is_null() {
            GdipFillPath(g, br as *mut GpBrush, path);
            GdipDeletePath(path);
        }
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
}

/// Draws a full V2 frosted glass card: feathered soft shadow + solid or gradient fill +
/// crisp 1px antialiased hairline border + subtle top specular catchlight.
pub(in crate::fly::draw) unsafe fn draw_glass_card(
    dc: HDC,
    rc: RECT,
    fill_from: u32,
    fill_to: u32,
    angle_deg: f32,
    border_col: u32,
    diam: i32,
    gt: &GlassTokens,
) {
    // The opaque face hides the interior of each shadow layer. Keep rounded corners and a margin.
    let clip = SaveDC(dc);
    if clip != 0 {
        let inner = inset(rc, diam / 2 + 2);
        if inner.right > inner.left && inner.bottom > inner.top {
            ExcludeClipRect(dc, inner.left, inner.top, inner.right, inner.bottom);
        }
    }
    draw_soft_shadow(dc, rc, diam, gt.dark, false);
    if clip != 0 { RestoreDC(dc, clip); }
    if fill_from == fill_to {
        fill(dc, rc, fill_from, diam);
    } else {
        fill_gradient_round(dc, rc, fill_from, fill_to, angle_deg, diam);
    }
    // Crisp 1px antialiased border on top (avoids double-inset corner halo artifacts)
    let stroke_rc = RECT { left: rc.left, top: rc.top, right: rc.right - 1, bottom: rc.bottom - 1 };
    fill_outline_alpha(dc, stroke_rc, 0, argb(border_col, 255), 1.0, diam);
    // Subtle top specular catchlight
    let pad = (diam / 2).clamp(sc(8), ((rc.right - rc.left) / 4).max(sc(8)));
    if rc.right - rc.left > pad * 2 + 6 {
        draw_top_catchlight(dc, rc.left + pad, rc.right - pad, rc.top + 1, gt.card_spec_argb);
    }
}

/// Draws a clean hairline-bordered rounded chip or button (no drop shadow).
pub(in crate::fly::draw) unsafe fn draw_bordered_pill(
    dc: HDC,
    rc: RECT,
    bg: u32,
    border: u32,
    diam: i32,
) {
    fill(dc, rc, bg, diam);
    let stroke_rc = RECT { left: rc.left, top: rc.top, right: rc.right - 1, bottom: rc.bottom - 1 };
    fill_outline_alpha(dc, stroke_rc, 0, argb(border, 255), 1.0, diam);
}

/// Draws a soft layered ambient glow near a card's top-right corner, clipped inside its 1px border.
pub(in crate::fly::draw) unsafe fn draw_corner_glow(
    dc: HDC,
    card_rc: RECT,
    diam: i32,
    accent: u32,
    dark: bool,
) {
    let (w, h) = ((card_rc.right - card_rc.left) as f32, (card_rc.bottom - card_rc.top) as f32);
    if w <= 4.0 || h <= 4.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let d = if style().square() { 0.0 } else { (diam - 2).max(0) as f32 };
    let clip_path = build_round_path(card_rc.left as f32 + 1.0, card_rc.top as f32 + 1.0, w - 2.0, h - 2.0, d);
    if !clip_path.is_null() {
        GdipSetClipPath(g, clip_path, CombineModeReplace);
        let s = SCALE.get().max(0.5);
        let cx = card_rc.right as f32 - 6.0 * s;
        let cy = card_rc.top as f32 + 4.0 * s;
        let r = 82.0 * s;
        let mut glow_path: *mut GpPath = null_mut();
        if GdipCreatePath(FillModeAlternate, &mut glow_path) == 0 && !glow_path.is_null() {
            GdipAddPathEllipse(glow_path, cx - r, cy - r, r * 2.0, r * 2.0);
            let mut pbr: *mut GpPathGradient = null_mut();
            if GdipCreatePathGradientFromPath(glow_path, &mut pbr) == 0 && !pbr.is_null() {
                let center_alpha: u8 = if dark { 28 } else { 17 };
                let surround = argb(accent, 0);
                let mut count = 1i32;
                GdipSetPathGradientCenterColor(pbr, argb(accent, center_alpha));
                GdipSetPathGradientSurroundColorsWithCount(pbr, &surround, &mut count);
                GdipFillPath(g, pbr as *mut GpBrush, glow_path);
                GdipDeleteBrush(pbr as *mut GpBrush);
            }
            GdipDeletePath(glow_path);
        }
        GdipDeletePath(clip_path);
    }
    GdipDeleteGraphics(g);
}

/// Fills a subtly tinted footer band with a 1px top hairline divider, clipped inside the card border.
pub(in crate::fly::draw) unsafe fn draw_card_footer_band(
    dc: HDC,
    card_rc: RECT,
    footer_top_y: i32,
    diam: i32,
    fill_col: u32,
    div_col: u32,
) {
    let (w, h) = ((card_rc.right - card_rc.left) as f32, (card_rc.bottom - card_rc.top) as f32);
    if w <= 4.0 || h <= 4.0 {
        return;
    }
    let band_h = ((card_rc.bottom - 1) - footer_top_y).max(0) as f32;
    if band_h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let d = if style().square() { 0.0 } else { (diam - 2).max(0) as f32 };
    let clip_path = build_round_path(card_rc.left as f32 + 1.0, card_rc.top as f32 + 1.0, w - 2.0, h - 2.0, d);
    if !clip_path.is_null() {
        GdipSetClipPath(g, clip_path, CombineModeReplace);
        let x = card_rc.left as f32 + 1.0;
        let fw = w - 2.0;
        let y = footer_top_y as f32;
        let mut br: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(argb(fill_col, 255), &mut br) == 0 && !br.is_null() {
            GdipFillRectangle(g, br as *mut GpBrush, x, y, fw, band_h);
            GdipDeleteBrush(br as *mut GpBrush);
        }
        let mut dbr: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(argb(div_col, 255), &mut dbr) == 0 && !dbr.is_null() {
            GdipFillRectangle(g, dbr as *mut GpBrush, x, y, fw, 1.0);
            GdipDeleteBrush(dbr as *mut GpBrush);
        }
        GdipDeletePath(clip_path);
    }
    GdipDeleteGraphics(g);
}

/// Draws a vertical pill-capped gradient accent bar inside `rc`.
pub(in crate::fly::draw) unsafe fn draw_vertical_accent_bar(
    dc: HDC,
    rc: RECT,
    top_argb: u32,
    bot_argb: u32,
) {
    let (w, h) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let p1 = PointF { X: rc.left as f32, Y: rc.top as f32 };
    let p2 = PointF { X: rc.left as f32, Y: rc.bottom as f32 };
    let mut br: *mut GpLineGradient = null_mut();
    if GdipCreateLineBrush(&p1, &p2, top_argb, bot_argb, WrapModeTileFlipXY, &mut br) == 0 && !br.is_null() {
        let path = build_round_path(rc.left as f32, rc.top as f32, w, h, w);
        if !path.is_null() {
            GdipFillPath(g, br as *mut GpBrush, path);
            GdipDeletePath(path);
        }
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_tokens_produce_distinct_layered_surfaces_for_every_preset() {
        for pr in nativebar_common::style::COLOR_PRESETS {
            assert_ne!(pr.top, pr.paper, "preset {} top vs paper", pr.id);
        }
        let gt = glass_tokens();
        assert_ne!(gt.card_bg, gt.ink);
        assert_ne!(gt.accent, gt.on_accent);
    }

    #[test]
    #[ignore = "writes visual inspection PNGs when NATIVEBAR_SNAP_DIR is set"]
    fn render_v2_visual_snapshots() {
        let Some(out_dir) = std::env::var_os("NATIVEBAR_SNAP_DIR").map(std::path::PathBuf::from) else {
            return;
        };
        assert!(
            std::env::var_os("NATIVEBAR_TEST_ROOT").is_some(),
            "set NATIVEBAR_TEST_ROOT to an isolated temp dir so snapshots never touch C:\\ProgramData\\NativeBar"
        );
        std::fs::create_dir_all(&out_dir).unwrap();
        let test_root = std::path::PathBuf::from(std::env::var_os("NATIVEBAR_TEST_ROOT").unwrap());
        let _ = std::fs::create_dir_all(test_root.join("NativeBar"));
        let _ = std::fs::write(test_root.join("NativeBar").join("lang.txt"), "zh\n");
        let com_init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        unsafe {
            let mut tok = 0usize;
            let mut inp: GdiplusStartupInput = zeroed();
            inp.GdiplusVersion = 1;
            GdiplusStartup(&mut tok, &inp, null_mut());
        }
        let _guard = pin_test_guard();
        let prev_scale = SCALE.replace(1.5);
        let prev_room = BAR_ROOM.replace(sc(960));
        // Seed rich representative pins (6 apps + 2 folders) and todos for realistic visual audit
        let sys32 = |n: &str| format!(r"C:\Windows\System32\{n}");
        let seeded_pins = vec![
            crate::start_pins::StartItem::App(sys32("notepad.exe")),
            crate::start_pins::StartItem::App(sys32("calc.exe")),
            crate::start_pins::StartItem::App(sys32("mspaint.exe")),
            crate::start_pins::StartItem::App(r"C:\Windows\explorer.exe".into()),
            crate::start_pins::StartItem::App(sys32("cmd.exe")),
            crate::start_pins::StartItem::App(sys32(r"WindowsPowerShell\v1.0\powershell.exe")),
            crate::start_pins::StartItem::Group {
                name: "办公套件".into(),
                apps: vec![sys32("notepad.exe"), sys32("write.exe"), sys32("calc.exe"), sys32("mspaint.exe")],
            },
            crate::start_pins::StartItem::Group {
                name: "系统工具".into(),
                apps: vec![sys32("cmd.exe"), sys32("taskmgr.exe"), sys32("control.exe"), sys32("regedit.exe")],
            },
            crate::start_pins::StartItem::App(sys32("taskmgr.exe")),
            crate::start_pins::StartItem::App(sys32("snippingtool.exe")),
        ];
        // Preload real Windows shell icons into icon_service so headless snapshots show authentic app icons
        let pin_px = bento_pin_icon_px(crate::start_prefs::current().rows());
        let mini_px = bento_folder_mini_px(pin_px);
        let app_gen = APPS_GEN.load(Acquire);
        for item in &seeded_pins {
            unsafe {
                match item {
                    crate::start_pins::StartItem::App(path) => {
                        crate::icon_service::preload_start_icon_sync(&wide(path), app_gen, pin_px);
                    }
                    crate::start_pins::StartItem::Group { apps, .. } => {
                        for mpath in apps {
                            crate::icon_service::preload_start_icon_sync(&wide(mpath), app_gen, mini_px);
                        }
                    }
                }
            }
        }
        lock_pins().items = seeded_pins;
        PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));

        let today = local_ymd();
        let mut first_todo_id = 0u64;
        if let Some(id1) = crate::todo::add(today, "完善半透磨砂设计稿与阴影层次", Some((14, 30))) {
            first_todo_id = id1;
            crate::pomodoro::toggle_link_todo(id1);
        }
        if let Some(id2) = crate::todo::add(today, "确认固定应用行列数与悬浮文件夹效果", None) {
            crate::todo::toggle_done(id2);
        }
        let _ = crate::todo::add(today, "整理离线古诗词与节气词库", Some((17, 0)));
        let _ = crate::todo::add(today, "统一右侧快捷设置与日历样式", None);

        let render = |k: Kind, file: &str| unsafe {
            let (lw, lh) = size(k);
            let (w, h) = (sc(lw), sc(lh));
            let mut canvas = crate::surface::Surface::default();
            let sdc = GetDC(null_mut());
            assert!(canvas.resize(sdc, w, h, true));
            ReleaseDC(null_mut(), sdc);
            let cr = RECT { left: 0, top: 0, right: w, bottom: h };
            PatBlt(canvas.dc, 0, 0, w, h, BLACKNESS);
            paint_panel(k, &mut canvas, cr);
            GdiFlush();
            let mut bgra = std::slice::from_raw_parts(canvas.bits as *const u8, (w * h * 4) as usize).to_vec();
            for px in bgra.chunks_exact_mut(4) {
                px[3] = 255;
            }
            let frame = nativebar_ui::headless::OffscreenFrame {
                width: w,
                height: h,
                bgra,
                focus: nativebar_ui::focus::FocusTree::new(),
            };
            std::fs::write(out_dir.join(file), frame.to_png()).unwrap();
        };

        for (preset_id, tag) in [("sunset", "sunset"), ("iris", "iris"), ("graphite", "graphite")] {
            let pr = nativebar_common::style::preset_by_id(preset_id).unwrap();
            pr.apply();
            nativebar_common::style::reload();
            start_bento::set_theme_open(false);
            start_popovers::set_city_open(false);
            cal_todo_input::close_rem_picker();
            OVER.set(None);
            start_bento::invalidate_cache();
            render(Kind::Start, &format!("start_{tag}.png"));
            if tag == "graphite" && first_todo_id != 0 {
                crate::pomodoro::toggle_link_todo(first_todo_id);
                start_bento::invalidate_cache();
                render(Kind::Start, "start_graphite_unlinked.png");
                crate::pomodoro::toggle_link_todo(first_todo_id);
                start_bento::invalidate_cache();
            }
            if tag == "sunset" {
                start_bento::set_theme_open(true);
                start_bento::invalidate_cache();
                render(Kind::Start, "start_sunset_themes.png");
                start_bento::set_theme_open(false);

                OVER.set(Some(Act::Power(1)));
                start_bento::invalidate_cache();
                render(Kind::Start, "start_sunset_power_tip.png");

                OVER.set(Some(Act::StartPoemNote));
                start_bento::invalidate_cache();
                render(Kind::Start, "start_sunset_poetry_hover.png");

                if first_todo_id != 0 {
                    OVER.set(Some(Act::TodoLinkPomo(first_todo_id)));
                    start_bento::invalidate_cache();
                    render(Kind::Start, "start_sunset_todo_hover.png");
                }
                OVER.set(None);

                let fake = crate::todo::TodoItem {
                    id: 1, date: today, text: "完善半透磨砂设计稿".into(),
                    done: false, reminder: Some((14, 30)), reminded: false, pomos: 0,
                };
                cal_todo_input::toggle_edit_rem(&fake, 380);
                start_bento::invalidate_cache();
                render(Kind::Start, "start_sunset_rem_popover.png");
                cal_todo_input::close_rem_picker();

                start_popovers::set_city_open(true);
                start_bento::invalidate_cache();
                render(Kind::Start, "start_sunset_city_popover.png");
                start_popovers::set_city_open(false);
                start_bento::invalidate_cache();
            }
            if tag != "iris" {
                let now = unsafe { display_now() };
                CAL.set((now.wYear as i32, now.wMonth as i32));
                SELDAY.set((0, 0, 0));
                cal_cd_input::reset_on_open();
                render(Kind::Cal, &format!("cal_{tag}.png"));
                if tag == "graphite" {
                    let target = cal_todo_input::shift_day(today, 5);
                    let _ = crate::countdown::add("项目发布日", target);
                    cal_cd_input::open_for_day(target);
                    render(Kind::Cal, "cal_graphite_cd_open.png");
                    cal_cd_input::reset_on_open();
                }
            }
        }

        SCALE.set(prev_scale);
        BAR_ROOM.set(prev_room);
        crate::icon_service::close_start(APPS_GEN.load(Acquire));
        if com_init {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }

    #[test]
    #[ignore = "writes README visual assets when NATIVEBAR_README_SNAP_DIR is set"]
    fn render_readme_assets() {
        use nativebar_common::style::Style;
        let Some(out_dir) = std::env::var_os("NATIVEBAR_README_SNAP_DIR").map(std::path::PathBuf::from) else {
            return;
        };
        assert!(
            std::env::var_os("NATIVEBAR_TEST_ROOT").is_some(),
            "set NATIVEBAR_TEST_ROOT to an isolated temp dir so snapshots never touch C:\\ProgramData\\NativeBar"
        );
        std::fs::create_dir_all(&out_dir).unwrap();
        let data_dir = std::path::PathBuf::from(std::env::var_os("NATIVEBAR_TEST_ROOT").unwrap()).join("NativeBar");
        std::fs::create_dir_all(&data_dir).unwrap();
        let _ = std::fs::write(data_dir.join("lang.txt"), "zh\n");
        let _ = std::fs::write(data_dir.join("align-left.txt"), "0\n");
        let _ = std::fs::write(data_dir.join("start-left.txt"), "0\n");
        let _ = std::fs::write(data_dir.join("bar-opacity.txt"), "88\n");

        let com_init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        unsafe {
            let mut tok = 0usize;
            let mut inp: GdiplusStartupInput = zeroed();
            inp.GdiplusVersion = 1;
            GdiplusStartup(&mut tok, &inp, null_mut());
        }
        let _guard = pin_test_guard();
        let prev_scale = SCALE.replace(1.5);
        SCALE_BITS.store(1.5f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
        let prev_room = BAR_ROOM.replace(sc(960));

        // Seed realistic Windows app pins & running buttons for the taskbar showcase.
        let sys32 = |n: &str| format!(r"C:\Windows\System32\{n}");
        let bar_apps = [
            r"C:\Windows\explorer.exe".to_string(),
            sys32("notepad.exe"),
            sys32("calc.exe"),
            sys32("mspaint.exe"),
            sys32("cmd.exe"),
            sys32(r"WindowsPowerShell\v1.0\powershell.exe"),
            sys32("taskmgr.exe"),
        ];
        let mut seeded_bar_pins = Vec::new();
        let mut seeded_btns = vec![Btn { pin: None, wins: vec![], mon: 0, title: String::new() }];
        let icon_sz = bar_compact_icon();
        let active_hwnd = 0x51A0_0001usize as HWND;
        for (idx, path) in bar_apps.iter().enumerate() {
            let rev = crate::icon_service::next_pin();
            unsafe { crate::icon_service::preload_pin_icon_sync(rev, path, icon_sz); }
            seeded_bar_pins.push(Pin {
                lnk: wide(path),
                target: path.clone(),
                args: String::new(),
                aumid: String::new(),
                revision: rev,
            });
            let wins = match idx {
                0 => vec![active_hwnd],
                1 => vec![0x51A0_0002usize as HWND],
                4 => vec![0x51A0_0003usize as HWND],
                _ => vec![],
            };
            seeded_btns.push(Btn { pin: Some(idx), wins, mon: 0, title: String::new() });
        }
        PINS.set(seeded_bar_pins);
        PRIMARY_N.set(seeded_btns.len());
        BTNS.set(seeded_btns);
        buttons::model::set_test_foreground(active_hwnd);
        BAT.set((86, true));
        VOL.set((64, false));

        // Seed Start menu Bento pins & To-Dos in Simplified Chinese.
        let seeded_start = vec![
            crate::start_pins::StartItem::App(sys32("notepad.exe")),
            crate::start_pins::StartItem::App(sys32("calc.exe")),
            crate::start_pins::StartItem::App(sys32("mspaint.exe")),
            crate::start_pins::StartItem::App(r"C:\Windows\explorer.exe".into()),
            crate::start_pins::StartItem::App(sys32("cmd.exe")),
            crate::start_pins::StartItem::App(sys32(r"WindowsPowerShell\v1.0\powershell.exe")),
            crate::start_pins::StartItem::Group {
                name: "办公套件".into(),
                apps: vec![sys32("notepad.exe"), sys32("write.exe"), sys32("calc.exe"), sys32("mspaint.exe")],
            },
            crate::start_pins::StartItem::Group {
                name: "系统工具".into(),
                apps: vec![sys32("cmd.exe"), sys32("taskmgr.exe"), sys32("control.exe"), sys32("regedit.exe")],
            },
        ];
        let pin_px = bento_pin_icon_px(crate::start_prefs::current().rows());
        let mini_px = bento_folder_mini_px(pin_px);
        let app_gen = APPS_GEN.load(Acquire);
        for item in &seeded_start {
            unsafe {
                match item {
                    crate::start_pins::StartItem::App(p) => { crate::icon_service::preload_start_icon_sync(&wide(p), app_gen, pin_px); }
                    crate::start_pins::StartItem::Group { apps, .. } => {
                        for mp in apps { crate::icon_service::preload_start_icon_sync(&wide(mp), app_gen, mini_px); }
                    }
                }
            }
        }
        lock_pins().items = seeded_start;
        PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));

        let today = local_ymd();
        if let Some(id1) = crate::todo::add(today, "完善 NativeBar 1.0 发布说明", Some((14, 30))) {
            crate::pomodoro::toggle_link_todo(id1);
        }
        if let Some(id2) = crate::todo::add(today, "更新应用图标与品牌 Logo", None) {
            crate::todo::toggle_done(id2);
        }
        let _ = crate::todo::add(today, "打包发布 GitHub Release", Some((17, 0)));

        let write_bar = |name: &str, w: i32, h: i32, alpha: u8| unsafe {
            let bgra = crate::paint::render_bar_bgra(w, h, alpha);
            std::fs::write(out_dir.join(format!("{name}.bgra")), &bgra).unwrap();
            std::fs::write(out_dir.join(format!("{name}.meta")), format!("{w}x{h}")).unwrap();
        };

        let render_panel = |k: Kind, file: &str| unsafe {
            let (lw, lh) = size(k);
            let (w, h) = (sc(lw), sc(lh));
            let mut canvas = crate::surface::Surface::default();
            let sdc = GetDC(null_mut());
            assert!(canvas.resize(sdc, w, h, true));
            ReleaseDC(null_mut(), sdc);
            let cr = RECT { left: 0, top: 0, right: w, bottom: h };
            PatBlt(canvas.dc, 0, 0, w, h, BLACKNESS);
            paint_panel(k, &mut canvas, cr);
            GdiFlush();
            let mut bgra = std::slice::from_raw_parts(canvas.bits as *const u8, (w * h * 4) as usize).to_vec();
            for px in bgra.chunks_exact_mut(4) { px[3] = 255; }
            let frame = nativebar_ui::headless::OffscreenFrame {
                width: w, height: h, bgra, focus: nativebar_ui::focus::FocusTree::new(),
            };
            std::fs::write(out_dir.join(file), frame.to_png()).unwrap();
        };

        let set_style = |style_name: &str, floating: bool, opacity: u8| {
            let _ = std::fs::write(data_dir.join("style.txt"), format!("{style_name}\n"));
            let _ = std::fs::write(data_dir.join("floating.txt"), if floating { "1\n" } else { "0\n" });
            let _ = std::fs::write(data_dir.join("bar-opacity.txt"), format!("{opacity}\n"));
            nativebar_common::style::reload();
            nativebar_common::style::side();
            std::thread::sleep(std::time::Duration::from_millis(1100));
            nativebar_common::style::reload();
        };

        let bar_h = bar_h();
        nativebar_common::with_language(i18n::Lang::Zh, || {
            for (file_tag, style_name, st_enum, floating, opacity, bw) in [
                ("normal", "normal", Style::Normal, false, 96u8, 1280i32),
                ("dock", "dock", Style::Dock, true, 88u8, 1040i32),
                ("win11_light", "win11-light", Style::Win11Light, false, 88u8, 1280i32),
                ("win11_dark", "win11-dark", Style::Win11Dark, false, 88u8, 1280i32),
            ] {
                set_style(style_name, floating, opacity);
                let alpha = if opacity >= 100 { 255 } else { ((255 * opacity as u32) / 100) as u8 };
                write_bar(&format!("bar_{file_tag}"), bw, bar_h, alpha);
                let png = crate::settings::render_studio_png(st_enum, 1.0, 0, i18n::Lang::Zh);
                std::fs::write(out_dir.join(format!("studio_{file_tag}.png")), png).unwrap();
            }

            // Hero assets at 1920px wide (Win11Dark, crisp glass, balanced Start + Studio).
            set_style("win11-dark", false, 88);
            write_bar("bar_hero", 1920, bar_h, ((255 * 88u32) / 100) as u8);
            let hero_studio = crate::settings::render_studio_png(Style::Win11Dark, 1.15, 0, i18n::Lang::Zh);
            std::fs::write(out_dir.join("studio_hero.png"), hero_studio).unwrap();

            crate::weather::seed_demo_snapshot();
            SCALE.set(1.25);
            SCALE_BITS.store(1.25f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
            start_bento::set_theme_open(false);
            start_popovers::set_city_open(false);
            cal_todo_input::close_rem_picker();
            OVER.set(None);
            start_bento::invalidate_cache();
            render_panel(Kind::Start, "start_hero.png");
        });

        SCALE.set(prev_scale);
        BAR_ROOM.set(prev_room);
        crate::icon_service::close_start(APPS_GEN.load(Acquire));
        if com_init {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}
