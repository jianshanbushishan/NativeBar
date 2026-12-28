use super::*;

/// Draws the power buttons; `cell(start, len)` is the button's rectangle along the bar.
pub(crate) unsafe fn paint_power(dc: HDC, l: &Layout, hot: i32, f_glyph: HFONT, cell: impl Fn(i32, i32) -> RECT) {
    let button_font = navigation_font(cell(0, sc(32)), f_glyph);
    SelectObject(dc, button_font);
    for (i, &k) in power_keys().iter().enumerate() {
        let rc = cell(l.power.0 + i as i32 * sc(32), sc(32));
        // No resting pill: every other bar button stays clear at rest, so translucent bars never show an opaque backdrop or dark AA corners (#2637).
        glow(dc, k, hot == k, rc, pal().bg, mix(pal().hover, pal().accent, 0.35), sc(8));
        text(dc, match k { POW_R => "\u{E777}", POW_S => "\u{E7E8}", POW_H => hibernate_glyph(), _ => "\u{E765}" }, rc, icon_ink(), DT_CENTER);
    }
    SelectObject(dc, f_glyph);
}

/// The buttons that share the row with Start and the apps, without the hidden ones (#277).
pub(crate) fn lead_keys() -> &'static [i32] {
    lead_row(opt(Opt::NoTaskView) == 0, opt(Opt::RecycleBin) != 0)
}

fn lead_row(taskview: bool, trash: bool) -> &'static [i32] {
    match (taskview, trash) {
        (true, true) => &[TASKVIEW, TRASH],
        (true, false) => &[TASKVIEW],
        (false, true) => &[TRASH],
        (false, false) => &[],
    }
}

/// The gear, compressed buttons and power group can have three different slot sizes.
/// Each caller restores the original font before the next lookup.
unsafe fn navigation_font(cell: RECT, fallback: HFONT) -> HFONT {
    let Some(px) = crate::paint::navigation_px(cell) else { return fallback };
    symbol_font(px, fallback)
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
    SelectObject(dc, navigation_font(cell, f_glyph));
    text(dc, glyph, cell, if hot { icon_ink() } else { mix(pal().dim, icon_ink(), 0.5) }, DT_CENTER);
    SelectObject(dc, f_glyph);
}

/// The gear, Task View and Recycle Bin; `cell(start, len)` is a button's rectangle along the bar.
pub(crate) unsafe fn paint_lead(dc: HDC, l: &Layout, hot: i32, f_glyph: HFONT, cell: impl Fn(i32, i32) -> RECT) {
    let all = [
        (GEAR, gear_on_bar().then_some(l.gear_x), sc(GEAR_X.1), "\u{E713}"),
        (TASKVIEW, l.lead_pos(TASKVIEW), l.bw, "\u{E7C4}"),
        (TRASH, l.lead_pos(TRASH), l.bw, "\u{E74D}"),
    ];
    for (k, at, len, glyph) in all {
        let Some(at) = at else { continue };
        let rc = cell(at, len);
        glow(dc, k, hot == k, rc, pal().bg, pal().hover, sc(8));
        lead_icon(dc, glyph, rc, hot == k, f_glyph);
    }
}
