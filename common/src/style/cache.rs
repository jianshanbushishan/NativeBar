//! Cached readers backed by %ProgramData%\NativeBar files; a change is seen within a second (`stale`).
use super::{data_dir, storage::read_file_in};
use std::{
    path::Path,
    sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed},
};

pub(super) fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The folder's own write time as last seen: it moves whenever a file in it is replaced, which is how `write_file` writes.
struct Folder {
    checked: AtomicU64, // ms
    wrote: AtomicU64,   // its write time, ns
    moved: AtomicU64,   // ms: when a new write time was noticed
}

impl Folder {
    const fn new() -> Folder {
        Folder { checked: AtomicU64::new(0), wrote: AtomicU64::new(0), moved: AtomicU64::new(0) }
    }
    /// A value read at `at` (ms) has to be read again. One look at the folder a second stands in for opening every
    /// settings file each second (15 files, 3 to 9 ms on the bar's thread).
    fn stale(&self, at: u64, now: u64, wrote: impl FnOnce() -> u64) -> bool {
        let age = now.saturating_sub(at);
        if at == 0 || age > 10_000 {
            return true; // a file edited in place does not move the folder's time
        }
        if age <= 1000 {
            return false;
        }
        if now.saturating_sub(self.checked.load(Relaxed)) > 1000 {
            self.checked.store(now, Relaxed);
            let t = wrote();
            if self.wrote.swap(t, Relaxed) != t {
                self.moved.store(now, Relaxed);
            }
        }
        self.moved.load(Relaxed) >= at
    }
}

// The bar owns a single non-recursive change handle. Sample its signalled state
// on existing cache checks, without a waiter thread or a separate timer.
#[cfg(windows)]
mod watch {
    use std::{os::windows::ffi::OsStrExt, path::Path, sync::{Mutex, OnceLock}};
    use windows_sys::Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Storage::FileSystem::{
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
        },
        System::Threading::WaitForSingleObject,
    };

    static WATCH: OnceLock<Mutex<Option<Watch>>> = OnceLock::new();

    struct Watch(usize);
    impl Drop for Watch {
        fn drop(&mut self) { unsafe { FindCloseChangeNotification(self.0 as HANDLE); } }
    }
    impl Watch {
        fn open(path: &Path) -> Option<Self> {
            let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            let mask = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
            let h = unsafe { FindFirstChangeNotificationW(wide.as_ptr(), 0, mask) };
            (h != INVALID_HANDLE_VALUE && !h.is_null()).then_some(Self(h as usize))
        }

        fn changed(&mut self, wait_ms: u32) -> Option<bool> {
            let h = self.0 as HANDLE;
            match unsafe { WaitForSingleObject(h, wait_ms) } {
                WAIT_TIMEOUT => Some(false),
                WAIT_OBJECT_0 if unsafe { FindNextChangeNotification(h) } != 0 => Some(true),
                _ => None,
            }
        }
    }

    pub(super) fn start() {
        WATCH.get_or_init(|| Mutex::new(super::data_dir().as_deref().and_then(Watch::open)));
    }

    pub(super) fn changed() -> Option<bool> {
        let mut guard = WATCH.get()?.lock().ok()?;
        let changed = guard.as_mut()?.changed(0);
        if changed.is_none() { *guard = None; }
        changed
    }

    #[test]
    fn directory_notifications_rearm_for_in_place_edits_and_renames() {
        let dir = std::env::temp_dir().join(format!("nativebar-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("style.txt");
        std::fs::write(&file, "old").unwrap();
        let mut watch = Watch::open(&dir).unwrap();
        assert_eq!(watch.changed(0), Some(false));
        std::fs::write(&file, "new value").unwrap();
        assert_eq!(watch.changed(2000), Some(true));
        std::fs::rename(&file, dir.join("other.txt")).unwrap();
        assert_eq!(watch.changed(2000), Some(true));
        drop(watch);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Call once after selecting the bar's permanent configuration directory.
pub fn watch_changes() {
    #[cfg(windows)]
    watch::start();
}

/// Whether a value of %ProgramData%\NativeBar read at `at` may have changed on the disk.
pub(super) fn stale(at: u64) -> bool {
    static DATA: Folder = Folder::new();
    let now = now_ms();
    #[cfg(windows)]
    if at != 0 && now >= at && now - at <= 60_000 {
        static WATCH_CHECKED: AtomicU64 = AtomicU64::new(0);
        if now - at <= 1000 { return false; }
        let checked = WATCH_CHECKED.load(Relaxed);
        if checked != 0 && now >= checked && now - checked <= 1000 {
            return DATA.moved.load(Relaxed) >= at;
        }
        if let Some(changed) = watch::changed() {
            if changed { DATA.moved.store(now, Relaxed); }
            WATCH_CHECKED.store(now, Relaxed);
            return DATA.moved.load(Relaxed) >= at;
        }
    }
    if now < at { return true; }
    DATA.stale(at, now, || {
        let t = data_dir().and_then(|d| d.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok());
        t.map_or(0, |d| d.as_nanos() as u64)
    })
}

pub(super) struct Flag {
    file: &'static str,
    val: AtomicU8, // 0 off, 1 on, MAX not read yet
    at: AtomicU64,
}

impl Flag {
    pub(super) const fn new(file: &'static str) -> Flag {
        Flag { file, val: AtomicU8::new(u8::MAX), at: AtomicU64::new(0) }
    }
    fn get_with<P: AsRef<Path>>(&self, dir: impl FnOnce() -> Option<P>, default: impl FnOnce() -> bool) -> bool {
        let v = self.val.load(Relaxed);
        if v != u8::MAX && !stale(self.at.load(Relaxed)) {
            return v == 1;
        }
        let d = dir();
        let on = read_file_in(d.as_ref().map(AsRef::as_ref), self.file).map_or_else(default, |s| s.trim() == "1");
        self.val.store(on as u8, Relaxed);
        self.at.store(now_ms().max(1), Relaxed);
        on
    }
    pub(super) fn get(&self, default: impl FnOnce() -> bool) -> bool {
        self.get_with(data_dir, default)
    }
    pub(super) fn invalidate(&self) {
        self.val.store(u8::MAX, Relaxed);
        self.at.store(0, Relaxed);
    }
}

/// A small integer setting in %ProgramData%\NativeBar\<file>, read again when it changed (`stale`).
pub(super) struct CachedU8 {
    file: &'static str,
    val: AtomicU8,
    at: AtomicU64,
}

impl CachedU8 {
    pub(super) const fn new(file: &'static str, init: u8) -> CachedU8 {
        CachedU8 { file, val: AtomicU8::new(init), at: AtomicU64::new(0) }
    }
    fn get_with<P: AsRef<Path>>(&self, dir: impl FnOnce() -> Option<P>, parse: impl FnOnce(Option<String>) -> u8) -> u8 {
        if stale(self.at.load(Relaxed)) {
            let d = dir();
            let val = parse(read_file_in(d.as_ref().map(AsRef::as_ref), self.file));
            self.val.store(val, Relaxed);
            self.at.store(now_ms().max(1), Relaxed);
            return val;
        }
        self.val.load(Relaxed)
    }
    pub(super) fn get(&self, parse: impl FnOnce(Option<String>) -> u8) -> u8 {
        self.get_with(data_dir, parse)
    }
    pub(super) fn store_memory(&self, val: u8) {
        self.val.store(val, Relaxed);
        self.at.store(now_ms().max(1), Relaxed);
    }
    pub(super) fn invalidate(&self) {
        self.at.store(0, Relaxed);
    }
}

/// A structured setting in %ProgramData%\NativeBar\<file>, read again when it changed (`stale`).
pub(super) struct Cached<T> {
    file: &'static str,
    val: std::sync::Mutex<T>,
    at: AtomicU64,
}

impl<T: Clone> Cached<T> {
    pub(super) const fn new(file: &'static str, init: T) -> Cached<T> {
        Cached { file, val: std::sync::Mutex::new(init), at: AtomicU64::new(0) }
    }
    fn get_with<P: AsRef<Path>>(&self, dir: impl FnOnce() -> Option<P>, parse: impl FnOnce(Option<&str>) -> T) -> T {
        let mut slot = self.val.lock().unwrap_or_else(|e| e.into_inner());
        if stale(self.at.load(Relaxed)) {
            let d = dir();
            *slot = parse(read_file_in(d.as_ref().map(AsRef::as_ref), self.file).as_deref());
            self.at.store(now_ms().max(1), Relaxed);
        }
        slot.clone()
    }
    pub(super) fn get(&self, parse: impl FnOnce(Option<&str>) -> T) -> T {
        self.get_with(data_dir, parse)
    }
    pub(super) fn store(&self, val: T) {
        *self.val.lock().unwrap_or_else(|e| e.into_inner()) = val;
        self.at.store(now_ms().max(1), Relaxed);
    }
    pub(super) fn invalidate(&self) {
        self.at.store(0, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_is_read_again_only_after_the_folder_changed_or_ten_seconds() {
        let f = Folder::new();
        let t = 1_000_000;
        assert!(f.stale(0, t, || 5)); // never read
        assert!(!f.stale(t, t + 900, || unreachable!()));
        assert!(f.stale(t, t + 1100, || 5)); // the first look at the folder: nothing to compare with
        let read = t + 1100;
        assert!(!f.stale(read + 1, read + 2200, || 5));
        assert!(f.stale(read + 1, read + 3300, || 6)); // a file was replaced
        assert!(f.stale(read + 2, read + 3400, || unreachable!())); // another value, the same change, no second look
        assert!(!f.stale(read + 3400, read + 5000, || 6));
        assert!(f.stale(read + 3400, read + 13_500, || 6));
    }

    #[test]
    fn warm_cache_hits_skip_dir_resolution_until_invalidated() {
        let dir = std::env::temp_dir().join(format!("nativebar-cache-lazy-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("flag.txt"), "1").unwrap();
        std::fs::write(dir.join("num.txt"), "42").unwrap();
        std::fs::write(dir.join("val.txt"), "hello").unwrap();

        let flag = Flag::new("flag.txt");
        let mut calls = 0usize;
        assert!(flag.get_with(|| { calls += 1; Some(dir.as_path()) }, || false));
        assert_eq!(calls, 1);
        assert!(flag.get_with(|| { calls += 1; Some(dir.as_path()) }, || false));
        assert_eq!(calls, 1);
        std::fs::write(dir.join("flag.txt"), "0").unwrap();
        assert!(flag.get_with(|| { calls += 1; Some(dir.as_path()) }, || false));
        assert_eq!(calls, 1);
        flag.invalidate();
        assert!(!flag.get_with(|| { calls += 1; Some(dir.as_path()) }, || true));
        assert_eq!(calls, 2);
        assert!(!flag.get_with(|| { calls += 1; Some(dir.as_path()) }, || true));
        assert_eq!(calls, 2);

        let num = CachedU8::new("num.txt", 7);
        let mut calls = 0usize;
        let parse_u8 = |s: Option<String>| s.and_then(|v| v.trim().parse().ok()).unwrap_or(7);
        assert_eq!(num.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_u8), 42);
        assert_eq!(calls, 1);
        assert_eq!(num.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_u8), 42);
        assert_eq!(calls, 1);
        std::fs::write(dir.join("num.txt"), "99").unwrap();
        assert_eq!(num.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_u8), 42);
        assert_eq!(calls, 1);
        num.invalidate();
        assert_eq!(num.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_u8), 99);
        assert_eq!(calls, 2);
        assert_eq!(num.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_u8), 99);
        assert_eq!(calls, 2);

        let val = Cached::new("val.txt", String::new());
        let mut calls = 0usize;
        let parse_str = |s: Option<&str>| s.unwrap_or_default().trim().to_string();
        assert_eq!(val.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_str), "hello");
        assert_eq!(calls, 1);
        assert_eq!(val.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_str), "hello");
        assert_eq!(calls, 1);
        std::fs::write(dir.join("val.txt"), "world").unwrap();
        assert_eq!(val.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_str), "hello");
        assert_eq!(calls, 1);
        val.invalidate();
        assert_eq!(val.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_str), "world");
        assert_eq!(calls, 2);
        assert_eq!(val.get_with(|| { calls += 1; Some(dir.as_path()) }, parse_str), "world");
        assert_eq!(calls, 2);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

