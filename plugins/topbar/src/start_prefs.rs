//! topbar's live view of the shared Start menu preferences in `%APPDATA%\WinRust\start-menu.txt`.
//! The registered broadcast reloads at once; the open panel checks for direct edits on its existing second tick.
//! Pointer movement and animation frames only read the in-memory snapshot.

use winrust_common::startmenu::StartPrefs;

pub(crate) use storage::{current, generation, poll_disk, reload};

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
        if let Some((_, prefs)) = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            return prefs.clone();
        }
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
        *state = Some((stamp(), prefs.clone()));
        GENERATION.fetch_add(1, Relaxed);
        prefs
    }

    pub(crate) fn generation() -> u64 { GENERATION.load(Relaxed) }

}

// Tests must never read a user's preferences, write the shared file or wake a live bar.
// A test thread owns its overrides even when several layouts are being tested in parallel.
#[cfg(test)]
mod storage {
    use super::*;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static PREFS: RefCell<StartPrefs> = RefCell::new(StartPrefs::default());
        static VERSION: Cell<u64> = const { Cell::new(1) };
    }

    pub(crate) fn current() -> StartPrefs { PREFS.with_borrow(Clone::clone) }
    pub(crate) fn poll_disk() -> bool { false }
    pub(crate) fn reload() -> StartPrefs { current() }
    pub(crate) fn generation() -> u64 { VERSION.get() }
}
