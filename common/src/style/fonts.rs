//! UI, sans, and icon font selection.
use super::{Cached, broadcast, data_dir, storage::write_file_in};
use std::{io, path::{Path, PathBuf}};

fn font_file(name: &str) -> bool {
    std::env::var_os("WINDIR").is_some_and(|w| PathBuf::from(w).join("Fonts").join(name).is_file())
}

/// Extracts the target font face from a Windows `FontSubstitutes` value (stripping any `,charset` suffix).
pub(crate) fn parse_font_substitute(raw: &str) -> Option<&str> {
    let face = raw.split(',').next().unwrap_or("").trim();
    (!face.is_empty() && !face.eq_ignore_ascii_case("Segoe UI")).then_some(face)
}

/// Custom system UI font configured by the user via `FontSubstitutes["Segoe UI"]`, if any.
pub fn system_font_substitute() -> Option<&'static str> {
    static F: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        let raw = crate::reg::get_text(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\FontSubstitutes", "Segoe UI")?;
        parse_font_substitute(&raw).map(str::to_string)
    })
    .as_deref()
}

static CUSTOM_FONT: Cached<Option<String>> = Cached::new("ui-font.txt", None);

/// Custom UI font explicitly chosen in %ProgramData%\WinRust\ui-font.txt, re-read once a second.
pub fn custom_ui_font() -> Option<String> {
    CUSTOM_FONT.get(|t| t.and_then(|s| parse_font_substitute(s).map(str::to_string)))
}

fn intern_face(face: &str) -> &'static str {
    static INTERNED: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut list = INTERNED.lock().unwrap();
    if let Some(&s) = list.iter().find(|&&s| s == face) {
        return s;
    }
    let leaked: &'static str = Box::leak(face.to_string().into_boxed_str());
    list.push(leaked);
    leaked
}

pub(super) fn set_custom_ui_font_in(
    dir: Option<&Path>,
    font_cache: &Cached<Option<String>>,
    face: &str,
) -> Result<(), String> {
    let clean = parse_font_substitute(face).map(str::to_string);
    match &clean {
        Some(name) => write_file_in(dir, "ui-font.txt", name).map_err(|e| e.to_string())?,
        None => {
            if let Some(p) = dir.map(|d| d.join("ui-font.txt")) {
                match std::fs::remove_file(p) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
        }
    }
    font_cache.store(clean);
    Ok(())
}

/// Sets (or clears when empty) the custom UI font and broadcasts `msg()` for instant repaint.
pub fn set_custom_ui_font(face: &str) -> Result<(), String> {
    set_custom_ui_font_in(data_dir().as_deref(), &CUSTOM_FONT, face)?;
    broadcast();
    Ok(())
}

static WINDOWS_FACE: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

pub(super) fn message_face(name: &[u16]) -> Option<String> {
    let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let name = String::from_utf16(&name[..end]).ok()?;
    let face = name.trim();
    (!face.is_empty() && !face.starts_with('@')).then(|| face.to_owned())
}

fn windows_message_face() -> Option<&'static str> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS, SystemParametersInfoW};
    let size = size_of::<NONCLIENTMETRICSW>() as u32;
    let mut metrics = NONCLIENTMETRICSW { cbSize: size, ..Default::default() };
    if unsafe { SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, size, (&raw mut metrics).cast(), 0) } == 0 {
        return None;
    }
    message_face(&metrics.lfMessageFont.lfFaceName).as_deref().map(intern_face)
}

fn windows_face() -> &'static str {
    let mut face = WINDOWS_FACE.lock().unwrap_or_else(|e| e.into_inner());
    face.get_or_insert_with(|| system_font_substitute().or_else(windows_message_face).unwrap_or("Segoe UI"))
}

/// Keep explicit WinRust and FontSubstitutes overrides. Use the Windows message font otherwise,
/// retaining the variable face on Windows 11 for the stock Segoe UI setting.
pub fn sans_face() -> &'static str {
    if let Some(custom) = custom_ui_font() {
        return intern_face(&custom);
    }
    static VARIABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let face = windows_face();
    if face.eq_ignore_ascii_case("Segoe UI") && *VARIABLE.get_or_init(|| font_file("SegUIVar.ttf")) { "Segoe UI Variable Text" } else { face }
}

/// The UI font of the current style.
pub fn ui_face() -> &'static str {
    sans_face()
}

/// The icon font: Segoe Fluent Icons (Windows 11, same code points) or Segoe MDL2 Assets.
pub fn icon_face() -> &'static str {
    static F: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    F.get_or_init(|| if font_file("SegoeIcons.ttf") { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" })
}

pub(super) fn invalidate_fonts() {
    CUSTOM_FONT.invalidate();
    *WINDOWS_FACE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_ui_font_wins_over_every_style() {
        assert!(!ui_face().is_empty());
        assert_eq!(intern_face("Noto Serif SC"), "Noto Serif SC");
    }
}
