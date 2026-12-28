//! Per-user enhancement preferences stored in `HKCU\Software\WinRust\Enhancements`.

use super::*;

pub(super) const KEY: &str = r"HKCU\Software\WinRust\Enhancements";
const KNOWN: [&str; 2] = ["BlockF1", "DragPreviews"];

pub(super) fn get(name: &str, default: u32) -> u32 {
    i18n::reg::get_dword(KEY, name).unwrap_or(default)
}

pub(super) fn put(name: &str, value: u32) {
    let _ = i18n::reg::set_dword(KEY, name, value);
}

pub(super) fn reset() {
    for name in KNOWN {
        i18n::reg::delete_value(KEY, name);
    }
}
