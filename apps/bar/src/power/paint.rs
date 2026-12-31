use super::*;
use windows_sys::Win32::Graphics::GdiPlus::{
    CombineModeReplace, GdipAddPathLine, GdipCreateLineBrushFromRectWithAngle,
    GdipDrawPath, GdipFillRectangle, GdipResetClip, GdipSetClipPath,
    GpLineGradient, RectF, WrapModeTileFlipXY,
};

fn argb(c: u32, a: u8) -> u32 {
    ((a as u32) << 24) | ((c & 255) << 16) | (c & 0xFF00) | ((c >> 16) & 255)
}

/// The buttons that share the row with Start and the apps, without the hidden ones (#277).
pub(crate) fn lead_keys() -> &'static [i32] {
    if opt(Opt::NoTaskView) == 0 { &[TASKVIEW] } else { &[] }
}

/// The icon font at `px` device pixels, or `fallback`.
pub(crate) unsafe fn symbol_font(px: i32, fallback: HFONT) -> HFONT {
    thread_local! {
        static NAV_FONTS: Cell<[(u64, HFONT); 4]> = const { Cell::new([(0, null_mut()); 4]) };
    }
    let face = nativebar_common::style::icon_face();
    let key = key_of((px, face));
    let cache = NAV_FONTS.get();
    if let Some((_, font)) = cache.iter().find(|(k, _)| *k == key) { return *font; }
    let font = CreateFontW(-px, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    if font.is_null() { return fallback; }
    let [first, second, third, (_, old)] = cache;
    NAV_FONTS.set([(key, font), first, second, third]);
    if !old.is_null() { DeleteObject(old); }
    font
}

/// The `glyph` of a one-slot button in `cell`, over its highlight.
pub(crate) unsafe fn lead_icon(dc: HDC, glyph: &str, cell: RECT, hot: bool, f_glyph: HFONT) {
    SelectObject(dc, f_glyph);
    text(dc, glyph, cell, if hot { icon_ink() } else { mix(pal().dim, icon_ink(), 0.5) }, DT_CENTER);
}

/// Computed geometry for the two layered rounded cards of the Fluent Task View icon.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TaskViewMetrics {
    pub(crate) back: [f32; 4],  // x, y, w, h
    pub(crate) front: [f32; 4], // x, y, w, h
    pub(crate) rad: f32,
    pub(crate) stroke: f32,
}

/// Pure layout calculation matching the Win11 Start logo (~21 px) and app icons (24 px) at 100% scale.
pub(crate) fn taskview_metrics(rc: RECT, icon_px: i32, scale: f32, hover: f32, press: f32, square: bool) -> TaskViewMetrics {
    let scale = scale.max(0.5);
    let slot = (rc.right - rc.left).min(rc.bottom - rc.top).max(1) as f32;
    let margin = (2.0 * scale).max(1.0);
    let max_span = (slot - 2.0 * margin).max(6.0);
    let base_w = (icon_px as f32 * 0.92).max(16.0 * scale).min(max_span);
    let base_h = (base_w * 0.82).min(max_span);
    let k = (1.0 + 0.04 * hover) * (1.0 - 0.12 * press);
    let w = (base_w * k).min(max_span);
    let h = (base_h * k).min(max_span);
    let card_w = w * 0.68;
    let card_h = h * 0.68;
    let rad = if square { 0.0 } else { (card_h * 0.24).clamp(2.0 * scale, 4.5 * scale) };
    let stroke = (1.0 * scale).clamp(1.0, 2.2);
    let cx = (rc.left + rc.right) as f32 * 0.5;
    let cy = (rc.top + rc.bottom) as f32 * 0.5;
    let spread = (1.1 * scale * hover).min(((max_span - w) * 0.35).max(0.0));
    let bx = cx - w * 0.5 - spread * 0.55;
    let by = cy + h * 0.5 - card_h + spread * 0.35;
    let fx = cx + w * 0.5 - card_w + spread * 0.55;
    let fy = cy - h * 0.5 - spread * 0.35;
    let clamp_xy = |x: f32, y: f32| {
        let min_x = rc.left as f32 + margin;
        let max_x = rc.right as f32 - margin - card_w;
        let min_y = rc.top as f32 + margin;
        let max_y = rc.bottom as f32 - margin - card_h;
        (
            if min_x <= max_x { x.clamp(min_x, max_x) } else { cx - card_w * 0.5 },
            if min_y <= max_y { y.clamp(min_y, max_y) } else { cy - card_h * 0.5 },
        )
    };
    let (bx, by) = clamp_xy(bx, by);
    let (fx, fy) = clamp_xy(fx, fy);
    TaskViewMetrics {
        back: [bx, by, card_w, card_h],
        front: [fx, fy, card_w, card_h],
        rad,
        stroke,
    }
}

unsafe fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, rad: f32) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) != 0 || path.is_null() {
        return null_mut();
    }
    if rad > 0.5 {
        let d = (rad * 2.0).min(w).min(h).max(1.0);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    } else {
        GdipAddPathLine(path, x, y, x + w, y);
        GdipAddPathLine(path, x + w, y, x + w, y + h);
        GdipAddPathLine(path, x + w, y + h, x, y + h);
    }
    GdipClosePathFigure(path);
    path
}

/// Paints the redesigned Fluent layered-card Task View vector icon inside `rc`.
pub(crate) unsafe fn draw_taskview_icon(dc: HDC, rc: RECT, hover: f32, press: f32) {
    let scale = display_scale().max(0.5);
    let m = taskview_metrics(rc, icon_px(), scale, hover, press, style().square());
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        let to_rect = |[x, y, w, h]: [f32; 4]| RECT {
            left: x.round() as i32,
            top: y.round() as i32,
            right: (x + w).round() as i32,
            bottom: (y + h).round() as i32,
        };
        let rad = (m.rad * 2.0).round() as i32;
        fill(dc, to_rect(m.back), mix(pal().bg, icon_ink(), 0.30), rad);
        fill(dc, to_rect(m.front), mix(icon_ink(), pal().accent, 0.35), rad);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

    let [bx, by, bw, bh] = m.back;
    let [fx, fy, fw, fh] = m.front;
    let back_path = rounded_rect_path(bx, by, bw, bh, m.rad);
    let front_path = rounded_rect_path(fx, fy, fw, fh, m.rad);
    if back_path.is_null() || front_path.is_null() {
        if !back_path.is_null() { GdipDeletePath(back_path); }
        if !front_path.is_null() { GdipDeletePath(front_path); }
        GdipDeleteGraphics(g);
        return;
    }

    if nativebar_common::style::high_contrast() {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(icon_ink(), 255), (1.5 * m.stroke).max(1.2), UnitPixel, &mut pen) == 0 && !pen.is_null() {
            GdipDrawPath(g, pen, back_path);
            GdipDeletePen(pen);
        }
        let mut bg_br: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(argb(pal().bg, 255), &mut bg_br) == 0 && !bg_br.is_null() {
            GdipFillPath(g, bg_br as *mut GpBrush, front_path);
            GdipDeleteBrush(bg_br as *mut GpBrush);
        }
        let front_ink = if hover > 0.5 { pal().accent } else { icon_ink() };
        let mut fpen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(front_ink, 255), (1.5 * m.stroke).max(1.2), UnitPixel, &mut fpen) == 0 && !fpen.is_null() {
            GdipDrawPath(g, fpen, front_path);
            let inset = (2.2 * scale).min(fw * 0.25);
            let bar_y = fy + (3.2 * scale).min(fh * 0.35);
            GdipDrawLine(g, fpen, fx + inset, bar_y, fx + fw - inset, bar_y);
            GdipDeletePen(fpen);
        }
    } else {
        let light = style().light();
        let (back_top, back_bot) = if light {
            (mix(pal().bg, icon_ink(), 0.18 + 0.05 * hover), mix(pal().bg, icon_ink(), 0.28 + 0.06 * hover))
        } else {
            (mix(pal().bg, icon_ink(), 0.30 + 0.06 * hover), mix(pal().bg, icon_ink(), 0.20 + 0.04 * hover))
        };
        let back_rf = RectF { X: bx, Y: by, Width: bw, Height: bh };
        let mut back_grad: *mut GpLineGradient = null_mut();
        if GdipCreateLineBrushFromRectWithAngle(&back_rf, argb(back_top, 255), argb(back_bot, 255), 90.0, 0, WrapModeTileFlipXY, &mut back_grad) == 0 && !back_grad.is_null() {
            GdipFillPath(g, back_grad as *mut GpBrush, back_path);
            GdipDeleteBrush(back_grad as *mut GpBrush);
        }
        let back_rim = mix(pal().bg, icon_ink(), 0.54 + 0.12 * hover);
        let mut bpen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(back_rim, 255), m.stroke, UnitPixel, &mut bpen) == 0 && !bpen.is_null() {
            GdipDrawPath(g, bpen, back_path);
            GdipDeletePen(bpen);
        }

        // Clipped elevation shadow strictly inside the back card so nothing bleeds onto the bar backdrop.
        GdipSetClipPath(g, back_path, CombineModeReplace);
        let shadow_path = rounded_rect_path(fx - 0.5 * scale, fy + 0.7 * scale, fw + 0.4 * scale, fh + 0.4 * scale, m.rad);
        if !shadow_path.is_null() {
            let mut sbr: *mut GpSolidFill = null_mut();
            let shadow_a = if light { 55 } else { 115 };
            if GdipCreateSolidFill(argb(rgb(0, 0, 0), shadow_a), &mut sbr) == 0 && !sbr.is_null() {
                GdipFillPath(g, sbr as *mut GpBrush, shadow_path);
                GdipDeleteBrush(sbr as *mut GpBrush);
            }
            GdipDeletePath(shadow_path);
        }
        GdipResetClip(g);

        // Front card: opaque Fluent gradient tinted gently toward the active accent color.
        let (front_top, front_bot) = if light {
            (
                mix(mix(icon_ink(), pal().accent, 0.24), pal().accent, 0.65 * hover),
                mix(mix(icon_ink(), pal().accent, 0.46), mix(pal().accent, pal().text, 0.15), 0.65 * hover),
            )
        } else {
            (
                mix(mix(icon_ink(), pal().accent, 0.20), mix(pal().text, pal().accent, 0.25), hover),
                mix(mix(icon_ink(), pal().accent, 0.42), mix(pal().accent, pal().text, 0.12), hover),
            )
        };
        let front_rf = RectF { X: fx, Y: fy, Width: fw, Height: fh };
        let mut front_grad: *mut GpLineGradient = null_mut();
        if GdipCreateLineBrushFromRectWithAngle(&front_rf, argb(front_top, 255), argb(front_bot, 255), 135.0, 0, WrapModeTileFlipXY, &mut front_grad) == 0 && !front_grad.is_null() {
            GdipFillPath(g, front_grad as *mut GpBrush, front_path);
            GdipDeleteBrush(front_grad as *mut GpBrush);
        }

        // Subtle top specular highlight strip clipped inside the front window card.
        GdipSetClipPath(g, front_path, CombineModeReplace);
        let mut hbr: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(argb(rgb(255, 255, 255), if light { 60 } else { 85 }), &mut hbr) == 0 && !hbr.is_null() {
            GdipFillRectangle(g, hbr as *mut GpBrush, fx, fy, fw, (1.8 * scale).max(1.2));
            GdipDeleteBrush(hbr as *mut GpBrush);
        }
        GdipResetClip(g);

        let front_rim = if light {
            argb(mix(icon_ink(), pal().accent, 0.5), 110)
        } else {
            argb(rgb(255, 255, 255), 85)
        };
        let mut fpen: *mut GpPen = null_mut();
        if GdipCreatePen1(front_rim, (m.stroke * 0.9).max(0.8), UnitPixel, &mut fpen) == 0 && !fpen.is_null() {
            GdipDrawPath(g, fpen, front_path);
            GdipDeletePen(fpen);
        }
    }

    GdipDeletePath(front_path);
    GdipDeletePath(back_path);
    GdipDeleteGraphics(g);
}

/// The gear and Task View; `cell(start, len)` is a button's rectangle along the bar.
pub(crate) unsafe fn paint_lead(dc: HDC, l: &Layout, hot: i32, f_glyph: HFONT, cell: impl Fn(i32, i32) -> RECT) {
    if gear_on_bar() {
        let rc = cell(l.gear_x, sc(GEAR_X.1));
        glow(dc, GEAR, hot == GEAR, rc, pal().bg, pal().hover, sc(8));
        lead_icon(dc, "\u{E713}", rc, hot == GEAR, f_glyph);
    }
    if let Some(at) = l.lead_pos(TASKVIEW) {
        let rc = cell(at, l.bw);
        let (th, tp) = (hv(TASKVIEW, hot == TASKVIEW), press_t(TASKVIEW));
        if th > 0.01 || tp > 0.0 {
            fill(dc, rc, mix(mix(pal().bg, pal().hover, th), pal().accent, 0.5 * tp), bar_btn_rad());
        }
        draw_taskview_icon(dc, rc, th, tp);
        if startup::standalone() {
            // Overlay a single digit without changing hit targets or bar layout.
            let n = workspaces::active_index().min(8);
            let side = sc(16).min(rc.right - rc.left).min(rc.bottom - rc.top);
            let r = RECT { left: rc.right - side, top: rc.bottom - side, ..rc };
            let bg = pal().accent;
            fill(dc, r, bg, side / 2);
            let ink = nativebar_ui::ensure_contrast(0xffffff, bg, 4.6);
            let old = SelectObject(dc, bar_fonts()[0]);
            text(dc, ["1","2","3","4","5","6","7","8","9"][n], r, ink, DT_CENTER);
            SelectObject(dc, old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taskview_metrics_matches_navigation_scale_and_never_clips() {
        let r1 = RECT { left: 0, top: 0, right: 44, bottom: 40 };
        let rest = taskview_metrics(r1, 24, 1.0, 0.0, 0.0, false);
        let span_w = (rest.front[0] + rest.front[2]) - rest.back[0];
        assert!((21.0..=23.5).contains(&span_w), "1x span_w={span_w}");

        let r2 = RECT { left: 0, top: 0, right: 88, bottom: 80 };
        let m2 = taskview_metrics(r2, 48, 2.0, 0.0, 0.0, false);
        let span_w2 = (m2.front[0] + m2.front[2]) - m2.back[0];
        assert!((42.0..=47.0).contains(&span_w2), "2x span_w2={span_w2}");

        let hovered = taskview_metrics(r1, 24, 1.0, 1.0, 0.0, false);
        assert!(hovered.front[0] > rest.front[0], "hover should shift front card right");
        assert!(hovered.front[1] < rest.front[1], "hover should shift front card up");
        assert!(hovered.back[0] < rest.back[0], "hover should shift back card left");
        assert!(hovered.back[1] > rest.back[1], "hover should shift back card down");

        let pressed = taskview_metrics(r1, 24, 1.0, 0.0, 1.0, false);
        assert!(pressed.front[2] < rest.front[2], "press should squeeze cards");
        assert!(pressed.front[3] < rest.front[3], "press should squeeze cards");

        for slot in [12, 18, 24] {
            let rc = RECT { left: 0, top: 0, right: slot, bottom: slot };
            let m = taskview_metrics(rc, 24, 1.0, 1.0, 0.0, false);
            for card in [m.back, m.front] {
                assert!(card[0] >= rc.left as f32 && card[1] >= rc.top as f32, "slot={slot} card={card:?}");
                assert!(card[0] + card[2] <= rc.right as f32 + 0.01 && card[1] + card[3] <= rc.bottom as f32 + 0.01, "slot={slot} card={card:?}");
            }
        }
        assert_eq!(taskview_metrics(r1, 24, 1.0, 0.0, 0.0, true).rad, 0.0);
    }

    #[test]
    fn taskview_icon_renders_non_empty_pixels_across_scales() {
        unsafe {
            crate::main_tests::init_gdiplus();
            let prev_scale = SCALE.replace(1.0);
            let slot = Cell::new(FrameBuf::EMPTY);
            for (scale, min_px) in [(1.0_f32, 60usize), (2.0_f32, 200usize)] {
                SCALE.set(scale);
                let w = sc(44);
                let h = sc(40);
                let rc = RECT { left: 0, top: 0, right: w, bottom: h };
                let (dc, bits) = frame_buffer(&slot, null_mut(), w, h, true);
                assert!(!dc.is_null() && !bits.is_null());
                let bg = 0x0018_2028u32;
                let count = (w * h) as usize;

                std::slice::from_raw_parts_mut(bits, count).fill(bg);
                draw_taskview_icon(dc, rc, 0.0, 0.0);
                GdiFlush();
                let rest_buf = std::slice::from_raw_parts(bits, count).to_vec();
                let changed = rest_buf.iter().filter(|&&p| (p & 0x00FF_FFFF) != bg).count();
                assert!(changed > min_px, "scale={scale}: taskview icon drew too few pixels ({changed})");

                std::slice::from_raw_parts_mut(bits, count).fill(bg);
                draw_taskview_icon(dc, rc, 1.0, 0.0);
                GdiFlush();
                let hover_buf = std::slice::from_raw_parts(bits, count);
                let diff = rest_buf.iter().zip(hover_buf).filter(|(a, b)| a != b).count();
                assert!(diff > 0, "scale={scale}: hover state should change rendered pixels");
            }
            slot.get().release();
            SCALE.set(prev_scale);
        }
    }
}
