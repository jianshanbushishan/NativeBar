//! One UI-side owner for bar, Start and popup icons. The STA gets owned request
//! data, never thread-local state. No shell/COM work runs under a queue lock.
use super::*;
use std::{collections::{HashSet, VecDeque}, rc::Rc, sync::{Arc, atomic::AtomicU64}, time::Duration};

pub(crate) const READY: u32 = WM_APP + 161;
pub(crate) const TIMER: usize = 0x4161;
const WORK_CAP: usize = 256; // queued + loading + not yet claimed
const CACHE_CAP: usize = 256;
const CLOSED_CAP: usize = 32;
const META_CAP: usize = 512;

pub(crate) fn next_pin() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Relaxed)
}

// Only owned icons are sent across the thread boundary. A menu can outlive
// cache eviction, a pin or even the originating application.
struct Owned(usize);

impl Drop for Owned {
    fn drop(&mut self) {
        if self.0 != 0 { unsafe { icon_contrast::destroy_tray_icon(self.0 as HICON); } }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Icon(Option<Rc<Owned>>);

impl Icon {
    fn new(icon: Owned) -> Self { Self((icon.0 != 0).then(|| Rc::new(icon))) }
    pub(crate) fn or(self, fallback: &Icon) -> Self {
        if self.0.is_none() { fallback.clone() } else { self }
    }
    #[cfg(test)]
    fn raw(&self) -> HICON { self.0.as_ref().map_or(null_mut(), |i| i.0 as HICON) }
    pub(crate) fn handle(&self) -> HICON {
        // LR_SHARED: never destroy the system's fallback.
        static DEFAULT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        self.0.as_ref().map_or_else(|| {
            *DEFAULT.get_or_init(|| unsafe { LoadIconW(null_mut(), IDI_APPLICATION) as usize }) as HICON
        }, |i| i.0 as HICON)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Window { hwnd: usize, pid: u32 }

impl Window {
    fn of(w: HWND) -> Self {
        Self { hwnd: w as usize, pid: unsafe { tray::window_pid(w) } }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Source {
    Pin(u64), // unique shortcut instance, not its current slot
    App(Arc<Artwork>), // immutable content incl. AUMID, executable, relaunch resource
    Start(Arc<[u16]>, u64),
    OwnRes(u16), // embedded PE icon resource for an own-process window (e.g. NativeBar Studio)
}

unsafe fn load_own_icon(res: u16, px: i32) -> HICON {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IMAGE_ICON, LoadImageW};
    if px <= 0 { return null_mut(); }
    LoadImageW(GetModuleHandleW(null()), res as usize as *const u16, IMAGE_ICON, px, px, 0) as HICON
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum Key {
    Inspect(Window),
    Image(Source, i32),
    Tray(tray::MissingIcon, i32),
}

impl Key {
    fn start(&self) -> bool { matches!(self, Self::Image(Source::Start(..), _)) }
}

#[derive(Default)]
struct Input {
    pin: Option<(Vec<u16>, String, String)>,
    fallback: bool,
}

struct Job {
    ticket: u64,
    key: Key,
    input: Input,
    host: usize,
    visible: bool,
}

enum ResultData {
    Meta(Arc<Artwork>, usize, Owned),
    Icon(Owned),
}

impl Job {
    unsafe fn run(&self) -> Option<ResultData> {
        let raw = match &self.key {
            Key::Inspect(win) => {
                let w = win.hwnd as HWND;
                if Window::of(w) != *win { return None; }
                let (art, stamp, icon) = inspect_window(w, win.pid, self.input.fallback);
                return Some(ResultData::Meta(Arc::new(art), stamp, Owned(icon as usize)));
            }
            Key::Image(Source::Pin(_), px) => {
                let (lnk, target, id) = self.input.pin.as_ref()?;
                lnk_icon_known(lnk, target, id, *px)
            }
            Key::Image(Source::Start(path, _), px) => lnk_icon_at(path, *px),
            Key::Image(Source::App(art), px) => art.render(*px),
            Key::Image(Source::OwnRes(res), px) => load_own_icon(*res, *px),
            Key::Tray(request, px) => request.load(*px),
        };
        Some(ResultData::Icon(Owned(raw as usize)))
    }
}

#[derive(Default)]
struct Queue {
    next: u64,
    running: bool,
    pending: HashMap<Key, u64>,
    fifo: VecDeque<Job>,
    ready: Vec<(Key, ResultData)>,
}

impl Queue {
    fn request(&mut self, key: Key, host: usize, visible: bool, input: impl FnOnce() -> Input) -> bool {
        if let Some(&ticket) = self.pending.get(&key) {
            if visible && let Some(i) = self.fifo.iter().position(|j| j.ticket == ticket && !j.visible) {
                let mut job = self.fifo.remove(i).unwrap();
                job.visible = true;
                self.fifo.push_front(job);
            }
            return true;
        }
        if self.pending.len() >= WORK_CAP {
            if !visible { return false; }
            let Some(i) = self.fifo.iter().rposition(|job| !job.visible) else { return false };
            self.pending.remove(&self.fifo.remove(i).unwrap().key);
        }
        self.next = self.next.wrapping_add(1);
        self.pending.insert(key.clone(), self.next);
        let job = Job { ticket: self.next, key, host, input: input(), visible };
        if visible { self.fifo.push_front(job); } else { self.fifo.push_back(job); }
        true
    }

    fn finish(&mut self, job: Job, value: Option<ResultData>) -> bool {
        if self.pending.get(&job.key) != Some(&job.ticket) { return false; }
        let Some(value) = value else {
            self.pending.remove(&job.key);
            return false;
        };
        let notify = !self.ready.iter().any(|(key, _)| key.start() == job.key.start());
        self.ready.push((job.key, value));
        notify
    }

    fn drain(&mut self, start: bool) -> Vec<(Key, ResultData)> {
        let mut batch = Vec::new();
        for (key, data) in std::mem::take(&mut self.ready) {
            if key.start() == start {
                self.pending.remove(&key);
                batch.push((key, data));
            } else {
                self.ready.push((key, data));
            }
        }
        batch
    }

    fn cancel(&mut self, discard: impl Fn(&Key) -> bool) {
        self.pending.retain(|key, _| !discard(key));
        self.fifo.retain(|job| !discard(&job.key));
        self.ready.retain(|(key, _)| !discard(key));
    }
}

type Work = Arc<Mutex<Queue>>;

static WORKER: shared::StaWorker<Work, ()> = shared::StaWorker::new(Duration::from_secs(2), || (), |_, work, _| {
    icon_batch(|| loop {
        let job = {
            let mut queue = work.lock().unwrap();
            let Some(job) = queue.fifo.pop_front() else { queue.running = false; break };
            job
        };
        let host = job.host as HWND;
        let result = unsafe { job.run() };
        let start = job.key.start();
        let ticket = job.ticket;
        if work.lock().unwrap().finish(job, result) {
            // Notifications carry no pointers. Start has its own timer, including in standalone preview.
            if unsafe { PostMessageW(host, READY, 0, 0) } == 0 {
                let mut q = work.lock().unwrap();
                // A close/reopen may have installed a new request for the same path.
                if q.pending.values().any(|&id| id == ticket) {
                    q.cancel(|key| key.start() == start);
                }
            }
        }
    });
});

struct Entry {
    icon: Icon,
    used: u64,
    failures: u8,
    retry_at: u64,
}

#[derive(Default)]
struct Cache {
    time: u64,
    entries: HashMap<Key, Entry>,
}

impl Cache {
    fn insert(&mut self, key: Key, icon: Owned) {
        if self.entries.len() >= CACHE_CAP && !self.entries.contains_key(&key) {
            let oldest = self.entries.iter().min_by_key(|(_, e)| e.used).unwrap().0.clone();
            self.entries.remove(&oldest);
        }
        let failures = if icon.0 == 0 { self.entries.get(&key).map_or(1, |e| e.failures.saturating_add(1)) } else { 0 };
        // After three attempts, back off for a minute. A future visible lookup
        // can recover from a disconnected drive or a busy Shell, without a timer.
        let retry_at = if failures >= 3 { unsafe { now_ms() + 60_000 } } else { 0 };
        self.time += 1;
        self.entries.insert(key, Entry { icon: Icon::new(icon), used: self.time, failures, retry_at });
    }

    fn lookup(&mut self, key: &Key, visible: bool) -> Option<Icon> {
        let e = self.entries.get_mut(key)?;
        if visible && e.failures != 0 && unsafe { now_ms() } >= e.retry_at { return None; }
        self.time += 1;
        e.used = self.time;
        Some(e.icon.clone())
    }

    fn trim(&mut self) {
        if self.entries.len() <= CLOSED_CAP { return; }
        let mut ages: Vec<_> = self.entries.values().map(|e| e.used).collect();
        let keep = ages.len() - CLOSED_CAP;
        let cutoff = *ages.select_nth_unstable(keep).1;
        self.entries.retain(|_, e| e.used >= cutoff);
    }
}

struct Meta {
    checked: u64,
    art: Arc<Artwork>,
    stamp: usize,
    fallback: Icon,
    need_fallback: bool,
}

#[derive(Default)]
struct IconService {
    work: Work,
    windows: HashMap<Window, Meta>,
    bar: Cache,
    start: Cache,
    host: usize,
    waiting: bool,
    retry_bar: Cell<bool>,
    retry_start: Cell<bool>,
}

thread_local! {
    static SERVICE: RefCell<IconService> = RefCell::new(IconService::default());
}

impl IconService {
    fn request(&self, key: Key, visible: bool, input: impl FnOnce() -> Input) {
        let start = key.start();
        let host = if start { fly::start_hwnd() as usize } else { self.host };
        if host == 0 { return; }
        let mut queue = self.work.lock().unwrap();
        if !queue.request(key, host, visible, input) {
            if visible { (if start { &self.retry_start } else { &self.retry_bar }).set(true); }
            return;
        }
        if !queue.running && !queue.fifo.is_empty() {
            queue.running = WORKER.submit(self.work.clone());
            if !queue.running { queue.cancel(|_| true); }
        }
    }

    /// If every slot belonged to a visible, in-flight or unclaimed request,
    /// wake both affected consumers once a batch has freed space.
    fn retry_blocked(&self) {
        if self.retry_bar.take() && self.host != 0 {
            unsafe {
                InvalidateRect(self.host as HWND, null(), 0);
                second::invalidate();
                let popup = thumbs::PVWND.get();
                if !popup.is_null() && IsWindowVisible(popup) != 0 { InvalidateRect(popup, null(), 0); }
            }
        }
        if self.retry_start.take() {
            let h = fly::start_hwnd();
            if !h.is_null() { unsafe { InvalidateRect(h, null(), 0); } }
        }
    }

    fn image(&mut self, source: Source, px: i32, visible: bool, input: impl FnOnce() -> Input) -> Icon {
        if px <= 0 { return Icon::default(); }
        let key = Key::Image(source, px);
        let cache = if key.start() { &mut self.start } else { &mut self.bar };
        if let Some(icon) = cache.lookup(&key, visible) {
            if icon.0.is_some() || !visible { return icon; }
        } else {
            self.request(key.clone(), visible, input);
        }
        // While a different DPI or row-density size renders, keep an existing cached size visible.
        if !visible { return Icon::default(); }
        let entries = if key.start() { &self.start.entries } else { &self.bar.entries };
        entries.iter().find_map(|(other, e)| match (other, &key) {
            (Key::Image(a, _), Key::Image(b, _)) if a == b && e.failures == 0 && e.icon.0.is_some() => Some(e.icon.clone()),
            _ => None,
        }).unwrap_or_default()
    }

    fn meta(&self, win: Window, visible: bool) -> Option<&Meta> {
        if win.pid == 0 { return None; }
        let meta = self.windows.get(&win);
        if meta.is_none_or(|m| unsafe { now_ms() }.saturating_sub(m.checked) >= META_TTL) {
            self.request(Key::Inspect(win), visible, || Input {
                fallback: meta.is_some_and(|m| m.need_fallback), ..Default::default()
            });
        }
        meta
    }

    fn cached_dying_window(&mut self, hwnd: usize, px: i32) -> Icon {
        let Some(meta) = self.windows.iter().find(|(k, _)| k.hwnd == hwnd).map(|(_, m)| m) else {
            return Icon::default();
        };
        let fallback = meta.fallback.clone();
        if !meta.art.has_image() || px <= 0 { return fallback; }
        let source = Source::App(meta.art.clone());
        let key = Key::Image(source, px);
        if let Some(icon) = self.bar.lookup(&key, false) && icon.0.is_some() {
            return icon;
        }
        self.bar.entries.iter().find_map(|(other, e)| match (other, &key) {
            (Key::Image(a, _), Key::Image(b, _)) if a == b && e.failures == 0 && e.icon.0.is_some() => Some(e.icon.clone()),
            _ => None,
        }).unwrap_or(fallback)
    }

    fn window(&mut self, win: Window, px: i32) -> Icon {
        if px > 0 && settings::is_hwnd(win.hwnd as HWND) {
            let key = Key::Image(Source::OwnRes(settings::ICON_RES), px);
            if let Some(icon) = self.bar.lookup(&key, true) && icon.0.is_some() {
                return icon;
            }
            let raw = unsafe { load_own_icon(settings::ICON_RES, px) };
            if !raw.is_null() {
                self.bar.insert(key.clone(), Owned(raw as usize));
                if let Some(icon) = self.bar.lookup(&key, true) {
                    return icon;
                }
            }
        }
        if win.pid == 0 {
            return self.cached_dying_window(win.hwnd, px);
        }
        let Some(meta) = self.meta(win, true) else { return Icon::default() };
        let fallback = meta.fallback.clone();
        if !meta.art.has_image() { return fallback; }
        let source = Source::App(meta.art.clone());
        let icon = self.image(source, px, true, Input::default);
        if icon.0.is_none() { fallback } else { icon }
    }

    fn button(&mut self, button: &Btn, px: i32) -> Icon {
        if let Some(i) = button.pin {
            let pin = PINS.with_borrow(|pins| pins.get(i).map(|p| {
                self.image(Source::Pin(p.revision), px, true, || Input {
                    pin: Some((p.lnk.clone(), p.target.clone(), p.aumid.clone())), fallback: false,
                })
            }));
            if let Some(icon) = pin.filter(|i| i.0.is_some()) { return icon; }
        }
        button.wins.first().map_or_else(Icon::default, |&w| self.window(Window::of(w), px))
    }

    /// A refresh changes the check time, never the version of an unchanged image.
    fn update(&mut self, win: Window, art: Arc<Artwork>, stamp: usize, icon: Owned, now: u64) -> (bool, bool) {
        let mut fallback = Icon::new(icon);
        let old = self.windows.remove(&win);
        let regroup = old.as_ref().map_or("", |m| &m.art.id) != art.id;
        let mut changed = true;
        let mut need_fallback = false;
        if let Some(old) = old.filter(|m| m.art == art) {
            need_fallback = old.need_fallback;
            if old.stamp == stamp && old.fallback.0.is_some() == fallback.0.is_some() {
                fallback = old.fallback;
                changed = false;
            }
        }
        if self.windows.len() >= META_CAP {
            let oldest = *self.windows.iter().min_by_key(|(_, m)| m.checked).unwrap().0;
            self.windows.remove(&oldest);
        }
        self.windows.insert(win, Meta { checked: now, art, stamp, fallback, need_fallback });
        (regroup, changed)
    }
}

pub(crate) fn attach(host: HWND) {
    SERVICE.with_borrow_mut(|s| s.host = host as usize);
}

pub(crate) fn app_id(w: HWND) -> String {
    SERVICE.with_borrow(|s| s.meta(Window::of(w), false).map(|m| m.art.id.clone()).unwrap_or_default())
}

pub(crate) fn button(b: &Btn, px: i32) -> Icon {
    SERVICE.with_borrow_mut(|s| s.button(b, px))
}

pub(crate) fn window(w: HWND, px: i32) -> Icon {
    SERVICE.with_borrow_mut(|s| s.window(Window::of(w), px))
}

pub(crate) fn request_tray(request: tray::MissingIcon, px: i32) {
    SERVICE.with_borrow(|s| s.request(Key::Tray(request, px), true, Input::default));
}

pub(crate) fn start_icon(path: &[u16], generation: u64, px: i32, visible: bool) -> Icon {
    SERVICE.with_borrow_mut(|s| s.image(Source::Start(path.into(), generation), px, visible, Input::default))
}

/// Synchronously loads a Start icon into the test cache so headless visual snapshot tests render
/// real Windows shell/exe icons without creating a live Start window.
#[cfg(test)]
pub(crate) unsafe fn preload_start_icon_sync(path: &[u16], generation: u64, px: i32) -> bool {
    if px <= 0 { return false; }
    let raw = lnk_icon_at(path, px);
    let ok = !raw.is_null();
    SERVICE.with_borrow_mut(|s| {
        s.start.insert(Key::Image(Source::Start(path.into(), generation), px), Owned(raw as usize));
    });
    ok
}

/// Synchronously loads a taskbar pin icon into the test cache so headless visual snapshots render
/// real Windows shell/exe icons without creating a live bar window.
#[cfg(test)]
pub(crate) unsafe fn preload_pin_icon_sync(revision: u64, target: &str, px: i32) -> bool {
    if px <= 0 { return false; }
    let w = wide(target);
    let raw = lnk_icon_at(&w, px);
    let ok = !raw.is_null();
    SERVICE.with_borrow_mut(|s| {
        s.bar.insert(Key::Image(Source::Pin(revision), px), Owned(raw as usize));
    });
    ok
}

pub(crate) fn close_start(generation: u64) {
    SERVICE.with_borrow_mut(|s| {
        s.work.lock().unwrap().cancel(Key::start);
        s.start.entries.retain(|key, entry| entry.failures == 0
            && matches!(key, Key::Image(Source::Start(_, v), _) if *v == generation));
        s.start.trim();
        s.retry_blocked();
    });
}

/// Keep icons for rapid reopens, then drop the Start-only HICONs. A pin
/// may have been replaced even when nobody has requested a catalog scan.
pub(crate) fn release_idle_start() {
    SERVICE.with_borrow_mut(|s| s.start = Cache::default());
}

pub(crate) fn drain_start(generation: u64) -> bool {
    SERVICE.with_borrow_mut(|s| {
        let ready = s.work.lock().unwrap().drain(true);
        if ready.is_empty() { return false; }
        s.retry_blocked();
        for (key, result) in ready {
            if matches!(&key, Key::Image(Source::Start(_, v), _) if *v == generation)
                && let ResultData::Icon(icon) = result {
                s.start.insert(key, icon);
            }
        }
        true
    })
}

pub(crate) fn forget_window(w: HWND) {
    SERVICE.with_borrow_mut(|s| {
        let old = s.windows.len();
        s.windows.retain(|win, _| win.hwnd != w as usize);
        let drop_own = !settings::has_window();
        let gone = |k: &Key| match k {
            Key::Inspect(win) => win.hwnd == w as usize,
            Key::Image(Source::App(art), _) if old != s.windows.len() => !s.windows.values().any(|m| &m.art == art),
            Key::Image(Source::OwnRes(_), _) => drop_own,
            _ => false,
        };
        if old != s.windows.len() || drop_own { s.bar.entries.retain(|k, _| !gone(k)); }
        s.work.lock().unwrap().cancel(gone);
    });
}

pub(crate) fn forget_pin(id: u64) {
    SERVICE.with_borrow_mut(|s| {
        let gone = |k: &Key| matches!(k, Key::Image(Source::Pin(r), _) if *r == id);
        s.bar.entries.retain(|k, _| !gone(k));
        s.work.lock().unwrap().cancel(gone);
    });
}

pub(crate) fn prune() {
    SERVICE.with_borrow_mut(|s| {
        let live: HashSet<_> = BTNS.with_borrow(|buttons| buttons.iter().flat_map(|b| b.wins.iter().map(|&w| w as usize)).collect());
        let old = s.windows.len();
        s.windows.retain(|win, _| live.contains(&win.hwnd));
        let drop_own = !settings::has_window();
        let gone = |k: &Key| match k {
            Key::Inspect(w) => !live.contains(&w.hwnd),
            Key::Image(Source::App(art), _) if old != s.windows.len() => !s.windows.values().any(|m| &m.art == art),
            Key::Image(Source::OwnRes(_), _) => drop_own,
            _ => false,
        };
        if old != s.windows.len() || drop_own { s.bar.entries.retain(|k, _| !gone(k)); }
        s.work.lock().unwrap().cancel(gone);
    });
}

pub(crate) fn size_changed() {
    SERVICE.with_borrow_mut(|s| {
        s.work.lock().unwrap().cancel(|key| matches!(key, Key::Image(..)));
        // Existing sizes remain valid LRU entries and serve as immediate
        // fallbacks while painting requests a new physical pixel size.
        s.bar.entries.retain(|_, e| e.failures == 0);
        s.start.entries.retain(|_, e| e.failures == 0);
    });
}

pub(crate) fn shutdown() {
    SERVICE.with_borrow_mut(|s| {
        s.work.lock().unwrap().cancel(|_| true);
        *s = IconService::default();
    });
}

pub(crate) unsafe fn ready(hwnd: HWND) {
    let arm = SERVICE.with_borrow_mut(|s| !std::mem::replace(&mut s.waiting, true));
    if arm && SetTimer(hwnd, TIMER, 16, None) == 0 { drain(hwnd); }
}

pub(crate) unsafe fn drain(hwnd: HWND) {
    KillTimer(hwnd, TIMER);
    let mut changed = HashSet::new();
    let mut pins = HashSet::new();
    let mut regroup = false;
    let mut tray_icons = Vec::new();
    SERVICE.with_borrow_mut(|s| {
        s.waiting = false;
        let batch = s.work.lock().unwrap().drain(false);
        s.retry_blocked();
        for (key, result) in batch {
            match (key, result) {
                (Key::Tray(request, _), ResultData::Icon(icon)) => tray_icons.push((request, icon)),
                (Key::Inspect(win), ResultData::Meta(art, stamp, icon)) if win == Window::of(win.hwnd as HWND) => {
                    let (id, image) = s.update(win, art, stamp, icon, now_ms());
                    regroup |= id && buttons::model::target(win.hwnd as HWND).is_some();
                    if image { changed.insert(win.hwnd); }
                }
                (key @ Key::Image(..), ResultData::Icon(icon)) => {
                    match &key {
                        Key::Image(Source::Pin(r), _) if PINS.with_borrow(|p| p.iter().any(|p| p.revision == *r)) => {
                            pins.insert(*r);
                        }
                        Key::Image(Source::App(art), _) => {
                            let mut live = false;
                            for (win, meta) in &mut s.windows {
                                if &meta.art != art { continue; }
                                live = true;
                                changed.insert(win.hwnd);
                                if icon.0 == 0 && !meta.need_fallback {
                                    meta.need_fallback = true;
                                    meta.checked = 0;
                                }
                            }
                            if !live { continue; }
                        }
                        _ => continue,
                    }
                    s.bar.insert(key, icon);
                }
                _ => {}
            }
        }
    });
    for (request, icon) in tray_icons { request.fill(icon.0 as HICON); }
    if regroup { events::schedule_full(hwnd); }
    if changed.is_empty() && pins.is_empty() { return; }
    let targets: Vec<_> = BTNS.with_borrow(|buttons| PINS.with_borrow(|items| {
        buttons.iter().enumerate().filter_map(|(index, b)| {
            let pin = b.pin.and_then(|i| items.get(i)).is_some_and(|p| pins.contains(&p.revision));
            let app = b.wins.first().is_some_and(|&w| changed.contains(&(w as usize)));
            (pin || app).then_some(buttons::model::Target { index, mon: b.mon })
        }).collect()
    }));
    paint::invalidate_apps(hwnd, &targets);
    if !pins.is_empty() && opt(Opt::OwnMonitor) != 0 { second::invalidate(); } // idle pins mirrored across displays
    if !changed.is_empty() {
        let popup = thumbs::PVWND.get();
        if !popup.is_null() && IsWindowVisible(popup) != 0 { InvalidateRect(popup, null(), 0); }
    }
}

#[cfg(test)]
mod tests;
