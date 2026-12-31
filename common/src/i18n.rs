use crate::{launch, style};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed},
};

/// The UI languages: English and Simplified Chinese. The Windows display language by default (English if not Chinese); the choice lives in %ProgramData%\NativeBar\lang.txt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Zh,
}

impl Lang {
    /// The name of the language in itself (for the switch button).
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Zh => "简体中文",
        }
    }
    /// The language after this one: the switch button toggles between them.
    pub fn next(self) -> Lang {
        match self {
            Lang::En => Lang::Zh,
            Lang::Zh => Lang::En,
        }
    }
    pub(crate) fn code(self) -> &'static str {
        ["en", "zh"][self as usize]
    }
    /// The language of a code or a lang.txt line (`en`, `zh`; `zh-CN`, `zh_CN`, `zh-TW`, etc. map to `Zh`).
    pub fn parse(s: &str) -> Lang {
        let s = s.strip_prefix('\u{feff}').unwrap_or(s).trim().to_ascii_lowercase().replace('_', "-");
        if s.starts_with("zh") { Lang::Zh } else { Lang::En }
    }
}

static LANG: AtomicU8 = AtomicU8::new(u8::MAX); // MAX = not read yet, else a `Lang`
static LANG_AT: AtomicU64 = AtomicU64::new(0); // when lang.txt was last read, ms since 1970

pub(crate) fn file() -> Option<PathBuf> {
    if let Some(root) = crate::ipc::sandbox_config_root() { return Some(root.join("shared/lang.txt")); }
    // Debug builds and tests can isolate the file under NATIVEBAR_TEST_ROOT; release builds always use Windows' ProgramData.
    if cfg!(debug_assertions) {
        if let Some(root) = std::env::var_os("NATIVEBAR_TEST_ROOT") {
            return Some(PathBuf::from(root).join("NativeBar").join("lang.txt"));
        }
    }
    Some(PathBuf::from(launch::program_data_dir()).join("NativeBar").join("lang.txt"))
}

thread_local! {
    static SCOPED_LANG: std::cell::Cell<Option<Lang>> = const { std::cell::Cell::new(None) };
}

pub fn scoped_lang() -> Option<Lang> {
    SCOPED_LANG.get()
}

/// Render a complete scene in one language without polling lang.txt mid-frame.
pub fn with_language<T>(language: Lang, draw: impl FnOnce() -> T) -> T {
    struct Restore(Option<Lang>);
    impl Drop for Restore {
        fn drop(&mut self) { SCOPED_LANG.set(self.0); }
    }
    let _guard = Restore(SCOPED_LANG.replace(Some(language)));
    draw()
}

#[test]
fn language_scopes_are_nested_and_local_to_the_caller() {
    assert_eq!(SCOPED_LANG.get(), None);
    with_language(Lang::Zh, || {
        assert_eq!(with_language(Lang::En, lang), Lang::En);
        assert_eq!(lang(), Lang::Zh);
    });
    assert_eq!(SCOPED_LANG.get(), None);
}

/// The current language at run time. In code that has unit tests use `lang!()` instead: it defaults to English under `cargo test`.
pub fn lang() -> Lang {
    if let Some(language) = SCOPED_LANG.get() { return language; }
    if now_ms().saturating_sub(LANG_AT.load(Relaxed)) > 1000 {
        reload_lang(); // another NativeBar program may have switched it
    }
    match LANG.load(Relaxed) {
        0 => Lang::En,
        1 => Lang::Zh,
        _ => {
            let l = file().and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(system_lang, |s| Lang::parse(&s));
            LANG.store(l as u8, Relaxed);
            LANG_AT.store(now_ms(), Relaxed);
            l
        }
    }
}

/// Until a language is picked (no lang.txt yet, e.g. the installer's first start): the Windows display language,
/// English when not Chinese.
fn system_lang() -> Lang {
    lang_of_langid(unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() })
}

/// The language of a Windows LANGID, by its primary language (the low 10 bits).
fn lang_of_langid(id: u16) -> Lang {
    match id & 0x3FF {
        0x04 => Lang::Zh,
        _ => Lang::En,
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Forgets the cached language: the next `lang()` reads lang.txt (on the broadcast, see `style::reload`).
pub fn reload_lang() {
    LANG.store(u8::MAX, Relaxed);
}

/// Switches this process, writes the choice and tells every NativeBar window to repaint in it.
/// False: the file could not be written (an unelevated installer, a user without rights on %ProgramData%), so the
/// other programs keep their language; the caller can say so instead of promising a restart that changes nothing.
pub fn set_lang(l: Lang) -> bool {
    LANG.store(l as u8, Relaxed);
    LANG_AT.store(now_ms(), Relaxed);
    let ok = match file() {
        Some(f) => {
            let _ = std::fs::create_dir_all(f.parent().unwrap());
            std::fs::write(&f, l.code()).is_ok()
        }
        None => false,
    };
    if ok {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(windows_sys::Win32::UI::WindowsAndMessaging::HWND_BROADCAST, style::msg(), 0, 0) };
    }
    ok
}

/// The bytes a console child (reg.exe, sc.exe, taskkill, PowerShell) writes to a pipe carry its console's code page —
/// the OEM one — not UTF-8, whatever `utf8_console` set for a window: `from_utf8_lossy` turns a non-ASCII
/// error into noise (#1285). Decode with the code page the child actually used.
pub fn oem_to_utf8(bytes: &[u8]) -> String {
    codepage_to_utf8(bytes, windows_sys::Win32::Globalization::CP_OEMCP)
}

fn codepage_to_utf8(bytes: &[u8], page: u32) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let mut wide = vec![0u16; bytes.len()]; // one unit per byte at most
    let n = unsafe { windows_sys::Win32::Globalization::MultiByteToWideChar(page, 0, bytes.as_ptr(), bytes.len() as i32, wide.as_mut_ptr(), wide.len() as i32) };
    String::from_utf16_lossy(&wide[..n.max(0) as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_file_accepts_utf8_bom_without_losing_chinese() {
        assert_eq!(Lang::parse(std::str::from_utf8(b"\xef\xbb\xbfzh").unwrap()), Lang::Zh);
        assert_eq!(Lang::parse(std::str::from_utf8(b"\xef\xbb\xbfzh-TW\r\n").unwrap()), Lang::Zh);
        assert_eq!(Lang::parse(" zh_CN\r\n"), Lang::Zh);
        assert_eq!(Lang::parse("en"), Lang::En);
    }

    #[test]
    fn langid_maps_to_ui_language() {
        assert_eq!(lang_of_langid(0x0804), Lang::Zh); // zh-CN
        assert_eq!(lang_of_langid(0x0404), Lang::Zh); // zh-TW
        assert_eq!(lang_of_langid(0x0C04), Lang::Zh); // zh-HK
        assert_eq!(lang_of_langid(0x0409), Lang::En); // en-US
        assert_eq!(lang_of_langid(0x0419), Lang::En);
        assert_eq!(lang_of_langid(0x0411), Lang::En);
    }

    #[test]
    fn oem_decode_keeps_ascii_and_empty_intact() {
        assert_eq!(oem_to_utf8(b""), "");
        assert_eq!(oem_to_utf8(b"reg add HKLM\\SOFTWARE\\X OK"), "reg add HKLM\\SOFTWARE\\X OK");
    }

    #[test]
    fn codepage_decode_reads_the_errors_a_console_child_writes() {
        // "错误: 拒绝访问。" in GBK: what reg.exe pipes on a Chinese Windows when an IFEO write is refused (#1285)
        let gbk: [u8; 16] = [180, 237, 206, 243, 58, 32, 190, 220, 190, 248, 183, 195, 206, 202, 161, 163];
        assert_eq!(codepage_to_utf8(&gbk, 936), "错误: 拒绝访问。");
    }
}
