//! Immutable Start-pin identities. Only the burst STA touches shortcut files.
//! One recent candidate suffices for the one live context menu.
use super::*;
use crate::{shared::StaWorker, start_pins::PinLayout};
use pins_io::{pin_exe_name, pin_name_key, resolved_pin_target};
use std::{os::windows::fs::MetadataExt, sync::Arc, time::Duration};

type Version = (u64, u64);
static REVISION: AtomicU64 = AtomicU64::new(1);
static DIRTY: AtomicBool = AtomicBool::new(false);
static PUBLISHED: Mutex<Option<Arc<Index>>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    pins: u64,
    apps: u64,
}

impl Stamp {
    fn read() -> Self { Self { pins: REVISION.load(Acquire), apps: APPS_GEN.load(Acquire) } }
}

fn shortcut(path: &str) -> bool {
    path.as_bytes().last_chunk::<4>().is_some_and(|s| s.eq_ignore_ascii_case(b".lnk"))
}

#[derive(Debug)]
struct Identity {
    raw: String,
    target: String,
    exe: Option<String>,
    name: String,
    version: Option<Version>,
}

impl Identity {
    fn new(path: &str, target: String, version: Option<Version>) -> Self {
        let raw = path.trim().to_owned();
        let target = if target.is_empty() { raw.to_lowercase() } else { target };
        Self { exe: pin_exe_name(&target), name: pin_name_key(&raw), raw, target, version }
    }

    fn matches(&self, other: &Self) -> bool {
        !self.raw.is_empty() && !other.raw.is_empty() && (
            self.raw.eq_ignore_ascii_case(&other.raw)
            || (!self.target.is_empty() && self.target.eq_ignore_ascii_case(&other.target))
            || (self.exe.is_some() && self.exe == other.exe && !self.name.is_empty() && self.name == other.name)
        )
    }
}

struct Index {
    stamp: Stamp,
    pins: Vec<Arc<Identity>>,
    candidate: Option<Arc<Identity>>,
}

impl Index {
    fn find(&self, path: &str) -> Option<&Arc<Identity>> {
        self.candidate.iter().chain(&self.pins).find(|id| id.raw.eq_ignore_ascii_case(path))
    }

    fn query(&self, path: &str) -> Option<bool> {
        let path = path.trim();
        if self.pins.is_empty() || path.is_empty() { return Some(false); }
        if let Some(candidate) = self.candidate.as_ref().filter(|c| c.raw.eq_ignore_ascii_case(path)) {
            return Some(self.pins.iter().any(|pin| pin.matches(candidate)));
        }
        if shortcut(path) || (has_exe_suffix(path) && msix_family(path).is_some()) {
            // Equal paths settle a hit, but a miss may still be an alias.
            return self.pins.iter().any(|id| id.raw.eq_ignore_ascii_case(path)).then_some(true);
        }
        let candidate = Identity::new(path, String::new(), None);
        Some(self.pins.iter().any(|pin| pin.matches(&candidate)))
    }
}

fn snapshot() -> Option<Arc<Index>> {
    PUBLISHED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Hot path. A missing snapshot or unresolved candidate is never an "Add" action.
pub(super) fn start_pinned(path: &str) -> Option<bool> {
    let index = snapshot()?;
    (index.stamp == Stamp::read()).then(|| index.query(path)).flatten()
}

fn version(path: &str) -> Option<Version> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.last_write_time(), m.len()))
}

fn identity(path: &str, old: Option<&Index>, apps: &[AppEntry]) -> Arc<Identity> {
    let path = path.trim();
    let link = shortcut(path);
    let version = link.then(|| version(path)).flatten();
    // Missing and unreadable shortcuts retry next time. A fresh directory scan
    // takes precedence over older cached identities, even for an unchanged stamp.
    let scanned = version.and_then(|v| apps.iter().find(|a| {
        a.shortcut_version == Some(v) && a.path_str.eq_ignore_ascii_case(path)
    })).and_then(|a| a.shortcut_target.as_deref());
    if let Some(prev) = old.and_then(|idx| idx.find(path))
        && (!link || version.is_some())
        && prev.version == version && scanned.is_none_or(|target| target == prev.target)
    {
        return Arc::clone(prev);
    }
    let target = scanned.map(str::to_owned).unwrap_or_else(|| resolved_pin_target(path));
    Arc::new(Identity::new(path, target, version))
}

fn build(layout: &PinLayout, stamp: Stamp, path: &str) -> Index {
    let old = snapshot();
    let apps = apps_arc();
    let mut index = Index { stamp, pins: Vec::new(), candidate: None };
    for p in layout.all_paths() {
        index.pins.push(identity(p, old.as_deref(), &apps));
    }
    // A catalog refresh should preserve the right-click target, rechecking its file version.
    let path = if path.is_empty() {
        old.as_ref().and_then(|s| s.candidate.as_ref()).map_or("", |c| c.raw.as_str())
    } else { path.trim() };
    if !path.is_empty() {
        index.candidate = Some(index.find(path).cloned().unwrap_or_else(|| {
            // Keep the original menu key while comparing against the stable AppsFolder pin.
            if let Some(target) = pins_io::StorePins::default().resolve(path) {
                return Arc::new(Identity::new(path, target, None));
            }
            identity(path, old.as_deref(), &apps)
        }));
    }
    index
}

fn refresh(path: &str) {
    for _ in 0..2 {
        let (layout, stamp) = {
            let pins = lock_pins();
            (pins.clone(), Stamp::read())
        };
        let index = build(&layout, stamp, path);
        if stamp != Stamp::read() { continue; }
        *PUBLISHED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(index));
        if !layout.is_empty() { warm_pin_names(&layout.items); }
        break;
    }
}

pub(in crate::fly) fn invalidate() -> u64 {
    REVISION.fetch_add(1, Release).wrapping_add(1)
}

pub(in crate::fly) fn pin_drag_changed() {
    DIRTY.store(true, Release);
    invalidate();
}

static WRITES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct Pending;
impl Pending {
    fn new() -> Self { WRITES.fetch_add(1, Release); Self }
}
impl Drop for Pending {
    fn drop(&mut self) { WRITES.fetch_sub(1, Release); }
}

pub(crate) fn pin_writes_ready() -> bool {
    if WRITES.load(Acquire) != 0 { return false; }
    if !DIRTY.load(Acquire) { return true; }
    // A failed write, or a drag interrupted by shutdown, retains the in-memory
    // layout. Retry on the existing shutdown handshake rather than on an idle timer.
    let current = lock_pins();
    if WRITES.load(Acquire) == 0 && DIRTY.load(Acquire) { persist(&current); }
    false
}

enum Job {
    Refresh { revision: Option<u64>, path: String, reply: Option<(isize, usize)> },
    Persist(PinLayout, u64, Pending),
    Toggle(String, bool, Pending),
    DropFiles(Vec<String>, isize, Pending),
}

fn notify(hwnd: isize, msg: u32, wp: usize) {
    if hwnd != 0 { unsafe { PostMessageW(hwnd as HWND, msg, wp, 0) }; }
}

static WORK: StaWorker<Job, ()> = StaWorker::new(Duration::from_secs(2), || (), |_, job, _| {
    match job {
        Job::Refresh { revision, path, reply } => {
            if revision == Some(REVISION.load(Acquire)) && !pins_io::pinned_load() {
                // A transient read failure must not create an empty index.
                if let Some((hw, token)) = reply { notify(hw, PIN_READY, token); }
                return;
            }
            refresh(&path);
            if let Some((hw, token)) = reply { notify(hw, PIN_READY, token); }
        }
        Job::Persist(layout, rev, _pending) => {
            if rev != REVISION.load(Acquire) { return; }
            let saved = pins_io::write(&layout);
            if saved {
                let _guard = lock_pins();
                if rev == REVISION.load(Acquire) { DIRTY.store(false, Release); }
            } else {
                pins_io::report(START_HW.load(Acquire), None);
            }
            refresh("");
        }
        Job::Toggle(path, expected, _pending) => edit(&[path], Some(expected), START_HW.load(Acquire)),
        Job::DropFiles(files, hwnd, _pending) => edit(&files, None, hwnd),
    }
});

pub(super) fn request(path: &str) {
    WORK.submit(Job::Refresh { revision: None, path: path.into(), reply: None });
}

pub(in crate::fly) fn prefetch_pins() {
    WORK.submit(Job::Refresh { revision: Some(REVISION.load(Acquire)), path: String::new(), reply: None });
}

pub(super) fn check(path: &str, hw: HWND, token: usize) {
    WORK.submit(Job::Refresh { revision: Some(REVISION.load(Acquire)), path: path.into(), reply: Some((hw as isize, token)) });
}

pub(super) fn toggle(path: String, expected: bool) {
    WORK.submit(Job::Toggle(path, expected, Pending::new()));
}

pub(super) fn drop_files(files: Vec<String>, hwnd: isize) {
    if !WORK.submit(Job::DropFiles(files, hwnd, Pending::new())) { pins_io::report(hwnd, None); }
}

/// Caller holds PIN_LAYOUT. The STA serializes writes with reads and menu edits.
pub(super) fn persist(layout: &PinLayout) {
    DIRTY.store(true, Release);
    let rev = invalidate();
    if !WORK.submit(Job::Persist(layout.clone(), rev, Pending::new())) {
        pins_io::report(START_HW.load(Acquire), None);
    }
}

pub(super) fn load_layout(read: impl FnOnce() -> Option<PinLayout>) -> bool {
    let revision = REVISION.load(Acquire);
    if DIRTY.load(Acquire) { return false; }
    let Some(next) = read() else { return false };
    let mut current = lock_pins();
    if revision != REVISION.load(Acquire) || DIRTY.load(Acquire) { return false; }
    if *current != next {
        *current = next;
        invalidate();
        drop(current);
        notify(START_HW.load(Acquire), WM_APP_APPS, 1);
    }
    true
}

fn edit(files: &[String], expected: Option<bool>, hwnd: isize) {
    if !pins_io::pinned_load() {
        pins_io::report(hwnd, None);
        return;
    }
    let (mut layout, stamp) = {
        let current = lock_pins();
        (current.clone(), Stamp::read())
    };
    let store = pins_io::StorePins::default();
    let mut index = build(&layout, stamp, "");
    let apps = apps_arc();
    let mut added = vec![];
    let mut changed = false;
    for path in files {
        let resolved = store.resolve(path);
        let path = resolved.as_ref().unwrap_or(path);
        let candidate = index.find(path).cloned().unwrap_or_else(|| identity(path, Some(&index), &apps));
        let hits: Vec<_> = index.pins.iter().filter(|p| p.matches(&candidate)).collect();
        // A stale "Remove" must never silently become "Add" or vice versa.
        if expected.is_some_and(|pinned| pinned == hits.is_empty()) { break; }
        if hits.is_empty() && layout.pin(path) {
            added.push(path.clone());
            index.pins.push(candidate);
            changed = true;
        } else if expected == Some(true) {
            for pin in hits { changed |= layout.unpin(&pin.raw); }
        }
    }
    if changed {
        let mut current = lock_pins();
        if stamp != Stamp::read() {
            drop(current);
            pins_io::report(hwnd, None);
            return;
        }
        *current = layout;
        let rev = invalidate();
        DIRTY.store(true, Release);
        let next = current.clone();
        drop(current);
        notify(START_HW.load(Acquire), WM_APP_APPS, 1);
        if !pins_io::write(&next) {
            pins_io::report(hwnd, None);
            return;
        }
        let _guard = lock_pins();
        if rev == REVISION.load(Acquire) { DIRTY.store(false, Release); }
    }
    if expected.is_none() { pins_io::report(hwnd, Some(added)); }
    refresh("");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(path: &str, target: &str) -> Arc<Identity> {
        Arc::new(Identity::new(path, target.to_lowercase(), None))
    }

    #[test]
    fn exact_alias_fallback_and_different_executables_keep_original_matching_rules() {
        let a = id(r"C:\menu\Simple Live.lnk", r"C:\bin\viewer.exe");
        assert!(a.matches(&id(r"  c:\MENU\simple live.LNK ", "")));
        assert!(a.matches(&id("another.lnk", r"C:\BIN\viewer.exe")));
        assert!(a.matches(&id("simple_live_app.lnk", r"D:\apps\viewer.exe")));
        assert!(!a.matches(&id("simple_live_app.lnk", r"D:\apps\browser.exe")));
        assert!(!a.matches(&id("other.lnk", r"D:\apps\viewer.exe")));
        assert!(!id("", "").matches(&id("", "")));
        assert!(!id("A.lnk", "").matches(&id("B.lnk", "")));
    }

    #[test]
    fn unknown_link_never_turns_into_a_false_negative() {
        let mut index = Index { stamp: Stamp::read(), pins: vec![], candidate: None };
        assert_eq!(index.query("unknown.lnk"), Some(false));
        index.pins.push(id("file.lnk", r"C:\app.exe"));
        assert_eq!(index.query("unknown.lnk"), None);
        assert_eq!(index.query("FILE.LNK"), Some(true));
        assert_eq!(index.query(r"C:\app.exe"), Some(true));
        assert_eq!(index.query(r"C:\other.exe"), Some(false));
        index.candidate = Some(id("unknown.lnk", r"c:\app.exe"));
        assert_eq!(index.query("unknown.lnk"), Some(true));
    }

    #[test]
    fn group_members_participate_and_stale_disk_reads_cannot_replace_edits() {
        let _guard = pin_test_guard();
        let layout = PinLayout::parse("first.exe\n[tools]\n  second.exe\n  third.exe");
        assert_eq!(build(&layout, Stamp::read(), "").query("THIRD.EXE"), Some(true));
        let saved = lock_pins().clone();
        assert!(!load_layout(|| { invalidate(); Some(layout) }));
        assert_eq!(*lock_pins(), saved);
    }

    #[test]
    fn fresh_catalog_target_is_reused_and_replaced_shortcut_is_rechecked() {
        let _guard = pin_test_guard();
        let _com = super::super::loader::Apartment::new();
        let file = std::env::temp_dir().join(format!("nativebar-index-{}.lnk", std::process::id()));
        let path = file.to_string_lossy();
        let write = |exe: &str| unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            link.SetPath(PCWSTR(wide(&i18n::launch::system_program(exe)).as_ptr())).unwrap();
            link.cast::<IPersistFile>().unwrap().Save(PCWSTR(wide(&path).as_ptr()), true).unwrap();
        };
        write("notepad.exe");
        let first = identity(&path, None, &[]);
        assert!(first.target.ends_with("notepad.exe"));
        let mut app = AppEntry::new("Test".into(), path.to_string());
        app.shortcut_version = first.version;
        app.shortcut_target = Some("from-catalog.exe".into());
        assert_eq!(identity(&path, None, std::slice::from_ref(&app)).target, "from-catalog.exe");
        let old = Index { stamp: Stamp::read(), pins: vec![first.clone()], candidate: None };
        assert!(Arc::ptr_eq(&first, &identity(&path, Some(&old), &[])));
        write("calc.exe");
        assert_ne!(version(&path), first.version);
        let changed = identity(&path, Some(&old), &[app]);
        let _ = std::fs::remove_file(&file);
        assert!(changed.target.ends_with("calc.exe"));
        assert!(!changed.matches(&id("other.lnk", &first.target)));
    }
}
