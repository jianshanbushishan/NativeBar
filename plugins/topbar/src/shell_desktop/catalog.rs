//! Desktop folder discovery, file notifications and Shell calls all run off the window thread.
use super::*;
use std::{
    os::windows::{ffi::OsStrExt, fs::MetadataExt, io::{AsRawHandle, FromRawHandle, OwnedHandle}},
    sync::{Arc, atomic::AtomicUsize, mpsc::{self, Receiver, Sender}},
    time::Duration,
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME,
        FILE_NOTIFY_CHANGE_FILE_NAME, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    },
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
};

pub(super) struct Entry {
    pub path: Vec<u16>,
    pub label: Vec<u16>,
    folder: bool,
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
            entries.push(Entry { path, label: wide(label(&text, folder)), folder });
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

pub(super) enum Update {
    Files(Vec<Entry>),
    Image(usize, usize, Icon),
}

struct Sink {
    host: usize,
    tx: Sender<Update>,
}

impl Sink {
    fn send(&self, update: Update) -> bool {
        self.tx.send(update).is_ok() && unsafe { PostMessageW(self.host as HWND, UPDATED, 0, 0) != 0 }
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
            let again = loop {
                if !sink.send(Update::Files(scan(&dirs))) { break false; }
                let i = WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, INFINITE) as usize;
                match i {
                    1 => break true, // F5 also retries previously missing/redirected folders.
                    i if i >= 2 && i < events.len() => {
                        if FindNextChangeNotification(events[i]) == 0 { break true; }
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
    pub updates: Receiver<Update>,
    generation: Arc<AtomicUsize>,
}

impl Catalog {
    pub unsafe fn start(hwnd: HWND) -> Option<Self> {
        let (tx, updates) = mpsc::channel();
        let host = hwnd as usize;
        let signals = Arc::new(Signals::new()?);
        let watch = signals.clone();
        let sink = Sink { host, tx: tx.clone() };
        shared::spawn(move || watch.watch(sink)).then(|| Self {
            signals, sink: Sink { host, tx }, updates, generation: Arc::default(),
        })
    }

    pub fn refresh(&self) {
        unsafe { SetEvent(self.signals.refresh.as_raw_handle()); }
    }

    pub fn images(&self, items: Vec<(Vec<u16>, i32)>) -> usize {
        let generation = self.generation.fetch_add(1, Relaxed).wrapping_add(1);
        if !items.is_empty() {
            let sink = Sink { host: self.sink.host, tx: self.sink.tx.clone() };
            IMAGES.submit(Batch { sink, current: self.generation.clone(), generation, items });
        }
        generation
    }
}

impl Drop for Catalog {
    fn drop(&mut self) {
        self.generation.fetch_add(1, Relaxed);
        unsafe { SetEvent(self.signals.stop.as_raw_handle()); }
    }
}

struct Batch {
    sink: Sink,
    generation: usize,
    current: Arc<AtomicUsize>,
    items: Vec<(Vec<u16>, i32)>,
}

// Only request the visible page. A resize or directory refresh supersedes older work,
// including results already posted to the window but not yet painted.
static IMAGES: shared::StaWorker<Batch, ()> = shared::StaWorker::new(Duration::from_secs(2), || (), |_, batch, rx| {
    let batch = rx.try_iter().last().unwrap_or(batch);
    icon_batch(|| {
        for (index, (path, px)) in batch.items.iter().enumerate() {
            if batch.current.load(Relaxed) != batch.generation { break; }
            let raw = unsafe { lnk_icon_at(path, *px) };
            if !batch.sink.send(Update::Image(batch.generation, index, Icon(raw as usize))) { break; }
        }
    });
});

pub(super) enum Action {
    Open(Vec<u16>),
    Properties(Vec<u16>),
}

impl Action {
    pub fn submit(self) {
        static OPEN: shared::StaWorker<Action, ()> = shared::StaWorker::new(Duration::from_secs(2), || (), |_, action, _| unsafe {
            match action {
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

    #[test]
    fn only_file_shortcuts_lose_the_suffix() {
        assert_eq!(label("启动.LnK", false), "启动");
        assert_eq!(label(".lnk", false), ".lnk");
        assert_eq!(label("folder.lnk", true), "folder.lnk");
        assert_eq!(label("report.pdf.exe", false), "report.pdf.exe");
    }
}
