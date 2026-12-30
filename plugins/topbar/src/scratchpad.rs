//! Persistent lightweight quick scratchpad ("灵感便签") for the optional Start Menu card.

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering::Relaxed},
};
#[cfg(not(test))]
use winrust_common::style::{read_or_missing, write_atomic_bytes};

const MAX_CHARS: usize = 500;

#[derive(Default)]
struct NoteStore {
    loaded: bool,
    text: String,
    revision: u64,
    saved: u64,
    worker: bool,
    failed: bool,
    due: Option<std::time::Instant>,
}

impl NoteStore {
    fn edit(&mut self, value: &str) {
        self.text = clamp_text(value);
        self.revision += 1;
        self.failed = false;
        self.due = Some(std::time::Instant::now() + std::time::Duration::from_millis(250));
    }

    fn finish(&mut self, revision: u64, ok: bool) {
        if ok { self.saved = revision; }
        self.failed = !ok && self.revision == revision;
    }
}

static STORE: std::sync::LazyLock<Mutex<NoteStore>> = std::sync::LazyLock::new(|| Mutex::new(NoteStore {
    loaded: cfg!(test), ..Default::default()
}));
static WAKE: std::sync::Condvar = std::sync::Condvar::new();
static GEN: AtomicU64 = AtomicU64::new(0);

pub(crate) fn generation() -> u64 { GEN.load(Relaxed) }

fn store() -> std::sync::MutexGuard<'static, NoteStore> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn preload() {
    let mut s = store();
    if !s.loaded && !s.worker { schedule(&mut s); }
}

pub(crate) fn text() -> String { store().text.clone() }

pub(crate) fn status() -> Option<&'static str> {
    let s = store();
    if s.failed {
        Some(t!("Ошибка · нажмите для повтора", "Failed · click to retry", zh: "读写失败，点击输入框重试"))
    } else if !s.loaded {
        Some(t!("Загрузка…", "Loading…", zh: "正在读取…"))
    } else { None }
}

pub(crate) fn set(new_text: &str) -> bool {
    if crate::bar_proc::stopping() { return false; }
    let mut s = store();
    if !s.loaded { return false; }
    s.edit(new_text);
    GEN.fetch_add(1, Relaxed);
    schedule(&mut s);
    true
}

// The close handshake polls readiness without blocking the window thread.
// A failed write remains editable and can be retried even after the flyout closes.
pub(crate) fn flush_ready() -> bool {
    let mut s = store();
    if s.saved == s.revision { return true; }
    s.due = None;
    if !s.failed { schedule(&mut s); }
    false
}

pub(crate) fn retry() {
    let mut s = store();
    if s.failed {
        s.failed = false;
        s.due = None;
        schedule(&mut s);
    }
}

fn schedule(s: &mut NoteStore) {
    if s.worker { WAKE.notify_one(); return; }
    s.worker = crate::shared::spawn(flush);
    if !s.worker { s.failed = true; GEN.fetch_add(1, Relaxed); }
}

fn flush() {
    #[cfg(not(test))]
    let path = crate::appdata_file("topbar-note.txt");
    let mut s = store();
    #[cfg(not(test))]
    if !s.loaded {
        drop(s);
        let loaded = read_or_missing(&path);
        s = store();
        match loaded {
            Ok(text) => { s.text = clamp_text(&text); s.loaded = true; }
            Err(_) => s.failed = true,
        }
        GEN.fetch_add(1, Relaxed);
    }
    while s.saved != s.revision && !s.failed {
        if let Some(due) = s.due && let Some(wait) = due.checked_duration_since(std::time::Instant::now()) {
            s = WAKE.wait_timeout(s, wait).unwrap_or_else(|e| e.into_inner()).0;
            continue;
        }
        let revision = s.revision;
        #[cfg(not(test))]
        let text = s.text.clone();
        drop(s);
        #[cfg(not(test))]
        let ok = winrust_common::launch::as_user(|| write_atomic_bytes(&path, text.as_bytes())).is_some_and(|r| r.is_ok());
        #[cfg(test)]
        let ok = true;
        s = store();
        s.finish(revision, ok);
        GEN.fetch_add(1, Relaxed);
    }
    s.worker = false;
}

fn clamp_text(s: &str) -> String {
    s.chars().take(MAX_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_save_keeps_latest_composition_and_retry_clears_dirty_state() {
        let mut draft = NoteStore::default();
        draft.edit("第一");
        draft.edit("第一段");
        draft.finish(1, false);
        assert!(!draft.failed);
        draft.finish(2, false);
        assert!(draft.failed && draft.saved == 0);
        assert_eq!(draft.text, "第一段");
        draft.finish(2, true);
        assert!(!draft.failed && draft.saved == draft.revision);
    }

    #[test]
    fn scratchpad_clamps_and_updates_generation() {
        let g0 = generation();
        assert!(set("周四前完成新主题验证"));
        assert_eq!(text(), "周四前完成新主题验证");
        assert!(generation() > g0);
        let huge = "a".repeat(MAX_CHARS + 50);
        assert_eq!(clamp_text(&huge).chars().count(), MAX_CHARS);
    }
}
