//! Thread-safe persistent store for Sticky Notes (`%APPDATA%\WinRust\sticky-notes.txt`).
//! Automatically migrates legacy `topbar-note.txt` text once on first load.

use super::{StickyNote, default_color_index, format_updated_now, preset, toggle_checklist_mode, parse_checklist, serialize_checklist};
use std::{
    io,
    sync::{Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};
use winrust_common::style::{COLOR_PRESETS, preset_index};
#[cfg(not(test))]
use winrust_common::style::{read_or_missing, write_atomic_bytes};

pub(crate) const DEFAULT_W: i32 = 264;
pub(crate) const DEFAULT_H: i32 = 204;
const MAX_TITLE_CHARS: usize = 80;
pub(super) const MAX_CONTENT_CHARS: usize = 4000;
const UNDO_TTL: Duration = Duration::from_secs(8);

struct UndoItem {
    note: StickyNote,
    index: usize,
    at: Instant,
}

enum InitialNotes {
    Saved(Vec<StickyNote>, u64, bool),
    Legacy(StickyNote),
    Empty,
}

// File reads, decoding and the style lookup all happen off the store lock.
fn read_initial(
    primary: io::Result<String>,
    legacy: impl FnOnce() -> io::Result<String>,
    color: impl FnOnce() -> u8,
) -> io::Result<InitialNotes> {
    let raw = primary?;
    if !raw.trim().is_empty() {
        let (notes, next_id, visible) = decode(&raw);
        return Ok(InitialNotes::Saved(notes, next_id, visible));
    }
    let old = legacy()?;
    if old.trim().is_empty() { return Ok(InitialNotes::Empty); }
    Ok(InitialNotes::Legacy(migrate_legacy(&old, color())))
}

struct NotesState {
    loaded: bool,
    preview: bool,
    notes: Vec<StickyNote>,
    next_id: u64,
    desktop_visible: bool,
    revision: u64,
    saved: u64,
    worker: bool,
    failed: bool,
    due: Option<Instant>,
    undo: Option<UndoItem>,
}

impl NotesState {
    fn new() -> Self {
        Self {
            loaded: cfg!(test),
            preview: false,
            notes: Vec::new(),
            next_id: 1,
            desktop_visible: true,
            revision: 0,
            saved: 0,
            worker: false,
            failed: false,
            due: None,
            undo: None,
        }
    }

    fn preview() -> Self {
        Self { loaded: true, preview: true, ..Self::new() }
    }

    fn finish_load(&mut self, initial: io::Result<InitialNotes>) {
        match initial {
            Ok(InitialNotes::Saved(notes, next_id, visible)) => {
                self.notes = notes;
                self.next_id = next_id;
                self.desktop_visible = visible;
            }
            Ok(InitialNotes::Legacy(note)) => {
                self.notes.push(note);
                self.next_id = 2;
                self.mark_dirty();
            }
            Ok(InitialNotes::Empty) => {}
            Err(_) => {
                self.failed = true;
                return;
            }
        }
        self.failed = false;
        self.loaded = true;
    }

    fn can_edit(&self, stopping: bool) -> bool { self.loaded && !stopping }

    fn apply<R: Default>(&mut self, stopping: bool, f: impl FnOnce(&mut Self) -> (bool, R)) -> (bool, R) {
        if !self.can_edit(stopping) { return (false, R::default()); }
        let (changed, out) = f(self);
        if changed && !self.preview { self.mark_dirty(); }
        (changed, out)
    }

    fn status(&self) -> Option<&'static str> {
        if self.failed && !self.loaded {
            Some(t!("Ошибка чтения · повторить", "Load failed · retry", zh: "读取失败，点击重试"))
        } else if self.failed {
            Some(t!("Ошибка сохранения · повторить", "Save failed · retry", zh: "保存失败，点击重试"))
        } else if !self.loaded {
            Some(t!("Загрузка…", "Loading…", zh: "正在读取…"))
        } else {
            None
        }
    }

    fn set_failed(&mut self, failed: bool) {
        if self.failed == failed { return; }
        self.failed = failed;
        #[cfg(not(test))]
        notify_bar(crate::NOTES_STATUS);
    }

    fn begin_retry(&mut self) -> bool {
        if !self.failed { return false; }
        self.set_failed(false);
        self.due = None;
        true
    }

    fn mark_dirty(&mut self) {
        self.revision += 1;
        self.set_failed(false);
        self.due = Some(Instant::now() + Duration::from_millis(250));
    }

    fn finish(&mut self, revision: u64, ok: bool) {
        if ok { self.saved = revision; }
        self.set_failed(!ok && self.revision == revision);
    }

    fn undo_remaining(&mut self) -> Option<Duration> {
        let left = UNDO_TTL.saturating_sub(self.undo.as_ref()?.at.elapsed());
        if !left.is_zero() { return Some(left); }
        self.undo = None;
        None
    }

    fn delete(&mut self, id: u64) -> (bool, bool) {
        let Some(idx) = self.notes.iter().position(|n| n.id == id) else { return (false, false); };
        let removed = self.notes.remove(idx);
        self.undo = Some(UndoItem { note: removed, index: idx, at: Instant::now() });
        (true, true)
    }

    fn undo_delete(&mut self) -> (bool, Option<u64>) {
        if self.undo_remaining().is_none() { return (false, None); }
        let Some(item) = self.undo.take() else { return (false, None); };
        let id = item.note.id;
        let idx = item.index.min(self.notes.len());
        self.notes.insert(idx, item.note);
        (true, Some(id))
    }

    fn set_bounds(&mut self, id: u64, x: i32, y: i32, w: i32, h: i32) -> (bool, ()) {
        let Some(n) = self.notes.iter_mut().find(|n| n.id == id) else { return (false, ()); };
        if (n.x, n.y, n.w, n.h) == (x, y, w, h) { return (false, ()); }
        n.x = x; n.y = y; n.w = w; n.h = h;
        (true, ())
    }
}

static STORE: LazyLock<Mutex<NotesState>> = LazyLock::new(|| Mutex::new(NotesState::new()));
static WAKE: Condvar = Condvar::new();

fn lock() -> std::sync::MutexGuard<'static, NotesState> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(not(test))]
fn notify_bar(message: u32) {
    let bar = crate::BAR.load(std::sync::atomic::Ordering::Relaxed) as windows_sys::Win32::Foundation::HWND;
    if !bar.is_null() {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(bar, message, 0, 0) };
    }
}

pub(crate) fn preload() {
    let mut s = lock();
    if !s.loaded && !s.worker && !s.failed {
        schedule(&mut s);
    }
}

/// A standalone preview has no bar to receive async notifications and must
/// never replace the running bar's notes file with its own copy.
pub(crate) fn init_preview() { *lock() = NotesState::preview(); }

pub(crate) fn status() -> Option<&'static str> { lock().status() }

pub(crate) fn failed() -> bool { lock().failed }

pub(crate) fn can_edit() -> bool { lock().can_edit(crate::bar_proc::stopping()) }

pub(crate) fn list() -> Vec<StickyNote> { lock().notes.clone() }

pub(crate) fn get(id: u64) -> Option<StickyNote> {
    lock().notes.iter().find(|n| n.id == id).cloned()
}

pub(crate) fn pinned_count() -> usize {
    lock().notes.iter().filter(|n| n.pinned).count()
}

pub(crate) fn desktop_visible() -> bool { lock().desktop_visible }

pub(crate) fn undo_remaining() -> Option<Duration> { lock().undo_remaining() }

fn mutate<R: Default>(f: impl FnOnce(&mut NotesState) -> (bool, R)) -> R {
    mutate_inner(true, f)
}

fn mutate_inner<R: Default>(sync_desktop: bool, f: impl FnOnce(&mut NotesState) -> (bool, R)) -> R {
    let (changed, out) = {
        let mut s = lock();
        let (changed, out) = s.apply(crate::bar_proc::stopping(), f);
        if changed && !s.preview { schedule(&mut s); }
        (changed, out)
    };
    if changed && sync_desktop {
        #[cfg(not(test))]
        unsafe { super::desktop::sync(); }
    }
    out
}

pub(crate) fn create(pinned: bool) -> Option<StickyNote> {
    mutate(|s| {
        let id = s.next_id;
        s.next_id = s.next_id.saturating_add(1).max(id + 1);
        let note = StickyNote {
            id,
            title: String::new(),
            content: String::new(),
            color: default_color_index(),
            pinned,
            always_on_top: pinned,
            folded: false,
            x: 0,
            y: 0,
            w: DEFAULT_W,
            h: DEFAULT_H,
            updated_at: format_updated_now(),
        };
        if pinned { s.desktop_visible = true; }
        s.notes.insert(0, note.clone());
        (true, Some(note))
    })
}

// Checklist prefixes and inserts before later rows can grow the serialized
// text. Reject the whole edit instead of trimming text from the last row.
fn replace_text(n: &mut StickyNote, title: Option<&str>, content: &str) -> (bool, bool) {
    if content.chars().nth(MAX_CONTENT_CHARS).is_some() { return (false, false); }
    if title.is_some_and(|t| t.chars().nth(MAX_TITLE_CHARS).is_some()) { return (false, false); }
    if n.content == content && title.is_none_or(|t| t == n.title) {
        return (false, true);
    }
    if let Some(title) = title { title.clone_into(&mut n.title); }
    content.clone_into(&mut n.content);
    n.updated_at = format_updated_now();
    (true, true)
}

pub(crate) fn update_text(id: u64, title: &str, content: &str) -> bool {
    mutate(|s| {
        let Some(n) = s.notes.iter_mut().find(|n| n.id == id) else { return (false, false); };
        replace_text(n, Some(title), content)
    })
}

pub(crate) fn set_color(id: u64, color: u8) {
    let c = (color as usize % COLOR_PRESETS.len()) as u8;
    mutate(|s| {
        let Some(n) = s.notes.iter_mut().find(|n| n.id == id) else { return (false, ()); };
        if n.color == c { return (false, ()); }
        n.color = c;
        n.updated_at = format_updated_now();
        (true, ())
    });
}

pub(crate) fn set_pinned(id: u64, pinned: bool) {
    mutate(|s| {
        let Some(n) = s.notes.iter_mut().find(|n| n.id == id) else { return (false, ()); };
        if n.pinned == pinned { return (false, ()); }
        n.pinned = pinned;
        if pinned { s.desktop_visible = true; }
        (true, ())
    });
}

pub(crate) fn set_always_on_top(id: u64, on: bool) {
    mutate(|s| {
        let Some(n) = s.notes.iter_mut().find(|n| n.id == id) else { return (false, ()); };
        if n.always_on_top == on { return (false, ()); }
        n.always_on_top = on;
        (true, ())
    });
}

pub(crate) fn set_folded(id: u64, folded: bool) {
    mutate(|s| {
        let Some(n) = s.notes.iter_mut().find(|n| n.id == id) else { return (false, ()); };
        if n.folded == folded { return (false, ()); }
        n.folded = folded;
        (true, ())
    });
}

#[allow(dead_code)]
pub(crate) fn set_bounds(id: u64, x: i32, y: i32, w: i32, h: i32) {
    set_bounds_quiet(id, x, y, w, h);
}

/// Persists desktop note bounds without triggering `desktop::sync()`.
pub(crate) fn set_bounds_quiet(id: u64, x: i32, y: i32, w: i32, h: i32) {
    mutate_inner(false, |s| s.set_bounds(id, x, y, w, h));
}

pub(crate) fn toggle_desktop_visible() -> bool {
    mutate(|s| {
        let has_pinned = s.notes.iter().any(|n| n.pinned);
        if !has_pinned && !s.notes.is_empty() {
            for n in s.notes.iter_mut().take(2) { n.pinned = true; }
            s.desktop_visible = true;
        } else {
            s.desktop_visible = !s.desktop_visible;
        }
        (true, s.desktop_visible)
    })
}

pub(crate) fn toggle_checklist(id: u64) -> bool {
    mutate(|s| {
        let Some(n) = s.notes.iter_mut().find(|n| n.id == id) else { return (false, false); };
        let content = toggle_checklist_mode(&n.content);
        replace_text(n, None, &content)
    })
}

pub(crate) fn toggle_check_item(id: u64, idx: usize) -> bool {
    mutate(|s| {
        let Some(n) = s.notes.iter_mut().find(|n| n.id == id) else { return (false, false); };
        let mut items = parse_checklist(&n.content);
        let Some(it) = items.get_mut(idx) else { return (false, false); };
        it.0 = !it.0;
        replace_text(n, None, &serialize_checklist(&items))
    })
}

pub(crate) fn delete(id: u64) -> bool {
    mutate(|s| s.delete(id))
}

pub(crate) fn undo_delete() -> Option<u64> {
    mutate(NotesState::undo_delete)
}

pub(crate) fn flush_ready() -> bool {
    let mut s = lock();
    if !s.loaded || s.saved == s.revision { return true; }
    s.due = None;
    if !s.failed { schedule(&mut s); }
    false
}

pub(crate) fn retry() {
    let mut s = lock();
    if s.begin_retry() { schedule(&mut s); }
}

fn schedule(s: &mut NotesState) {
    if s.worker { WAKE.notify_one(); return; }
    s.worker = crate::shared::spawn(flush_loop);
    if !s.worker { s.set_failed(true); }
}

fn flush_loop() {
    #[cfg(not(test))]
    let path = crate::appdata_file(r"WinRust\sticky-notes.txt");
    #[cfg(not(test))]
    let legacy_path = crate::appdata_file("topbar-note.txt");
    let mut s = lock();
    #[cfg(not(test))]
    if !s.loaded {
        drop(s);
        let loaded = read_initial(read_or_missing(&path), || read_or_missing(&legacy_path), default_color_index);
        s = lock();
        s.finish_load(loaded);
        notify_bar(crate::NOTES_READY);
    }
    while s.saved != s.revision && !s.failed {
        if let Some(due) = s.due && let Some(wait) = due.checked_duration_since(Instant::now()) {
            s = WAKE.wait_timeout(s, wait).unwrap_or_else(|e| e.into_inner()).0;
            continue;
        }
        let rev = s.revision;
        #[cfg(not(test))]
        let encoded = encode(&s.notes, s.next_id, s.desktop_visible);
        drop(s);
        #[cfg(not(test))]
        let ok = winrust_common::launch::as_user(|| {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            write_atomic_bytes(&path, encoded.as_bytes())
        }).is_some_and(|r| r.is_ok());
        #[cfg(test)]
        let ok = true;
        s = lock();
        s.finish(rev, ok);
    }
    s.worker = false;
}

fn clamp_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn migrate_legacy(old: &str, color: u8) -> StickyNote {
    StickyNote {
        id: 1,
        title: t!("Заметка", "Migrated Note", zh: "已迁移的灵感便签", tw: "已遷移的靈感便籤").into(),
        content: clamp_chars(old.trim_end(), MAX_CONTENT_CHARS),
        color,
        pinned: false,
        always_on_top: false,
        folded: false,
        x: 0,
        y: 0,
        w: DEFAULT_W,
        h: DEFAULT_H,
        updated_at: format_updated_now(),
    }
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(other) => { out.push('\\'); out.push(other); }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn encode(notes: &[StickyNote], next_id: u64, desktop_visible: bool) -> String {
    let mut out = format!("WRNOTE1\t{}\t{}\n", u8::from(desktop_visible), next_id.max(1));
    for n in notes {
        let color_id = preset(n.color).id;
        out.push_str(&format!(
            "N\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            n.id, color_id,
            u8::from(n.pinned), u8::from(n.always_on_top), u8::from(n.folded),
            n.x, n.y, n.w.max(180), n.h.max(120),
            escape(&n.updated_at), escape(&n.title), escape(&n.content),
        ));
    }
    out
}

pub(crate) fn decode(raw: &str) -> (Vec<StickyNote>, u64, bool) {
    let mut notes = Vec::new();
    let mut desktop_visible = true;
    let mut next_id = 1u64;
    for line in raw.lines() {
        let line = line.trim_start_matches('\u{FEFF}');
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.first() == Some(&"WRNOTE1") {
            if let Some(v) = parts.get(1) { desktop_visible = *v != "0"; }
            if let Some(n) = parts.get(2).and_then(|v| v.parse().ok()) { next_id = n; }
        } else if parts.first() == Some(&"N") && parts.len() >= 13 {
            let Ok(id) = parts[1].parse::<u64>() else { continue };
            let color = preset_index(parts[2]).unwrap_or(0) as u8;
            let pinned = parts[3] == "1";
            let always_on_top = parts[4] == "1";
            let folded = parts[5] == "1";
            let x = parts[6].parse().unwrap_or(0);
            let y = parts[7].parse().unwrap_or(0);
            let w = parts[8].parse().unwrap_or(DEFAULT_W).clamp(200, 640);
            let h = parts[9].parse().unwrap_or(DEFAULT_H).clamp(130, 640);
            let updated_at = unescape(parts[10]);
            let title = clamp_chars(&unescape(parts[11]), MAX_TITLE_CHARS);
            let content = clamp_chars(&unescape(parts[12]), MAX_CONTENT_CHARS);
            next_id = next_id.max(id.saturating_add(1));
            notes.push(StickyNote { id, title, content, color, pinned, always_on_top, folded, x, y, w, h, updated_at });
        }
    }
    (notes, next_id.max(1), desktop_visible)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_round_trips_all_twelve_presets_and_escapes() {
        let notes: Vec<StickyNote> = (0..COLOR_PRESETS.len()).map(|i| StickyNote {
            id: i as u64 + 1,
            title: format!("标题\\{}\t测试", i),
            content: "第一行\n第二行\\末尾\r\n- [x] 已完成".into(),
            color: i as u8,
            pinned: i % 2 == 0,
            always_on_top: i % 3 == 0,
            folded: i == 5,
            x: 100 + i as i32 * 10,
            y: 80,
            w: 280,
            h: 220,
            updated_at: "12-30 23:10".into(),
        }).collect();
        let raw = encode(&notes, 99, false);
        let (decoded, next_id, vis) = decode(&raw);
        assert!(!vis);
        assert_eq!(next_id, 99);
        assert_eq!(decoded, notes);
    }

    #[test]
    fn legacy_migration_creates_unpinned_note_preserving_text() {
        let n = migrate_legacy("周四前确认新版本发布\n补充文档", 6);
        assert_eq!(n.id, 1);
        assert_eq!(n.color, 6);
        assert!(!n.pinned);
        assert!(n.content.contains("周四前确认新版本发布"));
        assert!(!n.title.is_empty());
    }

    #[test]
    fn failed_save_keeps_latest_revision_until_retry() {
        let mut s = NotesState::new();
        s.mark_dirty();
        s.mark_dirty();
        s.finish(1, false);
        assert!(!s.failed);
        s.finish(2, false);
        assert!(s.failed && s.saved == 0);
        assert!(s.status().is_some());
        assert!(s.can_edit(false));
        assert!(s.begin_retry());
        assert!(s.status().is_none() && s.due.is_none());
        assert!(!s.begin_retry());
        s.finish(2, true);
        assert!(!s.failed && s.saved == 2);
    }

    #[test]
    fn failed_legacy_read_blocks_writes_and_retries_migration() {
        let mut s = NotesState { loaded: false, ..NotesState::new() };
        let loading = s.status().unwrap();
        s.finish_load(read_initial(Ok(String::new()), || Err(io::ErrorKind::PermissionDenied.into()), || 6));
        assert!(s.failed && !s.can_edit(false));
        assert_ne!(s.status().unwrap(), loading);
        assert!(s.notes.is_empty() && s.revision == 0);
        assert!(s.begin_retry());
        assert_eq!(s.status(), Some(loading));
        s.finish_load(read_initial(Ok(String::new()), || Ok("preserve me".into()), || 6));
        assert!(s.can_edit(false) && s.status().is_none());
        assert_eq!(s.notes[0].content, "preserve me");
        assert_eq!((s.next_id, s.revision), (2, 1));
    }

    #[test]
    fn primary_read_error_and_existing_store_both_skip_legacy() {
        let mut s = NotesState { loaded: false, ..NotesState::new() };
        s.finish_load(read_initial(Err(io::ErrorKind::InvalidData.into()), || panic!("read legacy"), || 6));
        assert!(s.failed && !s.can_edit(false));
        assert!(s.begin_retry());
        s.finish_load(read_initial(Ok(encode(&[], 4, false)), || panic!("read legacy"), || 6));
        assert!(s.can_edit(false) && !s.desktop_visible);
        assert_eq!((s.next_id, s.revision), (4, 0));
    }

    #[test]
    fn initial_load_restores_pinned_note_before_allocating_the_next_id() {
        let mut s = NotesState { loaded: false, ..NotesState::new() };
        let pinned = StickyNote { pinned: true, ..migrate_legacy("saved", 2) };
        let raw = encode(std::slice::from_ref(&pinned), 2, true);
        assert_eq!(s.apply(false, |_| (true, Some(1))), (false, None));
        s.finish_load(read_initial(Ok(raw), || panic!("read legacy"), || 0));
        assert!(s.desktop_visible && s.can_edit(false));
        assert_eq!(s.notes, [pinned]);
        assert_eq!((s.next_id, s.revision), (2, 0));
    }

    #[test]
    fn loading_and_shutdown_block_mutations_before_they_run() {
        let mut s = NotesState { loaded: false, ..NotesState::new() };
        s.notes.push(migrate_legacy("keep", 0));
        for (loaded, stopping) in [(false, false), (true, true)] {
            s.loaded = loaded;
            assert_eq!(s.apply(stopping, |s| s.delete(1)), (false, false));
            assert_eq!(s.apply(stopping, |s| {
                s.next_id += 1;
                (true, Some(s.next_id))
            }), (false, None));
            assert_eq!((s.notes.len(), s.next_id, s.revision), (1, 1, 0));
            assert!(s.undo.is_none() && s.due.is_none());
        }
    }

    #[test]
    fn preview_changes_stay_in_memory() {
        let mut s = NotesState::preview();
        assert!(s.can_edit(false));
        s.notes.push(migrate_legacy("preview", 0));
        assert_eq!(s.apply(false, |s| s.delete(1)), (true, true));
        assert!(s.notes.is_empty() && s.due.is_none() && s.saved == s.revision);
    }

    #[test]
    fn checklist_conversion_and_early_row_edits_cannot_truncate_the_tail() {
        let mut n = migrate_legacy(&"字".repeat(MAX_CONTENT_CHARS), 0);
        let original = n.clone();
        let converted = toggle_checklist_mode(&n.content);
        assert_eq!(replace_text(&mut n, None, &converted), (false, false));
        assert_eq!(n, original);

        let suffix = "\n- [x] last";
        let exact = format!("- [ ] {}{suffix}", "字".repeat(MAX_CONTENT_CHARS - 6 - suffix.len()));
        assert_eq!(replace_text(&mut n, None, &exact), (true, true));
        let original = n.clone();
        let mut items = parse_checklist(&n.content);
        items[0].1.push('新');
        assert_eq!(replace_text(&mut n, Some("changed"), &serialize_checklist(&items)), (false, false));
        assert_eq!(n, original);
    }

    #[test]
    fn quiet_bounds_change_only_marks_a_new_position_dirty_once() {
        let mut s = NotesState::new();
        s.notes.push(migrate_legacy("body", 0));
        assert!(s.apply(false, |s| s.set_bounds(1, 144, 88, 300, 240)).0);
        assert!(!s.apply(false, |s| s.set_bounds(1, 144, 88, 300, 240)).0);
        let n = &s.notes[0];
        assert_eq!((n.x, n.y, n.w, n.h), (144, 88, 300, 240));
        assert_eq!(s.revision, 1);
    }

    #[test]
    fn expired_undo_never_replaces_remaining_notes() {
        let mut s = NotesState::new();
        let keep = StickyNote { id: 2, ..migrate_legacy("keep", 1) };
        s.notes = vec![migrate_legacy("delete", 0), keep.clone()];
        assert!(s.delete(1).0);
        assert!(s.undo_remaining().is_some());
        s.undo.as_mut().unwrap().at -= UNDO_TTL;
        assert_eq!(s.undo_delete(), (false, None));
        assert!(s.undo_remaining().is_none());
        assert_eq!(s.notes, [keep]);
    }

    #[test]
    fn paste_checks_the_whole_edit_including_existing_text() {
        let mut n = migrate_legacy("keep", 0);
        let before = n.clone();
        let too_long = format!("{}{}", n.content, "a".repeat(MAX_CONTENT_CHARS - 3));
        assert_eq!(replace_text(&mut n, None, &too_long), (false, false));
        assert_eq!(replace_text(&mut n, Some(&"字".repeat(MAX_TITLE_CHARS + 1)), "new"), (false, false));
        assert_eq!(n, before);
    }

    #[test]
    fn undo_delete_restores_removed_note_at_original_index() {
        let mut s = NotesState::new();
        let a = migrate_legacy("body A", 0);
        let b = StickyNote { id: 2, ..migrate_legacy("body B", 1) };
        let c = StickyNote { id: 3, ..migrate_legacy("body C", 2) };
        s.notes = vec![a, b, c];
        let original = s.notes.clone();
        assert_eq!(s.apply(false, |s| s.delete(2)), (true, true));
        assert_eq!(s.apply(true, NotesState::undo_delete), (false, None));
        assert!(s.undo.is_some());
        assert_eq!(s.apply(false, NotesState::undo_delete), (true, Some(2)));
        assert_eq!(s.notes, original);
        assert!(s.undo.is_none());
    }
}
