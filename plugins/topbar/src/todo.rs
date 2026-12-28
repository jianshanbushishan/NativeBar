//! Persistent To-Do items with optional `HH:MM` scheduled reminders.
//! Stored in `%APPDATA%\WinRust\topbar-todos.txt` as TSV lines.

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

#[derive(Default)]
struct TodoStore {
    loaded: bool,
    next_id: u64,
    items: Vec<TodoItem>,
}

static STORE: Mutex<TodoStore> = Mutex::new(TodoStore {
    loaded: false,
    next_id: 1,
    items: Vec::new(),
});
static GEN: AtomicU64 = AtomicU64::new(0);

fn store_path() -> std::path::PathBuf {
    crate::appdata_file("topbar-todos.txt")
}

fn ensure_loaded(s: &mut TodoStore) {
    if s.loaded {
        return;
    }
    s.loaded = true;
    let raw = std::fs::read_to_string(store_path()).unwrap_or_default();
    let (items, next_id) = decode_store(&raw);
    s.items = items;
    s.next_id = next_id;
}

fn persist(s: &TodoStore) {
    let path = store_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, encode_store(&s.items));
}

fn bump() {
    GEN.fetch_add(1, Relaxed);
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

fn parse_ymd(s: &str) -> Option<(i32, i32, i32)> {
    let mut it = s.split('-');
    let y: i32 = it.next()?.parse().ok()?;
    let m: i32 = it.next()?.parse().ok()?;
    let d: i32 = it.next()?.parse().ok()?;
    ((1900..=2200).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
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

pub(crate) fn decode_store(raw: &str) -> (Vec<TodoItem>, u64) {
    let mut items = Vec::new();
    let mut max_id = 0u64;
    for line in raw.lines() {
        let cols: Vec<&str> = line.splitn(7, '\t').collect();
        if cols.len() < 7 {
            continue;
        }
        let Ok(id) = cols[0].parse::<u64>() else { continue };
        let Some(date) = parse_ymd(cols[1]) else { continue };
        let done = cols[2] == "1";
        let reminder = if cols[3] == "-" { None } else { parse_hm(cols[3]) };
        let reminded = cols[4] == "1";
        let pomos = cols[5].parse::<u16>().unwrap_or(0);
        let text = unescape_field(cols[6]);
        if text.trim().is_empty() {
            continue;
        }
        max_id = max_id.max(id);
        items.push(TodoItem { id, date, text, done, reminder, reminded, pomos });
    }
    (items, max_id.saturating_add(1).max(1))
}

pub(crate) fn generation() -> u64 {
    GEN.load(Relaxed)
}

pub(crate) fn load_once() {
    let mut s = STORE.lock().unwrap();
    let was = s.loaded;
    ensure_loaded(&mut s);
    if !was {
        bump();
    }
}

pub(crate) fn list_for(date: (i32, i32, i32), show_all: bool) -> Vec<TodoItem> {
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    s.items
        .iter()
        .filter(|it| show_all || it.date == date)
        .cloned()
        .collect()
}

pub(crate) fn has_undone_on(date: (i32, i32, i32)) -> bool {
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    s.items.iter().any(|it| !it.done && it.date == date)
}

pub(crate) fn count_on(date: (i32, i32, i32)) -> usize {
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    s.items.iter().filter(|it| it.date == date).count()
}

pub(crate) fn get_text(id: u64) -> Option<String> {
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    s.items.iter().find(|it| it.id == id).map(|it| it.text.clone())
}

pub(crate) fn add(date: (i32, i32, i32), raw_text: &str, explicit_reminder: Option<(u8, u8)>) -> Option<u64> {
    let (clean, inline_rem) = parse_inline_reminder(raw_text);
    if clean.is_empty() {
        return None;
    }
    let text: String = clean.chars().take(80).collect();
    let reminder = explicit_reminder.or(inline_rem);
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    let id = s.next_id;
    s.next_id = s.next_id.saturating_add(1);
    s.items.insert(0, TodoItem { id, date, text, done: false, reminder, reminded: false, pomos: 0 });
    persist(&s);
    bump();
    Some(id)
}

pub(crate) fn toggle_done(id: u64) {
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    if let Some(it) = s.items.iter_mut().find(|it| it.id == id) {
        it.done = !it.done;
        persist(&s);
        bump();
    }
}

pub(crate) fn delete(id: u64) {
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    let before = s.items.len();
    s.items.retain(|it| it.id != id);
    if s.items.len() != before {
        crate::pomodoro::clear_link_if(id);
        persist(&s);
        bump();
    }
}

pub(crate) fn set_reminder(id: u64, reminder: Option<(u8, u8)>) {
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    if let Some(it) = s.items.iter_mut().find(|it| it.id == id) {
        it.reminder = reminder;
        it.reminded = false;
        persist(&s);
        bump();
    }
}

pub(crate) fn bump_pomo(id: u64) {
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    if let Some(it) = s.items.iter_mut().find(|it| it.id == id) {
        it.pomos = it.pomos.saturating_add(1);
        persist(&s);
        bump();
    }
}

fn take_due_in(items: &mut [TodoItem], today: (i32, i32, i32), hour: u8, minute: u8) -> Vec<TodoItem> {
    let mut fired = Vec::new();
    for it in items.iter_mut() {
        if !it.done && !it.reminded && it.date == today && it.reminder == Some((hour, minute)) {
            it.reminded = true;
            fired.push(it.clone());
        }
    }
    fired
}

pub(crate) fn poll_due(today: (i32, i32, i32), hour: u8, minute: u8) -> Vec<TodoItem> {
    let mut s = STORE.lock().unwrap();
    ensure_loaded(&mut s);
    let fired = take_due_in(&mut s.items, today, hour, minute);
    if !fired.is_empty() {
        persist(&s);
        bump();
    }
    fired
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_roundtrips_and_escapes_control_chars() {
        let items = vec![
            TodoItem { id: 2, date: (2026, 12, 28), text: "A\tB\nC\\D".into(), done: false, reminder: Some((22, 30)), reminded: false, pomos: 3 },
            TodoItem { id: 5, date: (2027, 1, 1), text: "Backup".into(), done: true, reminder: None, reminded: true, pomos: 0 },
        ];
        let encoded = encode_store(&items);
        let (decoded, next_id) = decode_store(&encoded);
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
        let first = take_due_in(&mut items, (2026, 12, 28), 22, 15);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].id, 1);
        assert!(items[0].reminded);
        assert!(take_due_in(&mut items, (2026, 12, 28), 22, 15).is_empty());
    }
}
