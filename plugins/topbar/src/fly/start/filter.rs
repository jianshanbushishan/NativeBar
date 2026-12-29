//! Start menu search filtering and Windows recent history.

use super::*;
use winrust_common::apps::{Query, score_query};
use super::catalog::grouped;

const WINDOWS_RECENT_MAX: usize = 6;

thread_local! {
    // Explicit Start launches only. In-memory so switching off or restarting the bar clears this history.
    static HISTORY_GEN: Cell<u64> = const { Cell::new(0) };
    static WINDOWS_RECENT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub(in crate::fly) fn history_gen() -> u64 { HISTORY_GEN.get() }
fn bump_history() { HISTORY_GEN.set(history_gen().wrapping_add(1)); }

pub(in crate::fly) fn clear_windows_recent() {
    WINDOWS_RECENT.with_borrow_mut(Vec::clear);
    bump_history();
}

fn note_windows_recent(path: &str) {
    if crate::start_recent_layout() == crate::StartRecentLayout::Off {
        return;
    }
    WINDOWS_RECENT.with_borrow_mut(|recent| push_windows_recent(recent, path));
    bump_history();
}

pub(super) fn push_windows_recent(recent: &mut Vec<String>, path: &str) {
    let path = path.to_lowercase();
    recent.retain(|p| *p != path);
    recent.insert(0, path);
    recent.truncate(32); // keep alternatives if some are already pinned or no longer in the app list
}

/// Do not remember document/folder shortcuts when the optional unfiltered Start list is enabled.
pub(in crate::fly) unsafe fn note_windows_recent_launch(app: &AppEntry) {
    if crate::start_recent_layout() == crate::StartRecentLayout::Off || app.loose || !windows_recent_candidate(app) {
        return;
    }
    if !app.is_store && app.path_str.to_ascii_lowercase().ends_with(".lnk") {
        let target = crate::lnk_target(&app.path);
        if !target.ends_with(".exe") {
            return;
        }
    }
    note_windows_recent(&app.path_str);
}

fn windows_recent_candidate(app: &AppEntry) -> bool {
    let p = app.path_str.to_ascii_lowercase();
    !app.is_group && (app.is_store || p.ends_with(".exe") || p.ends_with(".lnk") || p.ends_with(".appref-ms") || p.ends_with(".url"))
}

pub(super) fn select_windows_recent(history: &[String], eligible: impl Fn(&str) -> Option<usize>) -> Vec<usize> {
    history.iter().filter_map(|path| eligible(path)).take(WINDOWS_RECENT_MAX).collect()
}

/// Prepend Recent to the visible list while keeping All complete, so all row actions share the same indices.
fn windows_recent(all: Vec<usize>, apps: &[AppEntry]) -> (Vec<usize>, Seg) {
    if crate::start_recent_layout() == crate::StartRecentLayout::Off || !QUERY.with_borrow(|q| q.is_empty()) {
        return (all, Seg { at: 0, n: 0, new: 0 });
    }
    if WINDOWS_RECENT.with_borrow(Vec::is_empty) {
        return (all, Seg { at: 0, n: 0, new: 0 });
    }
    let pinned_key = |p: &str| {
        if let Some(name) = crate::fly::resolve_uwp_pin_name(p) {
            name.to_lowercase()
        } else {
            std::path::Path::new(p).file_stem().unwrap_or_default().to_string_lossy().to_lowercase()
        }
    };
    let pins = if crate::opt(crate::Opt::NoStartPins) == 0 {
        lock_pins().all_paths().into_iter().map(|p| (p.to_lowercase(), pinned_key(p))).collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let mut head = WINDOWS_RECENT.with_borrow(|history| select_windows_recent(history, |path| {
        apps.iter().position(|app| {
            !app.loose && app.path_is(path)
                && windows_recent_candidate(app)
                && !pins.iter().any(|(p, n)| p == path || n == &app.lower)
        })
    }));
    let seg = Seg { at: 0, n: head.len(), new: 0 };
    head.extend(all);
    (head, seg)
}

pub(in crate::fly) fn filtered(apps: &[AppEntry], generation: u64) -> Vec<usize> {
    let (all, _) = filtered_all(apps, generation);
    let (all, seg) = windows_recent(all, apps);
    SEG.set(seg);
    all
}

/// The list as WinRust shows it: what matches the typed text, or all apps grouped by Start folder.
fn filtered_all(apps: &[AppEntry], generation: u64) -> (Vec<usize>, Seg) {
    let key = (QUERY_GEN.get(), generation, PINNED_GEN.get(), OPEN_GROUP_GEN.get(), crate::RECENT_GEN.load(Relaxed), crate::start_prefs::generation());
    if let Some(cached) = FILTER_CACHE.with_borrow(|c| c.as_ref().filter(|(k, ..)| *k == key).map(|(_, v, seg)| (v.clone(), *seg))) {
        return cached;
    }
    let q = QUERY.with_borrow(|q| q.trim().to_lowercase());
    let seg = Seg { at: 0, n: 0, new: 0 };
    let res: Vec<usize> = if q.is_empty() {
        let keys: Vec<(Option<&str>, Option<&str>)> = apps.iter().map(|a| (a.group.as_deref(), a.path_str.strip_prefix(GROUP))).collect();
        grouped(&keys, Vec::new(), &lock_open_group()).into_iter().filter(|&i| !apps[i].loose).collect()
    } else {
        // typed in the wrong layout: those matches come after the direct ones
        let fq = flip_layout(&q);
        let same_layout = fq == q;
        let (q, fq) = (Query::new(&q), Query::new(&fq));
        let mut v: Vec<(u8, u32, u8, usize)> = winrust_common::usage::with(|usage_map| apps
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.is_group)
            .filter_map(|(i, a)| {
                // a Chinese name's pinyin (full and initials) matches after its own letters
                let s = score_query(&a.lower, &a.initials, &q)
                    .or_else(|| a.pinyin.iter().filter_map(|(full, ini)| score_query(full, ini, &q)).min().map(|s| s + 4))
                    .or_else(|| if same_layout { None } else { score_query(&a.lower, &a.initials, &fq).map(|s| s + 4) })?;
                let u = usage_map.get(&a.lower).copied().unwrap_or(0);
                Some((winrust_common::apps::rank_level(s), u32::MAX - u, s, i))
            })
            .collect());
        v.sort_unstable(); // kind of match (rank_level), then most launched, then best match, then alphabetical (the list is sorted by name)
        v.into_iter().map(|x| x.3).collect()
    };
    FILTER_CACHE.set(Some((key, res.clone(), seg)));
    (res, seg)
}
