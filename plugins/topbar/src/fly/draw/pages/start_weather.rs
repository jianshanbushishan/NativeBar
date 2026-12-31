#![allow(unsafe_op_in_unsafe_fn)]
//! Weather card, including stale and unavailable states.

use super::*;
use crate::fly::start_bento::{BentoLayout, to_phys};
use windows_sys::Win32::Graphics::GdiPlus::{
    GdipAddPathBezier, GdipAddPathLine, GdipCreateLineBrush, GdipDrawEllipse, GdipDrawPath, GdipFillPath, GdipSetPenEndCap, GdipSetPenStartCap, GpLineGradient, LineCapRound, PointF, WrapModeTileFlipXY,
};

// Fixed slots correspond to the hero and each label/value pair, with a fixed type style per slot.
// Keep only the current strings, never a history of observed weather or device contexts.
#[derive(Default)]
struct Widths {
    face: &'static str,
    scale: u32,
    cells: [(String, i32); 7],
}
thread_local! { static WIDTHS: RefCell<Widths> = RefCell::new(Widths::default()); }
pub(in crate::fly::draw) fn reset_widths() { WIDTHS.set(Widths::default()); }
unsafe fn width(dc: HDC, slot: usize, text: &str) -> i32 {
    WIDTHS.with_borrow_mut(|cache| {
        let (face, scale) = (ui_face(), SCALE.get().to_bits());
        if cache.face != face || cache.scale != scale {
            *cache = Widths { face, scale, ..Default::default() };
        }
        let cell = &mut cache.cells[slot];
        if cell.0 != text {
            cell.1 = winrust_common::dwrite::measure_text(dc, text, 0, DT_SINGLELINE | DT_NOPREFIX).0;
            text.clone_into(&mut cell.0);
        }
        cell.1
    })
}

unsafe fn draw_location_pin(dc: HDC, cx: f32, cy: f32, s: f32, col: u32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let mut pen: *mut GpPen = null_mut();
    if GdipCreatePen1(argb(col, 240), (1.3 * s).max(1.1), UnitPixel, &mut pen) == 0 && !pen.is_null() {
        let r_head = 3.4 * s;
        GdipDrawEllipse(g, pen, cx - r_head, cy - 4.4 * s, r_head * 2.0, r_head * 2.0);
        GdipDrawLine(g, pen, cx - r_head * 0.78, cy - 1.6 * s, cx, cy + 4.4 * s);
        GdipDrawLine(g, pen, cx + r_head * 0.78, cy - 1.6 * s, cx, cy + 4.4 * s);
        GdipDeletePen(pen);
    }
    let mut br: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(argb(col, 240), &mut br) == 0 && !br.is_null() {
        let d = (2.1 * s).max(2.0);
        GdipFillEllipse(g, br as *mut GpBrush, cx - d * 0.5, cy - 1.0 * s - d * 0.5, d, d);
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
}

unsafe fn draw_weather_icon(dc: HDC, rc: RECT, kind: crate::weather::WeatherKind, dark: bool) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let x = rc.left as f32;
    let y = rc.top as f32;
    let w = (rc.right - rc.left) as f32;
    let h = (rc.bottom - rc.top) as f32;

    let fill_sun = |g: *mut GpGraphics, cx: f32, cy: f32, r_core: f32| {
        // Soft warm ambient halo
        let mut hbr: *mut GpSolidFill = null_mut();
        if GdipCreateSolidFill(argb(rgb(244, 178, 78), 42), &mut hbr) == 0 && !hbr.is_null() {
            let hr = r_core * 1.52;
            GdipFillEllipse(g, hbr as *mut GpBrush, cx - hr, cy - hr, hr * 2.0, hr * 2.0);
            GdipDeleteBrush(hbr as *mut GpBrush);
        }
        // Warm golden gradient orb
        let p1 = PointF { X: cx - r_core, Y: cy - r_core };
        let p2 = PointF { X: cx + r_core, Y: cy + r_core };
        let mut lbr: *mut GpLineGradient = null_mut();
        if GdipCreateLineBrush(&p1, &p2, argb(rgb(255, 232, 163), 255), argb(rgb(220, 130, 48), 255), WrapModeTileFlipXY, &mut lbr) == 0 && !lbr.is_null() {
            GdipFillEllipse(g, lbr as *mut GpBrush, cx - r_core, cy - r_core, r_core * 2.0, r_core * 2.0);
            GdipDeleteBrush(lbr as *mut GpBrush);
        }
    };

    let fill_cloud = |g: *mut GpGraphics, ox: f32, oy: f32, cw: f32, ch: f32| {
        // Fully opaque vertical frost gradient prevents internal overlap seams between lobes
        let top_col = if dark { argb(rgb(232, 239, 248), 255) } else { argb(rgb(255, 255, 255), 255) };
        let bot_col = if dark { argb(rgb(164, 182, 206), 255) } else { argb(rgb(214, 223, 235), 255) };
        let p1 = PointF { X: ox, Y: oy };
        let p2 = PointF { X: ox, Y: oy + ch };
        let mut lbr: *mut GpLineGradient = null_mut();
        if GdipCreateLineBrush(&p1, &p2, top_col, bot_col, WrapModeTileFlipXY, &mut lbr) == 0 && !lbr.is_null() {
            // Smooth multi-lobe cloud silhouette with clean rounded pill base
            GdipFillEllipse(g, lbr as *mut GpBrush, ox, oy + ch * 0.34, cw * 0.44, ch * 0.66);
            GdipFillEllipse(g, lbr as *mut GpBrush, ox + cw * 0.20, oy, cw * 0.54, ch * 0.88);
            GdipFillEllipse(g, lbr as *mut GpBrush, ox + cw * 0.56, oy + ch * 0.28, cw * 0.44, ch * 0.72);
            windows_sys::Win32::Graphics::GdiPlus::GdipFillRectangle(g, lbr as *mut GpBrush, ox + cw * 0.22, oy + ch * 0.56, cw * 0.56, ch * 0.44);
            GdipDeleteBrush(lbr as *mut GpBrush);
        }
    };

    match kind {
        crate::weather::WeatherKind::Clear => {
            fill_sun(g, x + w * 0.52, y + h * 0.48, w.min(h) * 0.28);
        }
        crate::weather::WeatherKind::PartlyCloudy => {
            fill_sun(g, x + w * 0.62, y + h * 0.34, w.min(h) * 0.21);
            fill_cloud(g, x + w * 0.14, y + h * 0.34, w * 0.70, h * 0.46);
        }
        crate::weather::WeatherKind::Cloudy => {
            fill_cloud(g, x + w * 0.12, y + h * 0.26, w * 0.76, h * 0.52);
        }
        crate::weather::WeatherKind::Rain | crate::weather::WeatherKind::Snow => {
            fill_cloud(g, x + w * 0.14, y + h * 0.14, w * 0.72, h * 0.48);
            if kind == crate::weather::WeatherKind::Rain {
                let mut pen: *mut GpPen = null_mut();
                if GdipCreatePen1(argb(rgb(96, 165, 250), 235), (w * 0.04).max(1.8), UnitPixel, &mut pen) == 0 && !pen.is_null() {
                    GdipSetPenStartCap(pen, LineCapRound);
                    GdipSetPenEndCap(pen, LineCapRound);
                    for i in 0..3 {
                        let rx = x + w * (0.34 + i as f32 * 0.18);
                        GdipDrawLine(g, pen, rx, y + h * 0.68, rx - w * 0.05, y + h * 0.85);
                    }
                    GdipDeletePen(pen);
                }
            } else {
                let mut br: *mut GpSolidFill = null_mut();
                if GdipCreateSolidFill(argb(rgb(219, 234, 254), 240), &mut br) == 0 && !br.is_null() {
                    let d = (w * 0.09).max(3.5);
                    for i in 0..3 {
                        let rx = x + w * (0.30 + i as f32 * 0.18);
                        GdipFillEllipse(g, br as *mut GpBrush, rx, y + h * (0.68 + (i % 2) as f32 * 0.08), d, d);
                    }
                    GdipDeleteBrush(br as *mut GpBrush);
                }
            }
        }
    }
    GdipDeleteGraphics(g);
}

/// Smooth cubic Bezier temperature sparkline with vertical gradient fill & hollow future nodes (exact V2 SVG).
unsafe fn draw_temp_curve(dc: HDC, rc: RECT, temps: [i32; 4], accent: u32, node_bg: u32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let s = SCALE.get().max(0.5);
    let min_t = *temps.iter().min().unwrap_or(&0);
    let max_t = *temps.iter().max().unwrap_or(&1);
    let span = (max_t - min_t).max(1) as f32;
    let w = (rc.right - rc.left) as f32;
    let h = (rc.bottom - rc.top) as f32;
    let pad_top = 4.5 * s;
    let pad_bot = 5.5 * s;
    let pts: [(f32, f32); 4] = std::array::from_fn(|i| {
        let px = rc.left as f32 + w * (i as f32 + 0.5) / 4.0;
        let norm = (temps[i] - min_t) as f32 / span;
        let py = rc.bottom as f32 - pad_bot - norm * (h - pad_top - pad_bot).max(2.0);
        (px, py)
    });

    // Build smooth cubic Bezier curve + closed gradient area fill underneath
    let mut curve: *mut GpPath = null_mut();
    let mut area: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut curve) == 0 && !curve.is_null()
        && GdipCreatePath(FillModeAlternate, &mut area) == 0 && !area.is_null()
    {
        for i in 1..4 {
            let (x0, y0) = pts[i - 1];
            let (x1, y1) = pts[i];
            let mx = (x0 + x1) * 0.5;
            GdipAddPathBezier(curve, x0, y0, mx, y0, mx, y1, x1, y1);
            GdipAddPathBezier(area, x0, y0, mx, y0, mx, y1, x1, y1);
        }
        GdipAddPathLine(area, pts[3].0, pts[3].1, pts[3].0, rc.bottom as f32);
        GdipAddPathLine(area, pts[3].0, rc.bottom as f32, pts[0].0, rc.bottom as f32);
        GdipClosePathFigure(area);

        // Soft vertical gradient fill (`accent` 24% -> 0%)
        let p1 = PointF { X: rc.left as f32, Y: rc.top as f32 };
        let p2 = PointF { X: rc.left as f32, Y: rc.bottom as f32 };
        let mut fbr: *mut GpLineGradient = null_mut();
        if GdipCreateLineBrush(&p1, &p2, argb(accent, 60), argb(accent, 0), WrapModeTileFlipXY, &mut fbr) == 0 && !fbr.is_null() {
            GdipFillPath(g, fbr as *mut GpBrush, area);
            GdipDeleteBrush(fbr as *mut GpBrush);
        }

        // Smooth 1.8px rounded stroke
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(accent, 235), (1.8 * s).max(1.4), UnitPixel, &mut pen) == 0 && !pen.is_null() {
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipDrawPath(g, pen, curve);
            GdipDeletePen(pen);
        }
        GdipDeletePath(curve);
        GdipDeletePath(area);
    }

    // Active node 0: solid accent with soft ambient halo; nodes 1..3: hollow paper-filled rings
    let r0 = (3.2 * s).max(3.0);
    let r1 = (2.3 * s).max(2.2);
    let mut halo: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(argb(accent, 48), &mut halo) == 0 && !halo.is_null() {
        let hr = r0 * 1.9;
        GdipFillEllipse(g, halo as *mut GpBrush, pts[0].0 - hr, pts[0].1 - hr, hr * 2.0, hr * 2.0);
        GdipDeleteBrush(halo as *mut GpBrush);
    }
    let mut solid: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(argb(accent, 255), &mut solid) == 0 && !solid.is_null() {
        GdipFillEllipse(g, solid as *mut GpBrush, pts[0].0 - r0, pts[0].1 - r0, r0 * 2.0, r0 * 2.0);
        GdipDeleteBrush(solid as *mut GpBrush);
    }
    let mut bg_br: *mut GpSolidFill = null_mut();
    let mut ring_pen: *mut GpPen = null_mut();
    if GdipCreateSolidFill(argb(node_bg, 255), &mut bg_br) == 0 && !bg_br.is_null()
        && GdipCreatePen1(argb(accent, 240), (1.5 * s).max(1.3), UnitPixel, &mut ring_pen) == 0 && !ring_pen.is_null()
    {
        for &(px, py) in &pts[1..] {
            GdipFillEllipse(g, bg_br as *mut GpBrush, px - r1, py - r1, r1 * 2.0, r1 * 2.0);
            GdipDrawEllipse(g, ring_pen, px - r1, py - r1, r1 * 2.0, r1 * 2.0);
        }
        GdipDeleteBrush(bg_br as *mut GpBrush);
        GdipDeletePen(ring_pen);
    }
    GdipDeleteGraphics(g);
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_weather_card(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    _f_small: HFONT,
    f_semi: HFONT,
    f_hero: HFONT,
    f_tiny: HFONT,
) {
    let Some(c) = b.weather else { return };
    // Diagonal 155° atmospheric sky wash (CSS 155deg -> GDI+ 65°) + feathered soft shadow
    draw_glass_card(dc, to_phys(c), gt.weather_from, gt.weather_to, 65.0, gt.card_border, sc(32), gt);

    let snap = crate::weather::snapshot();
    // Clean borderless city selector: accent location pin + semibold city + subtle ▾
    let city_rc = to_phys(b.weather_city);
    g(Act::StartWeatherCity, city_rc, gt.weather_from, gt.hover_card, sc(14));
    let s = SCALE.get().max(0.5);
    draw_location_pin(dc, city_rc.left as f32 + 9.0 * s, (city_rc.top + city_rc.bottom) as f32 * 0.5, s, gt.accent);
    SelectObject(dc, f_semi);
    text(dc, &format!("{} ▾", snap.as_ref().map(|s| s.city.clone()).unwrap_or_else(crate::weather::current_display_short)), RECT { left: city_rc.left + sc(18), right: city_rc.right - sc(2), ..city_rc }, gt.ink, DT_LEFT);

    SelectObject(dc, f_tiny);
    let Some(snap) = snap else {
        text(dc, t!("Нет данных", "Weather unavailable", zh: "暂无天气数据"),
            r(c.left + 8, c.top + 36, c.right - 8, c.bottom - 12), gt.sec, DT_CENTER);
        return;
    };
    let stamp = snap.observed.get(5..16).unwrap_or(&snap.observed).replace('T', " ");
    let date_lbl = if snap.live { stamp } else { tf!("Кэш {}", "Cached {}", zh: "缓存 {}", stamp) };
    text(dc, &date_lbl, r(c.left + 132, c.top + 8, c.right - 14, c.top + 30), gt.sec, DT_RIGHT);

    // Hero Temperature (40px Light 300) + condition + high/low + layered atmospheric weather art
    let temp_str = format!("{}°", snap.temp);
    SelectObject(dc, f_hero);
    let tw_px = width(dc, 0, &temp_str);
    let tw_log = ((tw_px as f32) / s).ceil() as i32;
    let desc_l = (c.left + 14 + tw_log + 8).min(c.right - 134);
    text(dc, &temp_str, r(c.left + 14, c.top + 33, desc_l - 2, c.top + 82), gt.ink, DT_LEFT);
    let station = snap.aqi.station_label();
    let desc_y = c.top + if station.is_some() { 32 } else { 41 };
    SelectObject(dc, f_semi);
    text(dc, snap.desc, r(desc_l, desc_y, c.right - 72, desc_y + 18), gt.accent, DT_LEFT);
    SelectObject(dc, f_tiny);
    text(dc, &format!("{}° / {}°", snap.high, snap.low), r(desc_l, desc_y + 18, c.right - 72, desc_y + 35), gt.sec, DT_LEFT);
    if let Some(station) = station {
        text(dc, &station, r(desc_l, desc_y + 35, c.right - 72, desc_y + 52), gt.sec, DT_LEFT | DT_END_ELLIPSIS);
    }
    draw_weather_icon(dc, r(c.right - 74, c.top + 32, c.right - 12, c.top + 84), snap.kind, gt.dark);

    // Top + Bottom hairline metrics strip (exact V2 `border-y`) with muted label + bold value
    let my = c.top + 89;
    fill(dc, r(c.left + 14, my, c.right - 14, my + 1), gt.divider, 0);
    fill(dc, r(c.left + 14, my + 24, c.right - 14, my + 25), gt.divider, 0);
    // Leave room for the AQI scale, estimate sign and three digits.
    let mw = (c.right - c.left - 28) / 3;
    let edges = [c.left + 14, c.left + 14 + mw + 10, c.left + 14 + 2 * mw + 5, c.right - 14];
    let wind_val = snap.wind
        .trim_start_matches("Wind ")
        .trim_start_matches("Ветер ")
        .trim_start_matches("微风 ")
        .trim_start_matches("微風 ")
        .trim_start_matches("东南 ")
        .trim_start_matches("北风 ")
        .trim_start_matches("东风 ")
        .trim_start_matches("东北 ")
        .trim_start_matches("西风 ")
        .to_string();
    let pairs: [(&str, String); 3] = [
        snap.aqi.metric(),
        (t!("Вл. ", "Hum ", zh: "湿度 ", tw: "濕度 "), format!("{}%", snap.humidity)),
        (t!("Ветер ", "Wind ", zh: "风力 ", tw: "風力 "), wind_val),
    ];
    for (i, (lbl, val)) in pairs.iter().enumerate() {
        let (ml, mr) = (edges[i], edges[i + 1]);
        SelectObject(dc, f_tiny);
        let lw_px = width(dc, i * 2 + 1, lbl);
        SelectObject(dc, f_semi);
        let vw_px = width(dc, i * 2 + 2, val);
        let cell = r(ml, my + 2, mr, my + 23);
        let total_w = lw_px + vw_px;
        let sx = (cell.left + ((cell.right - cell.left) - total_w) / 2).max(cell.left + sc(2));
        SelectObject(dc, f_tiny);
        text(dc, lbl, RECT { left: sx, right: (sx + lw_px + sc(2)).min(cell.right), ..cell }, gt.sec, DT_LEFT);
        SelectObject(dc, f_semi);
        text(dc, val, RECT { left: (sx + lw_px).min(cell.right), right: cell.right, ..cell }, gt.ink, DT_LEFT);
        if i < 2 {
            fill(dc, r(mr, my + 6, mr + 1, my + 19), gt.divider, 0);
        }
    }

    // Smooth cubic Bezier 4-slot forecast curve + crisp labels
    let curve_rc = r(c.left + 14, c.top + 118, c.right - 14, c.top + 142);
    let temps = [snap.slots[0].1, snap.slots[1].1, snap.slots[2].1, snap.slots[3].1];
    draw_temp_curve(dc, curve_rc, temps, gt.accent, gt.weather_to);
    let sw = (c.right - c.left - 28) / 4;
    for (i, (slot_lbl, temp, _)) in snap.slots.iter().enumerate() {
        let sl = c.left + 14 + i as i32 * sw;
        SelectObject(dc, f_semi);
        text(dc, &format!("{temp}°"), r(sl, c.top + 142, sl + sw, c.top + 158), if i == 0 { gt.accent } else { gt.ink }, DT_CENTER);
        SelectObject(dc, f_tiny);
        text(dc, slot_lbl, r(sl, c.top + 158, sl + sw, c.top + 173), gt.sec, DT_CENTER);
    }
}
