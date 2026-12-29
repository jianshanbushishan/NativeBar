//! topbar's live view of the shared Start menu preferences in `%APPDATA%\WinRust\start-menu.txt`.
//! The registered broadcast reloads at once; the open panel checks for direct edits on its existing second tick.
//! Pointer movement and animation frames only read the in-memory snapshot.

use winrust_common::startmenu::{StartLayout, StartPrefs};

pub(crate) use storage::{current, generation, poll_disk, reload, set_grid};

pub(crate) fn grid() -> bool { current().layout == StartLayout::Grid }

#[cfg(not(test))]
mod storage {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::sync::Mutex;
    use winrust_common::startmenu;

    type Stamp = Option<(std::time::SystemTime, u64)>;
    static STATE: Mutex<Option<(Stamp, StartPrefs)>> = Mutex::new(None);
    static GENERATION: AtomicU64 = AtomicU64::new(1);

    fn stamp() -> Stamp {
        let p = startmenu::path()?;
        let m = std::fs::metadata(p).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    pub(crate) fn current() -> StartPrefs {
        if let Some((_, prefs)) = *STATE.lock().unwrap_or_else(|e| e.into_inner()) { return prefs; }
        reload()
    }

    pub(crate) fn poll_disk() -> bool {
        let now = stamp();
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached, _)) = state.as_ref() {
            if *cached == now { return false; }
        }
        let prefs = startmenu::load();
        *state = Some((now, prefs));
        GENERATION.fetch_add(1, Relaxed);
        true
    }

    /// Forces a fresh read after the private broadcast from rust-settings.
    pub(crate) fn reload() -> StartPrefs {
        let prefs = startmenu::load();
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        *state = Some((stamp(), prefs));
        GENERATION.fetch_add(1, Relaxed);
        prefs
    }

    pub(crate) fn generation() -> u64 { GENERATION.load(Relaxed) }

    /// The old topbar-only grid toggle now writes the shared typed preference. Returns true when it was persisted.
    pub(crate) fn set_grid(grid: bool) -> bool {
        let mut prefs = startmenu::load();
        prefs.layout = if grid { StartLayout::Grid } else { StartLayout::List };
        if !startmenu::save(prefs) { return false; }
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        *state = Some((stamp(), prefs));
        GENERATION.fetch_add(1, Relaxed);
        startmenu::broadcast();
        true
    }
}

// Tests must never read a user's preferences, write the shared file or wake a live bar.
// A test thread owns its overrides even when several layouts are being tested in parallel.
#[cfg(test)]
mod storage {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        static PREFS: Cell<StartPrefs> = Cell::new(StartPrefs::default());
        static VERSION: Cell<u64> = const { Cell::new(1) };
    }

    pub(crate) fn current() -> StartPrefs { PREFS.get() }
    pub(crate) fn poll_disk() -> bool { false }
    pub(crate) fn reload() -> StartPrefs { current() }
    pub(crate) fn generation() -> u64 { VERSION.get() }
    pub(crate) fn set_grid(grid: bool) -> bool {
        let layout = if grid { StartLayout::Grid } else { StartLayout::List };
        PREFS.set(StartPrefs { layout, ..current() });
        VERSION.set(generation().wrapping_add(1));
        true
    }
}
