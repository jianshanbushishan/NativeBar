//! topbar: the settings files and use counters.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

mod bar_style;
pub(crate) use bar_style::*;

pub(super) static OPT_VALS: std::sync::OnceLock<[std::sync::atomic::AtomicU32; OPTS.len()]> = std::sync::OnceLock::new();
static LOCK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0xFF); // 0 off, 1 on, 0xFF not read yet

pub(super) fn appdata_file(name: &str) -> PathBuf {
    if let Some(p) = winrust_common::profile::trial_option_path(name) { return p; }
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(name)
}

fn read_opt_file(name: &str) -> Option<u32> {
    std::fs::read_to_string(appdata_file(name)).ok().and_then(|s| s.trim().parse().ok())
}

pub(crate) fn locked() -> bool {
    if LOCK.load(Relaxed) == 0xFF {
        LOCK.store(std::fs::read_to_string(appdata_file("topbar-lock.txt")).is_ok_and(|s| s.trim() == "1") as u8, Relaxed);
    }
    LOCK.load(Relaxed) == 1
}

pub(crate) fn set_locked(on: bool) {
    LOCK.store(on as u8, Relaxed);
    let _ = std::fs::write(appdata_file("topbar-lock.txt"), if on { "1" } else { "0" });
}

pub(crate) fn reset_locked() {
    let _ = std::fs::remove_file(appdata_file("topbar-lock.txt"));
    LOCK.store(0xFF, Relaxed);
}

pub(super) fn opt_vals() -> &'static [std::sync::atomic::AtomicU32; OPTS.len()] {
    OPT_VALS.get_or_init(|| {
        let mut vals = OPTS.map(|(o, f)| if matches!(o, Opt::StartGrid) { 0 } else { read_opt_file(f).unwrap_or(0) });
        vals[Opt::Attention as usize] = attention::Mode::from_opt(vals[Opt::Attention as usize]) as u32;
        vals.map(Into::into)
    })
}

pub(crate) fn opt(o: Opt) -> u32 {
    opt_vals()[o as usize].load(Relaxed)
}

/// Windows-style Start's Recent layout. The original toggle saved 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum StartRecentLayout {
    Off = 0,
    Vertical = 1,
    Horizontal = 2,
}

impl StartRecentLayout {
    fn from_opt(value: u32) -> Self {
        match value {
            1 => Self::Vertical,
            2 => Self::Horizontal,
            _ => Self::Off,
        }
    }
}

pub(crate) fn start_recent_layout() -> StartRecentLayout {
    StartRecentLayout::from_opt(opt(Opt::StartRecent))
}

#[cfg(test)]
#[test]
fn start_recent_layout_preserves_the_legacy_flag() {
    use StartRecentLayout::*;
    assert_eq!(StartRecentLayout::from_opt(0), Off);
    assert_eq!(StartRecentLayout::from_opt(1), Vertical);
    assert_eq!(StartRecentLayout::from_opt(2), Horizontal);
    assert_eq!(StartRecentLayout::from_opt(3), Off);
    assert_eq!([Off as u32, Vertical as u32, Horizontal as u32], [0, 1, 2]);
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

pub(crate) fn set_opt(o: Opt, v: u32) {
    if matches!(o, Opt::StartGrid) {
        crate::start_prefs::set_grid(v != 0);
        return;
    }
    set_opt_memory(o, v);
    // Layout tests exercise the numeric slots in memory, never the desktop user's files.
    #[cfg(not(test))]
    let _ = persist_opt(o, v);
}

pub(crate) fn persist_opt(o: Opt, v: u32) -> std::io::Result<()> {
    let file = appdata_file(OPTS[o as usize].1);
    if v != 0 {
        return winrust_common::style::write_atomic_bytes(&file, v.to_string().as_bytes());
    }
    match std::fs::remove_file(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub(crate) fn set_opt_memory(o: Opt, v: u32) {
    opt_vals()[o as usize].store(v, Relaxed);
    if matches!(o, Opt::Attention) {
        let bar = BAR.load(Relaxed) as HWND;
        if !bar.is_null() { unsafe { PostMessageW(bar, ATTENTION_CHANGED, 0, 0); } }
    }
    if matches!(o, Opt::DimIdle | Opt::DimStrength | Opt::DimDelay) {
        let bar = BAR.load(Relaxed) as HWND;
        if !bar.is_null() { unsafe { PostMessageW(bar, DIM_CHANGED, 0, 0); } }
    }
    if matches!(o, Opt::StartRecent) && StartRecentLayout::from_opt(v) == StartRecentLayout::Off {
        crate::fly::clear_windows_recent();
    }
}

/// Launches of the app called `name` (lower case).
pub(super) fn uses(name: &str) -> u32 {
    winrust_common::usage::count(name)
}

/// Counts one launch of the shortcut at `path`.
pub(super) fn bump(path: &str) {
    bump_name(&std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy());
}

/// Counts one launch of the app called `name` (Start search ranks by it).
pub(super) fn bump_name(name: &str) {
    let name = name.to_lowercase();
    winrust_common::usage::bump(&name);
    stamp(&name);
    RECENT_GEN.fetch_add(1, Relaxed);
}

static RECENT: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
pub(super) static RECENT_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub(super) fn last_used(name: &str) -> u64 {
    RECENT
        .lock()
        .unwrap()
        .get_or_insert_with(|| std::fs::read_to_string(appdata_file("topbar-recent.txt")).unwrap_or_default().lines().filter_map(|l| l.rsplit_once('\t')).filter_map(|(k, n)| Some((k.to_string(), n.parse().ok()?))).collect())
        .get(name)
        .copied()
        .unwrap_or(0)
}

pub(super) fn stamp(name: &str) {
    let (was, now) = (last_used(name), unix_now());
    if name.is_empty() || now.saturating_sub(was) < 20 {
        return;
    }
    let mut g = RECENT.lock().unwrap();
    let m = g.as_mut().unwrap();
    m.insert(name.to_string(), now);
    if m.len() > 240 {
        let mut all: Vec<(String, u64)> = m.drain().collect();
        all.sort_by(|a, b| b.1.cmp(&a.1));
        all.truncate(200);
        m.extend(all);
    }
    let _ = std::fs::write(appdata_file("topbar-recent.txt"), m.iter().map(|(k, n)| format!("{k}\t{n}\n")).collect::<String>());
    RECENT_GEN.fetch_add(1, Relaxed);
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
    fn spacing_normal_keeps_the_old_air_and_the_choices_are_ordered() {
        assert_eq!(SPACING_AIR[0], 8);
        let width = |i: usize| crate::fit::compact_width(24, SPACING_AIR[i]);
        let order = [1, 2, 0, 3, 4].map(width);
        assert!(order.windows(2).all(|p| p[0] < p[1]), "{order:?}");
        assert!(SPACING_AIR.iter().all(|&a| a > 0));
    }
}
