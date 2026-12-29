//! Per-user enhancement preferences stored in `HKCU\Software\WinRust\Enhancements`.

use super::*;

pub(super) const KEY: &str = r"HKCU\Software\WinRust\Enhancements";
const KNOWN: [&str; 2] = ["BlockF1", "DragPreviews"];

const TRIAL_FILES: [&str; 2] = ["topbar-block-f1.txt", "topbar-drag-previews.txt"];

thread_local! {
    static VALUES: Cell<[Option<u32>; 2]> = const { Cell::new([None; 2]) };
}

pub(super) fn invalidate() { VALUES.set([None; 2]); }

pub(crate) fn get(name: &str, default: u32) -> u32 {
    let Some(i) = KNOWN.iter().position(|&key| key == name) else { return default };
    let mut values = VALUES.get();
    if let Some(value) = values[i] { return value; }
    // A promoted trial can have an explicit override. A normal Studio edit
    // returns ownership to the existing registry preference.
    let value = std::fs::read_to_string(crate::appdata_file(TRIAL_FILES[i])).ok()
        .and_then(|s| s.trim().parse::<u32>().ok()).filter(|v| *v <= 1)
        .or_else(|| i18n::reg::get_dword(KEY, name)).unwrap_or(default);
    values[i] = Some(value);
    VALUES.set(values);
    value
}

pub(super) fn put(name: &str, value: u32) {
    let Some(i) = KNOWN.iter().position(|&key| key == name) else { return };
    let path = crate::appdata_file(TRIAL_FILES[i]);
    if ipc::sandbox_config_root().is_some() {
        let _ = i18n::style::write_atomic_bytes(&path, value.to_string().as_bytes());
    } else if i18n::reg::set_dword(KEY, name, value) {
        let _ = std::fs::remove_file(path);
    }
    invalidate();
    crate::run::sync_help();
}

pub(super) fn reset() {
    for (name, file) in KNOWN.into_iter().zip(TRIAL_FILES) {
        if ipc::sandbox_config_root().is_some() {
            put(name, 0);
        } else {
            i18n::reg::delete_value(KEY, name);
            let _ = std::fs::remove_file(crate::appdata_file(file));
        }
    }
    invalidate();
    crate::run::sync_help();
}
