//! Simplified Pomodoro timer engine (25m Focus / 5m Break) with daily count persistence.

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering::Relaxed},
};

pub(crate) const FOCUS_SECS: u32 = 25 * 60;
pub(crate) const BREAK_SECS: u32 = 5 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PomoMode {
    Focus,
    Break,
}

impl PomoMode {
    pub(crate) fn total_secs(self) -> u32 {
        match self {
            Self::Focus => FOCUS_SECS,
            Self::Break => BREAK_SECS,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PomoSnapshot {
    pub(crate) mode: PomoMode,
    pub(crate) remaining: u32,
    pub(crate) total: u32,
    pub(crate) running: bool,
    pub(crate) linked_todo: Option<u64>,
    pub(crate) completed_today: u32,
}

impl PomoSnapshot {
    /// True while counting down or paused mid-session (controls taskbar pill visibility).
    pub(crate) fn active(&self) -> bool {
        self.running || self.remaining < self.total
    }

    pub(crate) fn mmss(&self) -> String {
        format!("{:02}:{:02}", self.remaining / 60, self.remaining % 60)
    }

    pub(crate) fn progress(&self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (1.0 - self.remaining as f32 / self.total as f32).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PomoFinished {
    pub(crate) was_focus: bool,
    pub(crate) completed_today: u32,
    pub(crate) linked_todo: Option<u64>,
}

struct PomoState {
    loaded: bool,
    mode: PomoMode,
    remaining: u32,
    running: bool,
    linked_todo: Option<u64>,
    day: (i32, i32, i32),
    completed_today: u32,
}

static STATE: Mutex<PomoState> = Mutex::new(PomoState {
    loaded: false,
    mode: PomoMode::Focus,
    remaining: FOCUS_SECS,
    running: false,
    linked_todo: None,
    day: (0, 0, 0),
    completed_today: 0,
});
static GEN: AtomicU64 = AtomicU64::new(0);

fn store_path() -> std::path::PathBuf {
    crate::appdata_file("topbar-pomo.txt")
}

fn ensure_loaded(s: &mut PomoState) {
    if s.loaded {
        return;
    }
    s.loaded = true;
    let raw = std::fs::read_to_string(store_path()).unwrap_or_default();
    if let Some((day, count)) = decode_count(&raw) {
        s.day = day;
        s.completed_today = count;
    }
}

fn persist_count(day: (i32, i32, i32), count: u32) {
    let path = store_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, format!("{:04}-{:02}-{:02} {count}\n", day.0, day.1, day.2));
}

fn decode_count(raw: &str) -> Option<((i32, i32, i32), u32)> {
    let mut parts = raw.split_whitespace();
    let date = parts.next()?;
    let count: u32 = parts.next()?.parse().ok()?;
    let mut it = date.split('-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: i32 = it.next()?.parse().ok()?;
    let d: i32 = it.next()?.parse().ok()?;
    Some(((y, m, d), count))
}

fn sync_day(s: &mut PomoState, today: (i32, i32, i32)) {
    if s.day != today {
        s.day = today;
        s.completed_today = 0;
    }
}

fn bump() {
    GEN.fetch_add(1, Relaxed);
}

fn to_snapshot(s: &PomoState) -> PomoSnapshot {
    PomoSnapshot {
        mode: s.mode,
        remaining: s.remaining,
        total: s.mode.total_secs(),
        running: s.running,
        linked_todo: s.linked_todo,
        completed_today: s.completed_today,
    }
}

fn tick_state(s: &mut PomoState, today: (i32, i32, i32)) -> Option<PomoFinished> {
    sync_day(s, today);
    if !s.running {
        return None;
    }
    if s.remaining > 1 {
        s.remaining -= 1;
        return None;
    }
    s.running = false;
    let was_focus = s.mode == PomoMode::Focus;
    if was_focus {
        s.completed_today = s.completed_today.saturating_add(1);
    }
    let finished = PomoFinished {
        was_focus,
        completed_today: s.completed_today,
        linked_todo: s.linked_todo,
    };
    s.mode = if was_focus { PomoMode::Break } else { PomoMode::Focus };
    s.remaining = s.mode.total_secs();
    Some(finished)
}

pub(crate) fn generation() -> u64 {
    GEN.load(Relaxed)
}

pub(crate) fn snapshot() -> PomoSnapshot {
    let mut s = STATE.lock().unwrap();
    ensure_loaded(&mut s);
    let now = unsafe { crate::display_now() };
    let today = (now.wYear as i32, now.wMonth as i32, now.wDay as i32);
    if s.day != (0, 0, 0) && s.day != today {
        s.day = today;
        s.completed_today = 0;
    }
    to_snapshot(&s)
}

pub(crate) fn toggle_run() {
    let mut s = STATE.lock().unwrap();
    ensure_loaded(&mut s);
    if s.remaining == 0 {
        s.remaining = s.mode.total_secs();
    }
    s.running = !s.running;
    bump();
}

pub(crate) fn reset() {
    let mut s = STATE.lock().unwrap();
    ensure_loaded(&mut s);
    s.running = false;
    s.remaining = s.mode.total_secs();
    bump();
}

pub(crate) fn set_mode(mode: PomoMode) {
    let mut s = STATE.lock().unwrap();
    ensure_loaded(&mut s);
    s.running = false;
    s.mode = mode;
    s.remaining = mode.total_secs();
    bump();
}

pub(crate) fn toggle_link_todo(id: u64) {
    let mut s = STATE.lock().unwrap();
    ensure_loaded(&mut s);
    s.linked_todo = if s.linked_todo == Some(id) { None } else { Some(id) };
    bump();
}

pub(crate) fn clear_link_if(id: u64) {
    let mut s = STATE.lock().unwrap();
    if s.linked_todo == Some(id) {
        s.linked_todo = None;
        bump();
    }
}

pub(crate) fn tick(today: (i32, i32, i32)) -> Option<PomoFinished> {
    let mut s = STATE.lock().unwrap();
    ensure_loaded(&mut s);
    let prev_running = s.running;
    let res = tick_state(&mut s, today);
    if let Some(ref f) = res {
        if f.was_focus {
            persist_count(today, f.completed_today);
        }
        bump();
    } else if prev_running {
        bump();
    }
    res
}

pub(crate) fn bar_tip() -> String {
    let snap = snapshot();
    let label = match snap.mode {
        PomoMode::Focus => t!("Фокус", "Focus", zh: "专注", tw: "專注", ja: "集中"),
        PomoMode::Break => t!("Перерыв", "Break", zh: "休息", tw: "休息", ja: "休憩"),
    };
    format!("{label} · {}", snap.mmss())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> PomoState {
        PomoState {
            loaded: true,
            mode: PomoMode::Focus,
            remaining: FOCUS_SECS,
            running: false,
            linked_todo: Some(42),
            day: (2026, 12, 28),
            completed_today: 0,
        }
    }

    #[test]
    fn tick_completes_focus_bumps_count_and_switches_to_break() {
        let mut s = fresh();
        s.running = true;
        s.remaining = 2;
        assert!(tick_state(&mut s, (2026, 12, 28)).is_none());
        assert_eq!(s.remaining, 1);

        let done = tick_state(&mut s, (2026, 12, 28)).unwrap();
        assert!(done.was_focus);
        assert_eq!(done.completed_today, 1);
        assert_eq!(done.linked_todo, Some(42));
        assert!(!s.running);
        assert_eq!(s.mode, PomoMode::Break);
        assert_eq!(s.remaining, BREAK_SECS);
    }

    #[test]
    fn day_rollover_resets_completed_count() {
        let mut s = fresh();
        s.completed_today = 5;
        assert!(tick_state(&mut s, (2026, 12, 29)).is_none());
        assert_eq!(s.completed_today, 0);
        assert_eq!(s.day, (2026, 12, 29));
    }

    #[test]
    fn snapshot_active_and_mmss_format() {
        let s = fresh();
        let snap = to_snapshot(&s);
        assert!(!snap.active());
        assert_eq!(snap.mmss(), "25:00");
        assert_eq!(snap.progress(), 0.0);

        let mut s2 = fresh();
        s2.remaining = 65;
        let snap2 = to_snapshot(&s2);
        assert!(snap2.active());
        assert_eq!(snap2.mmss(), "01:05");
        assert!(snap2.progress() > 0.9);
    }
}
