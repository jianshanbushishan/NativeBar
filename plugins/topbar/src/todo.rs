//! Persistent To-Do items with optional `HH:MM` scheduled reminders.
//! User-scoped TSV storage. A failed load must never turn into a writable empty list.

use std::{io, path::Path};
use winrust_common::style::{read_or_missing, write_atomic_bytes};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering::Relaxed},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TodoItem {
    pub(crate) id: u64,
    pub(crate) date: (i32, i32, i32),
    pub(crate) text: String,
    pub(crate) done: bool,
    pub(crate) reminder: Option<(u8, u8)>,
    pub(crate) reminded: bool,
    pub(crate) pomos: u16,
}

type Date = (i32, i32, i32);
type Moment = (Date, (u8, u8));

impl TodoItem {
    fn due(&self) -> Option<Moment> {
        self.reminder.filter(|_| !self.done && !self.reminded).map(|hm| (self.date, hm))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StoreError {
    Read,
    Write,
}

struct TodoStore {
    loaded: bool,
    error: Option<StoreError>,
    next_id: u64,
    items: Vec<TodoItem>,
    next_due: Option<Moment>,
}

impl TodoStore {
    const fn new() -> Self {
        Self { loaded: false, error: None, next_id: 1, items: Vec::new(), next_due: None }
    }

    // Only retry failed reads at open, on user action or on the next minute boundary.
    // Drawing the 42 day cells must not repeatedly hit an unreadable file.
    fn load(&mut self, path: &Path) -> io::Result<()> {
        if self.loaded {
            return Ok(());
        }
        self.error = Some(StoreError::Read);
        let raw = read_or_missing(path)?;
        let (items, next_id) = decode_store(&raw).ok_or(io::ErrorKind::InvalidData)?;
        self.items = items;
        self.next_id = next_id;
        self.next_due = self.items.iter().filter_map(TodoItem::due).min();
        self.loaded = true;
        self.error = None;
        Ok(())
    }

    // Never publish a change (including an acknowledgement) before the atomic replace.
    fn commit<T>(&mut self, path: &Path, edit: impl FnOnce(&mut Vec<TodoItem>, u64) -> Option<T>) -> Option<T> {
        self.load(path).ok()?;
        let mut staged = self.items.clone();
        let result = edit(&mut staged, self.next_id)?;
        if write_atomic_bytes(path, encode_store(&staged).as_bytes()).is_err() {
            self.error = Some(StoreError::Write);
            return None;
        }
        self.next_due = staged.iter().filter_map(TodoItem::due).min();
        self.items = staged;
        self.error = None;
        Some(result)
    }

    fn add(&mut self, path: &Path, date: Date, text: String, reminder: Option<(u8, u8)>) -> Option<u64> {
        let id = self.commit(path, |items, id| {
            id.checked_add(1)?;
            items.insert(0, TodoItem { id, date, text, done: false, reminder, reminded: false, pomos: 0 });
            Some(id)
        })?;
        self.next_id = id + 1;
        Some(id)
    }

    fn poll(&mut self, path: &Path, now: Moment) -> Option<Vec<TodoItem>> {
        self.load(path).ok()?;
        if self.next_due? > now {
            return None;
        }
        self.commit(path, |items, _| Some(take_due_in(items, now)))
    }
}

static STORE: Mutex<TodoStore> = Mutex::new(TodoStore::new());
static GEN: AtomicU64 = AtomicU64::new(0);

fn store_path() -> std::path::PathBuf {
    crate::appdata_file("topbar-todos.txt")
}

fn read<T>(f: impl FnOnce(&TodoStore) -> T) -> T {
    f(&STORE.lock().unwrap())
}

fn change<T>(reschedule: bool, f: impl FnOnce(&mut TodoStore, &Path) -> Option<T>) -> Option<T> {
    let mut s = STORE.lock().unwrap();
    let before = (s.loaded, s.error);
    let result = f(&mut s, &store_path());
    if result.is_some() || before != (s.loaded, s.error) {
        GEN.fetch_add(1, Relaxed);
    }
    drop(s);
    if reschedule && result.is_some() {
        crate::bar_timer::wake();
    }
    result
}

pub(crate) fn error_text() -> Option<&'static str> {
    match read(|s| s.error)? {
        StoreError::Read => Some(t!("Задачи не прочитаны", "Cannot read tasks", zh: "无法读取待办，请重试", tw: "無法讀取待辦，請重試", ja: "タスクを読めません")),
        StoreError::Write => Some(t!("Задачи не сохранены", "Tasks not saved", zh: "待办保存失败，请重试", tw: "待辦儲存失敗，請重試", ja: "タスクを保存できません")),
    }
}

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn parse_ymd(s: &str) -> Option<(i32, i32, i32)> {
    let mut it = s.split('-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: i32 = it.next()?.parse().ok()?;
    let d: i32 = it.next()?.parse().ok()?;
    let last = match m {
        2 if y % 400 == 0 || y % 4 == 0 && y % 100 != 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (it.next().is_none() && (1..=9999).contains(&y) && (1..=last).contains(&d)).then_some((y, m, d))
}

fn parse_hm(s: &str) -> Option<(u8, u8)> {
    let (hh, mm) = s.split_once(':')?;
    if hh.len() > 2 || mm.len() != 2 || !hh.chars().all(|c| c.is_ascii_digit()) || !mm.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let h: u8 = hh.parse().ok()?;
    let m: u8 = mm.parse().ok()?;
    (h < 24 && m < 60).then_some((h, m))
}

/// Extracts an inline reminder like `"22:30 开会"`, `"开会 @22:30"`, or `"开会 22:30"`.
pub(crate) fn parse_inline_reminder(raw: &str) -> (String, Option<(u8, u8)>) {
    let trimmed = raw.trim();
    if let Some((first, rest)) = trimmed.split_once(char::is_whitespace) {
        if let Some(hm) = parse_hm(first.trim_start_matches('@')) {
            let clean = rest.trim();
            if !clean.is_empty() {
                return (clean.to_string(), Some(hm));
            }
        }
    }
    if let Some((head, last)) = trimmed.rsplit_once(char::is_whitespace) {
        if let Some(hm) = parse_hm(last.trim_start_matches('@')) {
            let clean = head.trim();
            if !clean.is_empty() {
                return (clean.to_string(), Some(hm));
            }
        }
    }
    (trimmed.to_string(), None)
}

/// Steps `(hour, minute)` by `delta_mins` modulo 24 hours.
pub(crate) fn step_hm(h: u8, m: u8, delta_mins: i32) -> (u8, u8) {
    let cur = (h as i32 % 24) * 60 + (m as i32 % 60);
    let next = (cur + delta_mins).rem_euclid(24 * 60);
    ((next / 60) as u8, (next % 60) as u8)
}

pub(crate) fn encode_store(items: &[TodoItem]) -> String {
    let mut out = String::new();
    for it in items {
        let rem = match it.reminder {
            Some((h, m)) => format!("{h:02}:{m:02}"),
            None => "-".to_string(),
        };
        out.push_str(&format!(
            "{}\t{:04}-{:02}-{:02}\t{}\t{}\t{}\t{}\t{}\n",
            it.id,
            it.date.0,
            it.date.1,
            it.date.2,
            u8::from(it.done),
            rem,
            u8::from(it.reminded),
            it.pomos,
            escape_field(&it.text)
        ));
    }
    out
}

fn decode_store(raw: &str) -> Option<(Vec<TodoItem>, u64)> {
    let mut items = Vec::new();
    let mut ids = std::collections::HashSet::new();
    let mut max_id = 0u64;
    let flag = |value| match value { "0" => Some(false), "1" => Some(true), _ => None };
    for line in raw.lines().filter(|line| !line.is_empty()) {
        let mut cols = line.splitn(7, '\t');
        let id = cols.next()?.parse().ok()?;
        let date = parse_ymd(cols.next()?)?;
        let done = flag(cols.next()?)?;
        let reminder = match cols.next()? { "-" => None, hm => Some(parse_hm(hm)?) };
        let reminded = flag(cols.next()?)?;
        let pomos = cols.next()?.parse().ok()?;
        let text = unescape_field(cols.next()?);
        if text.trim().is_empty() || !ids.insert(id) {
            return None;
        }
        max_id = max_id.max(id);
        items.push(TodoItem { id, date, text, done, reminder, reminded, pomos });
    }
    Some((items, max_id.checked_add(1)?))
}

pub(crate) fn generation() -> u64 {
    GEN.load(Relaxed)
}

pub(crate) fn load_once() {
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if read(|s| s.loaded) { return; }
    crate::shared::spawn_one(&BUSY, || {
        let mut loaded = TodoStore::new();
        let _ = loaded.load(&store_path());
        let mut state = STORE.lock().unwrap();
        // An explicit edit may have loaded and committed a newer list meanwhile.
        if state.loaded { return; }
        let ready = loaded.loaded;
        *state = loaded;
        GEN.fetch_add(1, Relaxed);
        drop(state);
        crate::start_prefs::notify();
        if ready { crate::bar_timer::wake(); }
    });
}

pub(crate) fn list_for(date: Date, show_all: bool) -> Vec<TodoItem> {
    read(|s| s.items.iter().filter(|it| show_all || it.date == date).cloned().collect())
}

pub(crate) fn get_text(id: u64) -> Option<String> {
    read(|s| s.items.iter().find(|it| it.id == id).map(|it| it.text.clone()))
}

pub(crate) fn add(date: Date, raw_text: &str, explicit_reminder: Option<(u8, u8)>) -> Option<u64> {
    let (clean, inline_rem) = parse_inline_reminder(raw_text);
    if clean.is_empty() {
        return None;
    }
    let text: String = clean.chars().take(80).collect();
    change(true, |s, path| s.add(path, date, text, explicit_reminder.or(inline_rem)))
}

fn update(id: u64, reschedule: bool, f: impl FnOnce(&mut TodoItem)) -> bool {
    change(reschedule, |s, path| s.commit(path, |items, _| {
        f(items.iter_mut().find(|it| it.id == id)?);
        Some(())
    })).is_some()
}

pub(crate) fn toggle_done(id: u64) {
    update(id, true, |it| it.done = !it.done);
}

pub(crate) fn delete(id: u64) {
    let deleted = change(true, |s, path| s.commit(path, |items, _| {
        let index = items.iter().position(|it| it.id == id)?;
        items.remove(index);
        Some(())
    }));
    if deleted.is_some() {
        crate::pomodoro::clear_link_if(id);
    }
}

pub(crate) fn set_reminder(id: u64, at: Option<Moment>) -> bool {
    update(id, true, |it| {
        let (date, reminder) = at.map_or((it.date, None), |(day, hm)| (day, Some(hm)));
        if (it.date, it.reminder) != (date, reminder) {
            it.date = date;
            it.reminder = reminder;
            it.reminded = false;
        }
    })
}

pub(crate) fn bump_pomo(id: u64) {
    update(id, false, |it| it.pomos = it.pomos.saturating_add(1));
}

fn take_due_in(items: &mut [TodoItem], now: Moment) -> Vec<TodoItem> {
    let mut fired = Vec::new();
    for it in items {
        if it.due().is_some_and(|at| at <= now) {
            it.reminded = true;
            fired.push(it.clone());
        }
    }
    fired
}

pub(crate) fn poll_due(today: Date, hour: u8, minute: u8) -> Vec<TodoItem> {
    let now = (today, (hour, minute));
    {
        // Avoid even resolving the user profile path on the normal, idle path.
        let s = STORE.lock().unwrap();
        if !s.loaded {
            drop(s);
            load_once();
            return Vec::new();
        }
        if s.next_due.is_none_or(|at| at > now) {
            return Vec::new();
        }
    }
    change(false, |s, path| s.poll(path, now)).unwrap_or_default()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn scratch(label: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("winrust-{label}-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn unreadable_or_malformed_store_is_not_published_or_overwritten() {
        let dir = scratch("todo-read");
        let path = dir.join("tasks");
        let mut store = TodoStore::new();
        let date = (2026, 12, 28);
        for contents in [&b"\xff"[..], b"1\t2026-12-28\t0\t-\t0\t0\tOK\nbroken\n"] {
            std::fs::write(&path, contents).unwrap();
            assert!(store.load(&path).is_err());
            assert!(!store.loaded);
            assert!(store.add(&path, date, "draft".into(), None).is_none());
            assert_eq!(std::fs::read(&path).unwrap(), contents);
        }
        std::fs::write(&path, "6\t2026-12-28\t0\t-\t0\t0\tOK\n").unwrap();
        assert_eq!(store.add(&path, date, "draft".into(), None), Some(7));
        assert_eq!(store.items.len(), 2);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn failed_replace_rolls_back_then_overdue_alerts_commit_only_once() {
        let dir = scratch("todo-commit");
        let path = dir.join("tasks");
        let mut store = TodoStore::new();
        let date = (2026, 12, 31);
        let tomorrow = (2027, 1, 1);
        assert_eq!(store.add(&path, date, "first".into(), Some((23, 55))), Some(1));
        assert_eq!(store.add(&path, tomorrow, "later".into(), Some((1, 0))), Some(2));
        assert_eq!(store.next_due, Some((date, (23, 55))));
        assert!(store.poll(&path, (date, (23, 54))).is_none());

        // A directory as the target forces the final rename to fail, even as admin.
        let blocked = dir.join("blocked");
        std::fs::create_dir(&blocked).unwrap();
        let before = store.items.clone();
        assert!(store.add(&blocked, date, "draft".into(), None).is_none());
        assert!(store.poll(&blocked, (tomorrow, (0, 7))).is_none());
        assert_eq!(store.items, before);
        assert_eq!(store.next_id, 3);
        assert_eq!(store.next_due, Some((date, (23, 55))));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), encode_store(&before));

        let fired = store.poll(&path, (tomorrow, (0, 8))).unwrap();
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].id, 1);
        assert_eq!(store.next_due, Some((tomorrow, (1, 0))));
        let mut restarted = TodoStore::new();
        assert!(restarted.poll(&path, (date, (23, 55))).is_none());
        assert!(restarted.poll(&path, (tomorrow, (0, 8))).is_none());
        let second = restarted.poll(&path, (tomorrow, (1, 4))).unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].id, 2);
        assert_eq!(restarted.next_due, None);
        std::fs::remove_dir(blocked).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn encode_decode_roundtrips_and_escapes_control_chars() {
        let items = vec![
            TodoItem { id: 2, date: (2026, 12, 28), text: "A\tB\nC\\D".into(), done: false, reminder: Some((22, 30)), reminded: false, pomos: 3 },
            TodoItem { id: 5, date: (2027, 1, 1), text: "Backup".into(), done: true, reminder: None, reminded: true, pomos: 0 },
        ];
        let encoded = encode_store(&items);
        let (decoded, next_id) = decode_store(&encoded).unwrap();
        assert_eq!(decoded, items);
        assert_eq!(next_id, 6);
    }

    #[test]
    fn inline_reminder_parses_prefix_and_suffix_times() {
        assert_eq!(parse_inline_reminder("22:30 开会"), ("开会".into(), Some((22, 30))));
        assert_eq!(parse_inline_reminder("开会 @09:05"), ("开会".into(), Some((9, 5))));
        assert_eq!(parse_inline_reminder("提交周报 18:00"), ("提交周报".into(), Some((18, 0))));
        assert_eq!(parse_inline_reminder("无时间待办"), ("无时间待办".into(), None));
        assert_eq!(parse_inline_reminder("25:99 invalid"), ("25:99 invalid".into(), None));
    }

    #[test]
    fn step_hm_wraps_across_midnight() {
        assert_eq!(step_hm(23, 55, 10), (0, 5));
        assert_eq!(step_hm(0, 5, -10), (23, 55));
        assert_eq!(step_hm(9, 15, -60), (8, 15));
    }

    #[test]
    fn poll_due_fires_only_once_for_undone_matching_items() {
        let mut items = vec![
            TodoItem { id: 1, date: (2026, 12, 28), text: "Due".into(), done: false, reminder: Some((22, 15)), reminded: false, pomos: 0 },
            TodoItem { id: 2, date: (2026, 12, 28), text: "Done".into(), done: true, reminder: Some((22, 15)), reminded: false, pomos: 0 },
            TodoItem { id: 3, date: (2026, 12, 29), text: "Tomorrow".into(), done: false, reminder: Some((22, 15)), reminded: false, pomos: 0 },
        ];
        let first = take_due_in(&mut items, ((2026, 12, 28), (22, 15)));
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].id, 1);
        assert!(items[0].reminded);
        assert!(take_due_in(&mut items, ((2026, 12, 28), (22, 15))).is_empty());
    }
}
