//! Code shared by the WinRust programs: the language switch (`t!`, `tf!`, `lang!`, `en!`), styles, shortcuts, Win+D.
//! Use it with `#[macro_use] extern crate winrust_common;` at the crate root.
//!
//! The language of %ProgramData%\WinRust\lang.txt ("en", "ru", "ja", "pt", "zh", ..., "uk"); until one is picked, the
//! Windows display language (English if untranslated). Every program follows a switch live: the file is read again at
//! most once a second, and the switch broadcasts `style::msg()`.

mod i18n;
#[cfg(feature = "audio")]
pub mod audio;
pub mod apps;
pub mod autodark;
pub mod barmenu;
pub mod brightness;
pub mod bt;
pub mod crash;
pub mod custom_presets;
pub mod desktop;
pub mod dpi;
#[cfg(feature = "dwrite")]
pub mod dwrite;
pub mod fg;
pub mod frames;
pub mod hdr;
pub mod icons;
pub mod install;
pub mod ipc;
pub mod launch;
pub mod motion;
pub mod msg;
pub mod place;
pub mod policy;
pub mod power;
pub mod power_mode;
pub mod proc;
pub mod profile;
pub mod quiet;
#[cfg(feature = "radios")]
pub mod radios;
pub mod reg;
pub mod scrollbar;
pub mod settings;
pub mod shortcuts;
pub mod startmenu;
pub mod style;
pub mod tables;
#[cfg(feature = "tasks")]
pub mod task;
pub mod touch;
pub mod usage;
pub mod utf16;
pub mod window_list;

pub use i18n::{Lang, lang, with_language, oem_to_utf8, reload_lang, set_lang};
#[cfg(test)]
use i18n::file;

/// Switch a real console window's output code page to UTF-8 so non-ASCII output is not garbled.
pub fn utf8_console() {
    use windows_sys::Win32::System::Console::{GetConsoleMode, GetStdHandle, SetConsoleOutputCP, STD_OUTPUT_HANDLE};
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut mode = 0u32;
        if !h.is_null() && h != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE && GetConsoleMode(h, &mut mode) != 0 {
            SetConsoleOutputCP(65001);
        }
    }
}

/// wlanapi.dll exists. Windows Server without the Wireless LAN Service feature has none; topbar loads it only on first
/// use (/DELAYLOAD in build.rs) so it starts there anyway (#390). Ask this before any Wlan* call.
pub fn wlan_api() -> bool {
    static OK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OK.get_or_init(|| {
        use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
        let name: Vec<u16> = "wlanapi.dll".encode_utf16().chain([0]).collect();
        !unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) }.is_null()
    })
}

/// "Show in folder": opens `path`'s folder with the file selected through the Windows shell handler.
pub fn reveal(path: &str) {
    if path.trim().is_empty() {
        return;
    }
    launch::explorer_select(path);
}

pub const THIS_PC: &str = "shell:MyComputerFolder";

pub fn is_this_pc_address(address: &str) -> bool {
    [THIS_PC, "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", "shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"]
        .iter().any(|known| address.eq_ignore_ascii_case(known))
}

/// The Windows build number (19045 = Windows 10 22H2, 22000 and up = Windows 11), read once. 0 if the registry will not say.
pub fn windows_build() -> u32 {
    static BUILD: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *BUILD.get_or_init(|| reg::get_text(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|s| s.trim().parse().ok()).unwrap_or(0))
}

/// Windows 11 or later: the taskbar moved its buttons to the middle there.
pub fn win11() -> bool {
    windows_build() >= 22000
}

/// `lang!()`: the current `Lang`. `cfg!(test)` is checked in the calling crate, so its unit tests keep their Russian expectations.
#[macro_export]
macro_rules! lang {
    () => {
        if cfg!(test) { $crate::Lang::Ru } else { $crate::lang() }
    };
}

/// `en!()`: true for English only.
#[macro_export]
macro_rules! en {
    () => {
        $crate::lang!() == $crate::Lang::En
    };
}

/// `dot!()`: true where the decimal separator is a dot (English, Japanese, Chinese); Russian and Portuguese use a comma.
#[macro_export]
macro_rules! dot {
    () => {
        matches!($crate::lang!(), $crate::Lang::En | $crate::Lang::Ja | $crate::Lang::Zh | $crate::Lang::ZhTw | $crate::Lang::Ko | $crate::Lang::Ar)
    };
}

/// `t!("русский", "english", ar: "العربية", ja: "日本語", pt: "português", ..)`: a text in the current language.
#[macro_export]
macro_rules! t {
    ($ru:expr, $en:expr $(, $k:ident : $v:expr)* $(,)?) => {{
        let l = $crate::lang!();
        #[allow(clippy::never_loop)]
        'text: loop {
            $( if l == $crate::__lang!($k) { break 'text $v; } )*
            break 'text if l == $crate::Lang::Ru { $ru } else { $en };
        }
    }};
}

/// `tf!("русский {}", "english {}", ar: "العربية {}", ja: "日本語 {}", .., args...)`: format! in the current language.
#[macro_export]
macro_rules! tf {
    (@arms $ru:literal $en:literal [$($acc:tt)*] , $k:ident : $v:literal $($rest:tt)*) => {
        $crate::tf!(@arms $ru $en [$($acc)* ($k $v)] $($rest)*)
    };
    (@arms $ru:literal $en:literal $arms:tt $($args:tt)*) => {
        $crate::tf!(@pick $ru $en $arms [$($args)*])
    };
    (@pick $ru:literal $en:literal [$(($k:ident $v:literal))*] $args:tt) => {{
        let l = $crate::lang!();
        #[allow(clippy::never_loop)]
        'text: loop {
            $( if l == $crate::__lang!($k) { break 'text $crate::tf!(@fmt $v $args); } )*
            break 'text if l == $crate::Lang::Ru { $crate::tf!(@fmt $ru $args) } else { $crate::tf!(@fmt $en $args) };
        }
    }};
    (@fmt $f:literal [$(, $a:expr)* $(,)?]) => {
        format!($f $(, $a)*)
    };
    ($ru:literal, $en:literal $($rest:tt)*) => {
        $crate::tf!(@arms $ru $en [] $($rest)*)
    };
}

/// The language a `t!`/`tf!` arm is named after.
#[doc(hidden)]
#[macro_export]
macro_rules! __lang {
    (ja) => { $crate::Lang::Ja };
    (pt) => { $crate::Lang::Pt };
    (zh) => { $crate::Lang::Zh };
    (cs) => { $crate::Lang::Cs };
    (tw) => { $crate::Lang::ZhTw };
    (ko) => { $crate::Lang::Ko };
    (tr) => { $crate::Lang::Tr };
    (fr) => { $crate::Lang::Fr };
    (de) => { $crate::Lang::De };
    (es) => { $crate::Lang::Es };
    (uk) => { $crate::Lang::Uk };
    (ar) => { $crate::Lang::Ar };
    (pl) => { $crate::Lang::Pl };
}

#[cfg(test)]
mod tests {
    #[test]
    fn tests_run_in_russian() {
        assert_eq!(t!("да", "yes", ar: "نعم", pl: "tak"), "да");
        assert_eq!(tf!("{} шт", "{} pcs", ar: "{} قطعة", pl: "{} szt.", 3), "3 шт");
        assert_eq!(t!("да", "yes", ar: "نعم", ja: "はい", pt: "sim", zh: "是", uk: "так", pl: "tak"), "да");
        assert_eq!(tf!("{} шт", "{} pcs", ar: "{} قطعة", ja: "{} 個", pt: "{} un.", zh: "{} 个", uk: "{} шт", pl: "{} szt.", 3), "3 шт");
    }

    #[test]
    fn lang_codes() {
        use super::Lang;
        assert_eq!(Lang::parse(" pt-BR "), Lang::Pt);
        assert_eq!(Lang::parse("ZH-cn"), Lang::Zh);
        assert_eq!(Lang::parse("zh_Hans"), Lang::Zh);
        assert_eq!(Lang::Zh.next(), Lang::Cs);
        assert_eq!(Lang::Cs.next(), Lang::Es);
        assert_eq!(Lang::Es.next(), Lang::De);
        assert_eq!(Lang::De.next(), Lang::Fr);
        assert_eq!(Lang::Fr.next(), Lang::Tr);
        assert_eq!(Lang::Tr.next(), Lang::ZhTw);
        assert_eq!(Lang::ZhTw.next(), Lang::Ko);
        assert_eq!(Lang::Ko.next(), Lang::Uk);
        assert_eq!(Lang::Uk.next(), Lang::Ar);
        assert_eq!(Lang::Ar.next(), Lang::Pl);
        assert_eq!(Lang::Pl.next(), Lang::En);
        assert_eq!(Lang::parse("pl-PL"), Lang::Pl);
        assert_eq!(Lang::parse("ar-SA"), Lang::Ar);
        assert_eq!(Lang::parse("ar"), Lang::Ar);
        assert_eq!(Lang::parse("uk-UA"), Lang::Uk);
        assert_eq!(Lang::parse("uk"), Lang::Uk);
        assert_eq!(Lang::parse("ko-KR"), Lang::Ko);
        assert_eq!(Lang::parse("zh-TW"), Lang::ZhTw);
        assert_eq!(Lang::parse("tr"), Lang::Tr);
        assert_eq!(Lang::parse("fr"), Lang::Fr);
        assert_eq!(Lang::parse("de"), Lang::De);
        assert_eq!(Lang::parse("es"), Lang::Es);
        assert_eq!(Lang::parse("cs-CZ"), Lang::Cs);
        assert_eq!(Lang::parse("JA"), Lang::Ja);
        assert_eq!(Lang::parse("ru"), Lang::Ru);
        assert_eq!(Lang::parse("x"), Lang::En);
        assert_eq!(Lang::Pt.next(), Lang::Zh);
    }

    fn known_folder(id: &windows_sys::core::GUID) -> String {
        use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::SHGetKnownFolderPath};
        let mut p: *mut u16 = std::ptr::null_mut();
        assert_eq!(unsafe { SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) }, 0);
        assert!(!p.is_null());
        let n = unsafe { (0..).take_while(|&i| *p.add(i) != 0).count() };
        let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) });
        unsafe { CoTaskMemFree(p as *mut _) };
        s
    }

    #[test]
    fn system_folders_ignore_bogus_environment() {
        let root = std::env::temp_dir().join(format!("winrust-system-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bogus_pf = root.join("ProgramFiles");
        let bogus_pd = root.join("ProgramData");
        let bogus_win = root.join("Windows");
        let make = |path: &std::path::Path, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        for rel in [
            r"WinRust\WinRust.exe",
            r"WinRust\version.txt",
            r"topbar\topbar.exe",
            r"PowerShell\7\pwsh.exe",
            r"bogus-only\probe.exe",
        ] {
            make(&bogus_pf.join(rel), "decoy");
        }
        for rel in [
            r"WinRust\lang.txt",
            r"WinRust\style.txt",
            r"WinRust\shortcuts.txt",
        ] {
            make(&bogus_pd.join(rel), "game");
        }
        make(&bogus_win.join("explorer.exe"), "decoy");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "tests::system_folders_ignore_bogus_environment_child"])
            .env("WINRUST_TEST_BOGUS_PF", &bogus_pf)
            .env("WINRUST_TEST_BOGUS_PD", &bogus_pd)
            .env("WINRUST_TEST_BOGUS_WIN", &bogus_win)
            .status()
            .unwrap();
        let _ = std::fs::remove_dir_all(&root);
        assert!(status.success(), "child test failed");
    }

    #[test]
    #[ignore = "run by system_folders_ignore_bogus_environment with bogus environment variables"]
    fn system_folders_ignore_bogus_environment_child() {
        use std::path::PathBuf;
        use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_Windows};
        let real_pf = known_folder(&FOLDERID_ProgramFiles);
        let real_pd = known_folder(&FOLDERID_ProgramData);
        let real_win = known_folder(&FOLDERID_Windows);
        let real_pf_path = PathBuf::from(&real_pf);
        let real_pd_path = PathBuf::from(&real_pd);
        let real_win_path = PathBuf::from(&real_win);
        let bogus_pf = PathBuf::from(std::env::var_os("WINRUST_TEST_BOGUS_PF").expect("bogus ProgramFiles"));
        let bogus_pd = PathBuf::from(std::env::var_os("WINRUST_TEST_BOGUS_PD").expect("bogus ProgramData"));
        let bogus_win = PathBuf::from(std::env::var_os("WINRUST_TEST_BOGUS_WIN").expect("bogus Windows"));
        unsafe {
            std::env::set_var("ProgramFiles", &bogus_pf);
            std::env::set_var("ProgramData", &bogus_pd);
            std::env::set_var("SystemRoot", &bogus_win);
            std::env::set_var("windir", &bogus_win);
            std::env::remove_var("WINRUST_TEST_BOGUS_PF");
            std::env::remove_var("WINRUST_TEST_BOGUS_PD");
            std::env::remove_var("WINRUST_TEST_BOGUS_WIN");
            std::env::remove_var("WINRUST_TEST_ROOT");
            std::env::remove_var("WINRUST_SHORTCUTS");
            std::env::remove_var("APPDATA");
        }
        assert_eq!(std::env::var_os("ProgramFiles").as_deref(), Some(bogus_pf.as_os_str()));
        assert_eq!(std::env::var_os("ProgramData").as_deref(), Some(bogus_pd.as_os_str()));
        assert_eq!(std::env::var_os("SystemRoot").as_deref(), Some(bogus_win.as_os_str()));
        assert_eq!(std::env::var_os("windir").as_deref(), Some(bogus_win.as_os_str()));
        assert_ne!(real_pf_path, bogus_pf);
        assert_ne!(real_pd_path, bogus_pd);
        assert_ne!(real_win_path, bogus_win);
        assert_eq!(super::launch::program_files_dir(), real_pf);
        assert_eq!(super::launch::program_data_dir(), real_pd);
        assert_eq!(super::launch::windows_dir(), real_win);
        assert_eq!(super::launch::system_program("explorer.exe"), format!(r"{real_win}\explorer.exe"));
        assert_eq!(super::launch::system_program("pwsh"), format!(r"{real_pf}\PowerShell\7\pwsh.exe"));
        assert_eq!(super::install::home(), real_pf_path.join("WinRust"));
        assert_eq!(super::install::self_exe(), real_pf_path.join(r"WinRust\WinRust.exe"));
        assert_eq!(super::install::version_file(), real_pf_path.join(r"WinRust\version.txt"));
        assert_eq!(
            super::install::component_exe_paths("topbar"),
            vec![real_pf_path.join(r"topbar\topbar.exe"), real_pf_path.join(r"topbar\reshell.exe")]
        );
        assert_eq!(super::install::installed_components(), super::install::installed_components_in(&real_pf_path));
        assert_eq!(super::style::data_dir(), Some(real_pd_path.join("WinRust")));
        assert_eq!(super::style::data_file("style.txt"), Some(real_pd_path.join(r"WinRust\style.txt")));
        assert_eq!(super::file(), Some(real_pd_path.join(r"WinRust\lang.txt")));
        assert_eq!(
            super::apps::own_start_menus(),
            vec![format!(r"{}\microsoft\windows\start menu\programs\", real_pd.trim_end_matches('\\').to_lowercase())]
        );
        assert_eq!(super::shortcuts::file(), Some(real_pd_path.join(r"WinRust\shortcuts.txt")));
        assert_eq!(super::shortcuts::program_file(r"topbar\topbar.exe"), real_pf_path.join(r"topbar\topbar.exe"));
        assert!(!super::shortcuts::pf(r"bogus-only\probe.exe"), "bogus ProgramFiles probe must not be found");
        assert_eq!(super::shortcuts::pf(r"topbar\topbar.exe"), real_pf_path.join(r"topbar\topbar.exe").is_file());
        #[cfg(feature = "apps")]
        assert_eq!(super::apps::start_menu_bases(), vec![real_pd_path]);
    }

    #[test]
    fn the_build_number_is_read() {
        assert!(super::windows_build() >= 10240, "{}", super::windows_build());
        assert_eq!(super::win11(), super::windows_build() >= 22000);
    }
}
