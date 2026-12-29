//! Bounded Start icon loading. Only the UI thread draws or evicts cached handles.
use super::*;

const START_PREFETCH: usize = 48;
const WORK_CAP: usize = 128; // includes the request in flight and completed but unclaimed icons
const CACHE_CAP: usize = 256;
const CLOSED_CAP: usize = 32; // keep roughly one screen for a quick reopen

#[derive(Default)]
struct IconQueue {
    generation: u64,
    running: bool,
    fifo: VecDeque<(Vec<u16>, i32)>,
    queued: HashSet<Vec<u16>>,
    ready: Vec<(Vec<u16>, isize)>,
}

impl IconQueue {
    fn reset(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.fifo.clear();
        self.queued.clear();
        for (_, raw) in self.ready.drain(..) {
            if raw != 0 { unsafe { DestroyIcon(raw as HICON); } }
        }
    }

    /// A visible row jumps ahead of speculative work. Never enqueue a second copy
    /// while its first result is waiting for the UI's batched drain.
    fn request(&mut self, path: &[u16], px: i32, visible: bool) -> bool {
        if self.queued.contains(path) {
            if visible && let Some(i) = self.fifo.iter().position(|(p, _)| p == path) {
                let item = self.fifo.remove(i).unwrap();
                self.fifo.push_front(item);
            }
            return true;
        }
        if self.queued.len() >= WORK_CAP {
            if !visible { return false; }
            let Some((stale, _)) = self.fifo.pop_back() else { return false };
            self.queued.remove(&stale);
        }
        self.queued.insert(path.to_vec());
        let item = (path.to_vec(), px);
        if visible { self.fifo.push_front(item); } else { self.fifo.push_back(item); }
        true
    }

    fn complete(&mut self, path: Vec<u16>, generation: u64, raw: isize) -> bool {
        if generation != self.generation { return false; }
        self.ready.push((path, raw));
        true
    }

    fn drain(&mut self) -> Vec<(Vec<u16>, isize)> {
        for (path, _) in &self.ready { self.queued.remove(path); }
        std::mem::take(&mut self.ready)
    }
}

static WORK: std::sync::LazyLock<Mutex<IconQueue>> = std::sync::LazyLock::new(|| Mutex::new(IconQueue::default()));
static WAKE: Condvar = Condvar::new();

fn icon_worker() {
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
    loop {
        let (path, px, generation) = {
            let q = WORK.lock().unwrap();
            let (mut q, _) = WAKE.wait_timeout_while(q, std::time::Duration::from_secs(12), |q| {
                q.fifo.is_empty() && START_HW.load(Acquire) != 0
            }).unwrap();
            let Some((path, px)) = q.fifo.pop_front() else {
                q.running = false;
                break;
            };
            (path, px, q.generation)
        };
        unsafe {
            let ic = lnk_icon_at(&path, px);
            if !WORK.lock().unwrap().complete(path, generation, ic as isize) {
                if !ic.is_null() { DestroyIcon(ic); }
                continue;
            }
            // Post each completion: the previous post may have gone to a closing panel.
            let hw = START_HW.load(Acquire);
            if hw != 0 { PostMessageW(hw as HWND, WM_APP_ICON, 0, 0); }
        }
    }
    if com { unsafe { windows::Win32::System::Com::CoUninitialize(); } }
}

fn request(path: &[u16], px: i32, visible: bool) -> bool {
    if START_HW.load(Acquire) == 0 { return false; }
    let mut q = WORK.lock().unwrap();
    if !q.request(path, px, visible) { return false; }
    if !q.running && !q.fifo.is_empty() {
        q.running = crate::shared::spawn(icon_worker);
    }
    WAKE.notify_one();
    q.running
}

struct Entry {
    icon: HICON,
    used: u64,
    retried: bool,
}

impl Drop for Entry {
    fn drop(&mut self) {
        if !self.icon.is_null() { unsafe { DestroyIcon(self.icon); } }
    }
}

#[derive(Default)]
struct IconCache {
    entries: HashMap<Vec<u16>, Entry>,
    clock: u64,
}

impl IconCache {
    fn trim_closed(&mut self) {
        if self.entries.len() <= CLOSED_CAP { return; }
        // Each lookup or insertion gets a unique timestamp. One partition drops all older handles at once.
        let mut ages: Vec<_> = self.entries.values().map(|e| e.used).collect();
        let keep = ages.len() - CLOSED_CAP;
        let cutoff = *ages.select_nth_unstable(keep).1;
        self.entries.retain(|_, e| e.used >= cutoff);
    }

    fn lookup(&mut self, path: &[u16]) -> Option<&mut Entry> {
        let entry = self.entries.get_mut(path)?;
        self.clock += 1;
        entry.used = self.clock;
        Some(entry)
    }

    fn insert(&mut self, path: Vec<u16>, icon: HICON) {
        if let Some(entry) = self.entries.get_mut(&path) {
            if entry.icon != icon {
                *entry = Entry { icon, used: entry.used, retried: false };
            }
            return;
        }
        if self.entries.len() >= CACHE_CAP {
            let oldest = self.entries.iter().min_by_key(|(_, e)| e.used).unwrap().0.clone();
            self.entries.remove(&oldest);
        }
        self.clock += 1;
        self.entries.insert(path, Entry { icon, used: self.clock, retried: false });
    }
}

thread_local! {
    static CACHE: RefCell<IconCache> = RefCell::new(IconCache::default());
}

pub(super) fn cached_icon(path: &[u16], px: i32) -> HICON {
    CACHE.with_borrow_mut(|cache| {
        let Some(entry) = cache.lookup(path) else {
            request(path, px.max(sc(48)), true);
            return null_mut();
        };
        if entry.icon.is_null() && !entry.retried {
            entry.retried = request(path, px.max(sc(48)), true);
        }
        entry.icon
    })
}

pub(super) fn prefetch_missing(path: &[u16], px: i32) {
    if !CACHE.with_borrow(|cache| cache.entries.contains_key(path)) {
        request(path, px.max(sc(48)), false);
    }
}

/// Pinned items may be absent from the catalog. Prioritize them on open.
pub(super) fn enqueue_missing_icons() {
    if opt(Opt::NoStartPins) != 0 { return; }
    let px = icon_px().max(sc(48));
    for path in lock_pins().all_paths().into_iter().take(START_PREFETCH) {
        prefetch_missing(&wide(path), px);
    }
}

/// Called after clearing START_HW. Late results from this panel belong to the old generation.
pub(super) fn close_start_icons() {
    WORK.lock().unwrap().reset();
    WAKE.notify_one();
    CACHE.with_borrow_mut(IconCache::trim_closed);
}

/// Changing icon size invalidates in-flight, ready and cached images together.
pub unsafe fn clear_icons() {
    WORK.lock().unwrap().reset();
    CACHE.with_borrow_mut(|cache| cache.entries.clear());
}

pub(super) unsafe fn drain_ready_icons() -> bool {
    let ready = WORK.lock().unwrap().drain();
    if ready.is_empty() { return false; }
    CACHE.with_borrow_mut(|cache| {
        for (path, raw) in ready { cache.insert(path, raw as HICON); }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_icon_result_cannot_consume_a_new_request_for_the_same_path() {
        let mut q = IconQueue::default();
        let path = vec![65, 0];
        q.request(&path, 24, false);
        let old = q.generation;
        q.reset();
        assert!(q.fifo.is_empty());
        assert!(q.request(&path, 48, true));
        assert!(!q.complete(path.clone(), old, 0));
        assert!(q.queued.contains(&path));
        assert_eq!(q.fifo.pop_front(), Some((path.clone(), 48)));
        assert!(q.complete(path, q.generation, 0));
        assert_eq!(q.drain().len(), 1);
        assert!(q.queued.is_empty());
    }

    #[test]
    fn closing_keeps_only_the_most_recently_used_icons() {
        let mut cache = IconCache::default();
        for i in 0..CACHE_CAP as u16 { cache.insert(vec![i], null_mut()); }
        cache.lookup(&[0]).unwrap();
        cache.trim_closed();
        assert_eq!(cache.entries.len(), CLOSED_CAP);
        assert!(cache.entries.contains_key([0].as_slice()));
        assert!(!cache.entries.contains_key([1].as_slice()));
        assert!(cache.entries.contains_key([CACHE_CAP as u16 - 1].as_slice()));
        cache.trim_closed();
        assert_eq!(cache.entries.len(), CLOSED_CAP);
    }

    #[test]
    fn work_budget_includes_undrained_results_and_visible_rows_jump_the_queue() {
        let mut q = IconQueue::default();
        for i in 0..4096 { q.request(&[i], 48, false); }
        assert_eq!(q.queued.len(), WORK_CAP);
        assert!(q.request(&[15], 48, true));
        assert_eq!(q.fifo.front().unwrap().0, [15]);
        assert!(q.request(&[4097], 48, true));
        assert_eq!(q.fifo.front().unwrap().0, [4097]);
        while let Some((path, _)) = q.fifo.pop_front() {
            assert!(q.complete(path, q.generation, 0));
        }
        assert!(q.request(&[15], 48, true));
        assert!(q.fifo.is_empty());
        assert!(!q.request(&[4098], 48, true));
        assert_eq!(q.drain().len(), WORK_CAP);
        assert!(q.request(&[4098], 48, true));
    }

    /// Process-wide USER object counts require an isolated test run.
    #[test]
    #[ignore]
    fn bench_start_icon_handles() {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetGuiResources, GR_USEROBJECTS};
        use windows_sys::Win32::UI::WindowsAndMessaging::{LoadIconW, IDI_APPLICATION};
        unsafe {
            let source = LoadIconW(null_mut(), IDI_APPLICATION);
            assert!(!source.is_null());
            let objects = || GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS);
            let before = objects();
            let mut cache = IconCache::default();
            for i in 0..4096 {
                let icon = CopyIcon(source);
                assert!(!icon.is_null());
                cache.insert(vec![i], icon);
            }
            let full = objects();
            assert_eq!(full - before, CACHE_CAP as u32);
            let mut q = IconQueue::default();
            for i in 0..WORK_CAP as u16 {
                let icon = CopyIcon(source);
                assert!(!icon.is_null());
                q.request(&[i], 48, false);
                let (path, _) = q.fifo.pop_front().unwrap();
                assert!(q.complete(path, q.generation, icon as isize));
            }
            let pending = objects();
            assert_eq!(pending - full, WORK_CAP as u32);
            q.reset();
            cache.trim_closed();
            assert_eq!(objects() - before, CLOSED_CAP as u32);
            drop(cache);
            eprintln!("USER objects: initial {before}, after 4096 inserts {full}, with pending results {pending}, after release {}", objects());
            assert_eq!(objects(), before);
        }
    }

    #[test]
    fn scrolling_a_large_catalog_keeps_recent_icons_and_bounds_failed_entries() {
        let mut cache = IconCache::default();
        cache.insert(vec![0], null_mut());
        for i in 1..4096 {
            cache.lookup(&[0]).unwrap();
            cache.insert(vec![i], null_mut());
        }
        assert_eq!(cache.entries.len(), CACHE_CAP);
        assert!(cache.lookup(&[0]).is_some());
        assert!(cache.lookup(&[1]).is_none());
        cache.lookup(&[4095]).unwrap().retried = true;
        cache.insert(vec![4095], null_mut());
        assert!(cache.lookup(&[4095]).unwrap().retried);
    }
}
