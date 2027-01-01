//! Code shared by the NativeBar programs: the language switch (`t!`, `tf!`, `lang!`, `en!`), styles, shortcuts, Win+D.
//! Use it with `#[macro_use] extern crate nativebar_common;` at the crate root.
//!
//! The language of %ProgramData%\NativeBar\lang.txt ("en", "zh"); until one is picked, the
//! Windows display language (English if not Chinese). Every program follows a switch live: the file is read again at
//! most once a second, and the switch broadcasts `style::msg()`.

mod i18n;
#[cfg(feature = "audio")]
pub mod audio;
pub mod apps;
pub mod autodark;
pub mod brightness;
pub mod bt;
pub mod crash;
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
pub mod lite;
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
pub(crate) mod registry_transaction;
pub mod settings;
pub mod shell_mode;
pub mod shell_report;
pub mod shortcuts;
pub mod startmenu;
pub mod style;
// The shell supervisor needs process SIDs without linking Task Scheduler.
#[path = "task/identity.rs"]
pub mod identity;
#[cfg(feature = "tasks")]
pub mod task;
pub mod touch;
pub mod usage;
mod utf16;
pub mod window_list;

pub use i18n::{Lang, lang, scoped_lang, with_language, oem_to_utf8, reload_lang, set_lang};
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

/// The Windows build number (19045 = Windows 10 22H2, 22000 and up = Windows 11), read once. 0 if the registry will not say.
pub fn windows_build() -> u32 {
    static BUILD: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *BUILD.get_or_init(|| reg::get_text(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber").and_then(|s| s.trim().parse().ok()).unwrap_or(0))
}

/// Windows 11 or later: the taskbar moved its buttons to the middle there.
pub fn win11() -> bool {
    windows_build() >= 22000
}

/// `lang!()`: the current `Lang`. `cfg!(test)` is checked in the calling crate, so its unit tests default to English.
#[macro_export]
macro_rules! lang {
    () => {
        if cfg!(test) { $crate::scoped_lang().unwrap_or($crate::Lang::En) } else { $crate::lang() }
    };
}

/// `en!()`: true for English only.
#[macro_export]
macro_rules! en {
    () => {
        $crate::lang!() == $crate::Lang::En
    };
}

/// `dot!()`: true where the decimal separator is a dot (both English and Chinese use `.`).
#[macro_export]
macro_rules! dot {
    () => {
        true
    };
}

/// `t!("english", "简体中文")`: a text in the current language.
/// `t!(@lang language, ...)` uses a view's sampled language, including in headless previews.
#[macro_export]
macro_rules! t {
    (@lang $language:expr, $en:expr, $zh:expr $(,)?) => {
        if $language == $crate::Lang::Zh { $zh } else { $en }
    };
    (@lang $language:expr, $en:expr $(,)?) => {{
        let _ = $language;
        $en
    }};
    ($en:expr, $zh:expr $(,)?) => {
        $crate::t!(@lang $crate::lang!(), $en, $zh)
    };
    ($en:expr $(,)?) => {
        $en
    };
}

/// `tf!("english {}", "简体中文 {}", args...)`: format! in the current language.
#[macro_export]
macro_rules! tf {
    (@lang $language:expr, $en:literal, $zh:literal $(, $a:expr)* $(,)?) => {
        if $language == $crate::Lang::Zh {
            format!($zh $(, $a)*)
        } else {
            format!($en $(, $a)*)
        }
    };
    ($en:literal, $zh:literal $(, $a:expr)* $(,)?) => {
        $crate::tf!(@lang $crate::lang!(), $en, $zh $(, $a)*)
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn tests_run_in_english() {
        assert_eq!(t!("yes", "是"), "yes");
        assert_eq!(tf!("{} pcs", "{} 个", 3), "3 pcs");
        crate::with_language(crate::Lang::Zh, || {
            assert_eq!(t!("yes", "是"), "是");
            assert_eq!(tf!("{} pcs", "{} 个", 3), "3 个");
        });
    }

    #[test]
    fn lang_codes() {
        use super::Lang;
        assert_eq!(Lang::parse("ZH-cn"), Lang::Zh);
        assert_eq!(Lang::parse("zh_Hans"), Lang::Zh);
        assert_eq!(Lang::parse("zh-TW"), Lang::Zh);
        assert_eq!(Lang::parse("en-US"), Lang::En);
        assert_eq!(Lang::parse("x"), Lang::En);
        assert_eq!(Lang::En.next(), Lang::Zh);
        assert_eq!(Lang::Zh.next(), Lang::En);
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
        let root = std::env::temp_dir().join(format!("nativebar-system-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bogus_pf = root.join("ProgramFiles");
        let bogus_pd = root.join("ProgramData");
        let bogus_win = root.join("Windows");
        let make = |path: &std::path::Path, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        for rel in [
            r"NativeBar\NativeBar-Admin.exe",
            r"NativeBar\version.txt",
            r"NativeBar\NativeBar.exe",
            r"PowerShell\7\pwsh.exe",
            r"bogus-only\probe.exe",
        ] {
            make(&bogus_pf.join(rel), "decoy");
        }
        for rel in [
            r"NativeBar\lang.txt",
            r"NativeBar\style.txt",
            r"NativeBar\shortcuts.txt",
        ] {
            make(&bogus_pd.join(rel), "game");
        }
        make(&bogus_win.join("explorer.exe"), "decoy");
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "tests::system_folders_ignore_bogus_environment_child"])
            .env("NATIVEBAR_TEST_BOGUS_PF", &bogus_pf)
            .env("NATIVEBAR_TEST_BOGUS_PD", &bogus_pd)
            .env("NATIVEBAR_TEST_BOGUS_WIN", &bogus_win)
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
        let bogus_pf = PathBuf::from(std::env::var_os("NATIVEBAR_TEST_BOGUS_PF").expect("bogus ProgramFiles"));
        let bogus_pd = PathBuf::from(std::env::var_os("NATIVEBAR_TEST_BOGUS_PD").expect("bogus ProgramData"));
        let bogus_win = PathBuf::from(std::env::var_os("NATIVEBAR_TEST_BOGUS_WIN").expect("bogus Windows"));
        unsafe {
            std::env::set_var("ProgramFiles", &bogus_pf);
            std::env::set_var("ProgramData", &bogus_pd);
            std::env::set_var("SystemRoot", &bogus_win);
            std::env::set_var("windir", &bogus_win);
            std::env::remove_var("NATIVEBAR_TEST_BOGUS_PF");
            std::env::remove_var("NATIVEBAR_TEST_BOGUS_PD");
            std::env::remove_var("NATIVEBAR_TEST_BOGUS_WIN");
            std::env::remove_var("NATIVEBAR_TEST_ROOT");
            std::env::remove_var("NATIVEBAR_SHORTCUTS");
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
        assert_eq!(super::install::home(), real_pf_path.join("NativeBar"));
        assert_eq!(super::install::self_exe(), real_pf_path.join(r"NativeBar\NativeBar-Admin.exe"));
        assert_eq!(
            super::install::component_exe_paths("nativebar"),
            vec![real_pf_path.join(r"NativeBar\NativeBar.exe"), real_pf_path.join(r"NativeBar\NativeBarHost.exe")]
        );
        assert_eq!(super::style::data_dir(), Some(real_pd_path.join("NativeBar")));
        assert_eq!(super::style::data_file("style.txt"), Some(real_pd_path.join(r"NativeBar\style.txt")));
        assert_eq!(super::file(), Some(real_pd_path.join(r"NativeBar\lang.txt")));
        assert_eq!(super::shortcuts::file(), Some(real_pd_path.join(r"NativeBar\shortcuts.txt")));
        assert_eq!(super::shortcuts::program_file(r"NativeBar\NativeBar.exe"), real_pf_path.join(r"NativeBar\NativeBar.exe"));
        assert!(!super::shortcuts::pf(r"bogus-only\probe.exe"), "bogus ProgramFiles probe must not be found");
        assert_eq!(super::shortcuts::pf(r"NativeBar\NativeBar.exe"), real_pf_path.join(r"NativeBar\NativeBar.exe").is_file());
    }

    #[test]
    fn the_build_number_is_read() {
        assert!(super::windows_build() >= 10240, "{}", super::windows_build());
        assert_eq!(super::win11(), super::windows_build() >= 22000);
    }
}
