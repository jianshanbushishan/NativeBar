//! Poll the official policy index on the existing minute pulse. No network, file access
//! or HTML parsing in the window thread. Keep the last good notice for each year.
use super::{CURRENT, notice};
use std::collections::BTreeMap;
use std::io::Read;
use std::sync::{Arc, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}};
use std::time::{SystemTime, UNIX_EPOCH};

const INDEX: &str = "/zhengce/zuixin/ZUIXINZHENGCE.json";
const DAY: u64 = 86_400;
const RETRY: u64 = 6 * 3600;
const MAX_CACHE: usize = 256 * 1024;
static BUSY: AtomicBool = AtomicBool::new(false);
static NEXT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn tick(year: i32) {
    if nativebar_common::lang!() != nativebar_common::Lang::Zh || !(2025..=2099).contains(&year) { return; }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    if (1..=DAY).contains(&NEXT.load(Relaxed).saturating_sub(now)) { return; }
    crate::shared::spawn_one(&BUSY, move || {
        const FILE: &str = "nativebar-cn-holidays.txt";
        let path = nativebar_common::ipc::sandbox_config_root()
            .map_or_else(|| crate::appdata_file(FILE), |root| root.join("user").join(FILE));
        let mut cache = nativebar_common::launch::as_user(|| read_cache(&path)).flatten().unwrap_or_default();
        if NEXT.load(Relaxed) == 0 && !cache.bodies.is_empty() { cache.publish(); }
        if let Some(next) = cache.deadline(now) {
            NEXT.store(next, Relaxed);
            return;
        }
        let previous = cache.bodies.clone();
        let ok = cache.update(year, get);
        cache.checked = if ok { now } else { 0 };
        if ok || cache.bodies != previous {
            cache.publish();
            let text = cache.encode();
            if text.len() <= MAX_CACHE && path.is_absolute() {
                let _ = nativebar_common::launch::as_user(|| nativebar_common::style::write_atomic_bytes(&path, text.as_bytes()));
            }
        }
        NEXT.store(now + if ok { DAY } else { RETRY }, Relaxed);
    });
}

fn get(path: &str) -> Option<String> {
    let limit = if path == INDEX { 1024 * 1024 } else { 96 * 1024 };
    crate::https::get("www.gov.cn", path, 443, limit, false)
}

// Accept only the canonical policy article path, never redirects or arbitrary index URLs.
fn article_path(url: &str) -> Option<&str> {
    let path = url.strip_prefix("https://www.gov.cn")?;
    let (month, file) = path.strip_prefix("/zhengce/content/")?.split_once('/')?;
    let id = file.strip_prefix("content_")?.strip_suffix(".htm")?;
    (month.len() == 6 && month.bytes().all(|c| c.is_ascii_digit())
        && (6..=10).contains(&id.len()) && id.bytes().all(|c| c.is_ascii_digit())).then_some(path)
}

fn articles(json: &str, year: i32) -> Option<BTreeMap<i32, String>> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "UPPERCASE")]
    struct Article {
        title: Option<String>,
        url: Option<String>,
    }
    let rows: Vec<Article> = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    let mut paths = BTreeMap::new();
    for row in rows {
        let Some(n) = row.title.as_deref().and_then(|s| s.strip_prefix("国务院办公厅关于"))
            .and_then(|s| s.strip_suffix("年部分节假日安排的通知"))
            .and_then(|s| s.parse::<i32>().ok()) else { continue };
        if !(year..=year + 1).contains(&n) || paths.contains_key(&n) { continue; }
        paths.insert(n, article_path(row.url.as_deref()?)?.to_owned());
    }
    Some(paths)
}

fn read_cache(path: &std::path::Path) -> Option<Cache> {
    if !path.is_absolute() { return None; }
    let mut raw = String::new();
    std::fs::File::open(path).ok()?.take(MAX_CACHE as u64 + 1).read_to_string(&mut raw).ok()?;
    (raw.len() <= MAX_CACHE).then(|| Cache::decode(&raw))
}

#[derive(Default)]
struct Cache {
    checked: u64,
    bodies: BTreeMap<i32, String>,
}

impl Cache {
    fn encode(&self) -> String {
        use std::fmt::Write;
        let mut out = format!("v1\t{}\n", self.checked);
        for (year, body) in &self.bodies { let _ = writeln!(out, "{year}\t{body}"); }
        out
    }

    fn decode(raw: &str) -> Self {
        let mut lines = raw.lines();
        let checked = lines.next().and_then(|s| s.strip_prefix("v1\t")?.parse().ok()).unwrap_or(0);
        let mut cache = Self { checked, ..Self::default() };
        for line in lines {
            let Some((year, body)) = line.split_once('\t') else { cache.checked = 0; continue };
            if let Ok(year) = year.parse() && notice::parse(year, body).is_some() {
                cache.bodies.insert(year, body.to_owned());
            } else { cache.checked = 0; }
        }
        cache
    }

    fn deadline(&self, now: u64) -> Option<u64> {
        (!self.bodies.is_empty() && now.checked_sub(self.checked)? < DAY).then(|| self.checked + DAY)
    }

    fn update(&mut self, year: i32, get: impl Fn(&str) -> Option<String>) -> bool {
        let Some(paths) = get(INDEX).and_then(|s| articles(&s, year)) else { return false };
        let mut complete = paths.contains_key(&year);
        for (year, path) in paths {
            let body = get(&path).and_then(|html| {
                let (_, content) = html.split_once("id=\"UCAP-CONTENT\"")?;
                let (_, content) = content.split_once('>')?;
                let text = notice::compact(content.split_once("</div>")?.0);
                notice::parse(year, &text).map(|_| text)
            });
            if let Some(text) = body {
                self.bodies.insert(year, text);
            } else { complete = false; }
        }
        complete
    }

    fn publish(&self) {
        let mut schedule = (*super::snapshot()).clone();
        for (&year, text) in &self.bodies {
            if let Some(periods) = notice::parse(year, text) { schedule.replace(year, periods); }
        }
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(schedule);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{Schedule, notice::tests::NOTICE_2026};

    #[test]
    fn index_discovers_next_year_and_a_partial_notice_never_overwrites_it() {
        let index = r#"[{"TITLE":null},{"TITLE":"其他政策","URL":null},
            {"TITLE":"国务院办公厅关于2026年部分节假日安排的通知",
             "URL":"https://www.gov.cn/zhengce/content/202511/content_7047090.htm"}]"#;
        let mut cache = Cache::default();
        let update = |c: &mut Cache, body: &str| c.update(2026, |path| match path {
            INDEX => Some(index.to_owned()),
            "/zhengce/content/202511/content_7047090.htm" => Some(format!(r#"<div id="UCAP-CONTENT">{body}</div>"#)),
            _ => panic!("unexpected article"),
        });
        assert!(articles(index, 2025).unwrap().contains_key(&2026));
        assert!(update(&mut cache, NOTICE_2026));
        let valid = cache.encode();
        assert!(!update(&mut cache, "一、元旦："));
        assert_eq!(cache.encode(), valid);
    }

    #[test]
    fn only_canonical_government_notices_are_read() {
        let url = "https://www.gov.cn/zhengce/content/202611/content_7085101.htm";
        assert!(article_path(url).is_some());
        assert!(article_path(&url.replace("gov.cn", "gov.cn.example")).is_none());
        assert!(article_path(&url.replace("202611", "../202611")).is_none());
        assert!(article_path(&url.replace("https:", "http:")).is_none());
        assert!(article_path(&format!("{url}?foo")).is_none());
    }

    #[test]
    fn refresh_failure_keeps_the_cached_year_and_clock_changes_cannot_pin_it() {
        let mut cache = Cache::default();
        cache.bodies.insert(2026, notice::compact(NOTICE_2026));
        cache.checked = 100_000;
        let mut restored = Cache::decode(&cache.encode());
        assert_eq!(restored.deadline(100_001), Some(100_000 + DAY));
        assert_eq!(restored.deadline(99_999), None);
        assert_eq!(restored.deadline(100_000 + DAY), None);
        assert!(!restored.update(2026, |_| None));
        assert_eq!(restored.bodies, cache.bodies);
        assert!(Cache::decode(&cache.encode().replace("共9天", "共8天")).bodies.is_empty());
    }

    #[test]
    #[ignore = "uses the live State Council policy index"]
    fn live_government_notices_match_the_offline_calendar() {
        let mut cache = Cache::default();
        let read = |path: &str| {
            eprintln!("GET {path}");
            let body = get(path)?;
            eprintln!("received {} bytes", body.len());
            Some(body)
        };
        assert!(cache.update(2025, read));
        assert!(cache.update(2026, read));
        for year in 2025..=2027 {
            let periods = notice::parse(year, &cache.bodies[&year]).unwrap();
            let mut expected = Schedule::builtin().0;
            expected.retain(|p| p.last.0 == year);
            assert_eq!(periods, expected);
        }
    }
}
