//! Built-in style palettes, custom colour overrides, and colour mixing helpers.
use super::{ALL, Cached, broadcast, data_file, own, read_file, style, try_set_bar_opacity, windows_looks, write_file};
use std::io;

/// Colours of one style, as COLORREF (0x00BBGGRR) like GDI wants them.
#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: u32,
    pub line: u32,
    pub hover: u32,
    pub active: u32,
    pub accent: u32,
    pub text: u32,
    pub dim: u32,
}

pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

/// In the order of `ALL`: Normal, Dock, Win11Light, Win11Dark.
pub const PALS: [Pal; 4] = [
    // normal: graphite with system blue
    Pal { bg: rgb(22, 22, 24), line: rgb(46, 46, 50), hover: rgb(36, 36, 40), active: rgb(44, 44, 49), accent: rgb(10, 132, 255), text: rgb(245, 245, 247), dim: rgb(142, 142, 147) },
    // dock: midnight ink with indigo
    Pal { bg: rgb(17, 18, 25), line: rgb(40, 42, 56), hover: rgb(29, 31, 42), active: rgb(37, 40, 54), accent: rgb(124, 134, 255), text: rgb(240, 241, 246), dim: rgb(138, 142, 160) },
    // Windows 11 light: neutral surfaces, subtle borders, and the system blue accent
    Pal { bg: rgb(243, 243, 243), line: rgb(229, 229, 229), hover: rgb(234, 234, 234), active: rgb(214, 214, 214), accent: rgb(0, 103, 192), text: rgb(26, 26, 26), dim: rgb(97, 97, 97) },
    // Windows 11 dark: charcoal surfaces and the brighter dark-mode system accent
    Pal { bg: rgb(32, 32, 32), line: rgb(59, 59, 59), hover: rgb(42, 42, 42), active: rgb(51, 51, 51), accent: rgb(96, 205, 255), text: rgb(255, 255, 255), dim: rgb(157, 157, 157) },
];

/// Status colours shared by every style.
pub const GOOD: u32 = rgb(48, 209, 88);
pub const WARN: u32 = rgb(255, 214, 10);
pub const BAD: u32 = rgb(255, 69, 58);

pub fn pal() -> &'static Pal {
    let base = &PALS[ALL.iter().position(|&s| s == style()).unwrap_or(0)];
    let Some(o) = custom_colors() else { return base };
    static CACHE: std::sync::Mutex<Vec<(usize, [u32; 8], &'static Pal)>> = std::sync::Mutex::new(Vec::new());
    let key = base as *const Pal as usize;
    let mut v = CACHE.lock().unwrap();
    if let Some(e) = v.iter().find(|e| e.0 == key && e.1 == o) {
        return e.2;
    }
    let p: &'static Pal = Box::leak(Box::new(custom_pal(base, o)));
    v.push((key, o, p));
    p
}

/// The style's palette with the user's colours on top.
pub(super) fn custom_pal(base: &Pal, o: [u32; 8]) -> Pal {
    let get = |i: usize, d: u32| if o[i] == u32::MAX { d } else { o[i] };
    let bg = get(0, base.bg);
    let text = get(5, base.text);
    let derive = o[0] != u32::MAX || o[5] != u32::MAX;
    Pal {
        bg,
        line: get(1, if derive { mix(bg, text, 0.12) } else { base.line }),
        hover: get(2, if derive { mix(bg, text, 0.07) } else { base.hover }),
        active: get(3, if derive { mix(bg, text, 0.12) } else { base.active }),
        accent: get(4, base.accent),
        text,
        dim: get(6, if derive { mix(bg, text, 0.55) } else { base.dim }),
    }
}

pub const COLOR_NAMES: [&str; 8] = ["bg", "line", "hover", "active", "accent", "text", "dim", "icon"];

static COLORS: Cached<[u32; 8]> = Cached::new("colors.txt", [u32::MAX; 8]);

pub(super) fn read_colors() -> [u32; 8] {
    parse_colors(&read_file("colors.txt").unwrap_or_default())
}

/// `bg=RRGGBB` pairs, one per line or separated by `;`; unknown names and junk are skipped.
pub(crate) fn parse_colors(text: &str) -> [u32; 8] {
    let mut o = [u32::MAX; 8];
    for l in text.split(['\n', ';']) {
        if let Some((k, v)) = l.split_once('=') {
            if let (Some(i), Ok(v)) = (COLOR_NAMES.iter().position(|n| *n == k.trim()), u32::from_str_radix(v.trim(), 16)) {
                if v <= 0xFFFFFF { o[i] = rgb((v >> 16) as u8, (v >> 8) as u8, v as u8); }
            }
        }
    }
    o
}

pub(crate) fn colors_text(c: &[u32; 8], sep: &str) -> String {
    c.iter().enumerate().filter(|(_, v)| **v != u32::MAX).map(|(i, v)| format!("{}={:02X}{:02X}{:02X}{sep}", COLOR_NAMES[i], v & 255, (v >> 8) & 255, (v >> 16) & 255)).collect()
}

/// The user's colours (one per `COLOR_NAMES`, u32::MAX = not set), None when none is set.
pub fn custom_colors() -> Option<[u32; 8]> {
    if own::active().is_some() { return None; }
    if let Some(look) = windows_looks::active() {
        return look.colors.iter().any(|&v| v != u32::MAX).then_some(look.colors);
    }
    let c = COLORS.get(|t| parse_colors(t.unwrap_or_default()));
    c.iter().any(|v| *v != u32::MAX).then_some(c)
}

/// Sets colour `i` (COLORREF; None = back to the style's own) and broadcasts a repaint.
pub fn try_set_custom_color(i: usize, c: Option<u32>) -> io::Result<()> {
    let mut cur = read_colors();
    cur[i] = c.unwrap_or(u32::MAX);
    save_colors(cur)
}

pub fn set_custom_color(i: usize, c: Option<u32>) {
    let _ = try_set_custom_color(i, c);
}

/// Back to the style's own colours and opacity.
pub fn try_reset_custom() -> io::Result<()> {
    save_colors([u32::MAX; 8])?;
    try_set_bar_opacity(100)
}

pub fn reset_custom() {
    let _ = try_reset_custom();
}

/// A successful single-file transaction can publish directly from its bytes.
pub(crate) fn publish_colors(text: &str) {
    COLORS.store(parse_colors(text));
}

pub(super) fn save_colors_quiet(c: [u32; 8]) -> io::Result<()> {
    let text = colors_text(&c, "\n");
    let f = data_file("colors.txt").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "ProgramData"))?;
    if !text.is_empty() || f.exists() {
        write_file("colors.txt", &text)?;
    }
    windows_looks::clear();
    COLORS.store(c);
    Ok(())
}

pub(super) fn save_colors(c: [u32; 8]) -> io::Result<()> {
    save_colors_quiet(c)?;
    broadcast();
    Ok(())
}

/// The bar's own icons: the text colour unless the user gave them one.
pub fn icon_ink() -> u32 {
    custom_colors().map(|c| c[7]).filter(|&c| c != u32::MAX).unwrap_or(pal().text)
}

/// A raised surface (a card, a tile): pure white on the light style, a step up from the background on the dark ones.
pub fn card() -> u32 {
    if style().light() { rgb(255, 255, 255) } else { mix(pal().bg, pal().text, 0.06) }
}

/// Text and glyphs drawn on an accent fill.
pub fn on_accent() -> u32 {
    if style().light() || dark(pal().accent) { rgb(255, 255, 255) } else { pal().bg }
}

/// Too dark for dark text on it: only an accent the user picked is.
fn dark(accent: u32) -> bool {
    let [r, g, b, _] = accent.to_le_bytes().map(u32::from);
    r * 299 + g * 587 + b * 114 < 90_000
}

/// `a` moved toward `b` by `t` (0..1), per channel.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t.clamp(0.0, 1.0)).round() as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

pub(super) fn invalidate_colors() {
    COLORS.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_picked_accent_is_too_dark_for_dark_text() {
        for (style, p) in ALL.iter().zip(&PALS).filter(|(s, _)| !s.light()) {
            assert!(!dark(p.accent), "{}", style.name());
        }
        assert!(dark(rgb(0, 0, 160)) && dark(rgb(120, 20, 40)) && dark(rgb(90, 90, 80)));
        assert!(!dark(rgb(0, 200, 0)) && !dark(rgb(255, 255, 255)));
    }
}
