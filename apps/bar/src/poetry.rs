//! Curated offline classical Chinese poetry & aphorism deck ("案头一诗") for the Start Menu.
//! Backed by `poetry_data.tsv` embedded in `.rdata`: zero heap allocation at lookup, no network.

use std::cell::Cell;
use std::hash::{BuildHasher, RandomState};
use std::time::{Duration, Instant};

const RAW: &str = include_str!("poetry_data.tsv");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Poem {
    pub(crate) lines: [&'static str; 2],
    pub(crate) dynasty: &'static str,
    pub(crate) author: &'static str,
    pub(crate) seal: &'static str,
    pub(crate) note: &'static str,
}

const fn count_entries(s: &str) -> usize {
    let b = s.as_bytes();
    let mut count = 0usize;
    let mut i = 0usize;
    while i < b.len() {
        let start = i;
        while i < b.len() && b[i] != b'\n' {
            i += 1;
        }
        let mut end = i;
        if end > start && b[end - 1] == b'\r' {
            end -= 1;
        }
        if end > start && b[start] != b'#' {
            count += 1;
        }
        if i < b.len() {
            i += 1;
        }
    }
    count
}

const fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

const fn coprime_stride(n: usize) -> usize {
    if n <= 2 {
        return 1;
    }
    let mut s = n / 4 + 13;
    while s < n {
        if gcd(s, n) == 1 {
            return s;
        }
        s += 1;
    }
    1
}

pub(crate) const COUNT: usize = count_entries(RAW);
const STRIDE: usize = coprime_stride(COUNT);

fn parse_line(line: &'static str) -> Option<Poem> {
    let mut parts = line.split('\t');
    let l0 = parts.next()?;
    let l1 = parts.next()?;
    let dynasty = parts.next()?;
    let author = parts.next()?;
    let seal = parts.next()?;
    let note = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if [l0, l1, dynasty, author, seal, note].iter().any(|s| s.is_empty()) {
        return None;
    }
    Some(Poem { lines: [l0, l1], dynasty, author, seal, note })
}

fn raw_lines() -> impl Iterator<Item = &'static str> {
    RAW.lines().filter(|l| !l.is_empty() && !l.starts_with('#'))
}

fn raw_entry(raw_idx: usize) -> Poem {
    raw_lines()
        .nth(raw_idx)
        .and_then(parse_line)
        .or_else(|| raw_lines().find_map(parse_line))
        .unwrap_or(Poem {
            lines: ["行到水穷处，坐看云起时。", "偶然值林叟，谈笑无还期。"],
            dynasty: "唐",
            author: "王维 ·《终南别业》",
            seal: "闲适",
            note: "于行止无碍间照见天地生机，最宜案头静心一读。",
        })
}

pub(crate) fn get(slot: usize) -> Poem {
    if COUNT == 0 {
        return raw_entry(0);
    }
    let raw_idx = ((slot % COUNT) * STRIDE) % COUNT;
    raw_entry(raw_idx)
}

// Start, its appreciation popover and its clipboard actions share one UI-thread
// selection. Parse the TSV only when changing poems, never on animation frames.
#[derive(Clone, Copy)]
struct Selection {
    slot: usize,
    poem: Poem,
    copied_at: Option<Instant>,
}

thread_local! {
    static CARD: Cell<Option<Selection>> = const { Cell::new(None) };
}

fn draw_slot(count: usize, previous: Option<usize>, draw: usize) -> usize {
    if count < 2 { return 0; }
    // Sample from the remaining slots without retrying if the draw repeats.
    let Some(last) = previous else { return draw % count };
    let slot = draw % (count - 1);
    slot + usize::from(slot >= last)
}

fn select(slot: usize) -> Poem {
    let poem = get(slot);
    CARD.set(Some(Selection { slot, poem, copied_at: None }));
    poem
}

pub(crate) fn on_open() {
    let previous = CARD.get().map(|s| s.slot);
    let draw = RandomState::new().hash_one(previous) as usize;
    select(draw_slot(COUNT, previous, draw));
}

pub(crate) fn current() -> Poem {
    CARD.get().map_or_else(|| select(0), |s| s.poem)
}

pub(crate) fn next() -> Poem {
    let slot = CARD.get().map_or(0, |s| s.slot);
    select((slot + 1) % COUNT.max(1))
}

pub(crate) fn mark_copied() {
    if let Some(mut s) = CARD.get() {
        s.copied_at = Some(Instant::now());
        CARD.set(Some(s));
    }
}

pub(crate) fn recently_copied() -> bool {
    CARD.get().and_then(|s| s.copied_at).is_some_and(|at| at.elapsed() < Duration::from_millis(1600))
}

pub(crate) fn copy_text() -> String {
    let p = current();
    format!("{}\n{}\n—— [{}] {}", p.lines[0], p.lines[1], p.dynasty, p.author)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn draws_cover_every_poem_except_the_last_one() {
        assert_eq!(draw_slot(0, None, usize::MAX), 0);
        assert_eq!(draw_slot(1, Some(0), usize::MAX), 0);
        for last in [None, Some(0), Some(COUNT / 2), Some(COUNT - 1)] {
            let expected: Vec<_> = (0..COUNT).filter(|&i| Some(i) != last).collect();
            let actual: Vec<_> = (0..expected.len()).map(|draw| draw_slot(COUNT, last, draw)).collect();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn opening_and_manual_changes_keep_the_card_and_clipboard_in_sync() {
        on_open();
        for _ in 0..20 {
            let p = current();
            assert_eq!(copy_text(), format!("{}\n{}\n—— [{}] {}", p.lines[0], p.lines[1], p.dynasty, p.author));
            mark_copied();
            assert_eq!(current(), p);
            let manual = next();
            assert_ne!(manual, p);
            assert!(!recently_copied());
            mark_copied();
            on_open();
            assert_ne!(current(), manual);
            assert!(!recently_copied());
        }
    }

    #[test]
    fn rain_verses_keep_their_original_attributions() {
        for (verse, dynasty, author) in [
            ("晴明风日雨干时，", "宋", "杨万里 ·《桑茶坑道中》"),
            ("半夜灯前十年事，", "唐", "杜荀鹤 ·《旅舍遇雨》"),
        ] {
            let p = raw_lines().filter_map(parse_line).find(|p| p.lines[0] == verse).unwrap();
            assert_eq!((p.dynasty, p.author), (dynasty, author));
        }
    }

    #[test]
    fn poems_are_well_formed_unique_and_cycle_cleanly() {
        assert_eq!(COUNT, 1000, "expected exactly 1000 entries, got {COUNT}");
        let lines: Vec<&'static str> = raw_lines().collect();
        assert_eq!(lines.len(), COUNT);

        let mut seen_l0 = HashSet::new();
        let mut seen_pair = HashSet::new();
        let mut by_dynasty: HashMap<&'static str, usize> = HashMap::new();
        let mut caigentan = 0usize;

        for (i, line) in lines.iter().enumerate() {
            let p = parse_line(line).unwrap_or_else(|| panic!("bad TSV at raw entry #{i}: {line}"));
            for (k, field) in [p.lines[0], p.lines[1], p.dynasty, p.author, p.seal, p.note].iter().enumerate() {
                assert_eq!(*field, field.trim(), "leading/trailing whitespace in entry #{i} field {k}: {field:?}");
            }
            assert!(
                (1..=14).contains(&p.lines[0].chars().count()),
                "entry #{i} line0 len out of range ({}): {}",
                p.lines[0].chars().count(),
                p.lines[0]
            );
            assert!(
                (1..=14).contains(&p.lines[1].chars().count()),
                "entry #{i} line1 len out of range ({}): {}",
                p.lines[1].chars().count(),
                p.lines[1]
            );
            assert_eq!(p.dynasty.chars().count(), 1, "entry #{i} dynasty must be 1 char: {}", p.dynasty);
            assert!(
                p.author.chars().count() <= 14,
                "entry #{i} author too long ({}): {}",
                p.author.chars().count(),
                p.author
            );
            assert_eq!(p.seal.chars().count(), 2, "entry #{i} seal must be 2 chars: {}", p.seal);
            let note_len = p.note.chars().count();
            assert!(
                (14..=55).contains(&note_len),
                "entry #{i} note len out of range ({note_len}): {}",
                p.note
            );
            assert!(seen_l0.insert(p.lines[0]), "duplicate line0 at entry #{i}: {}", p.lines[0]);
            assert!(seen_pair.insert((p.lines[0], p.lines[1])), "duplicate pair at entry #{i}: {:?}", p.lines);

            *by_dynasty.entry(p.dynasty).or_insert(0) += 1;
            if p.author.contains("菜根谭") {
                caigentan += 1;
            }
        }

        assert!(by_dynasty.get("唐").copied().unwrap_or(0) >= 340, "expected >= 340 Tang entries: {by_dynasty:?}");
        assert!(by_dynasty.get("宋").copied().unwrap_or(0) >= 300, "expected >= 300 Song entries: {by_dynasty:?}");
        assert_eq!(caigentan, 100, "expected exactly 100 Caigentan entries, got {caigentan}");
        for d in ["周", "楚", "汉", "魏", "晋", "元", "明", "清"] {
            assert!(by_dynasty.contains_key(d), "missing dynasty {d}: {by_dynasty:?}");
        }

        // Full bijection check with STRIDE.
        let mut visited = HashSet::new();
        for slot in 0..COUNT {
            let p = get(slot);
            assert!(visited.insert((p.lines[0], p.lines[1])), "stride collision at slot {slot}");
        }
        assert_eq!(visited.len(), COUNT);

        select(COUNT - 1);
        assert_eq!(next(), get(0));
        assert!(copy_text().contains(get(0).author));
    }
}
