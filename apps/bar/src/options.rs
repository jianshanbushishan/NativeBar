//! topbar: the settings files and use counters.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

mod bar_style;
pub(crate) use bar_style::*;

pub(super) static OPT_VALS: std::sync::OnceLock<[std::sync::atomic::AtomicU32; OPTS.len()]> = std::sync::OnceLock::new();
static LOCK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0xFF); // 0 off, 1 on, 0xFF not read yet

pub(super) fn appdata_file(name: &str) -> PathBuf {
    if let Some(p) = nativebar_common::profile::trial_option_path(name) { return p; }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(name)
}

fn read_opt_file(name: &str) -> Option<u32> {
    std::fs::read_to_string(appdata_file(name)).ok().and_then(|s| s.trim().parse().ok())
}

pub(crate) fn locked() -> bool {
    if LOCK.load(Relaxed) == 0xFF {
        LOCK.store(std::fs::read_to_string(appdata_file("nativebar-lock.txt")).is_ok_and(|s| s.trim() == "1") as u8, Relaxed);
    }
    LOCK.load(Relaxed) == 1
}

pub(crate) fn set_locked(on: bool) {
    LOCK.store(on as u8, Relaxed);
    let _ = std::fs::write(appdata_file("nativebar-lock.txt"), if on { "1" } else { "0" });
}

pub(crate) fn reset_locked() {
    LOCK.store(0xFF, Relaxed);
}

pub(super) fn opt_vals() -> &'static [std::sync::atomic::AtomicU32; OPTS.len()] {
    OPT_VALS.get_or_init(|| {
        let vals = OPTS.map(|(_, f)| read_opt_file(f).unwrap_or(0));
        vals.map(Into::into)
    })
}

pub(crate) fn opt(o: Opt) -> u32 {
    opt_vals()[o as usize].load(Relaxed)
}

/// Default opacity (percent, 55..=100) for Start Menu and Calendar/Notifications flyouts.
pub(crate) const DEFAULT_FLYOUT_OPACITY: u8 = 88;
pub(crate) const DEFAULT_NOTES_OPACITY: u8 = 100;
pub(crate) const MIN_FLYOUT_OPACITY: u8 = 55;

fn decode_flyout_opacity(raw: u32, default: u8) -> u8 {
    if raw == 0 { default } else { raw.clamp(MIN_FLYOUT_OPACITY as u32, 100) as u8 }
}

fn window_alpha(pct: u8, high_contrast: bool) -> u8 {
    if high_contrast { return 255; }
    ((encode_flyout_opacity(pct) * 255 + 50) / 100) as u8
}

pub(crate) fn opacity_alpha(pct: u8) -> u8 {
    window_alpha(pct, nativebar_common::style::high_contrast())
}

pub(crate) fn encode_flyout_opacity(pct: u8) -> u32 {
    pct.clamp(MIN_FLYOUT_OPACITY, 100) as u32
}

pub(crate) fn start_opacity() -> u8 {
    decode_flyout_opacity(opt(Opt::StartOpacity), DEFAULT_FLYOUT_OPACITY)
}

pub(crate) fn cal_opacity() -> u8 {
    decode_flyout_opacity(opt(Opt::CalOpacity), DEFAULT_FLYOUT_OPACITY)
}

pub(crate) fn notes_opacity() -> u8 {
    decode_flyout_opacity(opt(Opt::NotesOpacity), DEFAULT_NOTES_OPACITY)
}

pub(crate) fn desktop_notes_opacity() -> u8 {
    decode_flyout_opacity(opt(Opt::DesktopNotesOpacity), DEFAULT_NOTES_OPACITY)
}

/// The air on each side of an app icon, in logical px, by the Spacing option: normal, tight, tighter, wide, very wide.
pub(crate) const SPACING_AIR: [i32; 5] = [8, 4, 6, 11, 14];

fn spacing_air() -> i32 {
    SPACING_AIR.get(opt(Opt::Spacing) as usize).copied().unwrap_or(SPACING_AIR[0])
}

/// How much wider (or narrower) than normal an icon-only app button is, in logical px: both sides' air.
pub(crate) fn spacing_delta() -> i32 {
    2 * (spacing_air() - SPACING_AIR[0])
}

/// The air on each side of an app icon, scaled: what `fit::compact_width` adds to the icon.
pub(crate) fn icon_air() -> i32 {
    sc(spacing_air())
}

pub(crate) fn uncombine() -> bool {
    opt(Opt::NeverCombine) != 0 || side_titles()
}

/// The wide side bar: a row with the title for every window.
pub(crate) fn side_titles() -> bool {
    opt(Opt::SideTitles) != 0 && vert()
}

pub(super) fn fit_mode() -> bool {
    fit::keep_natural_widths(opt(Opt::FitContent) != 0, floating_bar()) && !vert()
}

pub(crate) unsafe fn win_title(w: HWND) -> String {
    let mut b = [0u16; 256];
    let n = GetWindowTextW(w, b.as_mut_ptr(), 256).max(0) as usize;
    let t = String::from_utf16_lossy(&b[..n]);
    if !t.trim().is_empty() {
        return t;
    }
    let exe = exe_of(w);
    std::path::Path::new(&exe).file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string()
}

pub(crate) fn set_opt_memory(o: Opt, v: u32) {
    opt_vals()[o as usize].store(v, Relaxed);
    match o {
        Opt::StartOpacity | Opt::CalOpacity | Opt::NotesOpacity => unsafe { crate::fly::refresh_open_opacity(); },
        Opt::DesktopNotesOpacity => unsafe { crate::notes::refresh_opacity(); },
        _ => {}
    }
}

/// Launches of the app called `name` (lower case).
pub(super) fn uses(name: &str) -> u32 {
    nativebar_common::usage::count(name)
}

/// Counts one launch of the shortcut at `path`.
pub(super) fn bump(path: &str) {
    bump_name(&std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy());
}

/// Counts one launch of the app called `name` (used to prioritize pinned app shortcuts).
pub(super) fn bump_name(name: &str) {
    nativebar_common::usage::bump(&name.to_lowercase());
}

pub(super) fn lnk_uses(lnk: &std::path::Path) -> u32 {
    uses(&lnk.file_stem().unwrap_or_default().to_string_lossy().to_lowercase())
}

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_opacity_defaults_to_opaque_and_respects_high_contrast() {
        let read = |n| decode_flyout_opacity(n, DEFAULT_NOTES_OPACITY);
        assert_eq!([0, 1, 55, 80, 100, 256].map(read), [100, 55, 55, 80, 100, 100]);
        assert_eq!(decode_flyout_opacity(0, DEFAULT_FLYOUT_OPACITY), 88);
        assert_eq!(window_alpha(read(55), false), 140);
        assert_eq!(window_alpha(read(80), false), 204);
        assert_eq!(window_alpha(read(55), true), 255);
        assert_eq!(window_alpha(read(0), false), 255);
    }

    #[test]
    fn spacing_normal_keeps_the_old_air_and_the_choices_are_ordered() {
        assert_eq!(SPACING_AIR[0], 8);
        let width = |i: usize| crate::fit::compact_width(24, SPACING_AIR[i]);
        let order = [1, 2, 0, 3, 4].map(width);
        assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
        assert!(SPACING_AIR.iter().all(|&a| a > 0));
    }
}
