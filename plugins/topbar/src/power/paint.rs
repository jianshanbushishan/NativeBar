use super::*;

/// The buttons that share the row with Start and the apps, without the hidden ones (#277).
pub(crate) fn lead_keys() -> &'static [i32] {
    if opt(Opt::NoTaskView) == 0 { &[TASKVIEW] } else { &[] }
}

/// The icon font at `px` device pixels, or `fallback`.
pub(crate) unsafe fn symbol_font(px: i32, fallback: HFONT) -> HFONT {
    thread_local! {
        static NAV_FONTS: Cell<[(u64, HFONT); 4]> = const { Cell::new([(0, null_mut()); 4]) };
    }
    let face = winrust_common::style::icon_face();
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

/// The gear and Task View; `cell(start, len)` is a button's rectangle along the bar.
pub(crate) unsafe fn paint_lead(dc: HDC, l: &Layout, hot: i32, f_glyph: HFONT, cell: impl Fn(i32, i32) -> RECT) {
    let all = [
        (GEAR, gear_on_bar().then_some(l.gear_x), sc(GEAR_X.1), "\u{E713}"),
        (TASKVIEW, l.lead_pos(TASKVIEW), l.bw, "\u{E7C4}"),
    ];
    for (k, at, len, glyph) in all {
        let Some(at) = at else { continue };
        let rc = cell(at, len);
        glow(dc, k, hot == k, rc, pal().bg, pal().hover, sc(8));
        lead_icon(dc, glyph, rc, hot == k, f_glyph);
    }
}
