//! Clock display format persistence and rendering helpers (consumed by `clock.rs`, `appmenu/clock.rs`,
//! `fly/cal_clock.rs`, `paint/side_clock*.rs`, and NativeBar Studio Pillar 2).

use super::*;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Format {
    pub(super) hour: u8,
    pub(super) date: u8,
    pub(super) seconds: bool,
    // Old clock files leave this bit unset. An explicit off must win even if Windows displays seconds.
    pub(super) explicit_seconds: bool,
    pub(super) weekday: bool,
    pub(super) inline: bool,
    pub(super) date_first: bool,
}

pub(super) const FILE: &str = "nativebar-clock.txt";

thread_local! {
    static CURRENT: Cell<Format> = Cell::new(load());
}

fn path() -> Option<PathBuf> {
    if let Some(p) = nativebar_common::profile::trial_option_path(FILE) { return Some(p); }
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(FILE))
}

fn load() -> Format {
    let raw = path().and_then(|p| std::fs::read(p).ok()).unwrap_or_default();
    decode(&raw)
}

fn decode(raw: &[u8]) -> Format {
    match raw {
        [1, hour @ (0 | 12 | 24), date @ 0..=4, flags @ 0..=31] => Format {
            hour: *hour,
            date: *date,
            seconds: flags & 1 != 0,
            explicit_seconds: flags & 16 != 0,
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

impl Format {
    pub(super) fn with_seconds(self, seconds: bool) -> Self {
        Self { seconds, explicit_seconds: self.hour == 0 || self.explicit_seconds, ..self }
    }

    pub(super) fn encode(self) -> Vec<u8> {
        let flags = self.seconds as u8 | (self.weekday as u8) << 1 | (self.inline as u8) << 2
            | (self.date_first as u8) << 3 | (self.explicit_seconds as u8) << 4;
        vec![1, self.hour, self.date, flags]
    }

    pub(super) fn patch(self) -> ConfigPatch {
        ConfigPatch::default().user_file(FILE, Some(self.encode()))
    }
}

pub(crate) fn toggle_seconds() {
    unsafe { wnd::toggle_seconds(); }
}

pub(crate) fn reload() -> bool {
    let next = load();
    CURRENT.replace(next) != next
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
            4 => format!("{m:02}/{d:02}/{y:04}"),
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
    render_with_lunar(t, original, crate::opt(Opt::ShowLunar) != 0)
}

pub(crate) fn render_with_lunar(t: &SYSTEMTIME, original: (String, String), show_lunar: bool) -> (String, String) {
    let (time, mut date) = CURRENT.get().render(t, original);
    if show_lunar {
        if let Some(ld) = crate::lunar::from_solar(t.wYear as i32, t.wMonth as i32, t.wDay as i32) {
            let tag = ld.solar_term.or(ld.festival).map(str::to_string).unwrap_or_else(|| format!("{}{}", ld.month_short, ld.day_name));
            if CURRENT.get().inline {
                return (format!("{time} · {tag}"), String::new());
            }
            if date.is_empty() {
                date = tag;
            } else {
                date.push_str(&format!(" · {tag}"));
            }
        }
    }
    (time, date)
}

pub(crate) fn one_line() -> bool {
    CURRENT.get().inline
}

pub(crate) fn hour_mode() -> u8 {
    CURRENT.get().hour
}

fn effective_seconds(format: Format, system: bool) -> bool {
    format.seconds || (format.hour == 0 && !format.explicit_seconds && system)
}

pub(crate) fn seconds() -> bool {
    shows_seconds(CURRENT.get())
}

pub(super) fn shows_seconds(format: Format) -> bool {
    effective_seconds(format, SHOW_SECONDS.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_seconds_override_both_system_values_and_survive_a_trial() {
        let legacy = decode(&[1, 0, 0, 0]);
        assert!(effective_seconds(legacy, true));
        assert!(!effective_seconds(legacy, false));
        for system in [true, false] {
            for want in [false, true] {
                let f = legacy.with_seconds(want);
                assert_eq!(effective_seconds(decode(&f.encode()), system), want);
            }
        }
    }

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

    #[test]
    fn mdy_and_lunar_suffix_format_cleanly() {
        let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
        t.wYear = 2026;
        t.wMonth = 12;
        t.wDay = 22;
        CURRENT.set(Format { date: 4, ..Format::default() });
        let (_, d_plain) = render_with_lunar(&t, ("09:00".into(), "old".into()), false);
        assert_eq!(d_plain, "12/22/2026");
        let (_, d_lunar) = render_with_lunar(&t, ("09:00".into(), "old".into()), true);
        assert!(d_lunar.starts_with("12/22/2026 · "), "got {d_lunar}");
        assert!(d_lunar.contains("冬至"), "got {d_lunar}");
        CURRENT.set(Format::default());
    }

    #[test]
    fn system_time_seconds_toggle_takes_effect_without_custom_hour_mode() {
        let prev = CURRENT.get();
        let prev_sys = SHOW_SECONDS.get();
        SHOW_SECONDS.set(false);
        CURRENT.set(Format { hour: 0, seconds: true, ..Format::default() });
        assert!(seconds());
        let mut t: SYSTEMTIME = unsafe { std::mem::zeroed() };
        (t.wYear, t.wMonth, t.wDay) = (2026, 1, 2);
        (t.wHour, t.wMinute, t.wSecond) = (9, 8, 7);
        let (tm, _) = unsafe { crate::clock_texts_for(&t, 0x0409, true, seconds()) };
        assert_eq!(tm, "09:08:07");
        SHOW_SECONDS.set(prev_sys);
        CURRENT.set(prev);
    }
}
