//! File overrides in the active settings store with legacy registry fallback.

use super::*;

pub(super) const KEY: &str = r"HKCU\Software\WinRust\Enhancements";
const KNOWN: [&str; 2] = ["BlockF1", "DragPreviews"];

const FILES: [&str; 2] = ["topbar-block-f1.txt", "topbar-drag-previews.txt"];

thread_local! {
    static VALUES: Cell<[Option<u32>; 2]> = const { Cell::new([None; 2]) };
}

pub(super) fn invalidate() { VALUES.set([None; 2]); }

pub(crate) fn get(name: &str, default: u32) -> u32 {
    let Some(i) = KNOWN.iter().position(|&key| key == name) else { return default };
    let mut values = VALUES.get();
    if let Some(value) = values[i] { return value; }
    let value = std::fs::read_to_string(crate::appdata_file(FILES[i])).ok()
        .and_then(|s| s.trim().parse::<u32>().ok()).filter(|v| *v <= 1)
        .or_else(|| i18n::reg::get_dword(KEY, name)).unwrap_or(default);
    values[i] = Some(value);
    VALUES.set(values);
    value
}

pub(super) fn patch(name: &str, value: u32) -> ConfigPatch {
    let mut p = ConfigPatch::default();
    if let Some(i) = KNOWN.iter().position(|&key| key == name) {
        p = p.user_file(FILES[i], Some(value.to_string().into_bytes()));
    }
    p
}

pub(super) fn reset(mut p: ConfigPatch) -> ConfigPatch {
    for file in FILES { p = p.user_file(file, Some(b"0".to_vec())); }
    p
}
