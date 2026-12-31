//! Desktop folder discovery, file notifications and Shell calls all run off the window thread.
use super::*;
use std::{
    os::windows::{ffi::OsStrExt, fs::MetadataExt, io::{AsRawHandle, FromRawHandle, OwnedHandle}},
    sync::{Arc, atomic::AtomicUsize},
    time::Duration,
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
        FILE_NOTIFY_CHANGE_FILE_NAME, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    },
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject},
};

#[derive(PartialEq, Eq)]
pub(super) struct Entry {
    pub layout_id: u64,
    pub modified: u64,
    pub path: Vec<u16>,
    pub label: Vec<u16>,
    pub(super) folder: bool,
    pub(super) system: bool,
}

impl Entry {
    // Compute the placement key on the scanner, not on each display change
    // and again when the window reclaims space in a full layout.
    pub fn new(path: Vec<u16>, label: Vec<u16>, folder: bool, system: bool, modified: u64) -> Self {
        Self { layout_id: layout::identity(&path), path, label, folder, system, modified }
    }
}

fn label(name: &str, folder: bool) -> &str {
    match name.rsplit_once('.') {
        Some((base, ext)) if !folder && !base.is_empty() && ext.eq_ignore_ascii_case("lnk") => base,
        _ => name,
    }
}

fn scan(dirs: &[PathBuf]) -> Vec<Entry> {
    let mut entries = Vec::new();
    for dir in dirs {
        let Ok(files) = dir.read_dir() else { continue };
        for file in files.flatten() {
            let Ok(meta) = file.metadata() else { continue };
            let name = file.file_name();
            let text = name.to_string_lossy();
            if meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
                || text.eq_ignore_ascii_case("desktop.ini") { continue; }
            let folder = meta.is_dir();
            let path = file.path().as_os_str().encode_wide().chain([0]).collect();
            entries.push(Entry::new(path, wide(label(&text, folder)), folder, false, meta.last_write_time()));
        }
    }
    entries.sort_by_cached_key(|e| (!e.folder, String::from_utf16_lossy(&e.label).to_lowercase()));
    entries
}

fn folders() -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_PublicDesktop};
    let mut dirs = Vec::new();
    for id in [FOLDERID_Desktop, FOLDERID_PublicDesktop] {
        if let Some(path) = crate::file_browser::known_folder(&id) {
            if !dirs.contains(&path) { dirs.push(path); }
        }
    }
    dirs
}

pub(super) struct Icon(usize);

impl Icon {
    pub fn handle(&self) -> HICON { self.0 as HICON }
}

impl Drop for Icon {
    fn drop(&mut self) {
        if self.0 != 0 { unsafe { DestroyIcon(self.handle()); } }
    }
}

// A blocked window needs only the newest scan and the current page of
// icons. Keep at most one wakeup outstanding, even during a long menu.
#[derive(Default)]
pub(super) struct Updates {
    files: Option<Vec<Entry>>,
    force: bool,
    pub images: Vec<(usize, usize, Icon)>,
    closed: bool,
}

impl Updates {
    fn empty(&self) -> bool { self.files.is_none() && self.images.is_empty() }

    fn replace_files(&mut self, entries: Vec<Entry>, force: bool) -> Option<Vec<Entry>> {
        self.force |= force;
        self.files.replace(entries)
    }

    fn add_icon(&mut self, generation: usize, index: usize, icon: Icon) -> Vec<(usize, usize, Icon)> {
        let old = if self.images.first().is_some_and(|v| v.0 != generation) {
            std::mem::take(&mut self.images)
        } else { Vec::new() };
        self.images.push((generation, index, icon));
        old
    }

    pub fn changed_files(&mut self, current: &[Entry]) -> Option<Vec<Entry>> {
        // Ignore invisible file churn without interrupting gestures or icon
        // extraction. Explicit refreshes also finish pending renames.
        self.files.take().filter(|files| self.force || current.iter().skip_while(|e| e.system).ne(files))
    }
}

#[derive(Clone)]
struct Sink {
    host: usize,
    pending: Arc<Mutex<Updates>>,
}

impl Sink {
    fn send<T>(&self, enqueue: impl FnOnce(&mut Updates) -> T) -> bool {
        let (wake, previous) = {
            let mut pending = self.pending.lock().unwrap();
            if pending.closed { return false; }
            (pending.empty(), enqueue(&mut pending))
        };
        // Releasing old paths and HICONs must never hold up the window.
        drop(previous);
        if !wake { return true; }
        loop {
            if unsafe { PostMessageW(self.host as HWND, UPDATED, 0, 0) } != 0 { return true; }
            if unsafe { GetLastError() } != ERROR_NOT_ENOUGH_QUOTA { return false; }
            // Temporary message queue saturation must not stop the watcher.
            thread::sleep(Duration::from_millis(50));
            let pending = self.pending.lock().unwrap();
            if pending.closed { return false; }
            if pending.empty() { return true; }
        }
    }
}

struct Signals {
    stop: OwnedHandle,
    refresh: OwnedHandle,
}

impl Signals {
    unsafe fn new() -> Option<Self> {
        let event = || {
            let h = CreateEventW(null(), 0, 0, null());
            (!h.is_null()).then(|| OwnedHandle::from_raw_handle(h))
        };
        Some(Self { stop: event()?, refresh: event()? })
    }

    unsafe fn watch(&self, sink: Sink) {
        use windows::Win32::System::Com::CoUninitialize;
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        'refresh: loop {
            let dirs = folders();
            let mut events = vec![self.stop.as_raw_handle(), self.refresh.as_raw_handle()];
            let flags = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES;
            // Arm before reading, so even changes made during a long scan are observed.
            for dir in &dirs {
                let path: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
                let h = FindFirstChangeNotificationW(path.as_ptr(), 0, flags);
                if h != INVALID_HANDLE_VALUE { events.push(h); }
            }
            let mut force = true;
            let again = loop {
                let entries = scan(&dirs);
                if !sink.send(|q| q.replace_files(entries, force)) { break false; }
                force = false;
                let i = WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, INFINITE) as usize;
                match i {
                    1 => break true, // F5 also retries previously missing/redirected folders.
                    i if i >= 2 && i < events.len() => {
                        // A fixed window bounds both scan frequency and latency under
                        // continuous writes. Stop/F5 interrupt it, idle stays infinite.
                        match WaitForMultipleObjects(2, events.as_ptr(), 0, 100) {
                            1 => break true,
                            WAIT_TIMEOUT => {}
                            _ => break false,
                        }
                        if events.iter().enumerate().skip(2).any(|(index, &h)| {
                            (index == i || WaitForSingleObject(h, 0) == WAIT_OBJECT_0)
                                && FindNextChangeNotification(h) == 0
                        }) { break true; }
                    }
                    _ => break false,
                }
            };
            for &h in &events[2..] { FindCloseChangeNotification(h); }
            if !again { break 'refresh; }
        }
        if com { CoUninitialize(); }
    }
}

pub(super) struct Catalog {
    signals: Arc<Signals>,
    sink: Sink,
    requests: Arc<Requests>,
}

impl Catalog {
    pub unsafe fn start(hwnd: HWND) -> Option<Self> {
        let host = hwnd as usize;
        let signals = Arc::new(Signals::new()?);
        let watch = signals.clone();
        let sink = Sink { host, pending: Arc::default() };
        let sender = sink.clone();
        shared::spawn(move || watch.watch(sender)).then(|| Self { signals, sink, requests: Arc::default() })
    }

    pub fn take_updates(&self) -> Updates {
        std::mem::take(&mut *self.sink.pending.lock().unwrap())
    }

    pub fn refresh(&self) {
        unsafe { SetEvent(self.signals.refresh.as_raw_handle()); }
    }

    pub fn images(&self, items: Vec<(usize, Vec<u16>, i32)>) -> usize {
        let (generation, wake) = self.requests.replace(items);
        if wake && !IMAGES.submit((self.requests.clone(), self.sink.clone())) {
            self.requests.pending.lock().unwrap().take();
        }
        generation
    }
}

impl Drop for Catalog {
    fn drop(&mut self) {
        self.sink.pending.lock().unwrap().closed = true;
        self.requests.current.fetch_add(1, Relaxed);
        unsafe { SetEvent(self.signals.stop.as_raw_handle()); }
    }
}

type Items = Vec<(usize, Vec<u16>, i32)>;

#[derive(Default)]
struct Requests {
    current: AtomicUsize,
    pending: Mutex<Option<(usize, Items)>>,
}

impl Requests {
    // A slow Shell extension can block the STA. Replace queued paths on
    // the producer side instead of accumulating whole pages in its channel.
    fn replace(&self, items: Items) -> (usize, bool) {
        let generation = self.current.fetch_add(1, Relaxed).wrapping_add(1);
        let mut pending = self.pending.lock().unwrap();
        let wake = pending.is_none() && !items.is_empty();
        if wake || pending.is_some() { *pending = Some((generation, items)); }
        (generation, wake)
    }
}

static IMAGES: shared::StaWorker<(Arc<Requests>, Sink), ()> = shared::StaWorker::new(Duration::from_secs(2), || (), |_, (requests, sink), _| {
    let Some((generation, items)) = requests.pending.lock().unwrap().take() else { return };
    if items.is_empty() || requests.current.load(Relaxed) != generation { return; }
    icon_batch(|| {
        for (index, path, px) in &items {
            if requests.current.load(Relaxed) != generation { break; }
            let icon = Icon(unsafe { lnk_icon_at(path, *px) } as usize);
            if requests.current.load(Relaxed) != generation { break; }
            if !sink.send(|q| q.add_icon(generation, *index, icon)) { break; }
        }
    });
});

pub(super) enum Action {
    Open(Vec<u16>),
    Properties(Vec<u16>),
    NewWindow(String),
    Terminal(PathBuf),
}

impl Action {
    pub fn submit(self) {
        static OPEN: shared::StaWorker<Action, ()> = shared::StaWorker::new(Duration::from_secs(2), || (), |_, action, _| unsafe {
            match action {
                Action::NewWindow(path) => { crate::file_browser::open(&path, true); }
                Action::Terminal(path) => { crate::file_browser::terminal_at(&path); }
                Action::Open(path) => {
                    if crate::activate::browse_desktop(&path) { return; }
                    let mut info = SHELLEXECUTEINFOW {
                        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC,
                        lpFile: path.as_ptr(), nShow: SW_SHOWNORMAL, ..zeroed()
                    };
                    ShellExecuteExW(&mut info);
                }
                Action::Properties(path) => {
                    SHObjectProperties(null_mut(), SHOP_FILEPATH as u32, path.as_ptr(), null());
                }
            }
        });
        OPEN.submit(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(modified: u64) -> Entry {
        Entry::new(wide(r"C:\Desktop\doc.txt"), wide("doc.txt"), false, false, modified)
    }

    #[test]
    fn rapid_paging_replaces_paths_behind_one_wakeup_even_across_a_refresh() {
        let queue = Requests::default();
        let page = |i| vec![(i, wide("shortcut.lnk"), 32)];
        assert_eq!(queue.replace(Vec::new()), (1, false));
        assert_eq!(queue.replace(page(0)), (2, true));
        for i in 1..500 { assert_eq!(queue.replace(page(i)), (2 + i, false)); }
        assert_eq!(queue.replace(Vec::new()), (502, false));
        assert_eq!(queue.replace(page(500)), (503, false));
        assert_eq!(queue.pending.lock().unwrap().take(), Some((503, page(500))));
        assert_eq!(queue.replace(page(501)), (504, true));
        assert_eq!(queue.replace(Vec::new()), (505, false));
        assert_eq!(queue.pending.lock().unwrap().take(), Some((505, Vec::new())));
    }

    #[test]
    fn bursts_keep_only_the_newest_scan_and_page_until_the_window_drains() {
        let mut q = Updates::default();
        assert!(q.empty());
        for n in 0..500 {
            let old = q.replace_files(vec![file(n)], n == 0);
            assert_eq!(old.map(|v| v[0].modified), n.checked_sub(1));
            assert!(!q.empty());
        }
        assert!(q.add_icon(1, 3, Icon(0)).is_empty());
        assert!(q.add_icon(1, 7, Icon(0)).is_empty());
        assert_eq!(q.add_icon(2, 1, Icon(0)).len(), 2);
        let mut drained = std::mem::take(&mut q);
        assert!(q.empty());
        assert_eq!(drained.images.len(), 1);
        assert_eq!(drained.images[0].0, 2);
        // The explicit refresh survives replacement by a later notification.
        assert_eq!(drained.changed_files(&[file(499)]).unwrap()[0].modified, 499);
    }

    #[test]
    fn identical_notifications_preserve_gestures_even_with_system_icons() {
        let current = [Entry::new(wide("shell:ThisPCFolder"), wide("PC"), true, true, 0), file(7)];
        let mut q = Updates::default();
        q.replace_files(vec![file(7)], false);
        assert!(q.changed_files(&current).is_none());
        q.replace_files(vec![file(8)], false);
        assert!(q.changed_files(&current).is_some());
        q.replace_files(Vec::new(), false);
        assert!(q.changed_files(&current).unwrap().is_empty());
    }

    #[test]
    fn only_file_shortcuts_lose_the_suffix() {
        assert_eq!(label("启动.LnK", false), "启动");
        assert_eq!(label(".lnk", false), ".lnk");
        assert_eq!(label("folder.lnk", true), "folder.lnk");
        assert_eq!(label("report.pdf.exe", false), "report.pdf.exe");
    }
}
