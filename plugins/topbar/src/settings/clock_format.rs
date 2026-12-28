//! Clock display format persistence and rendering helpers (consumed by `clock.rs`, `appmenu/clock.rs`,
//! `fly/cal_clock.rs`, `paint/side_clock*.rs`, and WinRust Studio Pillar 2).

use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Format {
    pub(super) hour: u8,
    pub(super) date: u8,
    pub(super) seconds: bool,
    pub(super) weekday: bool,
    pub(super) inline: bool,
    pub(super) date_first: bool,
}

const FILE: &str = "bar-clock.txt";

thread_local! {
    static CURRENT: Cell<Format> = Cell::new(load());
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(FILE))
}

fn load() -> Format {
    let raw = path().and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
    match raw.as_slice() {
        [1, hour @ (0 | 12 | 24), date @ 0..=3, flags @ 0..=31] => Format {
            hour: *hour,
            date: *date,
            seconds: flags & 1 != 0,
            weekday: flags & 2 != 0,
            inline: flags & 4 != 0,
            date_first: flags & 8 != 0,
        },
        _ => Format::default(),
    }
}

pub(super) fn current() -> Format {
    CURRENT.get()
}

pub(super) fn save(f: Format) {
    let flags = f.seconds as u8 | (f.weekday as u8) << 1 | (f.inline as u8) << 2 | (f.date_first as u8) << 3;
    if let Some(p) = path() {
        if std::fs::write(p, [1, f.hour, f.date, flags]).is_err() {
            return;
        }
    }
    CURRENT.set(f);
    unsafe {
        relook(false);
        second::invalidate();
    }
}

pub(crate) fn reload() -> bool {
    let next = load();
    CURRENT.replace(next) != next
}

pub(super) fn reset() {
    if CURRENT.get() != Format::default() {
        save(Format::default());
    }
}

fn localized(t: &SYSTEMTIME, pattern: &str, date: bool) -> String {
    let mut buf = [0u16; 80];
    let pattern = wide(pattern);
    let n = unsafe {
        let format = if date { GetDateFormatW } else { GetTimeFormatW };
        format(0x0400, 0, t, pattern.as_ptr(), buf.as_mut_ptr(), buf.len() as i32)
    };
    String::from_utf16_lossy(&buf[..n.saturating_sub(1).max(0) as usize])
}

impl Format {
    fn render(self, t: &SYSTEMTIME, (mut time, mut date): (String, String)) -> (String, String) {
        let (y, m, d) = (t.wYear, t.wMonth, t.wDay);
        if self.hour == 12 {
            time = localized(t, if self.seconds { "hh:mm:ss tt" } else { "hh:mm tt" }, false);
        } else if self.hour == 24 {
            time = format!("{:02}:{:02}", t.wHour, t.wMinute);
            if self.seconds {
                time.push_str(&format!(":{:02}", t.wSecond));
            }
        }
        date = match self.date {
            1 => format!("{y:04}-{m:02}-{d:02}"),
            2 => format!("{d:02}/{m:02}/{y:04}"),
            3 => format!("{}/{m:02}/{d:02}", if y > 1911 { y - 1911 } else { y }),
            _ => date,
        };
        if self.weekday {
            date.push_str(&format!(" {}", localized(t, "ddd", true)));
        }
        if self.date_first {
            std::mem::swap(&mut time, &mut date);
        }
        if self.inline {
            return (format!("{time}  {date}"), String::new());
        }
        (time, date)
    }
}

pub(crate) fn render(t: &SYSTEMTIME, original: (String, String), _side: bool) -> (String, String) {
    CURRENT.get().render(t, original)
}

pub(crate) fn one_line() -> bool {
    CURRENT.get().inline
}

pub(crate) fn custom_time() -> bool {
    CURRENT.get().hour != 0
}

pub(crate) fn hour_mode() -> u8 {
    CURRENT.get().hour
}

pub(crate) fn toggle_seconds() {
    let f = CURRENT.get();
    save(Format { seconds: !f.seconds, ..f });
}

pub(crate) fn seconds() -> bool {
    if custom_time() { CURRENT.get().seconds } else { SHOW_SECONDS.get() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midnight_leap_day_and_era() {
        let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
        t.wYear = 2024;
        t.wMonth = 2;
        t.wDay = 29;
        let f = Format { hour: 12, date: 3, seconds: true, ..Format::default() };
        let (time, date) = f.render(&t, ("old".into(), "old".into()));
        assert!(time.contains("12:00:00"));
        assert_eq!(date, "113/02/29");
        t.wYear = 1911;
        assert_eq!(f.render(&t, Default::default()).1, "1911/02/29");
    }

    #[test]
    fn single_line_survives_the_side_bar() {
        let t = unsafe { std::mem::zeroed() };
        let old = ("08:12".into(), "date".into());
        CURRENT.set(Format { inline: true, ..Format::default() });
        assert_eq!(render(&t, old.clone(), true), ("08:12  date".into(), String::new()));
        CURRENT.set(Format::default());
        assert_eq!(render(&t, old, true), ("08:12".into(), "date".into()));
    }

    #[test]
    fn default_and_compact() {
        let t = unsafe { std::mem::zeroed() };
        let old = ("08:12".into(), "date".into());
        assert_eq!(Format::default().render(&t, old.clone()), old);
        let f = Format { inline: true, ..Format::default() };
        assert_eq!(f.render(&t, old), ("08:12  date".into(), String::new()));
    }
}
