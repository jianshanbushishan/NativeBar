//! The UI style shared by the WinRust programs: %ProgramData%\WinRust\style.txt holds its name (the topbar settings window writes it).
//! Programs re-read it within a second of a change and repaint at once on the broadcast `set_style` sends (`msg()`).
use std::{
    io,
    sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, RegisterWindowMessageW};

mod bar;
mod cache;
mod corners;
mod fonts;
mod menus;
mod own;
mod palette;
mod presets;
mod storage;
mod windows_looks;

pub use bar::{
    AUTOHIDES, AutoHide, BAR_SIZES, ICON_SIZES, SIDES, Side, align_left,
    autohide, autohide_mode, bar_opacity, bar_size, floating, icon_size,
    preview_bar_opacity, side, start_left, tray_all,
};
pub use corners::{CORNERS, Corners, corners};
pub use fonts::{custom_ui_font, icon_face, sans_face, ui_face};
pub use menus::{high_contrast, menus};
pub use own::OwnStyle;
pub use palette::{
    BAD, COLOR_NAMES, GOOD, PALS, Pal, WARN, card, custom_colors, icon_ink, mix, on_accent, pal, rgb,
};
pub use presets::{
    COLOR_PRESETS, ColorPreset, active_preset, match_preset, preset_by_id, preset_index,
    quick_toggle_preset, remember_preset,
};
pub use storage::{SHARED_FILES, data_dir, data_file, read_or_missing, write_atomic_bytes};
pub use windows_looks::{WindowsLooks, refresh_windows_look, windows_looks};

use bar::{invalidate_all as invalidate_bar, invalidate_opacity};
pub use cache::watch_changes;
use cache::{Cached, CachedU8, Flag, now_ms, stale};
use corners::{invalidate_corners, square_with};
use fonts::invalidate_fonts;
pub(crate) use fonts::parse_font_substitute;
pub(crate) use palette::{colors_text, parse_colors, publish_colors};
use palette::{invalidate_colors, save_colors};
pub(crate) use storage::{read_file, write_file, write_bytes_in, replace_bytes_in};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Normal,     // graphite with blue accent
    Dock,       // floating pill dock in the middle
    Win11Light, // Windows 11 light surfaces
    Win11Dark,  // Windows 11 dark surfaces
}

pub const ALL: [Style; 4] = [Style::Normal, Style::Dock, Style::Win11Light, Style::Win11Dark];

impl Style {
    pub fn name(self) -> &'static str {
        match self {
            Style::Normal => "normal",
            Style::Dock => "dock",
            Style::Win11Light => "win11-light",
            Style::Win11Dark => "win11-dark",
        }
    }
    /// The name the user sees.
    pub fn title(self) -> &'static str {
        match self {
            Style::Normal => crate::t!("Обычный", "Normal", ar: "عادي", ja: "通常", pt: "Normal", zh: "正常", es: "Normal", tw: "標準", ko: "기본", uk: "Звичайний", de: "Normal", pl: "Zwykły"),
            Style::Dock => crate::t!("Плавающий док", "Floating dock", ar: "رصيف عائم", ja: "フローティング ドック", pt: "Dock flutuante", zh: "悬浮停靠", es: "Dock flotante", de: "Schwebendes Dock", fr: "Dock flottant", tr: "Yüzen dock", tw: "浮動 Dock", ko: "플로팅 도크", uk: "Плавучий док", pl: "Pływający dok"),
            Style::Win11Light => crate::t!("Windows 11 (светлая)", "Windows 11 Light", ar: "Windows 11 فاتح", ja: "Windows 11 ライト", pt: "Windows 11 claro", zh: "Windows 11 浅色", es: "Windows 11 claro", tw: "Windows 11 淺色", uk: "Windows 11 (світла)", de: "Windows 11 (hell)", pl: "Windows 11 (jasny)"),
            Style::Win11Dark => crate::t!("Windows 11 (тёмная)", "Windows 11 Dark", ar: "Windows 11 داكن", ja: "Windows 11 ダーク", pt: "Windows 11 escuro", zh: "Windows 11 深色", es: "Windows 11 oscuro", tw: "Windows 11 深色", uk: "Windows 11 (темна)", de: "Windows 11 (dunkel)", pl: "Windows 11 (ciemny)"),
        }
    }
    /// Unknown or empty text (no file yet, a hand edit) is the normal style.
    pub fn parse(s: &str) -> Style {
        ALL.into_iter().find(|v| v.name().eq_ignore_ascii_case(s.trim())).unwrap_or(Style::Normal)
    }
    /// Square corners everywhere: the user's choice, else the style's own.
    pub fn square(self) -> bool {
        square_with(self, corners())
    }
    /// Dark text on a light background.
    pub fn light(self) -> bool {
        self == Style::Win11Light
    }
}

static CUR: AtomicU8 = AtomicU8::new(u8::MAX); // index into ALL; MAX = not read yet
static READ_AT: AtomicU64 = AtomicU64::new(0); // when the file was last read, ms since the epoch

fn store(s: Style) {
    CUR.store(ALL.iter().position(|&v| v == s).unwrap_or(0) as u8, Relaxed);
    READ_AT.store(now_ms().max(1), Relaxed);
}

/// Re-read every cached value on the next call (invoked when another program broadcasts a look change).
pub fn reload() {
    invalidate_bar();
    invalidate_colors();
    invalidate_fonts();
    invalidate_corners();
    reload_manual_style();
    crate::autodark::reload();
    crate::profile::reload_tray_rules();
    if windows_looks::reload() {
        invalidate_colors();
        invalidate_opacity();
    }
}

fn reload_manual_style() {
    crate::reload_lang(); // the same broadcast also announces a language switch
    let name = std::env::var("WINRUST_STYLE").ok().or_else(|| read_file("style.txt"));
    store(Style::parse(&name.unwrap_or_default()));
}

/// The style this program shows.
pub fn style() -> Style {
    bar_style()
}

/// The shared style, which the bar shows. The file is read again within a second of a change.
pub fn bar_style() -> Style {
    if let Some((st, _, _)) = crate::autodark::active_look() { return st; }
    if let Some(look) = windows_looks::active() { return look.style; }
    if CUR.load(Relaxed) == u8::MAX || stale(READ_AT.load(Relaxed)) {
        reload_manual_style();
    }
    ALL[CUR.load(Relaxed) as usize % ALL.len()]
}

/// Switches this process and writes the choice without broadcasting a repaint yet.
fn try_set_style_quiet(s: Style) -> io::Result<()> {
    write_file("style.txt", s.name())?;
    windows_looks::clear();
    store(s);
    Ok(())
}

/// Switches this process, writes the choice and tells the other WinRust windows to repaint in it.
pub(crate) fn try_set_style(s: Style) -> io::Result<()> {
    try_set_style_quiet(s)?;
    broadcast();
    Ok(())
}

pub(crate) fn set_style(s: Style) {
    let _ = try_set_style(s);
}

/// Notify windows after the effective look changes.
pub fn broadcast() {
    unsafe { PostMessageW(HWND_BROADCAST, msg(), 0, 0) };
}

/// Studio refreshes its own bar from the completed transaction. Other processes
/// must still reload, even when they receive the message before its UI callback.
pub(crate) fn broadcast_committed() {
    unsafe { PostMessageW(HWND_BROADCAST, msg(), std::process::id() as usize, 0) };
}

/// The broadcast message a window gets when the style changed: call `reload()` and repaint.
pub fn msg() -> u32 {
    static M: AtomicU32 = AtomicU32::new(0);
    match M.load(Relaxed) {
        0 => {
            let n: Vec<u16> = "WinRustStyleChanged\0".encode_utf16().collect();
            let m = unsafe { RegisterWindowMessageW(n.as_ptr()) };
            M.store(m, Relaxed);
            m
        }
        m => m,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::bar::valid_icon_size;
    use super::fonts::{message_face, parse_font_substitute};
    use super::storage::{keep_tmp_on_replace_error, split_atomic_target};
    use std::path::Path;

    #[test]
    fn icons_have_a_colour_of_their_own() {
        let c = parse_colors("text=FF0000;icon=00FF00");
        assert_eq!((c[5], c[7]), (rgb(255, 0, 0), rgb(0, 255, 0)));
        assert_eq!(colors_text(&c, ";"), "text=FF0000;icon=00FF00;");
        assert_eq!(parse_colors("text=FF0000")[7], u32::MAX);
        let mut one = [u32::MAX; 8];
        one[0] = rgb(1, 2, 3);
        assert_eq!(parse_colors("bg=010203\nzz=1;text=GG"), one);
    }

    #[test]
    fn names_round_trip_and_junk_is_normal() {
        for s in ALL {
            assert_eq!(Style::parse(s.name()), s);
        }
        assert_eq!(Style::parse(" Dock\r\n"), Style::Dock);
        assert_eq!(Style::parse(""), Style::Normal);
        assert_eq!(Style::parse("neon"), Style::Normal);
        assert_eq!(PALS.len(), ALL.len());
    }

    #[test]
    fn windows_11_styles_have_light_and_dark_palettes() {
        assert_eq!(Style::parse("WIN11-LIGHT"), Style::Win11Light);
        assert_eq!(Style::parse("win11-dark"), Style::Win11Dark);
        assert!(Style::Win11Light.light());
        assert!(!Style::Win11Dark.light());
        assert!(!square_with(Style::Win11Light, Corners::Style) && !square_with(Style::Win11Dark, Corners::Style));
        assert_eq!(PALS[2].bg, rgb(243, 243, 243));
        assert_eq!(PALS[3].bg, rgb(32, 32, 32));
        assert_eq!(PALS[2].accent, rgb(0, 103, 192));
        assert_eq!(PALS[3].accent, rgb(96, 205, 255));
        assert_eq!(mix(rgb(0, 0, 0), rgb(200, 100, 50), 0.5), rgb(100, 50, 25));
    }

    #[test]
    fn side_parses_and_defaults_to_bottom() {
        assert_eq!(Side::parse(" Left\n"), Side::Left);
        assert_eq!(Side::parse("right"), Side::Right);
        assert_eq!(Side::parse("TOP"), Side::Top);
        assert_eq!(Side::Top.name(), "top");
        assert_eq!(Side::parse(""), Side::Bottom);
        assert_eq!(Side::parse("unknown"), Side::Bottom);
    }

    #[test]
    fn icon_size_accepts_menu_choices_only() {
        assert_eq!(valid_icon_size(50), Some(50));
        assert_eq!(valid_icon_size(60), Some(60));
        assert_eq!(valid_icon_size(100), Some(100));
        assert_eq!(valid_icon_size(55), None);
        assert_eq!(valid_icon_size(0), None);
    }

    #[test]
    fn shared_files_and_option_tables_are_complete() {
        let mut seen = std::collections::HashSet::new();
        for &name in SHARED_FILES {
            assert!(seen.insert(name), "duplicate shared file {name}");
        }
        for required in ["icons.txt", "windows-looks.txt", "tray-all.txt", "style.txt", "colors.txt", "ui-font.txt"] {
            assert!(seen.contains(required), "missing shared file {required}");
        }
        assert!(ICON_SIZES.iter().all(|&v| valid_icon_size(v) == Some(v)));
        assert_eq!(SIDES.len(), 4);
        assert_eq!(AUTOHIDES.len(), 3);
    }

    #[test]
    fn message_face_reads_horizontal_logfont_names_up_to_the_first_nul() {
        let face = |s: &str| message_face(&s.encode_utf16().collect::<Vec<_>>());
        assert_eq!(face("DejaVu Sans Mono\0old name").as_deref(), Some("DejaVu Sans Mono"));
        assert_eq!(face("微软雅黑").as_deref(), Some("微软雅黑"));
        assert_eq!(face("@微软雅黑"), None);
        assert_eq!(face(" \0stale"), None);
        assert_eq!(message_face(&[0xd800, 0]), None);
    }

    #[test]
    fn parse_font_substitute_handles_custom_names_and_defaults() {
        assert_eq!(parse_font_substitute(""), None);
        assert_eq!(parse_font_substitute("   "), None);
        assert_eq!(parse_font_substitute("Segoe UI"), None);
        assert_eq!(parse_font_substitute("segoe ui,0"), None);
        assert_eq!(parse_font_substitute("Pacifico"), Some("Pacifico"));
        assert_eq!(parse_font_substitute("  JetBrains Mono, 0 "), Some("JetBrains Mono"));
    }

    #[cfg(windows)]
    #[test]
    fn keep_tmp_only_on_replace_move_errors() {
        use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_UNABLE_TO_MOVE_REPLACEMENT, ERROR_UNABLE_TO_MOVE_REPLACEMENT_2, ERROR_UNABLE_TO_REMOVE_REPLACED};
        assert!(keep_tmp_on_replace_error(&io::Error::from_raw_os_error(ERROR_UNABLE_TO_MOVE_REPLACEMENT as i32)));
        assert!(keep_tmp_on_replace_error(&io::Error::from_raw_os_error(ERROR_UNABLE_TO_MOVE_REPLACEMENT_2 as i32)));
        assert!(!keep_tmp_on_replace_error(&io::Error::from_raw_os_error(ERROR_UNABLE_TO_REMOVE_REPLACED as i32)));
        assert!(!keep_tmp_on_replace_error(&io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION as i32)));
        assert!(!keep_tmp_on_replace_error(&io::Error::from_raw_os_error(ERROR_ACCESS_DENIED as i32)));
    }

    #[test]
    fn write_atomic_bytes_validates_targets_and_supports_non_utf8_names() {
        assert_eq!(split_atomic_target(Path::new("bare.txt")).unwrap(), (Path::new("."), std::ffi::OsStr::new("bare.txt")));
        assert_eq!(split_atomic_target(Path::new("sub/file.txt")).unwrap(), (Path::new("sub"), std::ffi::OsStr::new("file.txt")));
        for bad in ["", ".", "sub/dir/", "dir/.", "/"] {
            assert_eq!(write_atomic_bytes(Path::new(bad), b"x").unwrap_err().kind(), io::ErrorKind::InvalidInput, "bad={bad:?}");
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            for bad in ["C:\\", "sub\\dir\\", "dir\\."] {
                assert_eq!(write_atomic_bytes(Path::new(bad), b"x").unwrap_err().kind(), io::ErrorKind::InvalidInput, "bad={bad:?}");
            }
            let dir = std::env::temp_dir().join(format!("winrust-atomic-nonutf8-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let name = std::ffi::OsString::from_wide(&[b'a' as u16, 0xD800, b'.' as u16, b't' as u16, b'x' as u16, b't' as u16]);
            let target = dir.join(&name);
            write_atomic_bytes(&target, b"first").unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), b"first");
            write_atomic_bytes(&target, b"second").unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), b"second");
            let leftovers: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().as_encoded_bytes().ends_with(b".tmp"))
                .collect();
            assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}
