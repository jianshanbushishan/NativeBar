//! How often each app was started: `%APPDATA%\nativebar-usage.txt`, one "name<TAB>count" line per app, by lower-case name
//! (a shortcut's file name, an Apps folder entry's display name). Start (topbar) and the search card (rs-launcher) both
//! rank apps by it and both count launches into it, so each process rereads the file when the other one changed it,
//! counts on top of what is on disk, and replaces the file in one step.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

const FILE: &str = "nativebar-usage.txt";
/// How long a read is trusted before the file's time is checked again: sorting asks for hundreds of counts in a row.
const RECHECK: Duration = Duration::from_secs(1);

pub fn file() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(FILE)
}

/// The counts in the file's text; lines that do not parse are skipped.
pub fn parse(text: &str) -> HashMap<String, u32> {
    text.lines().filter_map(|l| l.rsplit_once('\t')).filter_map(|(k, n)| Some((k.to_string(), n.trim().parse().ok()?))).collect()
}

/// The file's text for `counts`, sorted by name so it does not change order on every write.
pub fn format(counts: &HashMap<String, u32>) -> String {
    let mut v: Vec<_> = counts.iter().collect();
    v.sort();
    v.into_iter().map(|(k, n)| format!("{k}\t{n}\n")).collect()
}

#[derive(Default)]
struct Cache {
    counts: HashMap<String, u32>,
    modified: Option<SystemTime>, // of the file when it was read
    checked: Option<Instant>,
}

impl Cache {
    fn modified(path: &Path) -> Option<SystemTime> {
        std::fs::metadata(path).and_then(|m| m.modified()).ok()
    }

    /// False when the file is there but cannot be read: the counts stay as they were.
    fn reload(&mut self, path: &Path) -> bool {
        let modified = Self::modified(path);
        let Ok(text) = crate::style::read_or_missing(path) else { return false };
        self.modified = modified;
        self.counts = parse(&text);
        self.checked = Some(Instant::now());
        true
    }

    fn fresh(&mut self) -> &HashMap<String, u32> {
        if self.checked.is_none_or(|t| t.elapsed() >= RECHECK) {
            let path = file();
            if self.checked.is_none() || Self::modified(&path) != self.modified {
                self.reload(&path);
            }
            self.checked = Some(Instant::now());
        }
        &self.counts
    }
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// Runs `f` on the counts (read again if the file changed since).
pub fn with<R>(f: impl FnOnce(&HashMap<String, u32>) -> R) -> R {
    f(CACHE.lock().unwrap().get_or_insert_with(Cache::default).fresh())
}

/// Launches of the app called `name` (lower case).
pub fn count(name: &str) -> u32 {
    with(|m| m.get(name).copied().unwrap_or(0))
}

fn write_at(path: &Path, counts: &HashMap<String, u32>) -> bool {
    crate::style::write_atomic_bytes(path, format(counts).as_bytes()).is_ok()
}

/// A writer batches launch deltas and retires when idle. The UI never waits for
/// a profile read, the cross-process lease or a slow atomic replacement.
#[derive(Default)]
struct Pending {
    deltas: HashMap<String, u32>,
    running: bool,
}

impl Pending {
    fn start(&mut self) {
        if self.running || self.deltas.is_empty() { return; }
        self.running = std::thread::Builder::new().spawn(drain).is_ok();
    }
}

static PENDING: std::sync::LazyLock<Mutex<Pending>> = std::sync::LazyLock::new(|| Mutex::new(Pending::default()));

pub fn bump(name: &str) {
    let mut queue = PENDING.lock().unwrap();
    let delta = queue.deltas.entry(name.to_lowercase()).or_default();
    *delta = delta.saturating_add(1);
    queue.start();
}

/// Called from the normal shutdown handshake after launch workers have finished.
pub fn flush_ready() -> bool {
    let mut queue = PENDING.lock().unwrap();
    queue.start();
    !queue.running && queue.deltas.is_empty()
}

fn merge(counts: &mut HashMap<String, u32>, deltas: &HashMap<String, u32>) {
    for (name, n) in deltas {
        let entry = counts.entry(name.clone()).or_default();
        *entry = entry.saturating_add(*n);
    }
}

fn drain() {
    loop {
        let batch = {
            let mut queue = PENDING.lock().unwrap();
            if queue.deltas.is_empty() {
                queue.running = false;
                return;
            }
            std::mem::take(&mut queue.deltas)
        };
        let mut next = Cache::default();
        let ok = crate::launch::as_user(|| add_at(&mut next, &file(), &batch)).unwrap_or(false);
        if ok {
            // Refresh from disk after the next read in case another process
            // took the lease between publishing and updating this cache.
            next.checked = None;
            *CACHE.lock().unwrap() = Some(next);
        } else {
            let mut queue = PENDING.lock().unwrap();
            merge(&mut queue.deltas, &batch);
            queue.running = false;
            return; // retry on the next launch or flush, no idle polling
        }
    }
}

fn add_at(c: &mut Cache, path: &Path, deltas: &HashMap<String, u32>) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    // Serialize cooperating writers on a separate handle: the counts file is
    // replaced atomically and cannot itself hold a lease across the rename.
    let lease = path.with_extension("lock");
    let mut tries = 0;
    let _lease = loop {
        match std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(&lease) {
            Ok(f) => break f,
            Err(e) if e.raw_os_error() == Some(32) && tries < 50 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return false,
        }
    };
    if !c.reload(path) { return false; }
    let mut counts = c.counts.clone();
    merge(&mut counts, deltas);
    if !write_at(path, &counts) { return false; }
    c.counts = counts;
    c.modified = Cache::modified(path);
    true
}

#[cfg(test)]
fn bump_at(c: &mut Cache, path: &Path, name: &str) {
    add_at(c, path, &HashMap::from([(name.to_lowercase(), 1)]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_round_trip() {
        let m = parse("visual studio code\t12\nbroken line\noutlook\t3\nbad\tx\n");
        assert_eq!(m.len(), 2);
        assert_eq!(m["visual studio code"], 12);
        assert_eq!(format(&m), "outlook\t3\nvisual studio code\t12\n");
        assert_eq!(parse(&format(&m)), m);
    }

    #[test]
    fn a_name_may_contain_tabs_the_count_is_after_the_last() {
        assert_eq!(parse("odd\tname\t4\n")["odd\tname"], 4);
    }

    #[test]
    fn a_launch_does_not_overwrite_an_unreadable_file() {
        let path = std::env::temp_dir().join(format!("nativebar-usage-unreadable-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut c = Cache::default();
        bump_at(&mut c, &path, "App");
        bump_at(&mut c, &path, "App");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "app\t2\n", "a missing file is created");

        let other = b"\xff\xfea\0p\0p\0\t\x009\0"; // UTF-16
        std::fs::write(&path, other).unwrap();
        bump_at(&mut c, &path, "App");
        let left = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("lock"));
        assert_eq!(left, other);
        assert_eq!(c.counts["app"], 2, "the counts read before stay in use");
    }

    #[test]
    fn overlapping_writers_merge_deltas_and_saturate() {
        let path = std::env::temp_dir().join(format!("nativebar-usage-merge-{}.txt", std::process::id()));
        std::fs::write(&path, "a\t4\nb\t4294967294\n").unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| assert!(add_at(&mut Cache::default(), &path, &HashMap::from([("a".into(), 2), ("b".into(), 1)]))));
            }
        });
        let counts = parse(&std::fs::read_to_string(&path).unwrap());
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("lock"));
        assert_eq!(counts["a"], 12);
        assert_eq!(counts["b"], u32::MAX);
    }

    #[test]
    fn write_at_replaces_file_without_leaving_temp_file() {
        let dir = std::env::temp_dir().join(format!("nativebar-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("nativebar-usage.txt");
        let counts = HashMap::from([("app".to_string(), 3)]);
        assert!(write_at(&path, &counts));
        assert_eq!(parse(&std::fs::read_to_string(&path).unwrap()), counts);

        // When target path is a directory, replacement fails and the temp file must be removed.
        let bad_dir = dir.join("target-is-dir");
        std::fs::create_dir_all(&bad_dir).unwrap();
        assert!(!write_at(&bad_dir, &counts));

        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");
    }
}
