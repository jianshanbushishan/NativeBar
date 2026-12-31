//! Taskbar placement, sizing, opacity, and auto-hide preferences.
use super::{CachedU8, Flag, windows_looks};

pub const ICON_SIZES: [u8; 6] = [50, 60, 70, 80, 90, 100];
pub const SIDES: [Side; 4] = [Side::Bottom, Side::Top, Side::Left, Side::Right];
pub const AUTOHIDES: [AutoHide; 3] = [AutoHide::Off, AutoHide::Smart, AutoHide::Always];

/// Auto-hide mode: off, smart (hide when a window overlaps), or always (#458). autohide.txt holds 0, 2 or 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AutoHide {
    Off,
    Always,
    Smart,
}

impl AutoHide {
    pub(super) fn from_file(n: u8) -> AutoHide {
        match n {
            1 => AutoHide::Always,
            2 => AutoHide::Smart,
            _ => AutoHide::Off,
        }
    }
}

static HIDE: CachedU8 = CachedU8::new("autohide.txt", 0);

/// Re-read once a second.
pub fn autohide_mode() -> AutoHide {
    AutoHide::from_file(HIDE.get(|s| s.and_then(|s| s.trim().parse().ok()).unwrap_or(0)))
}

/// The bar may hide, so it reserves no strip of the screen.
pub fn autohide() -> bool {
    autohide_mode() != AutoHide::Off
}

static FLOATING: Flag = Flag::new("floating.txt");

/// Whether non-Dock bars use the floating appearance. Re-read once a second.
pub fn floating() -> bool {
    FLOATING.get(|| false)
}

static ALIGN_LEFT: Flag = Flag::new("align-left.txt");

/// Start and the pinned apps sit at the bar's left end, like Windows 10. Without the file: left on 10, centered on 11.
pub fn align_left() -> bool {
    ALIGN_LEFT.get(|| !crate::win11())
}

static TRAY_ALL: Flag = Flag::new("tray-all.txt");

/// Every tray icon sits on the bar, none behind the arrow.
pub fn tray_all() -> bool {
    TRAY_ALL.get(|| !crate::win11() && crate::reg::get_dword(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer", "EnableAutoTray") == Some(0))
}

static START_LEFT: Flag = Flag::new("start-left.txt");

/// Start (Windows) button sits at the bar's far left end, even when app buttons stay centered.
pub fn start_left() -> bool {
    START_LEFT.get(|| false)
}

/// Which screen edge the topbar sits on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Bottom,
    Top,
    Left,
    Right,
}

impl Side {
    pub fn parse(s: &str) -> Side {
        match s.trim().to_ascii_lowercase().as_str() {
            "top" => Side::Top,
            "left" => Side::Left,
            "right" => Side::Right,
            _ => Side::Bottom,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Side::Bottom => "bottom",
            Side::Top => "top",
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

static SIDE: CachedU8 = CachedU8::new("side.txt", 0);

fn side_code(s: Side) -> u8 {
    match s {
        Side::Left => 1,
        Side::Right => 2,
        Side::Top => 3,
        Side::Bottom => 4,
    }
}

fn saved_side(text: Option<&str>) -> u8 {
    text.map(|s| (Side::parse(s), s.trim())).filter(|(side, s)| side.name().eq_ignore_ascii_case(s)).map_or(0, |(side, _)| side_code(side))
}

/// The bar's edge (bottom unless %ProgramData%\NativeBar\side.txt names another edge). Re-read once a second.
pub fn side() -> Side {
    match SIDE.get(|s| saved_side(s.as_deref())) {
        1 => Side::Left,
        2 => Side::Right,
        3 => Side::Top,
        _ => Side::Bottom,
    }
}

static OPACITY: CachedU8 = CachedU8::new("bar-opacity.txt", 100);

/// How opaque the topbar's background is, percent (0..=100; 0 = only the icons and texts show).
pub fn bar_opacity() -> u8 {
    if let Some((_, op, _)) = crate::autodark::active_look() { return op; }
    if let Some(look) = windows_looks::active() { return look.opacity; }
    OPACITY.get(|s| s.and_then(|s| s.trim().parse::<u8>().ok()).map_or(100, |v| v.min(100)))
}

/// Updates only the in-memory bar opacity cache for smooth slider dragging without disk I/O.
pub fn preview_bar_opacity(v: u8) {
    OPACITY.store_memory(v.min(100));
}

static SIZE: CachedU8 = CachedU8::new("bar-size.txt", 1);

/// Height class of the topbar: 0 small, 1 normal (default), 2 large, 3 very small.
pub fn bar_size() -> u8 {
    SIZE.get(|s| s.and_then(|s| s.trim().parse::<u8>().ok()).filter(|v| *v <= 3).unwrap_or(1))
}

/// The bar sizes in the order the settings list them, smallest first.
pub const BAR_SIZES: [u8; 4] = [3, 0, 1, 2];

static ICON_SIZE: CachedU8 = CachedU8::new("icon-size.txt", 60);

pub(super) fn valid_icon_size(v: u8) -> Option<u8> {
    (50..=100).contains(&v).then_some(v).filter(|v| v % 10 == 0)
}

/// Icon size as a percentage of the original, 60 by default.
pub fn icon_size() -> u8 {
    ICON_SIZE.get(|s| s.and_then(|s| s.trim().parse::<u8>().ok()).and_then(valid_icon_size).unwrap_or(60))
}

pub(super) fn invalidate_all() {
    for f in [&FLOATING, &ALIGN_LEFT, &TRAY_ALL, &START_LEFT] {
        f.invalidate();
    }
    for c in [&HIDE, &SIDE, &SIZE, &ICON_SIZE, &OPACITY] {
        c.invalidate();
    }
}

pub(super) fn invalidate_opacity() {
    OPACITY.invalidate();
}

#[cfg(test)]
mod side_tests {
    use super::*;

    #[test]
    fn saved_side_maps_known_edges_only() {
        for unset in [None, Some(""), Some("unknown")] {
            assert_eq!(saved_side(unset), 0, "{unset:?}");
        }
        for side in SIDES {
            assert_eq!(saved_side(Some(side.name())), side_code(side));
        }
        assert_eq!(saved_side(Some(" Bottom\r\n")), side_code(Side::Bottom));
    }
}
