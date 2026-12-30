//! Built-in solar-term & festival countdowns (powered by `lunar.rs`) plus user-persisted custom
//! countdowns (`%APPDATA%\topbar-countdowns.txt`), rendered inside the Calendar & Notifications flyout.

#[cfg(not(test))]
use std::path::Path;
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering::Relaxed},
};
#[cfg(not(test))]
use winrust_common::style::{read_or_missing, write_atomic_bytes};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CountdownEntry {
    pub(crate) custom_id: Option<u64>,
    pub(crate) name: String,
    pub(crate) date: (i32, i32, i32),
    pub(crate) days_left: i32,
    pub(crate) tag: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CustomCountdown {
    id: u64,
    date: (i32, i32, i32),
    name: String,
}

struct Store {
    #[allow(dead_code)]
    loaded: bool,
    next_id: u64,
    items: Vec<CustomCountdown>,
}

impl Store {
    const fn new() -> Self {
        Self { loaded: false, next_id: 1, items: Vec::new() }
    }

    #[cfg(not(test))]
    fn load(&mut self, path: &Path) {
        if self.loaded { return; }
        self.loaded = true;
        if let Ok(raw) = read_or_missing(path) {
            let (items, next_id) = decode(&raw);
            self.items = items;
            self.next_id = next_id;
        }
    }

    #[cfg(not(test))]
    fn save(&self, path: &Path) -> bool {
        write_atomic_bytes(path, encode(&self.items).as_bytes()).is_ok()
    }
}

static STORE: Mutex<Store> = Mutex::new(Store::new());
static GEN: AtomicU64 = AtomicU64::new(0);

pub(crate) fn generation() -> u64 { GEN.load(Relaxed) }

#[cfg(not(test))]
fn store_path() -> std::path::PathBuf {
    crate::appdata_file("topbar-countdowns.txt")
}

fn encode(items: &[CustomCountdown]) -> String {
    let mut out = String::new();
    for it in items {
        let safe = it.name.replace(['\t', '\r', '\n'], " ");
        out.push_str(&format!("{}\t{:04}-{:02}-{:02}\t{}\n", it.id, it.date.0, it.date.1, it.date.2, safe.trim()));
    }
    out
}

fn decode(raw: &str) -> (Vec<CustomCountdown>, u64) {
    let mut out = Vec::new();
    let mut max_id = 0u64;
    for line in raw.lines() {
        let mut parts = line.splitn(3, '\t');
        let Some(id) = parts.next().and_then(|s| s.trim().parse::<u64>().ok()).filter(|&n| n > 0) else { continue };
        let Some(d) = parts.next().and_then(parse_ymd) else { continue };
        let Some(name) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else { continue };
        max_id = max_id.max(id);
        out.push(CustomCountdown { id, date: d, name: name.to_string() });
    }
    (out, max_id + 1)
}

pub(crate) fn parse_ymd(s: &str) -> Option<(i32, i32, i32)> {
    let mut p = s.trim().split(['-', '/', '.']);
    let y: i32 = p.next()?.parse().ok()?;
    let m: i32 = p.next()?.parse().ok()?;
    let d: i32 = p.next()?.parse().ok()?;
    if (1970..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d) {
        Some((y, m, d))
    } else {
        None
    }
}

/// Computes upcoming built-in festival and solar-term countdowns from `today` (pure offline).
pub(crate) fn builtin_upcoming(today: (i32, i32, i32), max_count: usize) -> Vec<CountdownEntry> {
    let today_days = crate::lunar::days_from_civil(today.0, today.1 as u32, today.2 as u32);
    let mut found = Vec::new();
    let mut seen_term = false;
    for offset in 0..=365 {
        if found.len() >= max_count { break; }
        let (y, m, d) = crate::lunar::civil_from_days(today_days + offset);
        let Some(ld) = crate::lunar::from_solar(y, m, d) else { continue };
        if let Some(fest) = ld.festival {
            if matches!(fest, "元旦" | "除夕" | "春节" | "清明" | "劳动节" | "端午" | "中秋" | "国庆节") {
                found.push(CountdownEntry {
                    custom_id: None,
                    name: fest.to_string(),
                    date: (y, m, d),
                    days_left: offset,
                    tag: t!("Праздн.", "Holiday", zh: "节日", tw: "節日"),
                });
                continue;
            }
        }
        if !seen_term && offset > 0 {
            if let Some(term) = ld.solar_term {
                seen_term = true;
                found.push(CountdownEntry {
                    custom_id: None,
                    name: term.to_string(),
                    date: (y, m, d),
                    days_left: offset,
                    tag: t!("Сезон", "Term", zh: "节气", tw: "節氣"),
                });
            }
        }
    }
    found
}

/// Returns merged custom + upcoming built-in countdowns for display (up to `limit`).
pub(crate) fn entries(today: (i32, i32, i32), limit: usize) -> Vec<CountdownEntry> {
    let today_days = crate::lunar::days_from_civil(today.0, today.1 as u32, today.2 as u32);
    let customs: Vec<CountdownEntry> = {
        #[allow(unused_mut)]
        let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
        #[cfg(not(test))]
        s.load(&store_path());
        s.items.iter().filter_map(|it| {
            let d = crate::lunar::days_from_civil(it.date.0, it.date.1 as u32, it.date.2 as u32);
            let left = d - today_days;
            (left >= 0).then(|| CountdownEntry {
                custom_id: Some(it.id),
                name: it.name.clone(),
                date: it.date,
                days_left: left,
                tag: t!("Личн.", "Custom", zh: "自定义", tw: "自訂"),
            })
        }).collect()
    };
    let mut all = customs;
    let builtins = builtin_upcoming(today, limit.saturating_add(2));
    for b in builtins {
        if !all.iter().any(|e| e.name == b.name && e.date == b.date) {
            all.push(b);
        }
    }
    all.sort_by_key(|e| (e.days_left, e.custom_id.is_none()));
    all.truncate(limit);
    all
}

/// Pure bitmask of days in `(y, m)` with at least one custom countdown (bit `d - 1` for `d` in `1..=31`).
fn day_mask(items: &[CustomCountdown], y: i32, m: i32) -> u32 {
    let mut mask = 0u32;
    for it in items {
        if it.date.0 == y && it.date.1 == m && (1..=31).contains(&it.date.2) {
            mask |= 1u32 << (it.date.2 as u32 - 1);
        }
    }
    mask
}

/// Zero-allocation bitmask of days `1..=31` in `(y, m)` that have a custom countdown (bit `d - 1`).
pub(crate) fn custom_day_mask(y: i32, m: i32) -> u32 {
    #[allow(unused_mut)]
    let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(not(test))]
    s.load(&store_path());
    day_mask(&s.items, y, m)
}

/// Returns whether any custom countdown targets `date`.
pub(crate) fn has_custom_on(date: (i32, i32, i32)) -> bool {
    (1..=31).contains(&date.2) && (custom_day_mask(date.0, date.1) & (1u32 << (date.2 as u32 - 1))) != 0
}

pub(crate) fn add(name: &str, date: (i32, i32, i32)) -> Option<u64> {
    let name = name.trim();
    if name.is_empty() { return None; }
    let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(not(test))]
    s.load(&store_path());
    let id = s.next_id;
    s.next_id = id.saturating_add(1);
    s.items.push(CustomCountdown { id, date, name: name.chars().take(24).collect() });
    #[cfg(not(test))]
    if !s.save(&store_path()) {
        s.items.pop();
        return None;
    }
    GEN.fetch_add(1, Relaxed);
    Some(id)
}

pub(crate) fn delete(id: u64) -> bool {
    let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(not(test))]
    s.load(&store_path());
    let before = s.items.len();
    s.items.retain(|it| it.id != id);
    if s.items.len() == before { return false; }
    #[cfg(not(test))]
    let _ = s.save(&store_path());
    GEN.fetch_add(1, Relaxed);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_upcoming_finds_new_year_solar_term_and_spring_festival() {
        let items = builtin_upcoming((2026, 12, 30), 4);
        assert!(items.len() >= 3);
        assert_eq!(items[0].name, "元旦");
        assert_eq!(items[0].days_left, 2);
        assert!(items.iter().any(|e| e.name == "小寒"));
        assert!(items.iter().any(|e| e.name == "除夕" || e.name == "春节"));
    }

    #[test]
    fn encode_decode_custom_countdowns_round_trip() {
        let src = vec![
            CustomCountdown { id: 1, date: (2027, 1, 15), name: "版本发布".into() },
            CustomCountdown { id: 4, date: (2027, 3, 20), name: "春游".into() },
        ];
        let (back, next) = decode(&encode(&src));
        assert_eq!(back, src);
        assert_eq!(next, 5);
    }

    #[test]
    fn custom_day_mask_and_has_custom_on_track_saved_dates() {
        let items = vec![
            CustomCountdown { id: 1, date: (2027, 5, 1), name: "劳动节计划".into() },
            CustomCountdown { id: 2, date: (2027, 5, 31), name: "月底复盘".into() },
            CustomCountdown { id: 3, date: (2027, 6, 15), name: "年中总结".into() },
        ];
        assert_eq!(day_mask(&items, 2027, 5), 1u32 | (1u32 << 30));
        assert_eq!(day_mask(&items, 2027, 6), 1u32 << 14);
        assert_eq!(day_mask(&items, 2027, 7), 0);

        let far = (2099, 7, 14);
        assert!(!has_custom_on(far));
        let id = add("远期纪念", far).expect("add custom countdown");
        assert!(has_custom_on(far));
        assert_ne!(custom_day_mask(2099, 7) & (1u32 << 13), 0);
        assert!(delete(id));
        assert!(!has_custom_on(far));
    }
}
