//! topbar's live view of the shared Start menu preferences in `%APPDATA%\NativeBar\start-menu.txt`.
//! The registered broadcast reloads at once; the open panel checks for direct edits on its existing second tick.
//! Pointer movement and animation frames only read the in-memory snapshot.

use nativebar_common::startmenu::StartPrefs;
#[cfg(test)]
pub(crate) use storage::replace;

pub(crate) use storage::{current, generation, poll_disk, refresh, reload};
pub(crate) const READY: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 182;

/// Share a notification with the other Start snapshots. When warmup finishes
/// before the main window exists the first frame will just read the new state.
pub(crate) fn notify() {
    use std::sync::atomic::Ordering::Relaxed;
    let bar = crate::BAR.load(Relaxed);
    if bar != 0 {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(bar as _, READY, 0, 0); }
    }
}

#[cfg(not(test))]
mod storage {
    use super::*;
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering::{AcqRel, Acquire, Release}},
        mpsc::{SyncSender, TrySendError, sync_channel},
    };
    use nativebar_common::startmenu;

    type Stamp = Option<(std::time::SystemTime, u64)>;
    static STATE: Mutex<Option<(Stamp, StartPrefs)>> = Mutex::new(None);
    static GENERATION: AtomicU64 = AtomicU64::new(1);
    static FORCE: AtomicBool = AtomicBool::new(false);
    static WORKER: Mutex<Option<SyncSender<()>>> = Mutex::new(None);

    fn stamp() -> Stamp {
        let p = startmenu::path()?;
        let m = std::fs::metadata(p).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    pub(crate) fn current() -> StartPrefs {
        STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            .map(|(_, prefs)| prefs.clone()).unwrap_or_default()
    }

    fn check(force: bool) {
        let before = generation();
        let now = stamp();
        if !force && STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            .is_some_and(|(cached, _)| *cached == now) { return; }
        let prefs = startmenu::load();
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        // An acknowledged local edit supersedes an earlier background read.
        if generation() != before { return; }
        let changed = state.as_ref().is_none_or(|(_, old)| *old != prefs);
        *state = Some((now, prefs));
        if changed {
            GENERATION.fetch_add(1, Release);
            drop(state);
            notify();
        }
    }

    /// The single reader sleeps on an empty channel. A burst of notifications
    /// while reading schedules just one follow-up, with forced reads taking priority.
    pub(crate) fn poll_disk() {
        let mut worker = WORKER.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = worker.as_ref()
            && !matches!(tx.try_send(()), Err(TrySendError::Disconnected(_))) { return; }
        let (tx, rx) = sync_channel(1);
        if crate::shared::spawn(move || {
            loop {
                check(FORCE.swap(false, AcqRel));
                if rx.recv().is_err() { break; }
            }
        }) {
            *worker = Some(tx);
        }
    }

    pub(crate) fn refresh() {
        FORCE.store(true, Release);
        poll_disk();
    }

    /// Explicit read-after-write where the caller needs the committed value now.
    pub(crate) fn reload() -> StartPrefs {
        let now = stamp();
        let prefs = startmenu::load();
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        *state = Some((now, prefs.clone()));
        GENERATION.fetch_add(1, Release);
        prefs
    }

    pub(crate) fn generation() -> u64 { GENERATION.load(Acquire) }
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
    pub(crate) fn replace(prefs: StartPrefs) {
        PREFS.set(prefs);
        VERSION.set(VERSION.get() + 1);
    }
    pub(crate) fn poll_disk() {}
    pub(crate) fn refresh() {}
    pub(crate) fn reload() -> StartPrefs { current() }
    pub(crate) fn generation() -> u64 { VERSION.get() }
}
