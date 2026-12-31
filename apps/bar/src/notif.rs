//! Calendar notifications (#126): local reminders, standalone tray balloons and Windows toasts.
//! The calls wait, so they run in a thread; the flyout paints the last answer.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release}}};
use std::time::{Duration, Instant, SystemTime};
use windows::UI::Notifications::{KnownNotificationBindings, Management::UserNotificationListener, Management::UserNotificationListenerAccessStatus, NotificationKinds, UserNotification};

#[derive(Clone, PartialEq)]
pub struct Note {
    pub id: u32,
    pub aumid: String,
    pub app: String,
    pub text: String,
}

/// How many the panel shows.
pub const ROWS: usize = 3;

/// None: not read yet or Windows does not let us.
pub static LIST: Mutex<Option<Vec<Note>>> = Mutex::new(None);

/// Synthetic IDs >= 0x8000_0000 identify in-memory alerts. Never pass them to Windows.
const LOCAL_ID_BASE: u32 = 0x8000_0000;
const LOCAL_MAX: usize = 32;
static LOCAL: Mutex<Vec<Note>> = Mutex::new(Vec::new());
static LOCAL_NEXT_ID: AtomicU32 = AtomicU32::new(LOCAL_ID_BASE + 1);
static LOCAL_GEN: AtomicU64 = AtomicU64::new(0);

pub fn local_gen() -> u64 {
    LOCAL_GEN.load(Relaxed)
}

pub fn push_local(app: String, text: String) {
    let id = LOCAL_NEXT_ID.fetch_add(1, Relaxed) | LOCAL_ID_BASE;
    let note = Note { id, aumid: String::new(), app, text };
    {
        let mut local = LOCAL.lock().unwrap();
        local.insert(0, note.clone());
        local.truncate(LOCAL_MAX);
    }
    LOCAL_GEN.fetch_add(1, Relaxed);
    if !crate::quiet::on() {
        unsafe {
            use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT, SND_SYSTEM};
            let name: Vec<u16> = ".Default\0".encode_utf16().collect();
            let _ = PlaySoundW(windows::core::PCWSTR(name.as_ptr()), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM);
        }
    }
    if !crate::fly::any_open() && welcome() {
        FRESH.lock().unwrap().push(note);
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(super::BAR.load(Relaxed) as _, super::TOAST, 0, 0) };
    }
}

// Classic NIF_INFO messages are addressed directly to this tray. They need no
// Windows toast access. Keep a separate quota so bursts cannot evict reminders.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BalloonSource {
    FileBrowser,
    Guid([u8; 16]),
    Icon { pid: u32, hwnd: usize, uid: u32 },
}

struct Balloon {
    source: BalloonSource,
    at: Instant,
    note: Note,
    pending: bool,
}

struct Balloons {
    rows: Vec<Balloon>,
    checking: bool,
}

static BALLOONS: Mutex<Balloons> = Mutex::new(Balloons { rows: Vec::new(), checking: false });

impl Balloons {
    fn record(&mut self, source: BalloonSource, mut note: Note, at: Instant, pending: bool) -> bool {
        // Repeated NIM_MODIFY frames sometimes resend the same balloon.
        if self.rows.iter().any(|b| b.source == source && b.note.app == note.app && b.note.text == note.text
            && at.saturating_duration_since(b.at) < Duration::from_secs(6)) {
            return false;
        }
        note.id = LOCAL_NEXT_ID.fetch_add(1, Relaxed) | LOCAL_ID_BASE;
        self.rows.insert(0, Balloon { source, at, note, pending });
        self.rows.truncate(LOCAL_MAX);
        true
    }

    fn publish(&mut self, allowed: bool, fresh: &mut Vec<Note>) -> bool {
        self.checking = false;
        let before = fresh.len();
        for b in &mut self.rows {
            if std::mem::take(&mut b.pending) && allowed && fresh.len() < ROWS {
                fresh.push(b.note.clone());
            }
        }
        fresh.len() != before
    }

    // Empty NIF_INFO withdraws the pop-up, including one waiting on a Shell
    // query or the bar's TOAST message. Keep the received message in history.
    fn withdraw(&mut self, source: BalloonSource, fresh: &mut Vec<Note>) {
        for b in self.rows.iter_mut().filter(|b| b.source == source) {
            b.pending = false;
            fresh.retain(|n| n.id != b.note.id);
        }
    }

    fn remove(&mut self, id: Option<u32>, fresh: &mut Vec<Note>) {
        let keep = |n: &Note| n.id < LOCAL_ID_BASE || id.is_some_and(|id| id != n.id);
        self.rows.retain(|b| keep(&b.note));
        fresh.retain(keep);
    }
}

/// Save synchronously in arrival order. Only the pop-up needs the Shell state
/// query, which can call back into our tray window. Never wait for it here.
pub(crate) fn push_balloon(source: BalloonSource, note: Option<Note>) {
    let Some(note) = note else {
        BALLOONS.lock().unwrap().withdraw(source, &mut FRESH.lock().unwrap());
        return;
    };
    let pop = !crate::fly::any_open() && !crate::FULLSCREEN.load(Relaxed) && !crate::quiet::on();
    let mut history = BALLOONS.lock().unwrap();
    if !history.record(source, note, Instant::now(), pop) { return; }
    LOCAL_GEN.fetch_add(1, Relaxed);
    if !pop || history.checking { return; }
    history.checking = crate::shared::spawn(|| {
        let allowed = welcome();
        let mut history = BALLOONS.lock().unwrap();
        if history.publish(allowed, &mut FRESH.lock().unwrap()) {
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(super::BAR.load(Relaxed) as _, super::TOAST, 0, 0) };
        }
    });
    if !history.checking { history.rows[0].pending = false; }
}

/// Local rows stay available even when Windows denies notification access.
pub fn merged_snapshot() -> Option<Vec<Note>> {
    let mut local = LOCAL.lock().unwrap().clone();
    local.extend(BALLOONS.lock().unwrap().rows.iter().map(|b| b.note.clone()));
    let win = LIST.lock().unwrap().clone();
    match (local.is_empty(), win) {
        (true, None) => None,
        (true, Some(w)) => Some(w),
        (false, None) => Some(local),
        (false, Some(mut w)) => {
            let mut out = local;
            out.append(&mut w);
            Some(out)
        }
    }
}

/// How many notification jobs are in flight. Timer ticks start only when it is 0; forced actions (`opened`, `dismiss`,
/// `clear`) always add one, so a tick never runs beside a forced read and the last job to finish clears busy.
struct Busy(AtomicUsize);

/// Releases one in-flight slot when the job ends or is dropped because the thread could not start.
struct BusyGuard(&'static AtomicUsize);

impl Busy {
    const fn new() -> Self { Self(AtomicUsize::new(0)) }

    /// For a timer tick: `None` while any job is in flight, without changing the count.
    fn try_enter(&'static self) -> Option<BusyGuard> {
        self.0.compare_exchange(0, 1, Acquire, Relaxed).ok()?;
        Some(BusyGuard(&self.0))
    }

    /// For a forced read, even while another job is still running.
    fn enter(&'static self) -> BusyGuard {
        self.0.fetch_add(1, Acquire);
        BusyGuard(&self.0)
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) { self.0.fetch_sub(1, Release); }
}

static BUSY: Busy = Busy::new();

/// One line out of a toast's text elements.
fn one_line(parts: &[String]) -> String {
    parts.iter().flat_map(|p| p.split_whitespace()).collect::<Vec<_>>().join(" ")
}

fn note(n: &UserNotification) -> windows::core::Result<Note> {
    let texts = n.Notification()?.Visual()?.GetBinding(&KnownNotificationBindings::ToastGeneric()?)?.GetTextElements()?;
    let parts: Vec<String> = texts.into_iter().filter_map(|t| t.Text().ok().map(|s| s.to_string())).collect();
    let app = n.AppInfo().and_then(|a| a.DisplayInfo()).and_then(|d| d.DisplayName()).map(|s| s.to_string()).unwrap_or_default();
    let aumid = n.AppInfo().and_then(|a| a.AppUserModelId()).map(|s| s.to_string()).unwrap_or_default();
    Ok(Note { id: n.Id()?, aumid, app, text: one_line(&parts) })
}

fn read() -> windows::core::Result<Option<Vec<Note>>> {
    let l = UserNotificationListener::Current()?;
    if l.GetAccessStatus()? != UserNotificationListenerAccessStatus::Allowed {
        return Ok(None);
    }
    let all = l.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    let mut v: Vec<Note> = all.into_iter().filter_map(|n| note(&n).ok()).collect();
    v.reverse(); // newest first
    Ok(Some(v))
}

// GetNotificationsAsync can make WpnUserService rewrite hundreds of MiB even
// when no toast changed. Use timestamps and sizes as hints only, never read the DB.
type Stamp = [Option<(SystemTime, u64)>; 2];

fn stamp() -> Stamp {
    let Some(root) = std::env::var_os("LOCALAPPDATA") else { return [None; 2] };
    let dir = std::path::PathBuf::from(root).join(r"Microsoft\Windows\Notifications");
    ["wpndatabase.db", "wpndatabase.db-wal"].map(|name| {
        let file = dir.join(name).metadata().ok()?;
        Some((file.modified().ok()?, file.len()))
    })
}

struct Snapshot {
    files: Stamp,
    at: Instant,
    delay: Duration,
}

impl Snapshot {
    fn due(&self, files: Stamp, age: Duration) -> bool {
        age >= Duration::from_secs(600) || (files != self.files && age >= self.delay)
    }

    fn next_delay(last: Option<&Self>, unchanged: bool) -> Duration {
        match last {
            Some(s) if unchanged => (s.delay * 2).min(Duration::from_secs(30)),
            _ => Duration::from_secs(4),
        }
    }
}

const DISMISS_GRACE: Duration = Duration::from_secs(6);

#[derive(Default)]
struct DismissGuard {
    epoch: u64,
    pending: Option<HashMap<u32, Instant>>,
}

impl DismissGuard {
    const fn new() -> Self { Self { epoch: 0, pending: None } }

    fn epoch(&self) -> u64 { self.epoch }

    fn prune(&mut self, now: Instant) {
        if let Some(pending) = self.pending.as_mut() {
            pending.retain(|_, deadline| *deadline > now);
        }
    }

    fn record_dismissed(&mut self, ids: &[u32], now: Instant) -> u64 {
        self.prune(now);
        self.epoch = self.epoch.wrapping_add(1);
        if !ids.is_empty() {
            let deadline = now + DISMISS_GRACE;
            let pending = self.pending.get_or_insert_with(HashMap::new);
            for &id in ids {
                pending.insert(id, deadline);
            }
        }
        self.epoch
    }

    fn apply_read(&mut self, expected_epoch: u64, now: Instant, next: Option<Vec<Note>>) -> Option<Option<Vec<Note>>> {
        if self.epoch != expected_epoch {
            return None;
        }
        self.prune(now);
        let filtered = next.map(|mut v| {
            if let Some(pending) = self.pending.as_ref() {
                v.retain(|n| !pending.contains_key(&n.id));
            }
            v
        });
        Some(filtered)
    }
}

static LAST_SNAP: Mutex<Option<Snapshot>> = Mutex::new(None);
static DISMISS_GUARD: Mutex<DismissGuard> = Mutex::new(DismissGuard::new());

fn poll_due() -> bool {
    // A forced refresh may have started after this tick was queued.
    LAST_SNAP.try_lock().is_ok_and(|last| last.as_ref().is_none_or(|s| s.due(stamp(), s.at.elapsed())))
}

fn refresh_list(force: bool, expected_epoch: Option<u64>) -> bool {
    let mut last = LAST_SNAP.lock().unwrap();
    if !force && last.as_ref().is_some_and(|s| !s.due(stamp(), s.at.elapsed())) { return false; }
    let epoch = expected_epoch.unwrap_or_else(|| DISMISS_GUARD.lock().unwrap().epoch());
    let Ok(raw_next) = read() else { return false; };
    let files = stamp(); // never hold the UI-visible list lock across filesystem I/O
    let mut list = LIST.lock().unwrap();
    let Some(next) = DISMISS_GUARD.lock().unwrap().apply_read(epoch, Instant::now(), raw_next) else {
        return false;
    };
    let delay = Snapshot::next_delay(last.as_ref(), *list == next); // back off unrelated writes; sample after enumeration
    *list = next;
    *last = Some(Snapshot { files, at: Instant::now(), delay });
    true
}

enum Job {
    Open(Box<dyn FnOnce() + Send>),
    Dismiss(u64, Box<dyn FnOnce(&UserNotificationListener) + Send>),
}

struct Apartment(bool);

impl Apartment {
    fn enter() -> Self {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() })
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 { unsafe { windows::Win32::System::Com::CoUninitialize() }; }
    }
}

/// Opening the calendar and user actions force a read.
fn run(job: Job) -> bool {
    let guard = BUSY.enter();
    crate::shared::spawn(move || {
        let _busy = guard;
        let _com = Apartment::enter();
        let (expected_epoch, on_opened) = match job {
            Job::Open(done) => (None, Some(done)),
            Job::Dismiss(epoch, f) => {
                if let Ok(l) = UserNotificationListener::Current()
                    && l.GetAccessStatus().is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed)
                { f(&l); }
                (Some(epoch), None)
            }
        };
        if refresh_list(true, expected_epoch) {
            remember_list();
        }
        // Release the first frame even on access denial or a failed read.
        if let Some(done) = on_opened { done(); }
    })
}

pub fn refresh() { poll(false); }

pub fn opened(done: impl FnOnce() + Send + 'static) -> bool {
    remember_list();
    run(Job::Open(Box::new(done)))
}

const MAX_SEEN: usize = 1024;

#[derive(Default)]
struct Seen {
    live: HashSet<u32>,
    recent: VecDeque<u32>,
    recent_set: HashSet<u32>,
}

impl Seen {
    fn remember_recent(&mut self, id: u32) {
        if self.live.contains(&id) || !self.recent_set.insert(id) {
            return;
        }
        self.recent.push_back(id);
        while self.recent.len() > MAX_SEEN {
            if let Some(old) = self.recent.pop_front() {
                self.recent_set.remove(&old);
            }
        }
    }

    fn take_recent(&mut self, id: u32) {
        if self.recent_set.remove(&id) {
            self.recent.retain(|&x| x != id);
        }
    }
}

/// Notifications that came since the last look, for the bar's pop-up.
pub static FRESH: Mutex<Vec<Note>> = Mutex::new(Vec::new());
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

fn record_seen(seen: &mut Option<Seen>, ids: &[u32]) {
    if let Some(s) = seen.as_mut() {
        for &id in ids {
            s.remember_recent(id);
        }
    }
}

/// Records every notification currently listed in Calendar as seen so a later poll does not re-pop them.
fn remember_listed(seen: &mut Option<Seen>, now: &[Note]) { let _ = fresh(seen, now); }

fn remember_list() {
    if let Some(v) = LIST.lock().unwrap().as_ref() { remember_listed(&mut SEEN.lock().unwrap(), v); }
}

/// Records an opened notification as seen immediately, initializing from the listed panel items if needed.
fn mark_seen_in(seen: &mut Option<Seen>, listed: Option<&[Note]>, id: u32) {
    if seen.is_none() && let Some(now) = listed { remember_listed(seen, now); }
    seen.get_or_insert_with(Seen::default).remember_recent(id);
}

pub fn mark_seen(id: u32) {
    if id >= LOCAL_ID_BASE { return; }
    let list = LIST.lock().unwrap();
    mark_seen_in(&mut SEEN.lock().unwrap(), list.as_deref(), id);
}

/// What is new in `now`; the first look only remembers.
/// Live IDs stay tracked in full, and vanished IDs stay remembered up to `MAX_SEEN`
/// (in last-seen order) so transient gaps or disappear/reappear cycles do not re-toast.
fn fresh(seen: &mut Option<Seen>, now: &[Note]) -> Vec<Note> {
    let new_live: HashSet<u32> = now.iter().map(|n| n.id).collect();
    match seen.as_mut() {
        None => {
            *seen = Some(Seen { live: new_live, ..Seen::default() });
            Vec::new()
        }
        Some(s) => {
            let new: Vec<Note> = now.iter().filter(|n| !s.live.contains(&n.id) && !s.recent_set.contains(&n.id)).cloned().collect();
            for n in now {
                s.take_recent(n.id);
            }
            let old_live = std::mem::replace(&mut s.live, new_live);
            for id in old_live {
                if !s.live.contains(&id) {
                    s.remember_recent(id);
                }
            }
            new
        }
    }
}

/// Whether a pop-up may show now: not over a game, a presentation, in quiet hours or under "Do not disturb".
pub fn welcome() -> bool {
    let mut quns = 0;
    !crate::quiet::on() && unsafe { windows_sys::Win32::UI::Shell::SHQueryUserNotificationState(&mut quns) < 0 || quns == 5 } // QUNS_ACCEPTS_NOTIFICATIONS
}

/// Looks for new notifications and, with `pop`, tells the bar; nothing pops up over a game, a presentation, in quiet hours
/// or with "Do not disturb" on: the list has it all the same.
// shortcut: asked every 4 s; Windows gives its own event only to packaged apps
pub fn poll(pop: bool) {
    use windows_sys::Win32::System::Threading::{PTP_CALLBACK_INSTANCE, TrySubmitThreadpoolCallback};
    // The shell and the open calendar share one pending probe. Check file
    // metadata on a pool thread and only create a COM worker for actual reads.
    unsafe extern "system" fn probe(_: PTP_CALLBACK_INSTANCE, data: *mut std::ffi::c_void) {
        let (guard, pop) = *unsafe { Box::from_raw(data.cast::<(BusyGuard, bool)>()) };
        if poll_due() { read_tick(guard, pop); }
    }
    let Some(guard) = BUSY.try_enter() else { return };
    let data = Box::into_raw(Box::new((guard, pop)));
    if unsafe { TrySubmitThreadpoolCallback(Some(probe), data.cast(), std::ptr::null()) } == 0 {
        // No callback owns the guard on submission failure. Let the next tick retry.
        drop(unsafe { Box::from_raw(data) });
    }
}

fn read_tick(guard: BusyGuard, pop: bool) {
    crate::shared::spawn(move || {
        let _busy = guard;
        let _com = Apartment::enter();
        if !refresh_list(false, None) { return; }
        if !pop { remember_list(); return; }
        let new = LIST.lock().unwrap().as_ref().map(|v| fresh(&mut SEEN.lock().unwrap(), v)); // also without `pop`: what came meanwhile is no news later
        if let Some(new) = new {
            if !new.is_empty() && welcome() {
                FRESH.lock().unwrap().extend(new.into_iter().take(ROWS));
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(super::BAR.load(Relaxed) as _, super::TOAST, 0, 0) };
            }
        }
    });
}

// UserNotificationListener exposes the source app ID, not a toast activation callback.
// Only a confirmed match to an existing taskbar window may take focus.
fn same_app(source: &str, window: &str) -> bool {
    !source.is_empty() && source.eq_ignore_ascii_case(window)
}

pub fn activate(id: u32) -> bool {
    if id >= LOCAL_ID_BASE { return false; }
    let source = LIST.lock().unwrap().iter().flatten().find(|n| n.id == id).map(|n| n.aumid.clone());
    let Some(source) = source.filter(|s| !s.is_empty()) else { return false };
    let wins: Vec<_> = crate::BTNS.with_borrow(|b| b.iter().flat_map(|b| b.wins.iter().copied()).collect());
    for w in wins {
        unsafe {
            if windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(w) != 0
                && same_app(&source, &crate::buttons::win_meta(w)) {
                nativebar_common::fg::force_restore(w);
                return windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() == w;
            }
        }
    }
    false
}

pub fn dismiss(id: u32) {
    if id >= LOCAL_ID_BASE {
        LOCAL.lock().unwrap().retain(|n| n.id != id);
        BALLOONS.lock().unwrap().remove(Some(id), &mut FRESH.lock().unwrap());
        LOCAL_GEN.fetch_add(1, Relaxed);
        return;
    }
    let epoch = {
        let mut list = LIST.lock().unwrap();
        if let Some(v) = list.as_mut() {
            v.retain(|n| n.id != id); // the row goes at once; the read after corrects it
        }
        DISMISS_GUARD.lock().unwrap().record_dismissed(&[id], Instant::now())
    };
    record_seen(&mut SEEN.lock().unwrap(), &[id]);
    run(Job::Dismiss(epoch, Box::new(move |l| _ = l.RemoveNotification(id))));
}

pub fn clear() {
    {
        let mut history = BALLOONS.lock().unwrap();
        if !history.rows.is_empty() { LOCAL_GEN.fetch_add(1, Relaxed); }
        history.remove(None, &mut FRESH.lock().unwrap());
    }
    {
        let mut local = LOCAL.lock().unwrap();
        if !local.is_empty() {
            local.clear();
            LOCAL_GEN.fetch_add(1, Relaxed);
        }
    }
    let (ids, epoch) = {
        let mut list = LIST.lock().unwrap();
        let ids: Vec<u32> = list.as_mut().map(|v| v.drain(..).map(|n| n.id).collect()).unwrap_or_default();
        if ids.is_empty() { return; } // a local-only clear must not touch the Windows notification store
        let epoch = DISMISS_GUARD.lock().unwrap().record_dismissed(&ids, Instant::now());
        (ids, epoch)
    };
    record_seen(&mut SEEN.lock().unwrap(), &ids);
    run(Job::Dismiss(epoch, Box::new(move |l| {
        let _ = l.ClearNotifications(); // fails for an unpackaged app like this one: they came back on the next look (#315)
        for id in ids {
            let _ = l.RemoveNotification(id);
        }
    })));
}

#[cfg(test)]
mod tests {
    #[test]
    fn tray_balloons_deduplicate_retries_per_source_and_go_silent_without_replaying() {
        use super::*;
        let mut history = Balloons { rows: vec![], checking: false };
        let at = Instant::now();
        let note = || Note { id: 0, aumid: String::new(), app: "Sync".into(), text: "Ready".into() };
        let one = BalloonSource::Icon { pid: 1, hwnd: 2, uid: 3 };
        let two = BalloonSource::Icon { pid: 1, hwnd: 4, uid: 3 };
        assert!(history.record(one, note(), at, false)); // DND or a panel is open
        assert!(!history.record(one, note(), at + Duration::from_secs(1), true));
        assert!(history.record(two, note(), at + Duration::from_secs(2), true));
        let mut fresh = Vec::new();
        assert!(!history.publish(false, &mut fresh)); // fullscreen
        assert!(!history.publish(true, &mut fresh));
        assert!(history.record(one, note(), at + Duration::from_secs(6), true));
        assert!(history.publish(true, &mut fresh));
        assert_eq!(fresh.len(), 1);
        assert_eq!(history.rows.len(), 3);
        let id = fresh[0].id;
        assert!(id >= LOCAL_ID_BASE && !activate(id));
        history.remove(Some(id), &mut fresh);
        assert!(fresh.is_empty());
        assert_eq!(history.rows.len(), 2);
    }

    #[test]
    fn withdrawing_a_balloon_cancels_only_that_sources_queued_popups() {
        use super::*;
        let mut history = Balloons { rows: vec![], checking: true };
        let mut fresh = Vec::new();
        let at = Instant::now();
        let note = |text: &str| Note { id: 0, aumid: String::new(), app: "Sync".into(), text: text.into() };
        let one = BalloonSource::Guid([1; 16]);
        let two = BalloonSource::Guid([2; 16]);
        assert!(history.record(one, note("Ready"), at, true));
        assert!(history.record(two, note("Other"), at, true));
        assert!(history.publish(true, &mut fresh));
        assert!(history.record(one, note("Again"), at, true));
        history.withdraw(one, &mut fresh);
        assert!(!history.publish(true, &mut fresh));
        assert_eq!(history.rows.len(), 3);
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].text, "Other");
    }

    #[test]
    fn balloon_history_and_popup_batch_are_bounded_and_clear_cancels_pending_alerts() {
        use super::*;
        let mut history = Balloons { rows: vec![], checking: false };
        let at = Instant::now();
        let note = |id: u32| Note { id, aumid: String::new(), app: "Test".into(), text: id.to_string() };
        let source = BalloonSource::Guid([1; 16]);
        for i in 0..=LOCAL_MAX as u32 {
            assert!(history.record(source, note(i), at, true));
        }
        assert_eq!(history.rows.len(), LOCAL_MAX);
        assert_eq!(history.rows.last().unwrap().note.text, "1");
        let mut fresh = vec![note(7)];
        assert!(history.publish(true, &mut fresh));
        assert_eq!(fresh.len(), ROWS);
        assert_eq!(fresh[1].text, LOCAL_MAX.to_string());
        assert!(history.record(source, note(100), at, true));
        history.remove(None, &mut fresh);
        assert!(history.rows.is_empty());
        assert!(!history.publish(true, &mut fresh));
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].id, 7);
    }

    #[test]
    fn only_an_exact_nonempty_app_id_can_route_a_toast() {
        assert!(super::same_app("Mail!App", "mail!app"));
        assert!(!super::same_app("", ""));
        assert!(!super::same_app("Mail", "Mail!App"));
    }

    #[test]
    fn only_what_came_since_the_last_look_is_fresh() {
        let n = |id| super::Note { id, aumid: String::new(), app: String::new(), text: String::new() };
        let ids = |v: Vec<super::Note>| v.iter().map(|n| n.id).collect::<Vec<_>>();
        let mut seen = None;
        assert!(super::fresh(&mut seen, &[n(1), n(2)]).is_empty()); // the bar just started
        assert_eq!(ids(super::fresh(&mut seen, &[n(3), n(2)])), [3]);
        assert!(super::fresh(&mut seen, &[n(2)]).is_empty());
    }

    #[test]
    fn transient_empty_poll_and_reappearance_do_not_retoast() {
        let n = |id| super::Note { id, aumid: String::new(), app: String::new(), text: String::new() };
        let ids = |v: Vec<super::Note>| v.iter().map(|n| n.id).collect::<Vec<_>>();
        let mut seen = None;
        assert!(super::fresh(&mut seen, &[n(1), n(2)]).is_empty());
        assert!(super::fresh(&mut seen, &[]).is_empty());
        assert!(super::fresh(&mut seen, &[n(1), n(2)]).is_empty());
        assert!(super::fresh(&mut seen, &[n(2)]).is_empty());
        assert_eq!(ids(super::fresh(&mut seen, &[n(1), n(3)])), [3]);
    }

    #[test]
    fn dismiss_and_clear_record_ids_only_after_initial_poll() {
        let n = |id| super::Note { id, aumid: String::new(), app: String::new(), text: String::new() };
        let mut seen = None;
        super::record_seen(&mut seen, &[10]);
        assert!(seen.is_none());
        assert!(super::fresh(&mut seen, &[n(1)]).is_empty());
        super::record_seen(&mut seen, &[10, 11]);
        assert!(super::fresh(&mut seen, &[n(1), n(10), n(11)]).is_empty());
    }

    #[test]
    fn seen_history_is_bounded_and_preserves_live_ids() {
        let n = |id| super::Note { id, aumid: String::new(), app: String::new(), text: String::new() };
        let mut seen = None;
        assert!(super::fresh(&mut seen, &[n(1)]).is_empty());
        // Long-lived id 1 stays live across > MAX_SEEN vanished notifications and a 1-poll gap.
        for id in 2..=super::MAX_SEEN as u32 + 50 {
            let _ = super::fresh(&mut seen, &[n(1), n(id)]);
        }
        let _ = super::fresh(&mut seen, &[n(9999)]);
        assert!(super::fresh(&mut seen, &[n(1)]).is_empty());
        // Dismissing at capacity never evicts a live id.
        super::record_seen(&mut seen, &[5000]);
        assert!(super::fresh(&mut seen, &[n(1), n(5000)]).is_empty());
        // Vanished history stays strictly bounded and coherent.
        let state = seen.as_ref().unwrap();
        assert!(state.recent.len() <= super::MAX_SEEN);
        assert_eq!(state.recent.len(), state.recent_set.len());
        assert!(state.recent.iter().all(|id| state.recent_set.contains(id) && !state.live.contains(id)));
        // More than MAX_SEEN simultaneous live IDs never evict each other or re-toast.
        let big: Vec<_> = (20_000..20_000 + super::MAX_SEEN as u32 + 20).map(n).collect();
        let _ = super::fresh(&mut seen, &big);
        assert!(super::fresh(&mut seen, &big).is_empty());
    }

    #[test]
    fn idle_ticks_skip_enumeration_but_changes_and_reconciliation_refresh() {
        use super::*;
        let files = [Some((SystemTime::UNIX_EPOCH, 1)), None];
        let s = Snapshot { files, at: Instant::now(), delay: Duration::from_secs(4) };
        assert!(!s.due(files, Duration::from_secs(300)));
        assert!(!s.due([None; 2], Duration::from_secs(1)));
        assert!(s.due([None; 2], Duration::from_secs(4)));
        assert!(s.due(files, Duration::from_secs(600)));
    }

    #[test]
    fn toast_lines_become_one() {
        assert_eq!(super::one_line(&["Title".into(), "two\r\n lines".into(), String::new()]), "Title two lines");
    }

    #[test]
    fn timer_ticks_skip_while_any_job_is_in_flight() {
        static BUSY: super::Busy = super::Busy::new();
        let tick = BUSY.try_enter().unwrap();
        assert!(BUSY.try_enter().is_none()); // a second tick does not start another read
        let forced = BUSY.enter(); // opening or dismissing runs anyway
        assert!(BUSY.try_enter().is_none());
        drop(tick);
        assert!(BUSY.try_enter().is_none()); // the forced job is still in flight
        drop(forced);
        assert!(BUSY.try_enter().is_some()); // all finished: ticks run again
    }

    #[test]
    fn busy_clears_only_when_the_last_forced_job_finishes() {
        static BUSY: super::Busy = super::Busy::new();
        let first = BUSY.enter();
        let second = BUSY.enter();
        drop(first);
        assert!(BUSY.try_enter().is_none());
        drop(second);
        assert!(BUSY.try_enter().is_some());
    }

    #[test]
    fn a_worker_closed_before_it_starts_releases_busy() {
        static BUSY: super::Busy = super::Busy::new();
        let guard = BUSY.try_enter().unwrap();
        // shared::spawn drops the closure when Windows refuses the thread, and the guard with it.
        let worker = move || { let _busy = guard; };
        drop(worker);
        assert!(BUSY.try_enter().is_some());
    }

    #[test]
    fn calendar_viewed_notifications_do_not_repop_after_closing() {
        let n = |id| super::Note { id, aumid: String::new(), app: String::new(), text: String::new() };
        let ids = |v: Vec<super::Note>| v.iter().map(|n| n.id).collect::<Vec<_>>();
        // When SEEN is already initialized (normal poll happened before Calendar opened).
        let mut seen = None;
        assert!(super::fresh(&mut seen, &[n(1)]).is_empty());
        // A new notification arrives and is viewed in Calendar via opened()/refresh().
        super::remember_listed(&mut seen, &[n(2), n(1)]);
        // Poll after Calendar closes must not re-pop id 2, while a newer id 3 still pops.
        assert!(super::fresh(&mut seen, &[n(2), n(1)]).is_empty());
        assert_eq!(ids(super::fresh(&mut seen, &[n(3), n(2), n(1)])), [3]);

        // When SEEN was still None (Calendar opened before the first poll).
        let mut seen = None;
        super::remember_listed(&mut seen, &[n(10), n(11)]);
        assert!(super::fresh(&mut seen, &[n(10), n(11)]).is_empty());
        assert_eq!(ids(super::fresh(&mut seen, &[n(12), n(10), n(11)])), [12]);
    }

    #[test]
    fn opened_notification_marked_seen_does_not_repop() {
        let n = |id| super::Note { id, aumid: String::new(), app: String::new(), text: String::new() };
        let ids = |v: Vec<super::Note>| v.iter().map(|n| n.id).collect::<Vec<_>>();
        // When SEEN is initialized and a clicked notification was not in SEEN yet.
        let mut seen = None;
        assert!(super::fresh(&mut seen, &[n(1)]).is_empty());
        super::mark_seen_in(&mut seen, Some(&[n(2), n(1)]), 2);
        assert!(super::fresh(&mut seen, &[n(2), n(1)]).is_empty());
        assert_eq!(ids(super::fresh(&mut seen, &[n(3), n(2), n(1)])), [3]);

        // When SEEN is None and the user clicks a listed notification before the first poll.
        let mut seen = None;
        super::mark_seen_in(&mut seen, Some(&[n(5), n(4)]), 5);
        assert!(super::fresh(&mut seen, &[n(5), n(4)]).is_empty());
        assert_eq!(ids(super::fresh(&mut seen, &[n(6), n(5), n(4)])), [6]);

        // When SEEN is None and LIST is None, the clicked id itself is still suppressed.
        let mut seen = None;
        super::mark_seen_in(&mut seen, None, 7);
        assert!(super::fresh(&mut seen, &[n(7)]).is_empty());
        assert_eq!(ids(super::fresh(&mut seen, &[n(8), n(7)])), [8]);
    }

    #[test]
    fn snapshot_backoff_is_bounded_and_resets_on_change() {
        use super::*;
        let mut snap = Snapshot { files: [None; 2], at: Instant::now(), delay: Duration::from_secs(4) };
        let mut delays = Vec::new();
        for _ in 0..5 {
            snap.delay = Snapshot::next_delay(Some(&snap), true);
            delays.push(snap.delay);
        }
        assert_eq!(
            delays,
            [Duration::from_secs(8), Duration::from_secs(16), Duration::from_secs(30), Duration::from_secs(30), Duration::from_secs(30)]
        );
        assert_eq!(Snapshot::next_delay(Some(&snap), false), Duration::from_secs(4));
        assert_eq!(Snapshot::next_delay(None, true), Duration::from_secs(4));
    }

    #[test]
    fn local_notifications_merge_first_and_dismiss_without_windows_com() {
        use super::*;
        LOCAL.lock().unwrap().clear();
        let prev_win = LIST.lock().unwrap().replace(vec![Note { id: 7, aumid: String::new(), app: "Win".into(), text: "Toast".into() }]);
        let id = LOCAL_NEXT_ID.fetch_add(1, Relaxed) | LOCAL_ID_BASE;
        LOCAL.lock().unwrap().insert(0, Note { id, aumid: String::new(), app: "Reminder".into(), text: "Stand up".into() });
        let merged = merged_snapshot().unwrap();
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].id, id);
        assert_eq!(merged[1].id, 7);
        dismiss(id);
        let after = merged_snapshot().unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, 7);
        // Only a local balloon remains when Windows does not share toasts.
        *LIST.lock().unwrap() = None;
        let balloon = Note { id: 0, aumid: String::new(), app: "Sync".into(), text: "Ready".into() };
        assert!(BALLOONS.lock().unwrap().record(BalloonSource::Guid([1; 16]), balloon, Instant::now(), false));
        let only = merged_snapshot().unwrap();
        assert_eq!(only.len(), 1);
        assert_ne!(only[0].id, id);
        assert_eq!(only[0].text, "Ready");
        clear();
        assert!(merged_snapshot().is_none());
        *LIST.lock().unwrap() = prev_win;
    }

    #[test]
    fn stale_read_from_before_dismiss_or_clear_is_discarded() {
        use super::*;
        let n = |id| Note { id, aumid: String::new(), app: String::new(), text: String::new() };
        let mut guard = DismissGuard::default();
        let now = Instant::now();
        let before = guard.epoch();
        let after = guard.record_dismissed(&[1, 2], now);
        assert!(guard.apply_read(before, now, Some(vec![n(1), n(2)])).is_none());
        let kept = guard.apply_read(after, now, Some(vec![n(3)])).unwrap().unwrap();
        assert_eq!(kept.iter().map(|x| x.id).collect::<Vec<_>>(), vec![3]);
    }

    #[test]
    fn recently_dismissed_ids_are_suppressed_until_grace_expires_while_new_ids_pass() {
        use super::*;
        let n = |id| Note { id, aumid: String::new(), app: String::new(), text: String::new() };
        let mut guard = DismissGuard::default();
        let now = Instant::now();
        let epoch = guard.record_dismissed(&[10, 20], now);
        let within = guard.apply_read(epoch, now + Duration::from_secs(2), Some(vec![n(10), n(30), n(20)])).unwrap().unwrap();
        assert_eq!(within.iter().map(|x| x.id).collect::<Vec<_>>(), vec![30]);
        let expired = guard.apply_read(epoch, now + DISMISS_GRACE, Some(vec![n(10), n(30), n(20)])).unwrap().unwrap();
        assert_eq!(expired.iter().map(|x| x.id).collect::<Vec<_>>(), vec![10, 30, 20]);
    }
}
