//! Machine-local settings and bounded worker requests. No window handles, process
//! IDs, minimized state or focus history ever enter the file.
use super::{LIMIT, READY};
use nativebar_common::{ipc, launch, proc, style};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, HashMap}, io::{self, Read}, path::PathBuf,
    sync::{Arc, mpsc::{self, Receiver}}};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::PostMessageW};

pub(super) const COLORS: usize = 6;
pub(super) const RULES: usize = 128;
pub(super) const BATCH: usize = 64;
const BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Desk {
    pub name: String,
    pub color: usize,
}

impl Desk {
    pub fn new(index: usize) -> Self {
        Self { name: String::new(), color: index % COLORS }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct Layout {
    pub desks: Vec<Desk>,
    pub rules: BTreeMap<String, usize>,
}

impl Default for Layout {
    fn default() -> Self {
        Self { desks: vec![Desk::new(0)], rules: BTreeMap::new() }
    }
}

pub(super) fn name(text: &str) -> String {
    let mut name: String = text.trim().chars().filter(|c| !c.is_control()).take(32).collect();
    // Truncation can leave a trailing space. The result must pass validation
    // unchanged on the next load.
    name.truncate(name.trim_end().len());
    name
}

// Keys are normalized process image paths. Never resolve paths from the
// preferences file, treat them as commands, or match by basename alone.
fn usable_path(key: &str) -> bool {
    key.len() <= 2048 && std::path::Path::new(key).is_absolute() && !crate::grouping::is_host(key)
        && !key.chars().any(char::is_control)
}

fn valid_key(key: &str) -> bool {
    usable_path(key) && key == key.to_lowercase()
}

fn decode(bytes: &[u8]) -> Option<Layout> {
    if bytes.len() as u64 > BYTES { return None; }
    let data: Layout = serde_json::from_slice(bytes).ok()?;
    let n = data.desks.len();
    if !(1..=LIMIT).contains(&n) || data.rules.len() > RULES
        || data.desks.iter().any(|d| d.color >= COLORS || d.name != name(&d.name))
        || data.rules.iter().any(|(key, &desk)| desk >= n || !valid_key(key)) { return None; }
    Some(data)
}

fn path() -> Option<PathBuf> {
    if let Some(root) = ipc::sandbox_config_root() { return Some(root.join(r"user\workspaces.json")); }
    crate::file_browser::known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)
        .map(|p| p.join(r"NativeBar\workspaces.json"))
}

// A brief sharing violation must not make the whole session read-only or
// discard the last edit. Runs inside the standard-user worker only.
fn retry_sharing<T>(mut op: impl FnMut() -> io::Result<T>, mut wait: impl FnMut(u64)) -> io::Result<T> {
    use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
    for delay in [20, 60] {
        match op() {
            Err(e) if matches!(e.raw_os_error().map(|n| n as u32),
                Some(ERROR_LOCK_VIOLATION | ERROR_SHARING_VIOLATION)) => wait(delay),
            done => return done,
        }
    }
    op()
}

fn pause(ms: u64) { std::thread::sleep(std::time::Duration::from_millis(ms)); }

fn load() -> Option<Layout> {
    let path = path()?;
    let file = match retry_sharing(|| std::fs::File::open(&path), pause) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Layout::default()),
        other => other.ok()?,
    };
    let mut bytes = Vec::new();
    file.take(BYTES + 1).read_to_end(&mut bytes).ok()?;
    decode(&bytes)
}

fn save(data: &Layout) -> Option<()> {
    let bytes = serde_json::to_vec(data).ok()?;
    if bytes.len() as u64 > BYTES { return None; }
    let path = path()?;
    retry_sharing(|| style::write_atomic_bytes(&path, &bytes), pause).ok()
}

// The generation also rejects a same-process HWND recycled during a lookup.
#[derive(Clone, Copy)]
pub(super) struct Lookup {
    pub hwnd: usize,
    pub pid: u32,
    pub generation: u64,
}

pub(super) enum Job {
    Load,
    Save(Layout),
    Resolve(Vec<Lookup>),
}

pub(super) enum Reply {
    Loaded(Option<Layout>),
    Saved(bool),
    Resolved(Vec<(Lookup, Arc<str>)>),
    Disconnected,
}

// One image query per process, including access-denied results. Scope the
// cache to this bounded batch so PID reuse cannot inherit a stale exe.
fn resolve(items: Vec<Lookup>, mut query: impl FnMut(u32) -> Option<String>) -> Vec<(Lookup, Arc<str>)> {
    let mut paths = HashMap::<u32, Arc<str>>::new();
    items.into_iter().map(|item| {
        let key = paths.entry(item.pid).or_insert_with(|| {
            query(item.pid).map(|p| p.to_lowercase())
                .filter(|p| usable_path(p)).unwrap_or_default().into()
        });
        (item, Arc::clone(key))
    }).collect()
}

impl Job {
    fn run(self) -> Reply {
        match self {
            Self::Load => Reply::Loaded(launch::as_standard_user(load).flatten()),
            Self::Save(data) => Reply::Saved(launch::as_standard_user(|| save(&data)).flatten().is_some()),
            Self::Resolve(items) => Reply::Resolved(resolve(items, proc::exe_path)),
        }
    }

    pub fn start(self, bar: isize) -> Option<Receiver<Reply>> {
        let (tx, rx) = mpsc::sync_channel(1);
        crate::shared::spawn(move || {
            if tx.send(self.run()).is_err() { return; }
            // A full message queue shouldn't strand a pending save on shutdown.
            let mut delay = 20;
            while unsafe { PostMessageW(bar as HWND, READY, 0, 0) } == 0 {
                use windows_sys::Win32::Foundation::{ERROR_NOT_ENOUGH_QUOTA, GetLastError};
                if unsafe { GetLastError() } != ERROR_NOT_ENOUGH_QUOTA
                    || unsafe { crate::pid_of(bar as HWND) } != std::process::id() { break; }
                std::thread::sleep(std::time::Duration::from_millis(delay));
                delay = (delay * 2).min(500);
            }
        }).then_some(rx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_queries_each_pid_once_per_batch_and_keeps_window_identity() {
        let items: Vec<_> = (1..=BATCH).map(|hwnd| Lookup {
            hwnd, pid: (hwnd % 2) as u32, generation: hwnd as u64,
        }).collect();
        let mut calls = Vec::new();
        let results = resolve(items.clone(), |pid| {
            calls.push(pid);
            (pid == 1).then(|| r"C:\Apps\Editor.EXE".to_string())
        });
        assert_eq!(calls, [1, 0]);
        for (i, (item, path)) in results.iter().enumerate() {
            assert_eq!(item.hwnd, i + 1);
            assert_eq!(item.generation, (i + 1) as u64);
            assert_eq!(&**path, if item.pid == 1 { r"c:\apps\editor.exe" } else { "" });
            assert!(Arc::ptr_eq(path, &results[i % 2].1));
        }
        let next = resolve(items, |_| Some(r"C:\Tools\Other.exe".into()));
        assert_eq!(&*next[0].1, r"c:\tools\other.exe");
    }

    #[test]
    fn sharing_retry_stops_on_success_permanent_error_or_budget() {
        use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;
        let busy = || io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION as i32);
        let mut waits = Vec::new();
        let mut responses = [Err(busy()), Ok(42)].into_iter();
        assert_eq!(retry_sharing(|| responses.next().unwrap(), |ms| waits.push(ms)).unwrap(), 42);
        assert_eq!(waits, [20]);
        waits.clear();
        assert!(retry_sharing(|| Err::<(), _>(busy()), |ms| waits.push(ms)).is_err());
        assert_eq!(waits, [20, 60]);
        assert!(retry_sharing(|| Err::<(), _>(io::Error::other("stop")), |_| unreachable!()).is_err());
    }

    #[test]
    fn shared_hosts_cannot_redirect_unrelated_apps() {
        for name in ["applicationframehost.exe", "javaw.exe", "python.exe", "dllhost.exe"] {
            assert!(!valid_key(&format!(r"c:\apps\{name}")));
        }
        assert!(valid_key(r"c:\apps\myapplicationframehost.exe"));
    }

    #[test]
    fn ordered_unicode_layout_round_trips_while_invalid_targets_are_rejected() {
        let mut layout = Layout::default();
        layout.desks.push(Desk { name: "设计 🎨".into(), color: 4 });
        let exe = r"d:\编辑器\notes.exe".to_string();
        layout.rules.insert(exe.clone(), 1);
        let round_trip = |d: &Layout| decode(&serde_json::to_vec(d).unwrap());
        assert_eq!(round_trip(&layout).as_ref(), Some(&layout));
        layout.rules.insert(exe, 2);
        assert_eq!(round_trip(&layout), None);
        layout.rules.clear();
        layout.rules.insert("notes.exe".into(), 0);
        assert_eq!(round_trip(&layout), None);
        layout.rules.clear();
        layout.desks[0].color = COLORS;
        assert_eq!(round_trip(&layout), None);
        layout.desks.clear();
        assert_eq!(round_trip(&layout), None);
        layout.desks.resize(LIMIT + 1, Desk::new(0));
        assert_eq!(round_trip(&layout), None);
        assert_eq!(decode(&vec![b' '; BYTES as usize + 1]), None);
        assert_eq!(decode(b"{}"), None);
    }

    #[test]
    fn names_are_short_single_lines_and_can_be_reset() {
        assert_eq!(name("  工作\n区\t  "), "工作区");
        assert_eq!(name("\r\n"), "");
        assert_eq!(name(&"😀".repeat(40)), "😀".repeat(32));
        assert_eq!(name(&format!("{} abc", "a".repeat(31))), "a".repeat(31));
    }
}
