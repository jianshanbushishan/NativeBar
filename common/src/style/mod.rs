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
mod storage;
mod themes;
mod windows_looks;

pub use bar::{
    try_set_floating, try_set_tray_all, try_set_alttab_per_monitor,
    AUTOHIDES, AutoHide, BAR_SIZES, ICON_SIZES, OPACITIES, SIDES, Side, align_left,
    alttab_per_monitor, autohide, autohide_mode, bar_opacity, bar_size, floating, icon_size,
    preview_bar_opacity, reset_side, set_align_left, set_alttab_per_monitor, set_autohide_mode, set_bar_opacity, set_bar_size,
    set_floating, set_icon_size, set_side, set_start_left, set_tray_all, side, start_left,
    tray_all, try_set_align_left, try_set_autohide_mode, try_set_bar_opacity, try_set_bar_size,
    try_set_icon_size, try_set_side, try_set_start_left,
};
pub use corners::{CORNERS, Corners, corners, try_set_corners};
pub use fonts::{
    custom_ui_font, icon_face, sans_face, set_custom_ui_font, system_font_substitute, ui_face,
};
pub use menus::{high_contrast, menus, set_menu_theme, uxtheme_mode};
pub use own::{OwnStyle, set_own_style};
pub use palette::{
    BAD, COLOR_NAMES, GOOD, PALS, Pal, WARN, card, custom_colors, icon_ink, mix, on_accent, pal,
    reset_custom, rgb, set_custom_color, try_reset_custom, try_set_custom_color,
};
pub use storage::{SHARED_FILES, data_dir, data_file, is_writable, read_or_missing, write_atomic_bytes};
pub use themes::{Theme, reset_all, reset_all_quiet, save_themes, themes, themes_from_text, themes_text};
pub use windows_looks::{WindowsLooks, refresh_windows_look, windows_looks};

use bar::{clear_tray_all, invalidate_all as invalidate_bar, invalidate_opacity};
use cache::{Cached, CachedU8, Flag, now_ms, stale};
use corners::{invalidate_corners, square_with};
use fonts::invalidate_fonts;
pub(crate) use fonts::parse_font_substitute;
pub(crate) use palette::{colors_text, parse_colors, publish_colors};
use palette::{invalidate_colors, read_colors, save_colors, save_colors_quiet};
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

/// The style this program shows: the shared one, unless it has its own (`set_own_style`).
pub fn style() -> Style {
    own::active().unwrap_or_else(bar_style)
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
pub fn try_set_style_quiet(s: Style) -> io::Result<()> {
    write_file("style.txt", s.name())?;
    windows_looks::clear();
    store(s);
    Ok(())
}

/// Switches this process, writes the choice and tells the other WinRust windows to repaint in it.
pub fn try_set_style(s: Style) -> io::Result<()> {
    try_set_style_quiet(s)?;
    broadcast();
    Ok(())
}

pub fn set_style(s: Style) {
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
    use super::fonts::{message_face, parse_font_substitute, set_custom_ui_font_in};
    use super::storage::{is_writable_in, keep_tmp_on_replace_error, split_atomic_target};
    use super::themes::{b64url_decode, b64url_encode};
    use std::path::Path;

    #[test]
    fn icons_have_a_colour_of_their_own() {
        let c = parse_colors("text=FF0000;icon=00FF00");
        assert_eq!((c[5], c[7]), (rgb(255, 0, 0), rgb(0, 255, 0)));
        assert_eq!(colors_text(&c, ";"), "text=FF0000;icon=00FF00;");
        assert_eq!(parse_colors("text=FF0000")[7], u32::MAX);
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
    fn theme_line_round_trips() {
        let mut c = [u32::MAX; 8];
        c[0] = rgb(1, 2, 3);
        c[4] = rgb(250, 128, 0);
        let t = Theme { name: "Ночь\tтест".into(), style: Style::Dock, colors: c, opacity: 70 };
        let back = Theme::parse(&t.line()).unwrap();
        assert_eq!(back.name, "Ночь тест");
        assert_eq!((back.style, back.colors, back.opacity), (Style::Dock, c, 70));
        assert_eq!(Theme::parse("a\tnormal\t150\t").unwrap().opacity, 100);
        assert!(Theme::parse("").is_none() && Theme::parse("x\tnormal").is_none());
        let mut one = [u32::MAX; 8];
        one[0] = rgb(1, 2, 3);
        assert_eq!(parse_colors("bg=010203\nzz=1;text=GG"), one);
    }

    #[test]
    fn a_file_of_looks_round_trips_through_text() {
        let mut c = [u32::MAX; 8];
        c[4] = rgb(250, 128, 0);
        let looks = vec![
            Theme { name: "Ночь".into(), style: Style::Dock, colors: c, opacity: 70 },
            Theme { name: "Day".into(), style: Style::Win11Light, colors: [u32::MAX; 8], opacity: 100 },
        ];
        let text = themes_text(&looks);
        assert_eq!(themes_from_text(&text), looks);
        let marked = format!("\u{FEFF}# my looks\n{text}junk line\n");
        assert_eq!(themes_from_text(&marked), looks);
        assert!(themes_from_text("nothing here").is_empty() && themes_from_text("").is_empty());
    }

    #[test]
    fn theme_share_code_round_trips() {
        let mut c = [u32::MAX; 8];
        c[0] = rgb(1, 2, 3);
        c[6] = rgb(200, 100, 50);
        let t = Theme { name: "Ночь 🌙".into(), style: Style::Win11Dark, colors: c, opacity: 70 };
        let code = t.share_code();
        assert!(code.starts_with("WINRUST-LOOK-1:") && !code.contains(char::is_whitespace));
        let back = Theme::from_share_code(&format!("```text\n{code}\n```\n")).unwrap();
        assert_eq!(back, t);
        assert!(Theme::from_share_code("WINRUST-LOOK-1:not-base64!").is_none());
        assert!(Theme::from_share_code("other").is_none());
        assert_eq!(b64url_encode(b"hello"), "aGVsbG8");
        assert_eq!(b64url_decode("aGVsbG8"), Some(b"hello".to_vec()));
        assert!(b64url_decode("a").is_none() && b64url_decode("a!").is_none());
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
        for required in ["icons.txt", "windows-looks.txt", "tray-all.txt", "alttab-monitor.txt", "style.txt", "colors.txt", "ui-font.txt"] {
            assert!(seen.contains(required), "missing shared file {required}");
        }
        assert!(ICON_SIZES.iter().all(|&v| valid_icon_size(v) == Some(v)));
        assert!(OPACITIES.iter().all(|&v| v <= 100));
        assert_eq!(SIDES.len(), 4);
        assert_eq!(AUTOHIDES.len(), 3);
    }

    #[test]
    fn cached_flag_and_u8_round_trip_invalidate_and_propagate_errors() {
        let dir = std::env::temp_dir().join(format!("winrust-style-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let flag = Flag::new("test-flag.txt");
        assert!(!flag.get_in(Some(&dir), || false));
        flag.set_in(Some(&dir), true).unwrap();
        assert!(flag.get_in(Some(&dir), || false));
        std::fs::write(dir.join("test-flag.txt"), "0").unwrap();
        assert!(flag.get_in(Some(&dir), || false));
        flag.invalidate();
        assert!(!flag.get_in(Some(&dir), || false));
        assert!(flag.set_in(None, true).is_err());
        assert!(!flag.get_in(Some(&dir), || false));

        let num = CachedU8::new("test-num.txt", 60);
        assert_eq!(num.get_in(Some(&dir), |s| s.and_then(|v| v.trim().parse().ok()).unwrap_or(60)), 60);
        num.set_in(Some(&dir), 80, "80").unwrap();
        assert_eq!(num.get_in(Some(&dir), |s| s.and_then(|v| v.trim().parse().ok()).unwrap_or(60)), 80);
        std::fs::write(dir.join("test-num.txt"), "90").unwrap();
        assert_eq!(num.get_in(Some(&dir), |s| s.and_then(|v| v.trim().parse().ok()).unwrap_or(60)), 80);
        num.invalidate();
        assert_eq!(num.get_in(Some(&dir), |s| s.and_then(|v| v.trim().parse().ok()).unwrap_or(60)), 90);
        assert!(num.set_in(None, 50, "50").is_err());
        assert_eq!(num.get_in(Some(&dir), |s| s.and_then(|v| v.trim().parse().ok()).unwrap_or(60)), 90);

        assert!(is_writable_in(Some(&dir), "new-file.txt"));
        assert!(is_writable_in(Some(&dir), "test-flag.txt"));
        assert!(!is_writable_in(None, "test-flag.txt"));
        let _ = std::fs::remove_dir_all(&dir);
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

    #[test]
    fn custom_ui_font_round_trips_and_leaves_no_temp_files() {
        let dir = std::env::temp_dir().join(format!("winrust-style-font-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let font_cache = Cached::new("ui-font.txt", None);

        set_custom_ui_font_in(Some(&dir), &font_cache, "JetBrains Mono").unwrap();
        assert_eq!(font_cache.get_in(Some(&dir), |t| t.and_then(|s| parse_font_substitute(s).map(str::to_string))).as_deref(), Some("JetBrains Mono"));
        assert_eq!(std::fs::read_to_string(dir.join("ui-font.txt")).unwrap(), "JetBrains Mono");

        std::fs::write(dir.join("ui-font.txt"), "Fira Code").unwrap();
        assert_eq!(font_cache.get_in(Some(&dir), |t| t.and_then(|s| parse_font_substitute(s).map(str::to_string))).as_deref(), Some("JetBrains Mono"));
        font_cache.invalidate();
        assert_eq!(font_cache.get_in(Some(&dir), |t| t.and_then(|s| parse_font_substitute(s).map(str::to_string))).as_deref(), Some("Fira Code"));

        set_custom_ui_font_in(Some(&dir), &font_cache, "").unwrap();
        assert!(!dir.join("ui-font.txt").exists());
        assert_eq!(font_cache.get_in(Some(&dir), |t| t.and_then(|s| parse_font_substitute(s).map(str::to_string))), None);

        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
        let _ = std::fs::remove_dir_all(&dir);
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
