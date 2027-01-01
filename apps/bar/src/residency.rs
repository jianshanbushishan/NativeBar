//! Return unused heap space once a burst of Shell/COM or Studio allocations has settled.
//! No dedicated timer, polling of memory counters, or eviction of live working-set pages.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows_sys::Win32::System::{
    Memory::{HeapOptimizeResources, HeapSetInformation},
    SystemServices::{HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION},
    Threading::{PTP_CALLBACK_INSTANCE, TrySubmitThreadpoolCallback},
};

const QUIET_MS: u64 = 20_000;
// A second burst shortly after sign-in used to wait up to 90 s after
// the first sweep, even after the editor and all flyouts had closed.
const COOLDOWN_MS: u64 = 30_000;
static DUE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn after_burst() {
    DUE.fetch_max(unsafe { crate::now_ms() } + QUIET_MS, Relaxed);
}

fn take_due(due: &AtomicU64, now: u64, last: u64) -> bool {
    let at = due.load(Relaxed);
    at != 0 && now >= at && (last == 0 || now.saturating_sub(last) >= COOLDOWN_MS)
        && due.compare_exchange(at, 0, Relaxed, Relaxed).is_ok()
}

fn queue_if_due(due: &AtomicU64, now: u64, last: u64, submit: impl FnOnce() -> bool) -> bool {
    if !take_due(due, now, last) { return false; }
    if submit() { return true; }
    // Retry later without overwriting any newer request from another thread.
    due.fetch_max(now + QUIET_MS, Relaxed);
    false
}

/// Called on the existing bar status tick. Heap optimization can acquire allocator
/// locks, so never do it in the window procedure or while a panel is open.
pub(crate) fn on_tick() {
    thread_local! { static LAST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
    if crate::fly::any_open() || !crate::settings::can_release_frames() { return; }
    let now = unsafe { crate::now_ms() };
    crate::paint::release_idle_frames(now);
    // A minimized Studio can give up graphics, but its edit session is
    // still live. Leave the heap request pending until the window closes.
    if DUE.load(Relaxed) == 0 || crate::settings::has_window() { return; }
    unsafe extern "system" fn run(_: PTP_CALLBACK_INSTANCE, _: *mut std::ffi::c_void) {
        let success = reclaim();
        crate::login_trace::event(if success { "heap-reclaimed" } else { "heap-failed" });
    }
    if queue_if_due(&DUE, now, LAST.get(), || {
        if !crate::paint::before_heap_sweep(now) { return false; }
        crate::icon_service::release_idle_start();
        unsafe { TrySubmitThreadpoolCallback(Some(run), std::ptr::null_mut(), std::ptr::null()) != 0 }
    }) {
        LAST.set(now);
    }
}

#[test]
fn failed_submit_retries_after_quiet_and_preserves_newer_requests() {
    let due = AtomicU64::new(QUIET_MS);
    assert!(!queue_if_due(&due, QUIET_MS, 0, || false));
    assert!(!queue_if_due(&due, QUIET_MS + 1, 0, || panic!("early retry")));
    assert!(!queue_if_due(&due, 2 * QUIET_MS, 0, || {
        due.store(4 * QUIET_MS, Relaxed);
        false
    }));
    assert!(!queue_if_due(&due, 3 * QUIET_MS, 0, || panic!("newer request lost")));
    assert!(queue_if_due(&due, 4 * QUIET_MS, 0, || true));
    assert_eq!(due.load(Relaxed), 0);
}

pub(crate) fn reclaim() -> bool {
    let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, Flags: 0 };
    unsafe { HeapSetInformation(std::ptr::null_mut(), HeapOptimizeResources, (&raw const info).cast(), size_of_val(&info)) != 0 }
}

#[test]
fn heap_reclaim_only_runs_once_per_quiet_burst_and_observes_cooldown() {
    let due = AtomicU64::new(0);
    assert!(!take_due(&due, 100, 0));
    due.store(QUIET_MS, Relaxed);
    assert!(!take_due(&due, QUIET_MS - 1, 0));
    assert!(take_due(&due, QUIET_MS, 0));
    assert!(!take_due(&due, QUIET_MS, 0));
    due.store(2 * QUIET_MS, Relaxed);
    assert!(!take_due(&due, 2 * QUIET_MS, QUIET_MS));
    assert!(take_due(&due, QUIET_MS + COOLDOWN_MS, QUIET_MS));
}
