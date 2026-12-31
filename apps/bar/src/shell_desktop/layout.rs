//! Desktop positions are page, display and grid coordinates. A temporary
//! projection onto a smaller grid must never replace the user's saved homes.
use super::{Entry, Slot, UPDATED};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    io::{self, Read},
    os::windows::ffi::OsStrExt,
    path::Path,
    sync::{Arc, Mutex, mpsc::{self, Receiver, SyncSender}},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{DISPLAY_DEVICE_ACTIVE, DISPLAY_DEVICEW, EnumDisplayDevicesW},
    UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME,
};

const LIMIT: usize = 4096;
const MAX_BYTES: usize = 256 * 1024;

// Fixed, version-independent FNV-1a over UTF-16LE. The persisted keys are
// only used for placement. They are never decoded into file operations.
pub(super) fn identity(name: &[u16]) -> u64 {
    identity_units(name.iter().copied())
}

fn identity_units(name: impl Iterator<Item = u16>) -> u64 {
    name.take_while(|&u| u != 0).flat_map(u16::to_le_bytes)
        .fold(0xcbf29ce484222325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3))
}

pub(super) fn monitor_id(device: &[u16]) -> u64 { identity(device) }

// GDI display numbers can change when a laptop is docked. Resolve each
// adapter to its active monitor interface name on the storage worker.
fn interfaces() -> HashMap<u64, u64> {
    let device = || DISPLAY_DEVICEW { cb: size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
    let mut ids = HashMap::new();
    for i in 0..128 {
        let mut adapter = device();
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut adapter, 0) } == 0 { break; }
        if adapter.StateFlags & DISPLAY_DEVICE_ACTIVE == 0 { continue; }
        let key = monitor_id(&adapter.DeviceName);
        for j in 0..32 {
            let mut display = device();
            if unsafe { EnumDisplayDevicesW(adapter.DeviceName.as_ptr(), j, &mut display, EDD_GET_DEVICE_INTERFACE_NAME) } == 0 { break; }
            if display.StateFlags & DISPLAY_DEVICE_ACTIVE != 0 && display.DeviceID[0] != 0 {
                ids.insert(key, monitor_id(&display.DeviceID));
                break;
            }
        }
    }
    ids
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Preferences {
    pub auto: bool,
    pub visible: bool,
    pub size: u8,
    pub system: [bool; 3],
}

impl Default for Preferences {
    fn default() -> Self { Self { auto: false, visible: true, size: 1, system: [false; 3] } }
}

impl Preferences {
    // Before the first read returns, only changed defaults reflect user input.
    fn with_early_edits(mut self, edited: Self) -> Self {
        let defaults = Self::default();
        if edited.auto != defaults.auto { self.auto = edited.auto; }
        if edited.visible != defaults.visible { self.visible = edited.visible; }
        if edited.size != defaults.size { self.size = edited.size; }
        for (i, show) in edited.system.into_iter().enumerate() {
            if show != defaults.system[i] { self.system[i] = show; }
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Place {
    monitor: u64,
    col: usize,
    row: usize,
    page: usize,
}

impl Place {
    fn encodable(self) -> bool {
        self.col.max(self.row).max(self.page) <= usize::from(u16::MAX)
    }
}

type Homes = HashMap<u64, Place>;

#[derive(Default, Debug, PartialEq, Eq)]
struct Snapshot {
    prefs: Preferences,
    homes: Homes,
}

impl Snapshot {
    fn encode(&self) -> String {
        let p = self.prefs;
        let flags = [p.auto, p.visible, p.system[0], p.system[1], p.system[2]].into_iter().enumerate()
            .fold(0u8, |bits, (n, set)| bits | ((set as u8) << n));
        let mut text = format!("NBD1 {flags} {} {}\n", p.size, self.homes.len());
        for (id, Place { monitor, col, row, page }) in &self.homes {
            let _ = writeln!(text, "{id:x} {monitor:x} {col} {row} {page}");
        }
        text
    }

    fn parse(text: &str) -> Option<Self> {
        if text.len() > MAX_BYTES { return None; }
        let mut fields = text.split_ascii_whitespace();
        if fields.next()? != "NBD1" { return None; }
        let flags: u8 = fields.next()?.parse().ok()?;
        let size = fields.next()?.parse().ok()?;
        let count: usize = fields.next()?.parse().ok()?;
        if flags > 31 || size > 2 || count > LIMIT { return None; }
        let prefs = Preferences {
            auto: flags & 1 != 0, visible: flags & 2 != 0, size,
            system: [4u8, 8, 16].map(|bit| flags & bit != 0),
        };
        let mut homes = Homes::new();
        for _ in 0..count {
            let id = u64::from_str_radix(fields.next()?, 16).ok()?;
            let monitor = u64::from_str_radix(fields.next()?, 16).ok()?;
            let mut coord = || fields.next()?.parse::<u16>().ok().map(usize::from);
            let place = Place { monitor, col: coord()?, row: coord()?, page: coord()? };
            if homes.insert(id, place).is_some() { return None; }
        }
        fields.next().is_none().then_some(Self { prefs, homes })
    }

    fn read(path: &Path) -> Option<Self> {
        let file = match std::fs::File::open(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Some(Self::default()),
            result => result.ok()?,
        };
        let mut text = String::new();
        file.take(MAX_BYTES as u64 + 1).read_to_string(&mut text).ok()?;
        Self::parse(&text)
    }

    fn write(&self, path: &Path) -> bool {
        let text = self.encode();
        nativebar_common::launch::as_standard_user(|| {
            nativebar_common::style::write_atomic_bytes(path, text.as_bytes()).is_ok()
        }).unwrap_or(false)
    }
}

// One pending save replaces the previous one, even during a long disk
// operation. The worker sleeps indefinitely between edits/display changes.
#[derive(Default)]
struct Queue {
    refresh: bool,
    monitors: Option<HashMap<u64, u64>>,
    loaded: Option<Snapshot>,
    pending: Option<Snapshot>,
    error: bool,
}

impl Queue {
    // A menu action may arrive during startup, even immediately before
    // shutdown. Merge it with the disk copy whichever thread gets here first.
    fn merge_startup(&mut self, initial: Option<&Snapshot>) {
        if let Some(save) = &mut self.pending && let Some(saved) = self.loaded.as_ref().or(initial) {
            save.prefs = saved.prefs.with_early_edits(save.prefs);
            save.homes.clone_from(&saved.homes);
        }
    }
}

struct Worker {
    queue: Arc<Mutex<Queue>>,
    wake: SyncSender<()>,
    stopped: Receiver<()>,
}

impl Worker {
    fn start(hwnd: HWND) -> Option<Self> {
        let (wake, rx) = mpsc::sync_channel(1);
        let (done, stopped) = mpsc::sync_channel(1);
        let queue = Arc::new(Mutex::new(Queue::default()));
        let shared = queue.clone();
        let host = hwnd as usize;
        crate::shared::spawn(move || {
            let path = crate::appdata_file(r"NativeBar\desktop-layout.txt");
            let loaded = if path.is_absolute() { Snapshot::read(&path) } else { None };
            // A read error or a newer file version must not turn into a reset.
            let writable = loaded.is_some();
            let mut initial = Some(loaded.unwrap_or_default());
            let notify = || super::notify_worker_result(host as HWND, UPDATED);
            loop {
                let (refresh, save) = {
                    let mut q = shared.lock().unwrap();
                    q.merge_startup(initial.as_ref());
                    (std::mem::take(&mut q.refresh) || initial.is_some(), q.pending.take())
                };
                if refresh {
                    let ids = interfaces();
                    let mut q = shared.lock().unwrap();
                    if !q.refresh {
                        q.monitors = Some(ids);
                        if initial.is_some() {
                            q.loaded = initial.take();
                            q.error = !writable;
                        }
                        drop(q);
                        notify();
                    }
                }
                if let Some(snapshot) = save {
                    if !writable || !snapshot.write(&path) {
                        shared.lock().unwrap().error = true;
                        notify();
                    }
                }
                if rx.recv().is_err() { break; }
            }
            let _ = done.send(());
        }).then_some(Self { queue, wake, stopped })
    }
}

#[derive(Clone, Copy)]
enum Rename {
    Pending(u64),
    Applied { from: u64, to: u64 },
}

#[derive(Default)]
pub(super) struct Layout {
    pub prefs: Preferences,
    homes: Homes,
    monitors: HashMap<u64, u64>,
    worker: Option<Worker>,
    rename: Option<Rename>,
    waiting: bool,
    edited: bool,
}

impl Layout {
    pub(super) fn start(hwnd: HWND) -> Self {
        let mut layout = Self::default();
        layout.worker = Worker::start(hwnd);
        layout.waiting = layout.worker.is_some();
        layout
    }

    pub(super) fn refresh_monitors(&mut self) {
        if let Some(worker) = &self.worker {
            self.waiting = true;
            let mut q = worker.queue.lock().unwrap();
            q.monitors = None;
            q.refresh = true;
            let _ = worker.wake.try_send(());
        }
    }

    pub(super) fn drain(&mut self) -> bool {
        let Some(worker) = &self.worker else { return false };
        let mut q = worker.queue.lock().unwrap();
        let Some(monitors) = q.monitors.take() else { return false };
        self.monitors = monitors;
        self.waiting = false;
        q.merge_startup(None);
        let Some(loaded) = q.loaded.take() else { return true };
        drop(q);
        self.homes = loaded.homes;
        self.prefs = loaded.prefs.with_early_edits(self.prefs);
        self.transfer_home();
        true
    }

    // File notifications can beat the worker reply. Delay assigning new
    // homes until we know whether the rename succeeded and its exact suffix.
    pub(super) fn begin_rename(&mut self, source: &Path) {
        self.rename = Some(Rename::Pending(identity_units(source.as_os_str().encode_wide())));
    }

    pub(super) fn finish_rename(&mut self, target: Option<&Path>) -> bool {
        let Some(Rename::Pending(from)) = self.rename else { return false };
        self.rename = target.map(|p| Rename::Applied { from, to: identity_units(p.as_os_str().encode_wide()) });
        self.transfer_home();
        true
    }

    fn transfer_home(&mut self) {
        if let Some(Rename::Applied { from, to }) = self.rename
            && from != to && let Some(home) = self.homes.remove(&from) {
            self.homes.insert(to, home);
            self.save();
        }
    }

    pub(super) fn take_error(&mut self) -> bool {
        if let Some(worker) = &self.worker {
            std::mem::take(&mut worker.queue.lock().unwrap().error)
        } else {
            std::mem::take(&mut self.edited)
        }
    }

    pub(super) fn save(&mut self) {
        self.edited = true;
        if let Some(worker) = &self.worker {
            let save = Snapshot { prefs: self.prefs, homes: self.homes.clone() };
            worker.queue.lock().unwrap().pending = Some(save);
            let _ = worker.wake.try_send(());
        }
    }

    fn place(&self, slots: &[Slot], index: usize) -> Place {
        let s = slots[index % slots.len()];
        let monitor = self.monitors.get(&s.monitor).copied().unwrap_or(s.monitor);
        Place { monitor, col: s.col, row: s.row, page: index / slots.len() }
    }

    fn cells(&self, slots: &[Slot]) -> HashMap<Place, usize> {
        (0..slots.len()).map(|i| (self.place(slots, i), i)).collect()
    }

    fn reclaim(&mut self, entries: &[Entry]) {
        let present: HashSet<_> = entries.iter().map(|e| e.layout_id).filter(|id| self.homes.contains_key(id)).collect();
        self.homes.retain(|id, _| present.contains(id));
    }

    pub(super) fn arrange(&mut self, entries: &[Entry], slots: &[Slot]) -> Vec<Option<usize>> {
        if !self.prefs.visible || slots.is_empty() || entries.is_empty() { return vec![]; }
        if self.prefs.auto { return (0..entries.len()).map(Some).collect(); }
        let cells = self.cells(slots);
        let pages = entries.len().div_ceil(slots.len());
        let mut map = vec![None; pages * slots.len()];
        let mut loose = Vec::new();
        let mut old_name_visible = false;
        for (i, entry) in entries.iter().enumerate() {
            let id = entry.layout_id;
            if let Some(Rename::Applied { from, to }) = self.rename {
                if id == from { old_name_visible = true; }
                if id == to && !self.waiting { self.rename = None; }
            }
            if let Some(&home) = self.homes.get(&id)
                && home.page < pages
                && let Some(&offset) = cells.get(&Place { page: 0, ..home })
                && map[home.page * slots.len() + offset].is_none()
            {
                map[home.page * slots.len() + offset] = Some(i);
            } else {
                loose.push((i, id));
            }
        }
        // Fill the primary display first. Only brand new entries acquire a
        // home here. Disconnected displays and cropped rows keep theirs.
        let mut changed = false;
        let assign = !self.waiting && match self.rename {
            Some(Rename::Pending(_)) => false,
            Some(Rename::Applied { .. }) => !old_name_visible, // ignore a scan queued before the rename
            None => true,
        };
        let mut can_reclaim = !self.homes.is_empty();
        let free = map.iter_mut().enumerate().filter(|(_, v)| v.is_none());
        for ((slot, target), (i, id)) in free.zip(loose) {
            *target = Some(i);
            if !assign { continue; }
            if self.homes.len() == LIMIT && can_reclaim && !self.homes.contains_key(&id) {
                self.reclaim(entries);
                can_reclaim = false;
            }
            if self.homes.len() < LIMIT {
                let home = self.place(slots, slot);
                if home.encodable() && let std::collections::hash_map::Entry::Vacant(v) = self.homes.entry(id) {
                    v.insert(home);
                    changed = true;
                }
            }
        }
        if changed { self.save(); }
        while map.last() == Some(&None) { map.pop(); }
        map
    }

    // The anchor lands exactly under the pointer. Translate the remaining
    // selection in grid units, including across monitors with different DPI.
    pub(super) fn move_icons(&mut self, entries: &[Entry], slots: &[Slot], map: &[Option<usize>],
        selected: &[usize], from: usize, to: usize) -> bool {
        if self.waiting || matches!(self.rename, Some(Rename::Pending(_))) || self.prefs.auto || !self.prefs.visible || slots.is_empty() || from == to
            || selected.len() > LIMIT || !selected.contains(&from)
            || from / slots.len() != to / slots.len() { return false; }
        let mut group = selected.to_vec();
        group.sort_unstable();
        group.dedup();
        let entry = |at: usize| map.get(at).copied().flatten().and_then(|i| entries.get(i));
        let first = from / slots.len() * slots.len();
        if group.iter().any(|&i| i / slots.len() != from / slots.len() || entry(i).is_none()) { return false; }
        let src = slots[from - first];
        let dst = slots[to - first];
        let cells = self.cells(slots);
        let mut targets = HashSet::from([to]);
        let mut moves = vec![(from, to)];
        let mut outside = Vec::new();
        for &i in &group {
            if i == from { continue; }
            let s = slots[i - first];
            if s.monitor == src.monitor
                && let Some(col) = (dst.col + s.col).checked_sub(src.col)
                && let Some(row) = (dst.row + s.row).checked_sub(src.row)
                && let Some(&offset) = cells.get(&Place { col, row, ..self.place(slots, to - first) })
                && targets.insert(first + offset)
            {
                moves.push((i, first + offset));
            } else {
                outside.push(i);
            }
        }
        if !outside.is_empty() {
            let mut room: Vec<_> = (first..first + slots.len()).filter(|i| !targets.contains(i)).collect();
            room.sort_by_key(|&i| {
                let s = slots[i - first];
                (s.monitor != dst.monitor, s.col.abs_diff(dst.col) + s.row.abs_diff(dst.row), i)
            });
            for (i, slot) in outside.into_iter().zip(room) {
                targets.insert(slot);
                moves.push((i, slot));
            }
        }
        // Swap displaced icons into vacated cells. Icons merely borrowing a
        // slot while their screen is absent remain eligible for restoration.
        let mut vacated = group.iter().copied().filter(|i| !targets.contains(i));
        let mut changes = Homes::new();
        for (old, new) in moves {
            let id = entry(old).unwrap().layout_id;
            changes.insert(id, self.place(slots, new));
            if group.binary_search(&new).is_err() && let Some(other) = entry(new) {
                let key = other.layout_id;
                if self.homes.get(&key).is_none_or(|h| *h == self.place(slots, new))
                    && let Some(empty) = vacated.next() {
                    changes.insert(key, self.place(slots, empty));
                }
            }
        }
        if changes.len() > LIMIT || changes.values().any(|place| !place.encodable()) { return false; }
        let reserved: HashSet<_> = changes.values().copied().collect();
        self.homes.retain(|id, place| !changes.contains_key(id) && !reserved.contains(place));
        if self.homes.len() + changes.len() > LIMIT {
            self.reclaim(entries);
            let mut room = LIMIT - changes.len();
            self.homes.retain(|_, _| { let keep = room > 0; room = room.saturating_sub(1); keep });
        }
        self.homes.extend(changes);
        self.save();
        true
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            drop(worker.wake);
            if self.edited { let _ = worker.stopped.recv_timeout(Duration::from_millis(750)); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(n: usize) -> Vec<Entry> {
        (0..n).map(|i| Entry::new(
            format!(r"C:\Desktop\{i}").encode_utf16().chain([0]).collect(),
            vec![65, 0], false, false, 0,
        )).collect()
    }

    fn grid(monitor: u64, cols: usize, rows: usize) -> Vec<Slot> {
        (0..cols * rows).map(|i| Slot {
            monitor, col: i / rows, row: i % rows, rows, dpi: 96, size: 1, rect: Default::default(),
        }).collect()
    }

    fn all_once(map: &[Option<usize>], count: usize) {
        let mut actual = map.iter().copied().flatten().collect::<Vec<_>>();
        actual.sort_unstable();
        assert_eq!(actual, (0..count).collect::<Vec<_>>());
    }

    #[test]
    fn group_moves_keep_spacing_and_swap_only_occupied_targets() {
        let mut l = Layout::default();
        let files = files(5);
        let slots = grid(1, 3, 3);
        let map = l.arrange(&files, &slots);
        assert!(l.move_icons(&files, &slots, &map, &[2, 0, 2], 0, 3));
        let map = l.arrange(&files, &slots);
        assert_eq!(map, [Some(3), Some(1), None, Some(0), Some(4), Some(2)]);
        assert!(l.move_icons(&files, &slots, &map, &[3, 5], 3, 8));
        let map = l.arrange(&files, &slots);
        assert_eq!(map[8], Some(0));
        all_once(&map, files.len());
    }

    #[test]
    fn rename_preserves_a_manual_home_in_either_notification_order() {
        let mut slots = grid(1, 2, 2);
        slots.extend(grid(2, 2, 2));
        let original = files(2);
        let mut updated = files(2);
        let target = Path::new(r"C:\Desktop\工具.lnk");
        updated[0] = Entry::new(target.as_os_str().encode_wide().chain([0]).collect(), vec![65, 0], false, false, 0);
        let old = identity(&original[0].path);
        let new = identity(&updated[0].path);
        for watcher_first in [true, false] {
            let mut l = Layout::default();
            let map = l.arrange(&original, &slots);
            assert!(l.move_icons(&original, &slots, &map, &[0], 0, 7));
            let home = l.homes[&old];
            l.begin_rename(Path::new(r"C:\Desktop\0"));
            if watcher_first {
                l.arrange(&updated, &slots);
                assert!(!l.homes.contains_key(&new));
            }
            assert!(l.finish_rename(Some(target)));
            if !watcher_first { l.arrange(&original, &slots); }
            assert_eq!(l.arrange(&updated, &slots)[7], Some(0));
            assert_eq!(l.homes[&new], home);
            assert!(!l.homes.contains_key(&old));
            assert_eq!(l.homes.len(), 2);
        }
    }

    #[test]
    fn rejected_rename_keeps_the_source_and_allows_new_homes() {
        let mut l = Layout::default();
        let slots = grid(1, 2, 2);
        let entries = files(2);
        l.arrange(&entries[..1], &slots);
        let id = identity(&entries[0].path);
        let home = l.homes[&id];
        l.begin_rename(Path::new(r"C:\Desktop\0"));
        assert!(l.finish_rename(None));
        assert!(!l.finish_rename(Some(Path::new(r"C:\Desktop\1"))));
        l.arrange(&entries, &slots);
        assert_eq!(l.homes[&id], home);
        assert_eq!(l.homes.len(), 2);
    }

    #[test]
    fn full_layout_reclaims_absent_files_but_keeps_disconnected_display_homes() {
        let mut l = Layout::default();
        let mut slots = grid(1, 2, 2);
        slots.extend(grid(2, 2, 2));
        let entries = files(LIMIT + 1);
        l.arrange(&entries[..LIMIT], &slots);
        let borrowed = identity(&entries[4].path);
        let saved = l.homes[&borrowed];
        assert_eq!(saved.monitor, 2);
        all_once(&l.arrange(&entries[1..], &slots[..4]), LIMIT);
        assert_eq!(l.homes.len(), LIMIT);
        assert_eq!(l.homes[&borrowed], saved);
        assert!(!l.homes.contains_key(&identity(&entries[0].path)));
        assert!(l.homes.contains_key(&identity(&entries[LIMIT].path)));
    }

    #[test]
    fn reconnect_uses_device_identity_even_after_renumbering_and_resizing() {
        let mut l = Layout::default();
        l.monitors = HashMap::from([(1, 101), (2, 102)]);
        let files = files(3);
        let primary = grid(1, 2, 2);
        let mut both = primary.clone();
        both.extend(grid(2, 2, 2));
        let map = l.arrange(&files, &both);
        assert!(l.move_icons(&files, &both, &map, &[0, 1], 0, 6));
        let homes = l.homes.clone();
        let borrowed = l.arrange(&files, &primary);
        all_once(&borrowed, 3);
        assert_eq!(l.homes, homes);
        l.monitors = HashMap::from([(1, 101), (4, 102)]);
        let mut reconnected = primary;
        reconnected.extend(grid(4, 2, 3));
        let map = l.arrange(&files, &reconnected);
        assert_eq!(&map[7..], &[Some(0), Some(1)]);
        assert_eq!(l.homes, homes);
    }

    #[test]
    fn auto_and_hide_do_not_destroy_manual_positions_or_reorder_identically_named_entries() {
        let mut l = Layout::default();
        let mut files = files(3);
        let slots = grid(1, 3, 2);
        let map = l.arrange(&files, &slots);
        assert!(l.move_icons(&files, &slots, &map, &[1], 1, 5));
        let homes = l.homes.clone();
        l.prefs.visible = false;
        assert!(l.arrange(&files, &slots).is_empty());
        l.prefs.visible = true;
        l.prefs.auto = true;
        assert_eq!(l.arrange(&files, &slots), [Some(0), Some(1), Some(2)]);
        assert!(!l.move_icons(&files, &slots, &map, &[0], 0, 1));
        l.prefs.auto = false;
        files.swap(0, 1);
        assert_eq!(l.arrange(&files, &slots)[5], Some(0));
        assert_eq!(l.homes, homes);
    }

    #[test]
    fn overflow_page_indices_are_global_and_stale_drags_are_rejected() {
        let mut l = Layout::default();
        let files = files(6);
        let slots = grid(1, 2, 2);
        let map = l.arrange(&files, &slots);
        for (from, to) in [(0, 4), (6, 5), (3, usize::MAX), (0, 0)] {
            assert!(!l.move_icons(&files, &slots, &map, &[from], from, to));
        }
        assert!(l.move_icons(&files, &slots, &map, &[4, 5], 4, 6));
        let map = l.arrange(&files, &slots);
        assert_eq!(&map[4..], &[None, None, Some(4), Some(5)]);
        all_once(&map, files.len());
        all_once(&l.arrange(&files[..3], &slots), 3);
        assert!(l.arrange(&files, &[]).is_empty());
    }

    #[test]
    fn early_edits_preserve_the_disk_layout_even_before_the_first_refresh() {
        let saved = Snapshot {
            prefs: Preferences { visible: false, system: [false, true, false], ..Default::default() },
            homes: HashMap::from([(11, Place { monitor: 7, col: 2, row: 3, page: 0 })]),
        };
        let mut q = Queue::default();
        let mut early = Snapshot::default();
        early.prefs.size = 2;
        early.prefs.system[0] = true;
        q.pending = Some(early);
        q.merge_startup(Some(&saved));
        let result = q.pending.unwrap();
        assert_eq!(result.homes, saved.homes);
        assert_eq!(result.prefs.system, [true, true, false]);
        assert!(!result.prefs.visible);
        assert_eq!(result.prefs.size, 2);
    }

    #[test]
    fn bounded_file_preserves_preferences_and_rejects_partial_or_foreign_layouts() {
        let mut l = Layout::default();
        let files = files(LIMIT + 4);
        all_once(&l.arrange(&files, &grid(1, 2, 2)), files.len());
        assert_eq!(l.homes.len(), LIMIT);
        let prefs = Preferences { size: 2, visible: false, auto: true, system: [true, false, true] };
        let s = Snapshot { prefs, homes: l.homes.clone() };
        assert_eq!(Snapshot::parse(&s.encode()), Some(s));
        assert_eq!(monitor_id(&[77, 0, 55]), monitor_id(&[77]));
        assert_ne!(identity(&[0xd800, 0]), identity(&[0xd801, 0]));
        for bad in ["NBD2 3 1 0", "NBD1 3 3 1", "NBD1 0 0 4097", "NBD1 2 0 1\n1 1 3 4",
            "NBD1 3 1 1\n1 2 0 0 999999", "NBD1 2 0 2\n1 1 0 0 0\n1 1 0 2 0"] {
            assert_eq!(Snapshot::parse(bad), None);
        }
        assert!(Snapshot::parse(&" ".repeat(MAX_BYTES + 1)).is_none());
    }
}
