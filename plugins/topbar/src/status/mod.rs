//! topbar: status (split out of main.rs; shares its items through `super::*`).
use super::*;

thread_local! {
    pub(super) static WIRED: Cell<bool> = const { Cell::new(false) }; // physical non-Wi-Fi default route (#555)
    pub(crate) static OUTPUT_NAME: RefCell<String> = const { RefCell::new(String::new()) };
}

pub(crate) fn arcs_lit(q: i32) -> i32 {
    if q >= 67 { 3 } else if q >= 34 { 2 } else { 1 }
}

/// The Wi-Fi symbol drawn with anti-aliased arcs: `lit` of the 3 arcs in `on`, the rest in `off`, centered on (cx, cy),
/// `s` px tall. `mark`: 0 none, 1 a cross (not connected), 2 an exclamation mark (connected, no internet).
pub(crate) unsafe fn wifi_glyph(dc: HDC, cx: i32, cy: i32, s: i32, lit: i32, on: u32, off: u32, mark: u8) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let argb = |c: u32| 0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255);
    let pen = |c: u32, w: f32| {
        let mut p: *mut GpPen = null_mut();
        GdipCreatePen1(argb(c), w, UnitPixel, &mut p);
        GdipSetPenStartCap(p, LineCapRound);
        GdipSetPenEndCap(p, LineCapRound);
        p
    };
    let (sf, w) = (s as f32, (s as f32 * 0.12).max(1.6));
    let (bx, by) = (cx as f32, cy as f32 + sf * 0.36); // the point the arcs radiate from
    for i in 0..3 {
        let r = sf * (0.30 + 0.25 * i as f32);
        let p = pen(if i < lit { on } else { off }, w);
        GdipDrawArc(g, p, bx - r, by - r, 2.0 * r, 2.0 * r, 225.0, 90.0);
        GdipDeletePen(p);
    }
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(argb(if lit > 0 { on } else { off }), &mut br);
    GdipFillEllipse(g, br as *mut GpBrush, bx - w * 0.9, by - w * 0.9, w * 1.8, w * 1.8);
    GdipDeleteBrush(br as *mut GpBrush);
    // the mark sits at the lower right, on a cut-out of the background so it stays readable over the arcs
    let (mx, my, mr) = (bx + sf * 0.42, by - sf * 0.08, sf * 0.26);
    if mark > 0 {
        let mut bg: *mut GpSolidFill = null_mut();
        GdipCreateSolidFill(argb(pal().bg), &mut bg);
        GdipFillEllipse(g, bg as *mut GpBrush, mx - mr, my - mr, 2.0 * mr, 2.0 * mr);
        GdipDeleteBrush(bg as *mut GpBrush);
        let c = if mark == 1 { on } else { WARN };
        let p = pen(c, (w * 0.8).max(1.4));
        let d = mr * 0.5;
        if mark == 1 {
            GdipDrawLine(g, p, mx - d, my - d, mx + d, my + d);
            GdipDrawLine(g, p, mx + d, my - d, mx - d, my + d);
        } else {
            GdipDrawLine(g, p, mx, my - d * 1.2, mx, my + d * 0.2);
            GdipDrawLine(g, p, mx, my + d * 0.95, mx, my + d * 1.0);
        }
        GdipDeletePen(p);
    }
    GdipDeleteGraphics(g);
}

/// Fade key of the tray chevron's turn: a number no element of the bar has, or the two fades undo each other.
pub(crate) const TF_KEY: i32 = -42;

#[test]
fn the_chevrons_turn_has_a_fade_of_its_own() {
    let ids = [SYS_GRP, GEAR, SHOWDESK, TASKVIEW, CLOCK, LANG, WIFI_I, VOL_I, BAT_I];
    assert!(!ids.contains(&TF_KEY));
}

/// A chevron of half-width `s` around (cx, cy), drawn with round line ends; `deg` 0 points up, 180 down.
pub(crate) unsafe fn chevron(dc: HDC, cx: i32, cy: i32, s: i32, deg: f32, c: u32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let mut p: *mut GpPen = null_mut();
    GdipCreatePen1(0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255), (s as f32 * 0.32).max(1.4), UnitPixel, &mut p);
    GdipSetPenStartCap(p, LineCapRound);
    GdipSetPenEndCap(p, LineCapRound);
    let (sn, cs) = deg.to_radians().sin_cos();
    let pt = |x: f32, y: f32| (cx as f32 + x * cs - y * sn, cy as f32 + x * sn + y * cs);
    let (sf, h) = (s as f32, s as f32 * 0.5);
    let (a, b, d) = (pt(-sf, h), pt(0.0, -h), pt(sf, h));
    GdipDrawLine(g, p, a.0, a.1, b.0, b.1);
    GdipDrawLine(g, p, b.0, b.1, d.0, d.1);
    GdipDeletePen(p);
    GdipDeleteGraphics(g);
}

/// Compare the actual glyph, including the wired route and the warning mark.
/// Keep the raw signal strength in Link for the panels and tooltip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NetworkIcon {
    Wifi(i32),
    NoInternet(i32),
    Offline,
    Cable,
}

impl From<Link> for NetworkIcon {
    fn from(link: Link) -> Self {
        match link {
            Link::Wifi(q) => Self::Wifi(arcs_lit(q)),
            Link::NoInternet(q) => Self::NoInternet(arcs_lit(q)),
            Link::Offline => Self::Offline,
            Link::Cable => Self::Cable,
        }
    }
}

/// The network icon of the bar and the panels, for the current state.
pub(crate) unsafe fn net_icon(dc: HDC, cx: i32, cy: i32, s: i32, f_glyph: HFONT) {
    let (on, off) = (icon_ink(), mix(pal().dim, pal().bg, 0.45));
    match NetworkIcon::from(net()) {
        NetworkIcon::Wifi(lit) => wifi_glyph(dc, cx, cy, s, lit, on, off, 0),
        NetworkIcon::NoInternet(lit) => wifi_glyph(dc, cx, cy, s, lit, mix(on, pal().bg, 0.3), off, 2),
        NetworkIcon::Offline => wifi_glyph(dc, cx, cy, s, 0, on, mix(pal().dim, pal().bg, 0.2), 1),
        NetworkIcon::Cable => {
            SelectObject(dc, f_glyph);
            text(dc, "\u{E839}", RECT { left: cx - s, top: cy - s, right: cx + s, bottom: cy + s }, on, DT_CENTER);
        }
    }
}

/// Muting also changes the colour, even at zero volume.
pub(crate) fn volume_icon((vol, muted): (i32, bool)) -> (&'static str, bool) {
    let glyph = if muted || vol == 0 { "\u{E74F}" } else if vol < 34 { "\u{E993}" } else if vol < 67 { "\u{E994}" } else { "\u{E995}" };
    (glyph, muted)
}

mod volume;
mod wifi;

pub(crate) use volume::{begin_volume_drag, end_volume_drag, poll_volume, volume_push_ready, read_volume, handle_volume_read, set_volume, add_volume, toggle_mute};
pub(crate) use wifi::{wlan_present, wlan_radio_on, set_wlan_radio, wlan_iface_radio_on, read_wifi, show_wifi, net};
