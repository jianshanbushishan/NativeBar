//! Mainland China holiday periods and make-up workdays from the State Council notices.
//! The Chinese calendar supplies festival labels independently, even outside these years.

mod notice;
mod refresh;
pub(crate) use refresh::tick;
use std::sync::{Arc, LazyLock, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Holiday {
    pub(crate) name: &'static str,
    pub(crate) start: (i32, i32),
    pub(crate) end: (i32, i32),
    pub(crate) work: bool,
    /// One-based position in the break, or zero on a make-up workday.
    pub(crate) index: i32,
    pub(crate) total: i32,
}

type Date = (i32, i32, i32);
// Official name, inclusive first and last dates, and associated make-up workdays.
type Builtin = (&'static str, Date, Date, &'static [Date]);

const PERIODS: &[Builtin] = &[
    // 国办发明电〔2023〕7号, including the weekends joined to New Year and Dragon Boat.
    // https://www.beijing.gov.cn/fuwu/bmfw/sy/jrts/202310/t20231025_3286455.html
    ("元旦", (2023, 12, 30), (2024, 1, 1), &[]),
    ("春节", (2024, 2, 10), (2024, 2, 17), &[(2024, 2, 4), (2024, 2, 18)]),
    ("清明节", (2024, 4, 4), (2024, 4, 6), &[(2024, 4, 7)]),
    ("劳动节", (2024, 5, 1), (2024, 5, 5), &[(2024, 4, 28), (2024, 5, 11)]),
    ("端午节", (2024, 6, 8), (2024, 6, 10), &[]),
    ("中秋节", (2024, 9, 15), (2024, 9, 17), &[(2024, 9, 14)]),
    ("国庆节", (2024, 10, 1), (2024, 10, 7), &[(2024, 9, 29), (2024, 10, 12)]),

    // 国办发明电〔2024〕12号
    // https://www.forestry.gov.cn/c/www/szxx/594663.jhtml
    ("元旦", (2025, 1, 1), (2025, 1, 1), &[]),
    ("春节", (2025, 1, 28), (2025, 2, 4), &[(2025, 1, 26), (2025, 2, 8)]),
    ("清明节", (2025, 4, 4), (2025, 4, 6), &[]),
    ("劳动节", (2025, 5, 1), (2025, 5, 5), &[(2025, 4, 27)]),
    ("端午节", (2025, 5, 31), (2025, 6, 2), &[]),
    ("国庆节、中秋节", (2025, 10, 1), (2025, 10, 8), &[(2025, 9, 28), (2025, 10, 11)]),

    // 国办发明电〔2025〕7号
    // https://www.beijing.gov.cn/cs/gncs/zcwj/202603/t20260327_4568275.html
    ("元旦", (2026, 1, 1), (2026, 1, 3), &[(2026, 1, 4)]),
    ("春节", (2026, 2, 15), (2026, 2, 23), &[(2026, 2, 14), (2026, 2, 28)]),
    ("清明节", (2026, 4, 4), (2026, 4, 6), &[]),
    ("劳动节", (2026, 5, 1), (2026, 5, 5), &[(2026, 5, 9)]),
    ("端午节", (2026, 6, 19), (2026, 6, 21), &[]),
    ("中秋节", (2026, 9, 25), (2026, 9, 27), &[]),
    ("国庆节", (2026, 10, 1), (2026, 10, 7), &[(2026, 9, 20), (2026, 10, 10)]),

    // 国办发明电〔2026〕10号
    // https://www.forestry.gov.cn/lyj/1/szxx/20261105/695102.html
    ("元旦", (2027, 1, 1), (2027, 1, 3), &[]),
    ("春节", (2027, 2, 5), (2027, 2, 13), &[(2027, 1, 31), (2027, 2, 14)]),
    ("清明节", (2027, 4, 3), (2027, 4, 5), &[]),
    ("劳动节", (2027, 5, 1), (2027, 5, 5), &[(2027, 5, 8)]),
    ("端午节", (2027, 6, 9), (2027, 6, 9), &[]),
    ("中秋节", (2027, 9, 15), (2027, 9, 15), &[]),
    ("国庆节", (2027, 10, 1), (2027, 10, 7), &[(2027, 9, 26), (2027, 10, 9)]),
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Period {
    name: &'static str,
    first: Date,
    last: Date,
    workdays: Vec<Date>,
}

fn serial((y, m, d): Date) -> i32 {
    crate::lunar::days_from_civil(y, m as u32, d as u32)
}

/// Only replace a complete year. In particular, an incomplete page must never cancel a
/// make-up day, or turn an ordinary weekend into part of a holiday.
fn valid_year(year: i32, periods: &[Period]) -> bool {
    const SEPARATE: [&str; 7] = ["元旦", "春节", "清明节", "劳动节", "端午节", "中秋节", "国庆节"];
    const JOINT: [&str; 6] = ["元旦", "春节", "清明节", "劳动节", "端午节", "国庆节、中秋节"];
    let names = || periods.iter().map(|p| p.name);
    if !(2024..=2100).contains(&year) || !(names().eq(SEPARATE) || names().eq(JOINT)) { return false; }
    let valid = |date: Date| {
        (date.0 == year || date.0 == year - 1 && date.1 == 12 && date.2 >= 25)
            && (1..=12).contains(&date.1) && (1..=31).contains(&date.2)
            && crate::lunar::civil_from_days(serial(date)) == date
    };
    let mut taken = std::collections::BTreeSet::new();
    let mut previous = None;
    let mut days = 0;
    for p in periods {
        if !valid(p.first) || !valid(p.last) || p.last.0 != year || previous >= Some(p.first)
            || p.workdays.len() > 3 { return false; }
        let (a, b) = (serial(p.first), serial(p.last));
        if !(1..=12).contains(&(b - a + 1)) || !(a..=b).all(|d| taken.insert(d)) { return false; }
        let anchor = match p.name {
            "元旦" => (1, 1), "劳动节" => (5, 1), "国庆节" | "国庆节、中秋节" => (10, 1),
            "春节" if p.last.1 <= 2 => (p.last.1, p.last.2),
            "清明节" if p.last.1 == 4 && p.last.2 <= 8 => (p.last.1, p.last.2),
            "端午节" if (5..=6).contains(&p.last.1) => (p.last.1, p.last.2),
            "中秋节" if (9..=10).contains(&p.last.1) => (p.last.1, p.last.2),
            _ => return false,
        };
        if !(p.first..=p.last).contains(&(year, anchor.0, anchor.1)) { return false; }
        for &date in &p.workdays {
            if !valid(date) { return false; }
            let d = serial(date);
            if (d + 3).rem_euclid(7) < 5 || !(a - 16..=b + 16).contains(&d) || !taken.insert(d) { return false; }
        }
        previous = Some(p.last);
        days += b - a + 1;
    }
    (24..=40).contains(&days)
}

#[derive(Clone)]
pub(crate) struct Schedule(Vec<Period>);

impl Schedule {
    fn builtin() -> Self {
        Self(PERIODS.iter().map(|&(name, first, last, workdays)| Period {
            name, first, last, workdays: workdays.to_vec(),
        }).collect())
    }

    fn replace(&mut self, year: i32, periods: Vec<Period>) {
        self.0.retain(|p| p.last.0 != year);
        self.0.extend(periods);
    }

    pub(crate) fn lookup(&self, date: Date) -> Option<Holiday> {
        for p in &self.0 {
            let work = p.workdays.contains(&date);
            if !work && !(p.first..=p.last).contains(&date) { continue; }
            let start = serial(p.first);
            return Some(Holiday {
                name: p.name, start: (p.first.1, p.first.2), end: (p.last.1, p.last.2), work,
                index: if work { 0 } else { serial(date) - start + 1 },
                total: serial(p.last) - start + 1,
            });
        }
        None
    }
}

static CURRENT: LazyLock<RwLock<Arc<Schedule>>> = LazyLock::new(|| RwLock::new(Arc::new(Schedule::builtin())));

/// A single immutable snapshot for the entire frame, including the detail strip.
pub(crate) fn snapshot() -> Arc<Schedule> {
    Arc::clone(&CURRENT.read().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(y: i32, m: i32, d: i32) -> Option<Holiday> {
        snapshot().lookup((y, m, d))
    }

    #[test]
    fn reject_partial_invalid_and_conflicting_replacements() {
        let mut p = Schedule::builtin().0;
        p.retain(|p| p.last.0 == 2026);
        assert!(valid_year(2026, &p));
        assert!(!valid_year(2026, &p[..6]));
        p[1].workdays.push((2026, 2, 21));
        assert!(!valid_year(2026, &p));
        p[1].workdays.pop();
        p[1].last = (2026, 2, 30);
        assert!(!valid_year(2026, &p));
    }

    #[test]
    fn progress_crosses_month_and_year_boundaries() {
        assert_eq!(lookup(2024, 1, 1).unwrap().index, 3);
        assert_eq!(lookup(2025, 2, 1), Some(Holiday {
            name: "春节", start: (1, 28), end: (2, 4), work: false, index: 5, total: 8,
        }));
        assert_eq!(lookup(2025, 6, 2).unwrap().index, 3);
        assert_eq!(lookup(2025, 10, 6).unwrap().total, 8);
    }

    #[test]
    fn make_up_days_point_to_their_own_break() {
        assert_eq!(lookup(2026, 9, 20), Some(Holiday {
            name: "国庆节", start: (10, 1), end: (10, 7), work: true, index: 0, total: 7,
        }));
        assert_eq!(lookup(2027, 1, 31), lookup(2027, 2, 14));
        assert_eq!(lookup(2027, 1, 31).unwrap().total, 9);
    }

    #[test]
    fn no_inferred_days_off() {
        assert!(lookup(2024, 2, 9).is_none()); // Optional leave on New Year's Eve.
        assert!(lookup(2025, 2, 5).is_none());
        assert!(lookup(2026, 2, 21).is_some_and(|h| !h.work));
        assert!(lookup(2026, 2, 28).is_some_and(|h| h.work));
        assert_eq!(lookup(2027, 6, 9).unwrap().total, 1);
        assert!(lookup(2027, 6, 10).is_none());
        assert!(lookup(2028, 1, 1).is_none());
    }

    #[test]
    fn yearly_totals_match_the_notices() {
        for (year, days_off, workdays) in [(2024, 30, 8), (2025, 28, 5), (2026, 33, 6), (2027, 29, 5)] {
            let mut counts = [0, 0];
            for month in 1..=12 {
                for day in 1..=31 {
                    if let Some(h) = lookup(year, month, day) {
                        counts[usize::from(h.work)] += 1;
                    }
                }
            }
            assert_eq!(counts, [days_off, workdays], "{year}");
        }
    }
}
