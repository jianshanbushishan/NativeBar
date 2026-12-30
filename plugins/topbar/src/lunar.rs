//! Pure offline Chinese Lunar calendar (1901-2100), 24 solar terms, and common festivals.
//! Table values are verified against Windows `System.Globalization.ChineseLunisolarCalendar`.

/// Bit-packed lunar year entry for years 1901..=2100:
/// - bits 0..13: month-length mask (bit `m-1` = 1 for 30 days, 0 for 29 days)
/// - bits 13..17: 1-based leap month index in the year (0 = none; index `leap` is leap month `leap - 1`)
/// - bits 17..22: Gregorian day of Lunar New Year (1..=31)
/// - bit 22: Gregorian month of Lunar New Year minus 1 (0 = Jan, 1 = Feb)
const LUNAR_YEARS: [u32; 200] = [
    0x660752, 0x500EA5, 0x3AD64A, 0x60064B, 0x480A9B, 0x32B556, 0x5A056A, 0x440B59, 0x2C7752, 0x540752,
    0x3CFB25, 0x640B25, 0x4C0A4B, 0x34D4AB, 0x5C02AD, 0x46056B, 0x2E6B69, 0x560DA9, 0x431D92, 0x680E92,
    0x500D25, 0x38DA4D, 0x600A56, 0x4A02B6, 0x30B5B5, 0x5A06D4, 0x440EA9, 0x2E7E92, 0x540E92, 0x3CED26,
    0x62052B, 0x4C0A57, 0x34D2B6, 0x5C0B5A, 0x4806D4, 0x308EC9, 0x560749, 0x3F1693, 0x660A93, 0x50052B,
    0x36EA5B, 0x5E0AAD, 0x4A056A, 0x32BB55, 0x5A0BA4, 0x440B49, 0x2C7A93, 0x540A95, 0x3B152D, 0x620536,
    0x4C0AAD, 0x36D5AA, 0x5C05B2, 0x460DA5, 0x309D4A, 0x580D4A, 0x3F2A95, 0x640A97, 0x500556, 0x38EAB5,
    0x5E0AD5, 0x4A06D2, 0x32AEA5, 0x5A0EA5, 0x44064A, 0x2A8C97, 0x520A9B, 0x3D155A, 0x62056A, 0x4C0B69,
    0x36D752, 0x5E0B52, 0x460B25, 0x2EB64B, 0x560A4B, 0x3F34AB, 0x6402AD, 0x4E056D, 0x38EB69, 0x600DA9,
    0x4A0D92, 0x32BD25, 0x5A0D25, 0x457A4D, 0x680A56, 0x5202B6, 0x3AE5B5, 0x6206D5, 0x4C0EA9, 0x36DE92,
    0x5E0E92, 0x480D26, 0x2E8A56, 0x540A57, 0x3F34D6, 0x66035A, 0x4E06D5, 0x38D6C9, 0x600749, 0x4A0693,
    0x30B52B, 0x58052B, 0x420A5B, 0x2C755A, 0x52056A, 0x3B1B55, 0x640BA4, 0x4E0B49, 0x34DA93, 0x5C0A95,
    0x46052D, 0x2EAAAD, 0x540AB5, 0x3F55AA, 0x6605D2, 0x500DA5, 0x38FD4A, 0x600D4A, 0x4A0C95, 0x32B52E,
    0x580556, 0x420AB5, 0x2C75B2, 0x5406D2, 0x3AEEA5, 0x620725, 0x4C064B, 0x34CC97, 0x5A0CAB, 0x46055A,
    0x2E8AD6, 0x560B69, 0x3F9752, 0x660B52, 0x500B25, 0x38FA4B, 0x5E0A4B, 0x4804AB, 0x30C55B, 0x5805AD,
    0x420B6A, 0x2C7B52, 0x540D92, 0x3D1D25, 0x620D25, 0x4C0A55, 0x34D4AD, 0x5C04B6, 0x4405B5, 0x2E8DAA,
    0x560EC9, 0x433E92, 0x660E92, 0x500D26, 0x38EA56, 0x5E0A57, 0x4804D6, 0x30A6D5, 0x580755, 0x440749,
    0x2A8E93, 0x520693, 0x3B152B, 0x62052B, 0x4A0A5B, 0x34D55A, 0x5C056A, 0x460B65, 0x2EB74A, 0x560B4A,
    0x3F3A95, 0x660A95, 0x4E052D, 0x36EAAD, 0x5E0AB5, 0x4A05AA, 0x30ABA5, 0x580DA5, 0x440D4A, 0x2C9C95,
    0x520C96, 0x3B194E, 0x620556, 0x4C0AB5, 0x34D5B2, 0x5C06D2, 0x460EA5, 0x30AE4A, 0x54064B, 0x3D2C97,
    0x6404AB, 0x4E055B, 0x36EAD6, 0x5E0B6A, 0x4A0752, 0x32B725, 0x580B25, 0x420A8B, 0x2A749B, 0x5204AB,
];

const STEMS: [&str; 10] = ["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"];
const BRANCHES: [&str; 12] = ["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"];
const ZODIACS: [&str; 12] = ["鼠", "牛", "虎", "兔", "龙", "蛇", "马", "羊", "猴", "鸡", "狗", "猪"];
const LUNAR_MONTHS: [&str; 12] = ["正月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "十一月", "腊月"];
const LUNAR_MONTHS_SHORT: [&str; 12] = ["正月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "冬月", "腊月"];
const LUNAR_DAYS: [&str; 31] = [
    "", "初一", "初二", "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十",
    "十一", "十二", "十三", "十四", "十五", "十六", "十七", "十八", "十九", "二十",
    "廿一", "廿二", "廿三", "廿四", "廿五", "廿六", "廿七", "廿八", "廿九", "三十",
];

const TERM_NAMES: [&str; 24] = [
    "小寒", "大寒", "立春", "雨水", "惊蛰", "春分", "清明", "谷雨",
    "立夏", "小满", "芒种", "夏至", "小暑", "大暑", "立秋", "处暑",
    "白露", "秋分", "寒露", "霜降", "立冬", "小雪", "大雪", "冬至",
];
const TERM_C: [f64; 24] = [
    5.4055, 20.12, 3.87, 18.73, 5.63, 20.646, 4.81, 20.1,
    5.52, 21.04, 5.678, 21.37, 7.108, 22.83, 7.5, 23.13,
    7.646, 23.042, 8.318, 23.438, 7.438, 22.36, 7.18, 21.94,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LunarDate {
    pub(crate) year: i32,
    pub(crate) month: u32,
    pub(crate) day: u32,
    pub(crate) is_leap: bool,
    pub(crate) ganzhi_zodiac: String,
    pub(crate) month_name: String,
    pub(crate) month_short: String,
    pub(crate) day_name: &'static str,
    pub(crate) festival: Option<&'static str>,
    pub(crate) solar_term: Option<&'static str>,
}

impl LunarDate {
    pub(crate) fn cell_label(&self) -> String {
        if let Some(f) = self.festival {
            return f.to_string();
        }
        if let Some(t) = self.solar_term {
            return t.to_string();
        }
        if self.day == 1 {
            return self.month_short.clone();
        }
        self.day_name.to_string()
    }

    pub(crate) fn is_highlight(&self) -> bool {
        self.festival.is_some() || self.solar_term.is_some()
    }

    pub(crate) fn badge_tag(&self) -> Option<&'static str> {
        self.festival.or(self.solar_term)
    }

    pub(crate) fn month_day(&self) -> String {
        format!("{}{}", self.month_name, self.day_name)
    }
}

/// Days since 1970-01-01 for a Gregorian civil date (Howard Hinnant's algorithm).
pub(crate) fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = y - i32::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u32;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i32 - 719_468
}

/// Inverse of `days_from_civil`: returns `(year, month, day)`.
pub(crate) fn civil_from_days(z: i32) -> (i32, i32, i32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i32 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i32::from(m <= 2), m as i32, d as i32)
}

fn unpack_year(ly: i32) -> Option<(u32, u32, u32, i32)> {
    let idx = usize::try_from(ly - 1901).ok()?;
    let entry = *LUNAR_YEARS.get(idx)?;
    let mask = entry & 0x1FFF;
    let leap = (entry >> 13) & 0xF;
    let ny_day = (entry >> 17) & 0x1F;
    let ny_month = ((entry >> 22) & 0x1) + 1;
    let ny_civil = days_from_civil(ly, ny_month, ny_day);
    Some((mask, leap, if leap > 0 { 13 } else { 12 }, ny_civil))
}

fn solar_festival(m: i32, d: i32) -> Option<&'static str> {
    match (m, d) {
        (1, 1) => Some("元旦"),
        (2, 14) => Some("情人节"),
        (3, 8) => Some("妇女节"),
        (5, 1) => Some("劳动节"),
        (6, 1) => Some("儿童节"),
        (10, 1) => Some("国庆节"),
        (12, 25) => Some("圣诞"),
        _ => None,
    }
}

fn lunar_festival(month: u32, day: u32, is_leap: bool, month_days: i32) -> Option<&'static str> {
    if is_leap {
        return None;
    }
    if month == 12 && day as i32 == month_days {
        return Some("除夕");
    }
    match (month, day) {
        (1, 1) => Some("春节"),
        (1, 15) => Some("元宵"),
        (2, 2) => Some("龙抬头"),
        (5, 5) => Some("端午"),
        (7, 7) => Some("七夕"),
        (7, 15) => Some("中元"),
        (8, 15) => Some("中秋"),
        (9, 9) => Some("重阳"),
        (12, 8) => Some("腊八"),
        (12, 23) => Some("小年"),
        _ => None,
    }
}

/// 24 solar term name for a Gregorian date in 2000..=2099.
pub(crate) fn solar_term(y: i32, m: i32, d: i32) -> Option<&'static str> {
    if !(2000..=2099).contains(&y) || !(1..=12).contains(&m) {
        return None;
    }
    let yy = y - 2000;
    let idx1 = (m as usize - 1) * 2;
    let idx2 = idx1 + 1;
    let leap_adjust = |idx: usize| (if idx <= 1 { yy - 1 } else { yy }).div_euclid(4);
    let day1 = ((yy as f64) * 0.2422 + TERM_C[idx1]).floor() as i32 - leap_adjust(idx1);
    let day2 = ((yy as f64) * 0.2422 + TERM_C[idx2]).floor() as i32 - leap_adjust(idx2);
    if d == day1 {
        Some(TERM_NAMES[idx1])
    } else if d == day2 {
        Some(TERM_NAMES[idx2])
    } else {
        None
    }
}

pub(crate) fn from_solar(y: i32, m: i32, d: i32) -> Option<LunarDate> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let target = days_from_civil(y, m as u32, d as u32);
    let (_, _, _, ny_this) = unpack_year(y)?;
    let ly = if target < ny_this { y - 1 } else { y };
    let (mask, leap, months, ny_civil) = unpack_year(ly)?;
    let mut offset = target - ny_civil;
    if offset < 0 {
        return None;
    }

    let mut month_idx = 1u32;
    let mut month_days = 29i32;
    for i in 1..=months {
        month_days = if ((mask >> (i - 1)) & 1) != 0 { 30 } else { 29 };
        if offset < month_days {
            month_idx = i;
            break;
        }
        offset -= month_days;
    }

    let (is_leap, lunar_month) = if leap > 0 {
        if month_idx == leap {
            (true, month_idx - 1)
        } else if month_idx > leap {
            (false, month_idx - 1)
        } else {
            (false, month_idx)
        }
    } else {
        (false, month_idx)
    };
    if !(1..=12).contains(&lunar_month) {
        return None;
    }
    let lunar_day = (offset + 1) as u32;
    let stem_idx = (ly - 4).rem_euclid(10) as usize;
    let branch_idx = (ly - 4).rem_euclid(12) as usize;
    let ganzhi_zodiac = format!("{}{}{}年", STEMS[stem_idx], BRANCHES[branch_idx], ZODIACS[branch_idx]);
    let prefix = if is_leap { "闰" } else { "" };
    let month_name = format!("{prefix}{}", LUNAR_MONTHS[lunar_month as usize - 1]);
    let month_short = format!("{prefix}{}", LUNAR_MONTHS_SHORT[lunar_month as usize - 1]);
    let day_name = LUNAR_DAYS.get(lunar_day as usize).copied().unwrap_or("");
    let festival = lunar_festival(lunar_month, lunar_day, is_leap, month_days).or_else(|| solar_festival(m, d));
    let term = solar_term(y, m, d);

    Some(LunarDate {
        year: ly,
        month: lunar_month,
        day: lunar_day,
        is_leap,
        ganzhi_zodiac,
        month_name,
        month_short,
        day_name,
        festival,
        solar_term: term,
    })
}

/// Lunar month span label for a Gregorian month header (e.g., `"十月 – 十一月"` or `"腊月"`).
pub(crate) fn month_span(y: i32, m: i32, dim: i32) -> String {
    match (from_solar(y, m, 1), from_solar(y, m, dim)) {
        (Some(a), Some(b)) if a.month_name == b.month_name => a.month_name,
        (Some(a), Some(b)) => format!("{} – {}", a.month_name, b.month_name),
        (Some(a), None) => a.month_name,
        (None, Some(b)) => b.month_name,
        (None, None) => String::new(),
    }
}

/// Localized short weekday name (`"周一"`..`"周日"` in zh, `"Mo"`..`"Su"` in en).
pub(crate) fn weekday_short(y: i32, m: i32, d: i32) -> &'static str {
    let dow = (days_from_civil(y, m as u32, d as u32) + 3).rem_euclid(7) as usize; // Monday = 0
    [
        t!("Пн", "Mo", ar: "إث", ja: "月", pt: "Seg", zh: "周一", tw: "週一", es: "Lu", de: "Mo", fr: "Lu", tr: "Pt", ko: "월", uk: "Пн", pl: "Pn"),
        t!("Вт", "Tu", ar: "ثل", ja: "火", pt: "Ter", zh: "周二", tw: "週二", es: "Ma", de: "Di", fr: "Ma", tr: "Sa", ko: "화", uk: "Вт", pl: "Wt"),
        t!("Ср", "We", ar: "أر", ja: "水", pt: "Qua", zh: "周三", tw: "週三", es: "Mi", de: "Mi", fr: "Me", tr: "Ça", ko: "수", uk: "Ср", pl: "Śr"),
        t!("Чт", "Th", ar: "خم", ja: "木", pt: "Qui", zh: "周四", tw: "週四", es: "Ju", de: "Do", fr: "Je", tr: "Pe", ko: "목", uk: "Чт", pl: "Cz"),
        t!("Пт", "Fr", ar: "جم", ja: "金", pt: "Sex", zh: "周五", tw: "週五", es: "Vi", de: "Fr", fr: "Ve", tr: "Cu", ko: "금", uk: "Пт", pl: "Pt"),
        t!("Сб", "Sa", ar: "سب", ja: "土", pt: "Sáb", zh: "周六", tw: "週六", es: "Sá", de: "Sa", fr: "Sa", tr: "Ct", ko: "토", uk: "Сб", pl: "So"),
        t!("Вс", "Su", ar: "أح", ja: "日", pt: "Dom", zh: "周日", tw: "週日", es: "Do", de: "So", fr: "Di", tr: "Pz", ko: "일", uk: "Нд", pl: "Nd"),
    ][dow]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verified_dates_solar_terms_festivals_and_leap_month() {
        let d = from_solar(2026, 12, 28).unwrap();
        assert_eq!(d.ganzhi_zodiac, "丙午马年");
        assert_eq!(d.month_day(), "十一月二十");
        assert_eq!(d.cell_label(), "二十");

        assert_eq!(from_solar(2026, 12, 7).unwrap().solar_term, Some("大雪"));
        assert_eq!(from_solar(2026, 12, 22).unwrap().solar_term, Some("冬至"));
        assert_eq!(from_solar(2027, 1, 1).unwrap().festival, Some("元旦"));
        assert_eq!(from_solar(2027, 1, 5).unwrap().solar_term, Some("小寒"));
        assert_eq!(from_solar(2027, 1, 15).unwrap().festival, Some("腊八"));
        assert_eq!(from_solar(2027, 2, 5).unwrap().festival, Some("除夕"));
        assert_eq!(from_solar(2027, 2, 6).unwrap().festival, Some("春节"));

        let leap = from_solar(2025, 7, 25).unwrap();
        assert!(leap.is_leap);
        assert_eq!(leap.month_name, "闰六月");
        assert_eq!(leap.day, 1);
        assert_eq!(leap.cell_label(), "闰六月");

        assert_eq!(month_span(2026, 12, 31), "十月 – 十一月");
        // 2026-12-28 is Monday (index 0 in weekday_short)
        assert_eq!(weekday_short(2026, 12, 28), "Пн");
        assert_eq!(weekday_short(2026, 12, 27), "Вс");
    }

    #[test]
    fn out_of_range_years_return_none() {
        assert!(from_solar(1899, 5, 1).is_none());
        assert!(from_solar(2101, 5, 1).is_none());
        assert!(from_solar(2026, 0, 1).is_none());
    }
}
