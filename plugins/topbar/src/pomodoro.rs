//! Simplified Pomodoro timer engine (25m Focus / 5m Break) with daily count persistence.

use std::{io, path::Path, time::{Duration, Instant}};
use winrust_common::style::{read_or_missing, write_atomic_bytes};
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
    paused: bool,
    pub(crate) count_error: bool,
    pub(crate) linked_todo: Option<u64>,
    pub(crate) completed_today: u32,
}

impl PomoSnapshot {
    /// True while counting down or paused mid-session (controls taskbar pill visibility).
    pub(crate) fn active(&self) -> bool {
        self.running || self.paused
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

type Date = (i32, i32, i32);

/// The display may share an existing one-second cadence, completion cannot.
#[derive(Clone, Copy)]
pub(crate) struct Countdown {
    pub display_ms: u32,
    pub finish_ms: u32,
}

struct PomoState {
    mode: PomoMode,
    remaining: Duration,
    deadline: Option<Instant>,
    linked_todo: Option<u64>,
    day: Date,
    completed_today: u32,
    loaded: bool,
    dirty: bool,
    retry_at: Option<Instant>,
}

impl PomoState {
    const fn new() -> Self {
        Self {
            mode: PomoMode::Focus,
            remaining: Duration::from_secs(FOCUS_SECS as u64),
            deadline: None,
            linked_todo: None,
            day: (0, 0, 0),
            completed_today: 0,
            loaded: false,
            dirty: false,
            retry_at: None,
        }
    }

    fn reset(&mut self) {
        self.deadline = None;
        self.remaining = Duration::from_secs(self.mode.total_secs() as u64);
    }

    fn toggle(&mut self, now: Instant) {
        if let Some(end) = self.deadline {
            // An expired session still needs its single completion event from tick().
            if now < end {
                self.remaining = end - now;
                self.deadline = None;
            }
        } else {
            self.deadline = Some(now + self.remaining);
        }
    }

    fn left(&self, now: Instant) -> Duration {
        self.deadline.map_or(self.remaining, |end| end.saturating_duration_since(now))
    }

    fn countdown(&self, now: Instant) -> Option<Countdown> {
        self.deadline?;
        let left = self.left(now);
        let finish_ms = left.as_nanos().div_ceil(1_000_000).max(1) as u32;
        let display_ms = if seconds(left) != seconds(self.remaining) { 1 } else { (finish_ms - 1) % 1000 + 1 };
        Some(Countdown { display_ms, finish_ms })
    }

    fn snapshot(&self, now: Instant) -> PomoSnapshot {
        let total = self.mode.total_secs();
        PomoSnapshot {
            mode: self.mode,
            remaining: seconds(self.left(now)),
            total,
            running: self.deadline.is_some(),
            paused: self.deadline.is_none() && self.remaining < Duration::from_secs(total as u64),
            count_error: self.retry_at.is_some(),
            linked_todo: self.linked_todo,
            completed_today: self.completed_today,
        }
    }

    fn sync_day(&mut self, today: Date) {
        if self.day != today {
            self.day = today;
            self.completed_today = 0;
            self.dirty = false;
            self.loaded = false;
            self.retry_at = None;
        }
    }

    // During a read failure completed_today contains only this session's increments.
    // Merge them exactly once after recovery before attempting any replacement.
    fn sync_count(&mut self, path: &Path) -> io::Result<()> {
        if !self.loaded {
            let raw = read_or_missing(path)?;
            if !raw.is_empty() {
                let (day, count) = decode_count(&raw).ok_or(io::ErrorKind::InvalidData)?;
                if self.day == day {
                    self.completed_today = self.completed_today.saturating_add(count);
                }
            }
            self.loaded = true;
        }
        if self.dirty {
            let (y, m, d) = self.day;
            let text = format!("{y:04}-{m:02}-{d:02} {}\n", self.completed_today);
            write_atomic_bytes(path, text.as_bytes())?;
            self.dirty = false;
        }
        Ok(())
    }

    fn refresh(&mut self, now: Instant, today: Date) {
        let prev = (self.day, self.completed_today, self.retry_at.is_some());
        self.sync_day(today);
        if (!self.loaded || self.dirty) && self.retry_at.is_none_or(|at| now >= at) {
            self.retry_at = self.sync_count(&store_path()).err().map(|_| now + Duration::from_secs(60));
        }
        if prev != (self.day, self.completed_today, self.retry_at.is_some()) {
            bump();
        }
    }

    fn tick(&mut self, now: Instant) -> Option<PomoFinished> {
        let end = self.deadline?;
        self.remaining = end.saturating_duration_since(now);
        if !self.remaining.is_zero() {
            return None;
        }
        let was_focus = self.mode == PomoMode::Focus;
        if was_focus {
            self.completed_today = self.completed_today.saturating_add(1);
            self.dirty = true;
        }
        let finished = PomoFinished {
            was_focus,
            completed_today: self.completed_today,
            linked_todo: self.linked_todo,
        };
        self.mode = if was_focus { PomoMode::Break } else { PomoMode::Focus };
        self.reset();
        Some(finished)
    }
}

fn seconds(duration: Duration) -> u32 {
    duration.as_secs() as u32 + u32::from(duration.subsec_nanos() != 0)
}

static STATE: Mutex<PomoState> = Mutex::new(PomoState::new());
static GEN: AtomicU64 = AtomicU64::new(0);

fn store_path() -> std::path::PathBuf {
    crate::appdata_file("topbar-pomo.txt")
}

fn decode_count(raw: &str) -> Option<(Date, u32)> {
    let mut parts = raw.split_whitespace();
    let date = crate::todo::parse_ymd(parts.next()?)?;
    let count = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((date, count))
}

fn bump() {
    GEN.fetch_add(1, Relaxed);
}

pub(crate) fn generation() -> u64 {
    GEN.load(Relaxed)
}

pub(crate) fn snapshot() -> PomoSnapshot {
    let mut s = STATE.lock().unwrap();
    let time = unsafe { crate::display_now() };
    let today = (time.wYear as i32, time.wMonth as i32, time.wDay as i32);
    s.refresh(Instant::now(), today);
    s.snapshot(Instant::now())
}

pub(crate) fn next_tick_ms() -> Option<u32> {
    countdown().map(|c| c.display_ms)
}

pub(crate) fn countdown() -> Option<Countdown> {
    STATE.lock().unwrap().countdown(Instant::now())
}

fn change(f: impl FnOnce(&mut PomoState)) {
    {
        let mut s = STATE.lock().unwrap();
        f(&mut s);
        bump();
    }
    crate::bar_timer::wake();
}

pub(crate) fn toggle_run() {
    change(|s| s.toggle(Instant::now()));
}

pub(crate) fn reset() {
    change(PomoState::reset);
}

pub(crate) fn set_mode(mode: PomoMode) {
    change(|s| {
        s.mode = mode;
        s.reset();
    });
}

pub(crate) fn toggle_link_todo(id: u64) {
    let mut s = STATE.lock().unwrap();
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

pub(crate) fn tick(today: Date) -> Option<PomoFinished> {
    let mut s = STATE.lock().unwrap();
    let now = Instant::now();
    s.refresh(now, today);
    let prev = seconds(s.remaining);
    let result = s.tick(now);
    if result.is_some() || prev != seconds(s.remaining) {
        bump();
    }
    if result.is_some() && s.dirty {
        s.refresh(now, today);
    }
    result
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

    #[test]
    fn delayed_tick_finishes_once_and_never_charges_extra_sessions() {
        let mut s = PomoState::new();
        s.linked_todo = Some(42);
        let start = Instant::now();
        s.toggle(start);
        assert_eq!(s.countdown(start).map(|c| c.display_ms), Some(1000));
        let late = start + Duration::from_millis(1_435_250);
        assert!(s.tick(late).is_none());
        assert!(s.tick(late).is_none());
        let snap = s.snapshot(late);
        assert!(snap.active() && snap.running);
        assert_eq!(snap.mmss(), "01:05");
        assert!(snap.progress() > 0.9);
        let timer = s.countdown(late).unwrap();
        assert_eq!(timer.display_ms, 750);
        assert_eq!(timer.finish_ms, 64_750);

        let wake = start + Duration::from_secs(6000);
        assert_eq!(s.countdown(wake).map(|c| c.display_ms), Some(1));
        s.toggle(wake);
        let done = s.tick(wake).unwrap();
        assert!(done.was_focus);
        assert_eq!(done.completed_today, 1);
        assert_eq!(done.linked_todo, Some(42));
        assert!(!s.snapshot(wake).active());
        assert_eq!(s.mode, PomoMode::Break);
        assert_eq!(s.snapshot(wake).mmss(), "05:00");
        assert!(s.tick(wake).is_none());
        assert_eq!(s.countdown(wake).map(|c| c.display_ms), None);
    }

    #[test]
    fn pause_and_resume_keep_fractional_seconds() {
        let mut s = PomoState::new();
        let start = Instant::now();
        assert_eq!(s.snapshot(start).mmss(), "25:00");
        assert!(!s.snapshot(start).active());
        s.toggle(start);
        s.toggle(start + Duration::from_millis(250));
        let later = start + Duration::from_secs(900);
        assert_eq!(s.countdown(later).map(|c| c.display_ms), None);
        assert!(s.snapshot(later).active());
        s.toggle(later);
        assert_eq!(s.countdown(later).map(|c| c.display_ms), Some(750));
        assert!(s.tick(later + Duration::from_millis(1_499_749)).is_none());
        assert!(s.tick(later + Duration::from_millis(1_499_750)).is_some());
    }

    #[test]
    fn day_rollover_resets_completed_count() {
        let mut s = PomoState::new();
        s.completed_today = 5;
        s.loaded = true;
        s.dirty = true;
        s.retry_at = Some(Instant::now());
        s.sync_day((2026, 12, 29));
        assert_eq!(s.completed_today, 0);
        assert!(!s.loaded && !s.dirty && s.retry_at.is_none());
        assert_eq!(s.day, (2026, 12, 29));
    }

    #[test]
    fn unreadable_count_is_never_replaced_and_recovery_merges_once() {
        let dir = crate::todo::tests::scratch("pomo");
        let path = dir.join("count");
        std::fs::write(&path, b"\xff").unwrap();
        let mut s = PomoState::new();
        s.sync_day((2026, 12, 29));
        assert!(s.sync_count(&path).is_err());
        let start = Instant::now();
        s.toggle(start);
        s.tick(start + Duration::from_secs(1500)).unwrap();
        assert!(s.sync_count(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"\xff");
        std::fs::write(&path, "2026-12-29 7\n").unwrap();
        s.sync_count(&path).unwrap();
        s.sync_count(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "2026-12-29 8\n");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
