//! Read only the numbered schedule in a State Council annual holiday notice.
//! Reject changed wording instead of inferring dates from a partial announcement.

use super::{Date, Period, serial, valid_year};

pub(super) fn compact(html: &str) -> String {
    let mut text = String::new();
    let mut hidden = None;
    let mut parts = html.split('<');
    text.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let Some((tag, body)) = part.split_once('>') else { continue };
        let tag = tag.split_ascii_whitespace().next().unwrap_or_default();
        if let Some(close) = hidden {
            if !tag.eq_ignore_ascii_case(close) { continue; }
            hidden = None;
        } else if tag.eq_ignore_ascii_case("script") {
            hidden = Some("/script");
            continue;
        } else if tag.eq_ignore_ascii_case("style") {
            hidden = Some("/style");
            continue;
        }
        text.push_str(body);
    }
    text.retain(|c| !c.is_whitespace() && !matches!(c, '\u{200b}' | '\u{feff}'));
    for space in ["&nbsp;", "&ensp;", "&emsp;", "&#160;", "&#12288;", "&#x3000;"] {
        if text.contains(space) { text = text.replace(space, ""); }
    }
    text
}

fn number(text: &str) -> Option<(i32, &str)> {
    let len = text.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=2).contains(&len) { return None; }
    Some((text[..len].parse().ok()?, &text[len..]))
}

// Only the second endpoint and subsequent workdays may omit the month.
fn date(year: i32, text: &str, month: Option<i32>) -> Option<(Date, &str)> {
    // New Year can start in December of the preceding year.
    let (year, text) = if let Some(tail) = text.get(4..).and_then(|s| s.strip_prefix('年')) {
        let explicit = text[..4].parse().ok()?;
        if !(year - 1..=year).contains(&explicit) { return None; }
        (explicit, tail)
    } else {
        (year, text)
    };
    let (n, rest) = number(text)?;
    let (m, d, rest) = if let Some(rest) = rest.strip_prefix('月') {
        let (day, rest) = number(rest)?;
        (n, day, rest)
    } else {
        (month?, n, rest)
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) { return None; }
    let mut rest = rest.strip_prefix('日')?;
    if let Some(annotation) = rest.strip_prefix(['（', '(']) {
        let (note, tail) = annotation.split_once(['）', ')'])?;
        if note.is_empty() || note.contains(['（', '(', '。', '至']) { return None; }
        rest = tail;
    }
    Some(((year, m, d), rest))
}

fn period<'a>(year: i32, name: &'static str, text: &'a str) -> Option<(Period, &'a str)> {
    let (first, rest) = date(year, text, None)?;
    let (last, rest) = match rest.strip_prefix('至') {
        Some(tail) => date(year, tail, Some(first.1))?,
        None => (first, rest),
    };
    let (summary, mut rest) = rest.strip_prefix("放假")?.split_once('。')?;
    let adjusted = summary.starts_with("调休");
    let summary = summary.strip_prefix("调休").unwrap_or(summary);
    let count = if let Some(total) = summary.strip_prefix(['，', ',']) {
        total.strip_prefix('共')?.strip_suffix('天')?
    } else {
        let total = summary.strip_suffix("，不调休").unwrap_or(summary);
        if adjusted || first != last { return None; }
        total.strip_suffix('天')?
    };
    let (days, trailing) = number(count)?;
    if !trailing.is_empty() || days == 0 || serial(last) - serial(first) + 1 != days {
        return None;
    }
    let mut workdays = Vec::new();
    if adjusted {
        let mut month = None;
        loop {
            let (workday, tail) = date(year, rest, month)?;
            workdays.push(workday);
            if let Some(tail) = tail.strip_prefix("上班。") {
                rest = tail;
                break;
            }
            if workdays.len() >= 3 { return None; }
            month = Some(workday.1);
            rest = tail.strip_prefix(['、', '，', ','])?;
        }
    }
    Some((Period { name, first, last, workdays }, rest))
}

pub(super) fn parse(year: i32, html: &str) -> Option<Vec<Period>> {
    if !(1000..=9999).contains(&year) { return None; }
    let text = compact(html);
    let title = format!("国务院办公厅关于{year}年部分节假日安排的通知");
    let (_, body) = text.split_once(&title)?;
    let mut rest = &body[body.find("一、元旦")?..];
    let mut periods = Vec::with_capacity(7);
    for (ordinal, expected) in [
        ("一、", "元旦"), ("二、", "春节"), ("三、", "清明节"), ("四、", "劳动节"),
        ("五、", "端午节"), ("六、", "中秋节"), ("七、", "国庆节"),
    ] {
        let (heading, tail) = rest.strip_prefix(ordinal)?.split_once(['：', ':'])?;
        let combined = ordinal == "六、" && matches!(heading, "国庆节、中秋节" | "中秋节、国庆节");
        let name = if combined { "国庆节、中秋节" } else if heading == expected { expected } else { return None };
        let (entry, tail) = period(year, name, tail)?;
        periods.push(entry);
        rest = tail;
        if combined { break; }
    }
    if !rest.is_empty() && !["节假日期间", "鼓励", "国务院办公厅"].iter().any(|s| rest.starts_with(s)) {
        return None;
    }
    valid_year(year, &periods).then_some(periods)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const NOTICE_2025: &str = "
        <h1>国务院办公厅关于2025年<br>部分节假日安排的通知</h1>
        <p>一、元旦：1月1日（周三）放假1天，不调休。</p>
        <p>二、春节：1月28日（农历除夕、周二）至2月4日（农历正月初七、周二）放假调休，共8天。
        1月26日（周日）、2月8日（周六）上班。</p>
        三、清明节：4月4日至6日放假，共3天。
        四、劳动节：5月1日至5日放假调休，共5天。4月27日上班。
        五、端午节：5月31日至6月2日放假，共3天。
        六、国庆节、中秋节：10月1日至8日放假调休，共8天。9月28日、10月11日上班。
        节假日期间，各地区……";

    pub(in crate::cn_holidays) const NOTICE_2026: &str = "
        国务院办公厅关于2026年部分节假日安排的通知
        一、<strong>元旦：</strong>1月1日（周四）至3日（周六）放假调休，共3天。1月4日（周日）上班。
        二、春节：2月15日（农历腊月二十八、周日）至23日（农历正月初七、周一）放假调休，共9天。
        2月14日（周六）、2月28日（周六）上班。
        三、清明节：4月4日至6日放假，共3天。
        四、劳动节：5月1日至5日放假调休，共5天。5月9日上班。
        五、端午节：6月19日至21日放假，共3天。
        六、中秋节：9月25日至27日放假，共3天。
        七、国庆节：10月1日至7日放假调休，共7天。9月20日、10月10日上班。";

    const NOTICE_2027: &str = "
        国务院办公厅关于&nbsp;2027&nbsp;年部分节假日安排的通知
        一、元旦：1月1日至3日放假，共3天。
        二、春节：2月5日（农历除夕、周五）至13日（农历正月初八、周六）放假调休，共9天。
        1月31日（周日）、2月14日（周日）上班。
        三、清明节：4月3日至5日放假，共3天。
        四、劳动节：5月1日至5日放假调休，共5天。5月8日上班。
        五、端午节：6月9日（周三）放假，共1天。
        六、中秋节：9月15日（周三）放假，共1天。
        七、国庆节：10月1日至7日放假调休，共7天。9月26日、10月9日上班。
        鼓励单位和个人……";

    #[test]
    fn parses_combined_break_and_cross_month_ranges() {
        let periods = parse(2025, NOTICE_2025).unwrap();
        assert_eq!(periods.len(), 6);
        assert_eq!(periods[1].last, (2025, 2, 4));
        assert_eq!(periods[4].last, (2025, 6, 2));
        assert_eq!(periods[5].name, "国庆节、中秋节");
    }

    #[test]
    fn supports_explicit_years_for_new_year() {
        let notice = NOTICE_2026.replace("1月1日（周四）至3日（周六）", "2025年12月30日至2026年1月1日");
        assert_eq!(parse(2026, &notice).unwrap()[0].first, (2025, 12, 30));
    }

    #[test]
    fn parses_make_up_workdays_and_single_day_breaks() {
        let periods = parse(2026, NOTICE_2026).unwrap();
        assert_eq!(periods[1].workdays, [(2026, 2, 14), (2026, 2, 28)]);
        assert_eq!(periods[6].workdays, [(2026, 9, 20), (2026, 10, 10)]);
        let periods = parse(2027, NOTICE_2027).unwrap();
        assert_eq!(periods[1].workdays, [(2027, 1, 31), (2027, 2, 14)]);
        assert_eq!(periods[4].first, periods[4].last);
        assert!(periods[5].workdays.is_empty());
    }

    #[test]
    fn rejects_incomplete_or_inconsistent_notices() {
        assert!(parse(2027, NOTICE_2026).is_none());
        for (old, new) in [
            ("共9天", "共8天"), ("1月4日（周日）上班。", ""), ("六、中秋节", "六、清明节"),
            ("2月28日", "2月30日"), ("2月28日", "2月14日"), ("9月20日", "9月26日"),
            ("10月10日上班。", ""), ("10月10日上班。", "10月10日上班。10月11日上班。"),
        ] {
            assert!(parse(2026, &NOTICE_2026.replace(old, new)).is_none(), "{old} -> {new}");
        }
    }
}
