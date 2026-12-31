//! Per-menu style choice parsed from `NativeBar\folder-style.txt` (used by the bar desktop context menu).
use super::{ALL, Style};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OwnStyle {
    /// No style of its own: the shared one, with the user's colours.
    Bar,
    /// Windows 11 light or dark, whichever Windows' app mode says.
    Windows,
    Fixed(Style),
}

impl OwnStyle {
    /// Unknown or empty text (no file, a hand edit) is the shared style.
    pub fn parse(s: &str) -> OwnStyle {
        let s = s.trim();
        if s.eq_ignore_ascii_case("windows") { return OwnStyle::Windows; }
        ALL.into_iter().find(|v| v.name().eq_ignore_ascii_case(s)).map_or(OwnStyle::Bar, OwnStyle::Fixed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_parse_and_junk_is_the_shared_style() {
        for s in ALL {
            assert_eq!(OwnStyle::parse(s.name()), OwnStyle::Fixed(s));
        }
        assert_eq!(OwnStyle::parse(" Windows\r\n"), OwnStyle::Windows);
        assert_eq!(OwnStyle::parse("DOCK"), OwnStyle::Fixed(Style::Dock));
        assert_eq!(OwnStyle::parse("bar"), OwnStyle::Bar);
        assert_eq!(OwnStyle::parse(""), OwnStyle::Bar);
        assert_eq!(OwnStyle::parse("neon"), OwnStyle::Bar);
    }
}
