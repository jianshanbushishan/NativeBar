//! Follow Windows with a pair of saved looks or built-in styles.
use super::{Style, parse_colors};
use std::{
    io,
    sync::{LazyLock, Mutex},
};

#[derive(Clone, PartialEq, Debug)]
struct SavedLook {
    name: String,
    style: Style,
    colors: [u32; 8],
    opacity: u8,
}

impl SavedLook {
    fn parse(l: &str) -> Option<Self> {
        let mut f = l.trim_end_matches('\r').splitn(4, '\t');
        let name = f.next().filter(|n| !n.trim().is_empty())?.to_string();
        let style = Style::parse(f.next()?);
        let opacity = f.next()?.trim().parse::<u8>().ok()?.min(100);
        Some(Self { name, style, colors: parse_colors(f.next().unwrap_or("")), opacity })
    }
}

fn saved_looks() -> Vec<SavedLook> {
    super::read_file("themes.txt").unwrap_or_default().trim_start_matches('\u{FEFF}').lines().filter_map(SavedLook::parse).collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowsLooks {
    pub light: String,
    pub dark: String,
}

impl WindowsLooks {
    /// Saved look names cannot contain tabs (the delimiter in themes.txt).
    #[cfg(test)]
    fn builtin_key(style: Style) -> String {
        format!("\t{}", style.name())
    }

    pub fn builtin_style(key: &str) -> Option<Style> {
        let id = key.strip_prefix('\t')?;
        super::ALL.iter().copied().find(|s| s.name() == id)
    }

    fn parse(text: &str) -> Self {
        let mut result = Self::default();
        for (key, name) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "light" => result.light = name.into(),
                "dark" => result.dark = name.into(),
                _ => {}
            }
        }
        result
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Look {
    pub style: Style,
    pub colors: [u32; 8],
    pub opacity: u8,
}

impl From<&SavedLook> for Look {
    fn from(value: &SavedLook) -> Self {
        Self { style: value.style, colors: value.colors, opacity: value.opacity }
    }
}

#[derive(Default)]
struct Selection {
    pair: Option<[Look; 2]>,
    light: bool,
}

impl Selection {
    fn read() -> Self {
        let pair = if std::env::var_os("NATIVEBAR_STYLE").is_some() {
            None // a process's existing preview override takes priority
        } else {
            let names = windows_looks();
            if names.light.is_empty() || names.dark.is_empty() { None } else { find_pair(&names, &saved_looks()) }
        };
        Self { light: pair.is_some() && windows_is_light(), pair }
    }

    fn active(&self) -> Option<Look> {
        self.pair.map(|pair| pair[usize::from(!self.light)])
    }
}

static STATE: LazyLock<Mutex<Selection>> = LazyLock::new(|| Mutex::new(Selection::read()));

pub fn windows_looks() -> WindowsLooks {
    let text = super::read_file("windows-looks.txt").unwrap_or_default();
    WindowsLooks::parse(&text)
}

fn find_pair(names: &WindowsLooks, themes: &[SavedLook]) -> Option<[Look; 2]> {
    let find = |name: &str| match WindowsLooks::builtin_style(name) {
        Some(style) => Some(Look { style, colors: [u32::MAX; 8], opacity: 100 }),
        None => themes.iter().find(|t| t.name == name).map(Look::from),
    };
    Some([find(names.light.as_str())?, find(names.dark.as_str())?])
}

pub(super) fn windows_is_light() -> bool {
    crate::reg::get_dword(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme").unwrap_or(1) != 0
}

pub(super) fn active() -> Option<Look> {
    STATE.lock().unwrap().active()
}

pub(super) fn reload() -> bool {
    let next = Selection::read();
    let mut state = STATE.lock().unwrap();
    let changed = state.active() != next.active();
    *state = next;
    changed
}

/// Update the effective look on a Windows appearance notification: whether this program looks different now. No settings are written.
pub fn refresh_windows_look() -> bool {
    let mut state = STATE.lock().unwrap();
    let before = state.active();
    if before.is_none() { return false; }
    state.light = windows_is_light();
    state.active() != before
}

fn save(names: &WindowsLooks) -> io::Result<()> {
    super::write_file("windows-looks.txt", &format!("light={}\ndark={}\n", names.light, names.dark))
}

pub(super) fn clear() {
    let mut state = STATE.lock().unwrap();
    if state.pair.is_none() {
        return;
    }
    *state = Selection::default();
    drop(state);
    if windows_looks() != WindowsLooks::default() {
        let _ = save(&WindowsLooks::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_need_no_saved_looks_and_can_pair_with_one() {
        let day = WindowsLooks::builtin_key(Style::Win11Light);
        let night = WindowsLooks::builtin_key(Style::Win11Dark);
        let names = WindowsLooks::parse(&format!("light={day}\ndark={night}\n"));
        let pair = find_pair(&names, &[]).unwrap();
        assert!(pair[0].style == Style::Win11Light && pair[1].style == Style::Win11Dark);
        let saved = SavedLook { name: "night".into(), style: Style::Dock, colors: [42; 8], opacity: 74 };
        let mixed = WindowsLooks { dark: saved.name.clone(), ..names };
        let pair = find_pair(&mixed, &[saved]).unwrap();
        assert_eq!(pair[1].opacity, 74);
        assert_eq!(pair[0].colors, [u32::MAX; 8]);
    }

    #[test]
    fn switches_between_named_looks_and_requires_both_to_exist() {
        let themes = [
            SavedLook { name: "Day = ivory".into(), style: Style::Win11Light, colors: [1; 8], opacity: 100 },
            SavedLook { name: "Night = ink".into(), style: Style::Dock, colors: [2; 8], opacity: 85 },
        ];
        let names = WindowsLooks::parse("light=Day = ivory\r\ndark=Night = ink\r\n");
        let pair = find_pair(&names, &themes).unwrap();
        assert_eq!(Selection { pair: Some(pair), light: true }.active().unwrap().colors, [1; 8]);
        assert_eq!(Selection { pair: Some(pair), light: false }.active().unwrap().opacity, 85);
        assert!(find_pair(&names, &themes[..1]).is_none());
        assert!(find_pair(&WindowsLooks::default(), &themes).is_none());
    }
}
