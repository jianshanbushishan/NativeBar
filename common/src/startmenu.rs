//! Per-user Start menu appearance preferences shared by topbar and rust-settings.
//!
//! The old grid switch lived only in `%APPDATA%\topbar-start-grid.txt` and was read once by topbar. The typed file here
//! is the new source of truth; when it is absent its layout is migrated from that legacy value. `broadcast()` tells a
//! running topbar to reload immediately, while a modified-time check on the reader side is the fallback.

use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartLayout {
    List,
    Grid,
}

pub const MIN_PIN_COLS: u8 = 3;
pub const MAX_PIN_COLS: u8 = 6;
pub const MIN_PIN_ROWS: u8 = 1;
pub const MAX_PIN_ROWS: u8 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartPrefs {
    pub layout: StartLayout,
    pub group_by_initial: bool,
    pub pin_cols: u8,
    pub pin_rows: u8,
    pub show_weather: bool,
    pub show_poetry: bool,
    pub show_pomo: bool,
    pub show_todo: bool,
    pub show_media: bool,
    pub show_note: bool,
    pub weather_city: u8,
    pub weather_city_name: String,
    pub weather_lat_x100: i32,
    pub weather_lon_x100: i32,
}

impl Default for StartPrefs {
    fn default() -> Self {
        Self {
            layout: StartLayout::List,
            group_by_initial: true,
            pin_cols: 4,
            pin_rows: 2,
            show_weather: true,
            show_poetry: true,
            show_pomo: true,
            show_todo: true,
            show_media: false,
            show_note: false,
            weather_city: 0,
            weather_city_name: String::new(),
            weather_lat_x100: 0,
            weather_lon_x100: 0,
        }
    }
}

impl StartPrefs {
    pub fn cols(&self) -> usize { self.pin_cols.clamp(MIN_PIN_COLS, MAX_PIN_COLS) as usize }
    pub fn rows(&self) -> usize { self.pin_rows.clamp(MIN_PIN_ROWS, MAX_PIN_ROWS) as usize }
    pub fn pins_per_page(&self) -> usize { self.cols() * self.rows() }
}

/// Strips control/delimiter characters and caps custom city names to 40 Unicode scalar values.
pub fn sanitize_city_name(name: &str) -> String {
    name.chars()
        .filter(|&c| !matches!(c, '\r' | '\n' | '\t' | '\0'))
        .collect::<String>()
        .trim()
        .chars()
        .take(40)
        .collect()
}

fn parse_bool(v: &str) -> Option<bool> {
    match v {
        "0" | "false" => Some(false),
        "1" | "true" => Some(true),
        _ => None,
    }
}

/// Parses the small `key=value` file. Missing or malformed fields keep their defaults; unknown keys are ignored so a
/// newer topbar can add preferences without breaking older readers.
pub fn parse(text: &str) -> StartPrefs {
    let mut p = StartPrefs::default();
    for line in text.lines() {
        let Some((key, value)) = line.trim().split_once('=') else { continue };
        let value = value.trim();
        match key.trim() {
            "layout" if value == "grid" => p.layout = StartLayout::Grid,
            "layout" if value == "list" => p.layout = StartLayout::List,
            "group_by_initial" => if let Some(b) = parse_bool(value) { p.group_by_initial = b; },
            "pin_cols" => if let Ok(v) = value.parse::<u8>() { p.pin_cols = v.clamp(MIN_PIN_COLS, MAX_PIN_COLS); },
            "pin_rows" => if let Ok(v) = value.parse::<u8>() { p.pin_rows = v.clamp(MIN_PIN_ROWS, MAX_PIN_ROWS); },
            "show_weather" => if let Some(b) = parse_bool(value) { p.show_weather = b; },
            "show_poetry" => if let Some(b) = parse_bool(value) { p.show_poetry = b; },
            "show_pomo" => if let Some(b) = parse_bool(value) { p.show_pomo = b; },
            "show_todo" => if let Some(b) = parse_bool(value) { p.show_todo = b; },
            "show_media" => if let Some(b) = parse_bool(value) { p.show_media = b; },
            "show_note" => if let Some(b) = parse_bool(value) { p.show_note = b; },
            "weather_city" => if let Ok(v) = value.parse::<u8>() { p.weather_city = v.min(15); },
            "weather_city_name" => p.weather_city_name = sanitize_city_name(value),
            "weather_lat_x100" => if let Ok(v) = value.parse::<i32>() { p.weather_lat_x100 = v.clamp(-9000, 9000); },
            "weather_lon_x100" => if let Ok(v) = value.parse::<i32>() { p.weather_lon_x100 = v.clamp(-18000, 18000); },
            _ => {}
        }
    }
    if p.weather_city_name.is_empty() {
        p.weather_lat_x100 = 0;
        p.weather_lon_x100 = 0;
    }
    p
}

pub fn encode(p: &StartPrefs) -> String {
    let mut out = format!(
        "version=2\nlayout={}\ngroup_by_initial={}\npin_cols={}\npin_rows={}\nshow_weather={}\nshow_poetry={}\nshow_pomo={}\nshow_todo={}\nshow_media={}\nshow_note={}\nweather_city={}\n",
        if p.layout == StartLayout::Grid { "grid" } else { "list" },
        u8::from(p.group_by_initial),
        p.pin_cols.clamp(MIN_PIN_COLS, MAX_PIN_COLS),
        p.pin_rows.clamp(MIN_PIN_ROWS, MAX_PIN_ROWS),
        u8::from(p.show_weather),
        u8::from(p.show_poetry),
        u8::from(p.show_pomo),
        u8::from(p.show_todo),
        u8::from(p.show_media),
        u8::from(p.show_note),
        p.weather_city.min(15),
    );
    let city = sanitize_city_name(&p.weather_city_name);
    if !city.is_empty() {
        out.push_str(&format!(
            "weather_city_name={}\nweather_lat_x100={}\nweather_lon_x100={}\n",
            city,
            p.weather_lat_x100.clamp(-9000, 9000),
            p.weather_lon_x100.clamp(-18000, 18000),
        ));
    }
    out
}

fn roaming() -> Option<PathBuf> {
    crate::ipc::sandbox_config_root().map(|root| root.join("user")).or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
}

/// `%APPDATA%\WinRust\start-menu.txt`.
pub fn path() -> Option<PathBuf> { roaming().map(|a| a.join("WinRust").join("start-menu.txt")) }

/// Layout saved by the old topbar-only setting, before the typed preferences file existed.
fn legacy_layout() -> StartLayout {
    let Some(p) = roaming().map(|a| a.join("topbar-start-grid.txt")) else { return StartLayout::List };
    match std::fs::read_to_string(p).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
        Some(1) => StartLayout::Grid,
        _ => StartLayout::List,
    }
}

pub fn load() -> StartPrefs {
    if let Some(p) = path() {
        if let Ok(text) = std::fs::read_to_string(p) { return parse(&text); }
    }
    StartPrefs { layout: legacy_layout(), ..StartPrefs::default() }
}

/// Writes the typed file atomically (same-directory temporary then replace). Returns false when the per-user directory
/// or file could not be written so Settings can report the failure instead of pretending the switch took effect.
pub fn save(prefs: &StartPrefs) -> bool {
    let Some(p) = path() else { return false };
    let Some(dir) = p.parent() else { return false };
    if std::fs::create_dir_all(dir).is_err() { return false; }
    let tmp = dir.join(format!("start-menu.tmp-{}", std::process::id()));
    if std::fs::write(&tmp, encode(prefs)).is_err() { return false; }
    if std::fs::rename(&tmp, &p).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

fn changed_message() -> u32 {
    static MSG: OnceLock<u32> = OnceLock::new();
    *MSG.get_or_init(|| unsafe {
        let name: Vec<u16> = "WinRust.StartMenuChanged\0".encode_utf16().collect();
        windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(name.as_ptr())
    })
}

/// Wakes every topbar instance so an already-open Start menu updates without closing it.
pub fn broadcast() {
    let msg = changed_message();
    if msg != 0 {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(windows_sys::Win32::UI::WindowsAndMessaging::HWND_BROADCAST, msg, 0, 0) };
    }
}

/// True for the private reload notification sent by `broadcast()`.
pub fn is_changed_message(msg: u32) -> bool { msg != 0 && msg == changed_message() }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_list_with_grouping_enabled() {
        let p = StartPrefs::default();
        assert_eq!(p.layout, StartLayout::List);
        assert!(p.group_by_initial);
        assert_eq!((p.pin_cols, p.pin_rows, p.pins_per_page()), (4, 2, 8));
        assert!(p.show_weather && p.show_poetry && p.show_pomo && p.show_todo);
        assert!(!p.show_media && !p.show_note);
        assert_eq!(parse(""), p);
        assert_eq!(parse("version=1\ngarbage\nlayout=sideways\n"), p);
    }

    #[test]
    fn encode_parse_round_trip_all_combinations_and_aliases() {
        for layout in [StartLayout::List, StartLayout::Grid] {
            for group in [false, true] {
                let p = StartPrefs {
                    layout, group_by_initial: group, pin_cols: 5, pin_rows: 3,
                    show_weather: false, show_poetry: true, show_pomo: false,
                    show_todo: true, show_media: true, show_note: true, weather_city: 2,
                    weather_city_name: String::new(), weather_lat_x100: 0, weather_lon_x100: 0,
                };
                assert_eq!(parse(&encode(&p)), p);
            }
        }
        assert_eq!(parse("layout=grid\ngroup_by_initial=false\n"), StartPrefs { layout: StartLayout::Grid, group_by_initial: false, ..StartPrefs::default() });
        assert_eq!(parse("layout=list\ngroup_by_initial=true\nfuture=value\n"), StartPrefs { layout: StartLayout::List, group_by_initial: true, ..StartPrefs::default() });
        let clamped = parse("pin_cols=99\npin_rows=0\nweather_city=99\n");
        assert_eq!((clamped.pin_cols, clamped.pin_rows, clamped.weather_city), (MAX_PIN_COLS, MIN_PIN_ROWS, 15));

        let custom = StartPrefs {
            weather_city_name: "苏州".into(),
            weather_lat_x100: 3130,
            weather_lon_x100: 12059,
            ..StartPrefs::default()
        };
        assert_eq!(parse(&encode(&custom)), custom);
        let dirty = parse("weather_city_name= \tTokyo\r \nweather_lat_x100=99999\nweather_lon_x100=-99999\n");
        assert_eq!((dirty.weather_city_name.as_str(), dirty.weather_lat_x100, dirty.weather_lon_x100), ("Tokyo", 9000, -18000));
        assert_eq!(sanitize_city_name(&"城".repeat(50)).chars().count(), 40);
    }
}
