//! Persistent lightweight quick scratchpad ("灵感便签") for the optional Start Menu card.

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering::Relaxed},
};
#[cfg(not(test))]
use winrust_common::style::{read_or_missing, write_atomic_bytes};

const MAX_CHARS: usize = 500;

struct NoteStore {
    loaded: bool,
    text: String,
}

static STORE: Mutex<NoteStore> = Mutex::new(NoteStore { loaded: false, text: String::new() });
static GEN: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub(crate) fn generation() -> u64 { GEN.load(Relaxed) }

#[cfg(not(test))]
fn path() -> std::path::PathBuf {
    crate::appdata_file("topbar-note.txt")
}

pub(crate) fn text() -> String {
    let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
    if !s.loaded {
        s.loaded = true;
        #[cfg(not(test))]
        if let Ok(raw) = read_or_missing(&path()) {
            s.text = clamp_text(&raw);
        }
    }
    s.text.clone()
}

pub(crate) fn set(new_text: &str) -> bool {
    let clamped = clamp_text(new_text);
    let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
    s.loaded = true;
    #[cfg(not(test))]
    if write_atomic_bytes(&path(), clamped.as_bytes()).is_err() {
        return false;
    }
    s.text = clamped;
    GEN.fetch_add(1, Relaxed);
    true
}

fn clamp_text(s: &str) -> String {
    s.chars().take(MAX_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
