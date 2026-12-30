//! Lightweight weather data for the Start Menu card & Studio Location: 8 curated city presets,
//! 72-city offline gazetteer, async Open-Meteo Geocoding + Forecast via dynamically-loaded
//! `winhttp.dll` (zero external crate dependencies), local disk cache, and graceful offline fallback.

#[cfg(not(test))]
use std::ffi::c_void;
use std::fmt::Write as _;
#[cfg(not(test))]
use std::sync::atomic::AtomicBool;
#[cfg(not(test))]
use std::time::Duration;
use std::{sync::{Mutex, atomic::{AtomicU64, Ordering::Relaxed}}, time::Instant};
#[cfg(not(test))]
use winrust_common::style::{read_or_missing, write_atomic_bytes};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WeatherKind { Clear, PartlyCloudy, Cloudy, Rain, Snow }

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct CityPreset {
    pub(crate) name: &'static str, pub(crate) lat: f32, pub(crate) lon: f32,
    pub(crate) fallback_temp: i32, pub(crate) fallback_hi: i32, pub(crate) fallback_lo: i32,
    pub(crate) fallback_kind: WeatherKind, pub(crate) fallback_aqi: &'static str,
    pub(crate) fallback_hum: u8, pub(crate) fallback_wind: &'static str, pub(crate) fallback_slots: [i32; 4],
}

pub(crate) const CITIES: &[CityPreset] = &[
    CityPreset { name: "杭州 · 西湖", lat: 30.27, lon: 120.15, fallback_temp: 14, fallback_hi: 16, fallback_lo: 8, fallback_kind: WeatherKind::PartlyCloudy, fallback_aqi: "优 32", fallback_hum: 58, fallback_wind: "东南 2级", fallback_slots: [14, 16, 13, 10] },
    CityPreset { name: "北京 · 朝阳", lat: 39.92, lon: 116.44, fallback_temp: 5, fallback_hi: 7, fallback_lo: -3, fallback_kind: WeatherKind::Clear, fallback_aqi: "优 28", fallback_hum: 34, fallback_wind: "北风 3级", fallback_slots: [5, 7, 3, -1] },
    CityPreset { name: "上海 · 静安", lat: 31.23, lon: 121.45, fallback_temp: 15, fallback_hi: 17, fallback_lo: 9, fallback_kind: WeatherKind::Cloudy, fallback_aqi: "良 46", fallback_hum: 64, fallback_wind: "东风 2级", fallback_slots: [15, 17, 14, 11] },
    CityPreset { name: "深圳 · 南山", lat: 22.53, lon: 113.93, fallback_temp: 23, fallback_hi: 25, fallback_lo: 18, fallback_kind: WeatherKind::PartlyCloudy, fallback_aqi: "优 26", fallback_hum: 68, fallback_wind: "微风 2级", fallback_slots: [23, 25, 22, 20] },
    CityPreset { name: "成都 · 武侯", lat: 30.64, lon: 104.04, fallback_temp: 12, fallback_hi: 14, fallback_lo: 7, fallback_kind: WeatherKind::Cloudy, fallback_aqi: "良 52", fallback_hum: 72, fallback_wind: "微风 1级", fallback_slots: [12, 14, 11, 9] },
    CityPreset { name: "南京 · 玄武", lat: 32.05, lon: 118.80, fallback_temp: 11, fallback_hi: 13, fallback_lo: 4, fallback_kind: WeatherKind::Clear, fallback_aqi: "优 36", fallback_hum: 51, fallback_wind: "东北 2级", fallback_slots: [11, 13, 10, 6] },
    CityPreset { name: "武汉 · 武昌", lat: 30.55, lon: 114.32, fallback_temp: 13, fallback_hi: 15, fallback_lo: 6, fallback_kind: WeatherKind::PartlyCloudy, fallback_aqi: "良 48", fallback_hum: 60, fallback_wind: "东南 2级", fallback_slots: [13, 15, 12, 8] },
    CityPreset { name: "西安 · 雁塔", lat: 34.22, lon: 108.95, fallback_temp: 9, fallback_hi: 11, fallback_lo: 1, fallback_kind: WeatherKind::Clear, fallback_aqi: "良 54", fallback_hum: 42, fallback_wind: "西风 2级", fallback_slots: [9, 11, 7, 3] },
];

const PRESET_META: &[(&str, &str, &str)] = &[
    ("杭州", "Hangzhou", "浙江"), ("北京", "Beijing", "直辖市"), ("上海", "Shanghai", "直辖市"), ("深圳", "Shenzhen", "广东"),
    ("成都", "Chengdu", "四川"), ("南京", "Nanjing", "江苏"), ("武汉", "Wuhan", "湖北"), ("西安", "Xi'an", "陕西"),
];

/// Offline gazetteer: `(zh_name, en_or_pinyin, region, lat, lon)` — 72 major domestic & global cities.
const GAZETTEER: &[(&str, &str, &str, f32, f32)] = &[
    ("广州", "Guangzhou", "广东", 23.13, 113.26), ("重庆", "Chongqing", "直辖市", 29.56, 106.55), ("天津", "Tianjin", "直辖市", 39.13, 117.20),
    ("苏州", "Suzhou", "江苏", 31.30, 120.59), ("青岛", "Qingdao", "山东", 36.07, 120.38), ("大连", "Dalian", "辽宁", 38.91, 121.61),
    ("厦门", "Xiamen", "福建", 24.48, 118.09), ("长沙", "Changsha", "湖南", 28.23, 112.94), ("郑州", "Zhengzhou", "河南", 34.75, 113.62),
    ("合肥", "Hefei", "安徽", 31.82, 117.23), ("福州", "Fuzhou", "福建", 26.07, 119.30), ("济南", "Jinan", "山东", 36.65, 117.12),
    ("沈阳", "Shenyang", "辽宁", 41.80, 123.43), ("哈尔滨", "Harbin", "黑龙江", 45.80, 126.53), ("长春", "Changchun", "吉林", 43.82, 125.32),
    ("昆明", "Kunming", "云南", 25.04, 102.71), ("贵阳", "Guiyang", "贵州", 26.65, 106.63), ("南宁", "Nanning", "广西", 22.82, 108.37),
    ("海口", "Haikou", "海南", 20.04, 110.20), ("三亚", "Sanya", "海南", 18.25, 109.51), ("珠海", "Zhuhai", "广东", 22.27, 113.58),
    ("佛山", "Foshan", "广东", 23.02, 113.12), ("东莞", "Dongguan", "广东", 23.02, 113.75), ("无锡", "Wuxi", "江苏", 31.49, 120.31),
    ("宁波", "Ningbo", "浙江", 29.87, 121.54), ("温州", "Wenzhou", "浙江", 27.99, 120.70), ("泉州", "Quanzhou", "福建", 24.87, 118.68),
    ("嘉兴", "Jiaxing", "浙江", 30.75, 120.76), ("绍兴", "Shaoxing", "浙江", 30.00, 120.58), ("金华", "Jinhua", "浙江", 29.08, 119.65),
    ("常州", "Changzhou", "江苏", 31.81, 119.97), ("南通", "Nantong", "江苏", 31.98, 120.89), ("徐州", "Xuzhou", "江苏", 34.21, 117.28),
    ("扬州", "Yangzhou", "江苏", 32.39, 119.41), ("烟台", "Yantai", "山东", 37.46, 121.45), ("潍坊", "Weifang", "山东", 36.71, 119.16),
    ("石家庄", "Shijiazhuang", "河北", 38.04, 114.51), ("太原", "Taiyuan", "山西", 37.87, 112.55), ("呼和浩特", "Hohhot", "内蒙古", 40.84, 111.75),
    ("兰州", "Lanzhou", "甘肃", 36.06, 103.83), ("银川", "Yinchuan", "宁夏", 38.49, 106.23), ("西宁", "Xining", "青海", 36.62, 101.78),
    ("乌鲁木齐", "Urumqi", "新疆", 43.83, 87.62), ("拉萨", "Lhasa", "西藏", 29.65, 91.17), ("大理", "Dali", "云南", 25.61, 100.27),
    ("丽江", "Lijiang", "云南", 26.87, 100.23), ("桂林", "Guilin", "广西", 25.27, 110.29), ("洛阳", "Luoyang", "河南", 34.62, 112.45),
    ("宜昌", "Yichang", "湖北", 30.69, 111.29), ("襄阳", "Xiangyang", "湖北", 32.01, 112.12), ("南昌", "Nanchang", "江西", 28.68, 115.86),
    ("香港", "Hong Kong", "中国香港", 22.32, 114.17), ("澳门", "Macau", "中国澳门", 22.20, 113.54), ("台北", "Taipei", "中国台湾", 25.03, 121.57),
    ("高雄", "Kaohsiung", "中国台湾", 22.63, 120.30), ("东京", "Tokyo", "日本", 35.68, 139.69), ("首尔", "Seoul", "韩国", 37.57, 126.98),
    ("新加坡", "Singapore", "新加坡", 1.35, 103.82), ("伦敦", "London", "英国", 51.51, -0.13), ("巴黎", "Paris", "法国", 48.86, 2.35),
    ("柏林", "Berlin", "德国", 52.52, 13.40), ("莫斯科", "Moscow", "俄罗斯", 55.76, 37.62), ("纽约", "New York", "美国", 40.71, -74.01),
    ("旧金山", "San Francisco", "美国", 37.77, -122.42), ("洛杉矶", "Los Angeles", "美国", 34.05, -118.24), ("西雅图", "Seattle", "美国", 47.61, -122.33),
    ("悉尼", "Sydney", "澳大利亚", -33.87, 151.21), ("墨尔本", "Melbourne", "澳大利亚", -37.81, 144.96), ("多伦多", "Toronto", "加拿大", 43.65, -79.38),
    ("温哥华", "Vancouver", "加拿大", 49.28, -123.12), ("曼谷", "Bangkok", "泰国", 13.76, 100.50), ("迪拜", "Dubai", "阿联酋", 25.20, 55.27),
];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CityCandidate {
    pub(crate) name: String,
    pub(crate) sub: String,
    pub(crate) lat: f32,
    pub(crate) lon: f32,
    pub(crate) preset_idx: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WeatherSnapshot {
    #[allow(dead_code)]
    pub(crate) city_idx: usize,
    pub(crate) city: String,
    pub(crate) lat_x100: i32,
    pub(crate) lon_x100: i32,
    pub(crate) temp: i32,
    pub(crate) high: i32,
    pub(crate) low: i32,
    pub(crate) kind: WeatherKind,
    pub(crate) desc: &'static str,
    pub(crate) aqi: String,
    pub(crate) humidity: u8,
    pub(crate) wind: String,
    pub(crate) slots: [(String, i32, WeatherKind); 4],
    #[allow(dead_code)]
    pub(crate) live: bool,
}

impl WeatherKind {
    pub(crate) fn from_wmo(code: i32) -> Self {
        match code {
            0 => Self::Clear,
            1 | 2 => Self::PartlyCloudy,
            3 | 45 | 48 => Self::Cloudy,
            71..=77 | 85 | 86 => Self::Snow,
            51..=67 | 80..=82 | 95..=99 => Self::Rain,
            _ => Self::PartlyCloudy,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Clear => t!("Ясно", "Clear", zh: "晴朗", tw: "晴朗"),
            Self::PartlyCloudy => t!("Перем.", "Partly cloudy", zh: "多云转晴", tw: "多雲轉晴"),
            Self::Cloudy => t!("Облачно", "Cloudy", zh: "阴云", tw: "陰雲"),
            Self::Rain => t!("Дождь", "Rain", zh: "小雨", tw: "小雨"),
            Self::Snow => t!("Снег", "Snow", zh: "小雪", tw: "小雪"),
        }
    }
}

fn wind_level(kmh: f32) -> String {
    let lv = match kmh.round() as i32 { ..=5 => 1, 6..=11 => 2, 12..=19 => 3, 20..=28 => 4, 29..=38 => 5, _ => 6 };
    tf!("Ветер {} б.", "Wind Bft {}", zh: "微风 {}级", tw: "微風 {}級", lv)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LocKey { name: String, lat_x100: i32, lon_x100: i32, preset_idx: Option<usize> }

fn to_x100(v: f32, lim: f32) -> i32 { (v * 100.0).round().clamp(-lim, lim) as i32 }

fn current_loc_key() -> LocKey {
    let (name, lat, lon, preset_idx) = current_location();
    LocKey { name, lat_x100: to_x100(lat, 9000.0), lon_x100: to_x100(lon, 18000.0), preset_idx }
}

fn default_slot_labels() -> [String; 3] {
    let h = unsafe {
        let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
        st.wHour as u32
    };
    [format!("{:02}:00", (h + 3) % 24), format!("{:02}:00", (h + 6) % 24), format!("{:02}:00", (h + 9) % 24)]
}

fn fallback_snapshot_for(loc: &LocKey) -> WeatherSnapshot {
    let now_lbl = t!("Сейчас", "Now", zh: "现在", tw: "現在").to_string();
    let hrs = default_slot_labels();
    if let Some(idx) = loc.preset_idx {
        let idx = idx % CITIES.len();
        let c = CITIES[idx];
        let k = c.fallback_kind;
        let k2 = if k == WeatherKind::PartlyCloudy { WeatherKind::Clear } else { k };
        return WeatherSnapshot {
            city_idx: idx, city: c.name.to_string(),
            lat_x100: to_x100(c.lat, 9000.0), lon_x100: to_x100(c.lon, 18000.0),
            temp: c.fallback_temp, high: c.fallback_hi, low: c.fallback_lo, kind: k, desc: k.label(),
            aqi: c.fallback_aqi.to_string(), humidity: c.fallback_hum, wind: c.fallback_wind.to_string(),
            slots: [(now_lbl, c.fallback_slots[0], k), (hrs[0].clone(), c.fallback_slots[1], k2), (hrs[1].clone(), c.fallback_slots[2], k), (hrs[2].clone(), c.fallback_slots[3], WeatherKind::Clear)],
            live: false,
        };
    }
    let k = WeatherKind::PartlyCloudy;
    WeatherSnapshot {
        city_idx: 0, city: loc.name.clone(), lat_x100: loc.lat_x100, lon_x100: loc.lon_x100,
        temp: 18, high: 22, low: 13, kind: k, desc: k.label(),
        aqi: "—".to_string(), humidity: 55, wind: wind_level(8.0),
        slots: [(now_lbl, 18, k), (hrs[0].clone(), 21, WeatherKind::Clear), (hrs[1].clone(), 19, k), (hrs[2].clone(), 15, WeatherKind::Clear)],
        live: false,
    }
}

struct WeatherCache { loc: LocKey, snap: Option<WeatherSnapshot>, last_fetch: Option<Instant>, disk_loaded: bool }
static STATE: Mutex<WeatherCache> = Mutex::new(WeatherCache {
    loc: LocKey { name: String::new(), lat_x100: 0, lon_x100: 0, preset_idx: None },
    snap: None, last_fetch: None, disk_loaded: false,
});

struct GeocodeState { query: String, searching: bool, results: Vec<CityCandidate>, error: Option<&'static str> }
static GEOCODE: Mutex<GeocodeState> = Mutex::new(GeocodeState {
    query: String::new(), searching: false, results: Vec::new(), error: None,
});

#[cfg(not(test))]
static FETCHING: AtomicBool = AtomicBool::new(false);
static GEN: AtomicU64 = AtomicU64::new(0);

pub(crate) fn generation() -> u64 { GEN.load(Relaxed) }

#[allow(dead_code)]
pub(crate) fn current_city_index() -> usize { (crate::start_prefs::current().weather_city as usize) % CITIES.len() }

/// Returns `(display_name, lat, lon, preset_idx)` for the active location (custom city or preset).
pub(crate) fn current_location() -> (String, f32, f32, Option<usize>) {
    let prefs = crate::start_prefs::current();
    if !prefs.weather_city_name.is_empty() {
        return (prefs.weather_city_name, prefs.weather_lat_x100 as f32 / 100.0, prefs.weather_lon_x100 as f32 / 100.0, None);
    }
    let idx = (prefs.weather_city as usize) % CITIES.len();
    let c = CITIES[idx];
    (c.name.to_string(), c.lat, c.lon, Some(idx))
}

/// Latitude in tenths of a degree (`i16`) for the active location (custom city or preset).
pub(crate) fn current_lat_x10() -> i16 {
    (current_location().1 * 10.0).round().clamp(-600.0, 600.0) as i16
}

/// Short label for Studio: custom city name if set, otherwise localized preset short name.
pub(crate) fn current_display_short() -> String {
    let prefs = crate::start_prefs::current();
    if !prefs.weather_city_name.is_empty() { return prefs.weather_city_name; }
    city_short_label((prefs.weather_city as usize) % CITIES.len()).to_string()
}

/// Latitude in tenths of a degree (`i16`) used by AutoDark Sunrise/Sunset schedules.
pub(crate) fn city_lat_x10(idx: usize) -> i16 { (CITIES[idx % CITIES.len()].lat * 10.0).round() as i16 }

/// Short localized city name for Studio location selectors.
pub(crate) fn city_short_label(idx: usize) -> &'static str {
    match idx % CITIES.len() {
        0 => t!("Ханчжоу", "Hangzhou", zh: "杭州", tw: "杭州"),
        1 => t!("Пекин", "Beijing", zh: "北京", tw: "北京"),
        2 => t!("Шанхай", "Shanghai", zh: "上海", tw: "上海"),
        3 => t!("Шэньчжэнь", "Shenzhen", zh: "深圳", tw: "深圳"),
        4 => t!("Чэнду", "Chengdu", zh: "成都", tw: "成都"),
        5 => t!("Нанкин", "Nanjing", zh: "南京", tw: "南京"),
        6 => t!("Ухань", "Wuhan", zh: "武汉", tw: "武漢"),
        _ => t!("Сиань", "Xi'an", zh: "西安", tw: "西安"),
    }
}

fn match_rank(q: &str, zh: &str, en: &str, sub: &str) -> Option<u8> {
    let (zh_l, en_l, sub_l) = (zh.to_lowercase(), en.to_lowercase(), sub.to_lowercase());
    let en_plain = en_l.replace('\'', "");
    if zh_l == q || en_l == q || en_plain == q { Some(0) }
    else if zh_l.starts_with(q) || en_l.starts_with(q) || en_plain.starts_with(q) { Some(1) }
    else if zh_l.contains(q) || en_l.contains(q) || en_plain.contains(q) { Some(2) }
    else if sub_l.contains(q) { Some(3) }
    else { None }
}

fn search_offline_ranked(query: &str, limit: usize, max_rank: u8) -> Vec<CityCandidate> {
    if limit == 0 { return Vec::new(); }
    let q_raw = query.trim();
    if q_raw.is_empty() {
        return CITIES.iter().enumerate().take(limit).map(|(i, c)| CityCandidate {
            name: city_short_label(i).to_string(), sub: PRESET_META[i].2.to_string(),
            lat: c.lat, lon: c.lon, preset_idx: Some(i),
        }).collect();
    }
    let q = q_raw.to_lowercase();
    let zh_ui = matches!(lang!(), winrust_common::Lang::Zh | winrust_common::Lang::ZhTw) || !q_raw.is_ascii();
    let mut hits: Vec<(u8, bool, CityCandidate)> = Vec::new();
    for (i, c) in CITIES.iter().enumerate() {
        let (zh, en, sub) = PRESET_META[i];
        let mut rank = match_rank(&q, zh, en, sub);
        if rank.is_none() && (c.name.to_lowercase().contains(&q) || city_short_label(i).to_lowercase().contains(&q)) {
            rank = Some(2);
        }
        if let Some(r) = rank && r <= max_rank {
            hits.push((r, false, CityCandidate { name: if zh_ui { zh } else { en }.to_string(), sub: sub.to_string(), lat: c.lat, lon: c.lon, preset_idx: Some(i) }));
        }
    }
    for &(zh, en, sub, lat, lon) in GAZETTEER {
        if let Some(r) = match_rank(&q, zh, en, sub) && r <= max_rank {
            hits.push((r, true, CityCandidate { name: if zh_ui { zh } else { en }.to_string(), sub: sub.to_string(), lat, lon, preset_idx: None }));
        }
    }
    hits.sort_by_key(|(r, non_preset, _)| (*r, *non_preset));
    let mut out = Vec::with_capacity(limit);
    for (_, _, cand) in hits {
        if !out.iter().any(|x: &CityCandidate| x.name.eq_ignore_ascii_case(&cand.name)) {
            out.push(cand);
            if out.len() >= limit { break; }
        }
    }
    out
}

/// Searches the 8 built-in presets and 72-city offline gazetteer (empty query returns presets).
pub(crate) fn search_offline(query: &str, limit: usize) -> Vec<CityCandidate> {
    search_offline_ranked(query, limit, 3)
}

/// Returns the best direct city-name/alias offline match (excluding province-only matches).
pub(crate) fn match_offline_direct(query: &str) -> Option<CityCandidate> {
    if query.trim().is_empty() { return None; }
    search_offline_ranked(query, 1, 2).into_iter().next()
}

pub(crate) fn geocode_is_searching() -> bool {
    GEOCODE.lock().unwrap_or_else(|e| e.into_inner()).searching
}

pub(crate) fn geocode_results_for(query: &str) -> (bool, Vec<CityCandidate>, Option<&'static str>) {
    let q = query.trim();
    let st = GEOCODE.lock().unwrap_or_else(|e| e.into_inner());
    if !q.is_empty() && st.query.eq_ignore_ascii_case(q) { (st.searching, st.results.clone(), st.error) }
    else { (false, Vec::new(), None) }
}

pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { out.push(*b as char); }
        else { let _ = write!(out, "%{b:02X}"); }
    }
    out
}

/// Starts an asynchronous Open-Meteo Geocoding API lookup on a background thread (no-op in tests).
pub(crate) fn request_geocode(query: &str) {
    let q = query.trim().to_string();
    if q.is_empty() { return; }
    #[cfg(test)]
    {
        let mut st = GEOCODE.lock().unwrap_or_else(|e| e.into_inner());
        st.query = q; st.searching = false; st.results.clear(); st.error = None;
    }
    #[cfg(not(test))]
    {
        {
            let mut st = GEOCODE.lock().unwrap_or_else(|e| e.into_inner());
            if st.query.eq_ignore_ascii_case(&q) && (st.searching || !st.results.is_empty()) { return; }
            st.query = q.clone(); st.searching = true; st.results.clear(); st.error = None;
        }
        GEN.fetch_add(1, Relaxed);
        let lang = if matches!(lang!(), winrust_common::Lang::Zh | winrust_common::Lang::ZhTw) { "zh" } else { "en" };
        std::thread::spawn(move || {
            let path = format!("/v1/search?name={}&count=6&language={lang}&format=json", percent_encode(&q));
            let outcome = match winhttp_get("geocoding-api.open-meteo.com", &path) {
                Some(body) => {
                    let list = parse_open_meteo_geocode(&body);
                    if list.is_empty() { (Vec::new(), Some(t!("Город не найден", "No matching city found", zh: "未找到匹配城市"))) }
                    else { (list, None) }
                }
                None => (Vec::new(), Some(t!("Нет связи с сервером", "Geocoding request failed", zh: "联网查询失败，请检查网络"))),
            };
            let mut st = GEOCODE.lock().unwrap_or_else(|e| e.into_inner());
            if st.query.eq_ignore_ascii_case(&q) {
                st.searching = false; st.results = outcome.0; st.error = outcome.1;
                GEN.fetch_add(1, Relaxed);
            }
        });
    }
}

#[cfg(not(test))]
fn sync_autodark_lat(lat_x10: i16) {
    let mut ad = winrust_common::autodark::config();
    if ad.sun_lat_x10 != lat_x10 {
        ad.sun_lat_x10 = lat_x10;
        let _ = winrust_common::profile::ConfigPatch::default().autodark(ad).commit();
    }
}

/// Invalidates cached weather after the active preset or custom city changes.
pub(crate) fn on_location_changed() {
    let loc = current_loc_key();
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.loc = loc; st.snap = None; st.last_fetch = None;
    drop(st);
    GEN.fetch_add(1, Relaxed);
    trigger_refresh_if_stale();
}

/// Compatibility alias for invalidating cached weather after selecting a city.
#[allow(dead_code)]
pub(crate) fn on_city_changed(_idx: usize) { on_location_changed(); }

/// Persists preset city `idx`, clears custom city, syncs AutoDark latitude, and refreshes weather.
pub(crate) fn select_preset(idx: usize) {
    let idx = idx % CITIES.len();
    #[cfg(not(test))]
    {
        let mut prefs = crate::start_prefs::current();
        prefs.weather_city = idx as u8;
        prefs.weather_city_name.clear();
        prefs.weather_lat_x100 = 0;
        prefs.weather_lon_x100 = 0;
        let _ = winrust_common::startmenu::save(&prefs);
        winrust_common::startmenu::broadcast();
        crate::start_prefs::reload();
        sync_autodark_lat(city_lat_x10(idx));
    }
    #[cfg(test)]
    let _ = idx;
    on_location_changed();
}

/// Persists any custom city `(name, lat, lon)`, syncs AutoDark latitude, and refreshes weather.
#[allow(dead_code)]
pub(crate) fn select_custom(name: &str, lat: f32, lon: f32) {
    let clean = winrust_common::startmenu::sanitize_city_name(name);
    if clean.is_empty() { return; }
    let (lat_x100, lon_x100) = (to_x100(lat, 9000.0), to_x100(lon, 18000.0));
    #[cfg(not(test))]
    {
        let mut prefs = crate::start_prefs::current();
        prefs.weather_city_name = clean;
        prefs.weather_lat_x100 = lat_x100;
        prefs.weather_lon_x100 = lon_x100;
        let _ = winrust_common::startmenu::save(&prefs);
        winrust_common::startmenu::broadcast();
        crate::start_prefs::reload();
        sync_autodark_lat((lat * 10.0).round().clamp(-600.0, 600.0) as i16);
    }
    #[cfg(test)]
    let _ = (lat_x100, lon_x100);
    on_location_changed();
}

pub(crate) fn snapshot() -> WeatherSnapshot {
    let loc = current_loc_key();
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !st.disk_loaded {
        st.disk_loaded = true;
        st.loc = loc.clone();
        #[cfg(not(test))]
        if let Ok(raw) = read_or_missing(&crate::appdata_file("topbar-weather.txt")) {
            if let Some(loaded) = decode_cache(&raw, &loc) { st.snap = Some(loaded); }
        }
    }
    if st.loc != loc { st.loc = loc.clone(); st.snap = None; st.last_fetch = None; }
    st.snap.clone().unwrap_or_else(|| fallback_snapshot_for(&loc))
}

pub(crate) fn trigger_refresh_if_stale() {
    #[cfg(not(test))]
    {
        let loc = current_loc_key();
        let should = {
            let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
            if st.loc != loc {
                st.loc = loc.clone(); st.snap = None; st.last_fetch = None; true
            } else {
                st.last_fetch.is_none_or(|t| t.elapsed() >= Duration::from_secs(1800))
            }
        };
        if !should || FETCHING.swap(true, Relaxed) { return; }
        std::thread::spawn(move || {
            let res = fetch_open_meteo(&loc);
            let retrigger = {
                let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
                if st.loc == loc {
                    st.last_fetch = Some(Instant::now());
                    if let Some(snap) = res {
                        let _ = write_atomic_bytes(&crate::appdata_file("topbar-weather.txt"), encode_cache(&snap).as_bytes());
                        st.snap = Some(snap);
                        GEN.fetch_add(1, Relaxed);
                    }
                    false
                } else { true }
            };
            FETCHING.store(false, Relaxed);
            if retrigger { trigger_refresh_if_stale(); }
        });
    }
}

fn cache_sig(name: &str, lat_x100: i32, lon_x100: i32) -> String {
    format!("{}@{},{}", name.replace(['\t', '\r', '\n'], " "), lat_x100, lon_x100)
}

fn encode_cache(s: &WeatherSnapshot) -> String {
    format!(
        "v2\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{},{},{},{}\n",
        cache_sig(&s.city, s.lat_x100, s.lon_x100), s.temp, s.high, s.low, s.kind as u8, s.humidity,
        s.wind.replace('\t', " "), s.aqi.replace('\t', " "),
        s.slots[0].1, s.slots[1].1, s.slots[2].1, s.slots[3].1,
    )
}

fn decode_cache(raw: &str, want: &LocKey) -> Option<WeatherSnapshot> {
    let f: Vec<&str> = raw.lines().next()?.trim().split('\t').collect();
    if f.len() < 10 || f[0] != "v2" || f[1] != cache_sig(&want.name, want.lat_x100, want.lon_x100) { return None; }
    let (temp, high, low) = (f[2].parse().ok()?, f[3].parse().ok()?, f[4].parse().ok()?);
    let kind = match f[5].parse::<u8>().ok()? {
        0 => WeatherKind::Clear, 1 => WeatherKind::PartlyCloudy, 2 => WeatherKind::Cloudy,
        3 => WeatherKind::Rain, 4 => WeatherKind::Snow, _ => WeatherKind::PartlyCloudy,
    };
    let (humidity, wind, aqi) = (f[6].parse().ok()?, f[7].to_string(), f[8].to_string());
    let nums: Vec<i32> = f[9].split(',').filter_map(|s| s.parse().ok()).collect();
    if nums.len() < 4 { return None; }
    let now_lbl = t!("Сейчас", "Now", zh: "现在", tw: "現在").to_string();
    let hrs = default_slot_labels();
    Some(WeatherSnapshot {
        city_idx: want.preset_idx.unwrap_or(0), city: want.name.clone(),
        lat_x100: want.lat_x100, lon_x100: want.lon_x100,
        temp, high, low, kind, desc: kind.label(), aqi, humidity, wind,
        slots: [(now_lbl, nums[0], kind), (hrs[0].clone(), nums[1], kind), (hrs[1].clone(), nums[2], kind), (hrs[2].clone(), nums[3], kind)],
        live: true,
    })
}

/// Pure parser for the Open-Meteo current + hourly response JSON (no serde/JSON crate needed).
#[allow(dead_code)]
pub(crate) fn parse_open_meteo(json: &str, city_idx: usize) -> Option<WeatherSnapshot> {
    let idx = city_idx % CITIES.len();
    let c = CITIES[idx];
    parse_open_meteo_for(json, c.name, to_x100(c.lat, 9000.0), to_x100(c.lon, 18000.0), Some(idx))
}

fn parse_open_meteo_for(json: &str, name: &str, lat_x100: i32, lon_x100: i32, preset_idx: Option<usize>) -> Option<WeatherSnapshot> {
    let cur = &json[json.find("\"current\":{")?..];
    let temp = extract_num(cur, "\"temperature_2m\":")?.round() as i32;
    let hum = extract_num(cur, "\"relative_humidity_2m\":").unwrap_or(55.0).clamp(0.0, 100.0).round() as u8;
    let kind = WeatherKind::from_wmo(extract_num(cur, "\"weather_code\":").unwrap_or(1.0).round() as i32);
    let wind_kmh = extract_num(cur, "\"wind_speed_10m\":").unwrap_or(8.0);
    let mut slots_t = [temp, temp + 1, temp - 1, temp - 3];
    if let Some(hpos) = json.find("\"hourly\":{") {
        if let Some(arr) = extract_num_array(&json[hpos..], "\"temperature_2m\":[") {
            let now_h = unsafe {
                let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = std::mem::zeroed();
                windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
                st.wHour as usize
            };
            for (k, offset) in [0usize, 3, 6, 9].into_iter().enumerate() {
                if let Some(&v) = arr.get(now_h + offset).or_else(|| arr.get(offset)) { slots_t[k] = v.round() as i32; }
            }
        }
    }
    let high = slots_t.iter().copied().max().unwrap_or(temp).max(temp + 1);
    let low = slots_t.iter().copied().min().unwrap_or(temp).min(temp - 2);
    let now_lbl = t!("Сейчас", "Now", zh: "现在", tw: "現在").to_string();
    let hrs = default_slot_labels();
    let aqi = preset_idx.map(|i| CITIES[i % CITIES.len()].fallback_aqi).unwrap_or("—").to_string();
    Some(WeatherSnapshot {
        city_idx: preset_idx.unwrap_or(0), city: name.to_string(), lat_x100, lon_x100,
        temp, high, low, kind, desc: kind.label(), aqi, humidity: hum, wind: wind_level(wind_kmh),
        slots: [(now_lbl, slots_t[0], kind), (hrs[0].clone(), slots_t[1], kind), (hrs[1].clone(), slots_t[2], kind), (hrs[2].clone(), slots_t[3], kind)],
        live: true,
    })
}

fn skip_ws(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i].is_ascii_whitespace() { i += 1; }
    i
}

fn extract_json_str(obj: &str, key: &str) -> Option<String> {
    let b = obj.as_bytes();
    let mut pos = 0usize;
    while let Some(found) = obj[pos..].find(key) {
        let abs = pos + found;
        let after_key = skip_ws(b, abs + key.len());
        if (abs == 0 || b[abs - 1] != b'\\') && b.get(after_key) == Some(&b':') {
            let mut i = skip_ws(b, after_key + 1);
            if b.get(i) != Some(&b'"') { return None; }
            i += 1;
            let (mut out, mut hi_surr) = (String::new(), None::<u16>);
            while i < b.len() {
                if b[i] == b'"' { return Some(out); }
                if b[i] == b'\\' && i + 1 < b.len() {
                    i += 1;
                    match b[i] {
                        b'"' => { out.push('"'); i += 1; }
                        b'\\' => { out.push('\\'); i += 1; }
                        b'/' => { out.push('/'); i += 1; }
                        b'n' => { out.push('\n'); i += 1; }
                        b'r' => { out.push('\r'); i += 1; }
                        b't' => { out.push('\t'); i += 1; }
                        b'u' if i + 5 <= b.len() => {
                            let code = u16::from_str_radix(std::str::from_utf8(&b[i + 1..i + 5]).ok()?, 16).ok()?;
                            i += 5;
                            if (0xD800..=0xDBFF).contains(&code) { hi_surr = Some(code); }
                            else if let Some(hi) = hi_surr.take() {
                                if (0xDC00..=0xDFFF).contains(&code) {
                                    if let Some(c) = char::from_u32(0x10000 + (((hi as u32 - 0xD800) << 10) | (code as u32 - 0xDC00))) { out.push(c); }
                                }
                            } else if let Some(c) = char::from_u32(code as u32) { out.push(c); }
                        }
                        other => { out.push(other as char); i += 1; }
                    }
                    continue;
                }
                let c = obj[i..].chars().next()?;
                out.push(c);
                i += c.len_utf8();
            }
            return None;
        }
        pos = abs + key.len();
    }
    None
}

fn parse_geocode_entry(obj: &str) -> Option<CityCandidate> {
    let clean = winrust_common::startmenu::sanitize_city_name;
    let name = clean(&extract_json_str(obj, "\"name\"")?);
    if name.is_empty() { return None; }
    let (lat, lon) = (extract_num(obj, "\"latitude\":")?, extract_num(obj, "\"longitude\":")?);
    if !lat.is_finite() || !lon.is_finite() || !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    let admin1 = extract_json_str(obj, "\"admin1\"").map(|s| clean(&s)).unwrap_or_default();
    let country = extract_json_str(obj, "\"country\"").map(|s| clean(&s)).unwrap_or_default();
    let sub = match (!admin1.is_empty() && admin1 != name, !country.is_empty() && country != admin1) {
        (true, true) => format!("{admin1}, {country}"),
        (true, false) => admin1,
        (false, true) => country,
        (false, false) => String::new(),
    };
    Some(CityCandidate { name, sub, lat, lon, preset_idx: None })
}

/// Pure zero-dependency parser for the Open-Meteo Geocoding API JSON response.
pub(crate) fn parse_open_meteo_geocode(json: &str) -> Vec<CityCandidate> {
    let Some(rpos) = json.find("\"results\"") else { return Vec::new() };
    let b = json.as_bytes();
    let i = skip_ws(b, rpos + "\"results\"".len());
    if b.get(i) != Some(&b':') { return Vec::new(); }
    let mut i = skip_ws(b, i + 1);
    if b.get(i) != Some(&b'[') { return Vec::new(); }
    i += 1;
    let (mut out, mut in_str, mut esc, mut depth, mut obj_start) = (Vec::new(), false, false, 0usize, None);
    while i < b.len() {
        let ch = b[i];
        if in_str {
            if esc { esc = false; } else if ch == b'\\' { esc = true; } else if ch == b'"' { in_str = false; }
            i += 1;
            continue;
        }
        match ch {
            b'"' => in_str = true,
            b'{' => { if depth == 0 { obj_start = Some(i); } depth += 1; }
            b'}' if depth > 0 => {
                depth -= 1;
                if depth == 0 && let Some(start) = obj_start.take() && let Some(cand) = parse_geocode_entry(&json[start..=i]) {
                    let dup = out.iter().any(|x: &CityCandidate| x.name.eq_ignore_ascii_case(&cand.name) && (x.lat - cand.lat).abs() < 0.15 && (x.lon - cand.lon).abs() < 0.15);
                    if !dup {
                        out.push(cand);
                        if out.len() >= 6 { break; }
                    }
                }
            }
            b']' if depth == 0 => break,
            _ => {}
        }
        i += 1;
    }
    out
}

fn extract_num(hay: &str, key: &str) -> Option<f32> {
    let rest = hay[hay.find(key)? + key.len()..].trim_start();
    let end = rest.find(|c: char| !matches!(c, '0'..='9' | '-' | '+' | '.')).unwrap_or(rest.len());
    rest[..end].parse::<f32>().ok()
}

fn extract_num_array(hay: &str, key: &str) -> Option<Vec<f32>> {
    let rest = &hay[hay.find(key)? + key.len()..];
    let vals: Vec<f32> = rest[..rest.find(']')?].split(',').filter_map(|s| s.trim().parse::<f32>().ok()).collect();
    (!vals.is_empty()).then_some(vals)
}

#[cfg(not(test))]
fn fetch_open_meteo(loc: &LocKey) -> Option<WeatherSnapshot> {
    let path = format!(
        "/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m&hourly=temperature_2m&forecast_days=2&timezone=auto",
        loc.lat_x100 as f32 / 100.0, loc.lon_x100 as f32 / 100.0,
    );
    let body = winhttp_get("api.open-meteo.com", &path)?;
    parse_open_meteo_for(&body, &loc.name, loc.lat_x100, loc.lon_x100, loc.preset_idx)
}

#[cfg(not(test))]
fn winhttp_get(host: &str, path: &str) -> Option<String> {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    type HInternet = *mut c_void;
    type FnOpen = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> HInternet;
    type FnConnect = unsafe extern "system" fn(HInternet, *const u16, u16, u32) -> HInternet;
    type FnOpenReq = unsafe extern "system" fn(HInternet, *const u16, *const u16, *const u16, *const u16, *const *const u16, u32) -> HInternet;
    type FnSend = unsafe extern "system" fn(HInternet, *const u16, u32, *const c_void, u32, u32, usize) -> i32;
    type FnRecv = unsafe extern "system" fn(HInternet, *mut c_void) -> i32;
    type FnRead = unsafe extern "system" fn(HInternet, *mut u8, u32, *mut u32) -> i32;
    type FnTimeout = unsafe extern "system" fn(HInternet, i32, i32, i32, i32) -> i32;
    type FnClose = unsafe extern "system" fn(HInternet) -> i32;

    let dll_name: Vec<u16> = "winhttp.dll\0".encode_utf16().collect();
    let hmod = unsafe { LoadLibraryExW(dll_name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
    if hmod.is_null() { return None; }
    macro_rules! sym {
        ($name:literal, $ty:ty) => {{
            let p = unsafe { GetProcAddress(hmod, concat!($name, "\0").as_ptr()) };
            if p.is_none() { unsafe { FreeLibrary(hmod); } return None; }
            unsafe { std::mem::transmute::<_, $ty>(p.unwrap()) }
        }};
    }
    let open = sym!("WinHttpOpen", FnOpen);
    let connect = sym!("WinHttpConnect", FnConnect);
    let open_req = sym!("WinHttpOpenRequest", FnOpenReq);
    let send = sym!("WinHttpSendRequest", FnSend);
    let recv = sym!("WinHttpReceiveResponse", FnRecv);
    let read = sym!("WinHttpReadData", FnRead);
    let set_to = sym!("WinHttpSetTimeouts", FnTimeout);
    let close = sym!("WinHttpCloseHandle", FnClose);

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let (ua, whost, wverb, wpath) = (wide("WinRustTopbar/1.0"), wide(host), wide("GET"), wide(path));
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    let mut out = Vec::new();
    unsafe {
        let sess = open(ua.as_ptr(), 0, std::ptr::null(), std::ptr::null(), 0);
        if !sess.is_null() {
            let _ = set_to(sess, 3000, 3000, 3500, 3500);
            let conn = connect(sess, whost.as_ptr(), 443, 0);
            if !conn.is_null() {
                let req = open_req(conn, wverb.as_ptr(), wpath.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
                if !req.is_null() {
                    if send(req, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) != 0 && recv(req, std::ptr::null_mut()) != 0 {
                        let (mut buf, mut got) = ([0u8; 4096], 0u32);
                        while out.len() < 65_536 && read(req, buf.as_mut_ptr(), buf.len() as u32, &mut got) != 0 && got > 0 {
                            out.extend_from_slice(&buf[..got as usize]);
                        }
                    }
                    close(req);
                }
                close(conn);
            }
            close(sess);
        }
        FreeLibrary(hmod);
    }
    String::from_utf8(out).ok().filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_meteo_and_round_trips_cache() {
        let sample = r#"{"current":{"temperature_2m":14.6,"relative_humidity_2m":58,"weather_code":2,"wind_speed_10m":9.2},"hourly":{"temperature_2m":[8,9,10,11,12,13,14,15,16,17,18,17,16,15,14,13,12,11,10,9,8,7,6,5,5,6,7,8,9,10,11,12,13,14,15,16]}}"#;
        let snap = parse_open_meteo(sample, 0).unwrap();
        assert_eq!(snap.temp, 15);
        assert_eq!(snap.humidity, 58);
        assert_eq!(snap.kind, WeatherKind::PartlyCloudy);
        assert!(snap.live);
        let enc = encode_cache(&snap);
        let want0 = LocKey { name: CITIES[0].name.to_string(), lat_x100: 3027, lon_x100: 12015, preset_idx: Some(0) };
        let want1 = LocKey { name: CITIES[1].name.to_string(), lat_x100: 3992, lon_x100: 11644, preset_idx: Some(1) };
        let dec = decode_cache(&enc, &want0).unwrap();
        assert_eq!((dec.temp, dec.high, dec.low, dec.humidity, dec.kind), (snap.temp, snap.high, snap.low, snap.humidity, snap.kind));
        assert!(decode_cache(&enc, &want1).is_none());

        let custom = parse_open_meteo_for(sample, "苏州", 3130, 12059, None).unwrap();
        assert_eq!(custom.city, "苏州");
        let want_sz = LocKey { name: "苏州".into(), lat_x100: 3130, lon_x100: 12059, preset_idx: None };
        let dec_sz = decode_cache(&encode_cache(&custom), &want_sz).unwrap();
        assert_eq!((dec_sz.city.as_str(), dec_sz.temp), ("苏州", 15));
    }

    #[test]
    fn offline_gazetteer_searches_presets_and_custom_cities() {
        assert_eq!(search_offline("", 10).len(), CITIES.len());
        assert_eq!(search_offline("杭州", 4)[0].preset_idx, Some(0));
        let sz = search_offline("苏州", 4);
        assert_eq!((sz[0].name.as_str(), sz[0].preset_idx), ("苏州", None));
        let tk = search_offline("tokyo", 4);
        assert_eq!(tk[0].name, "Tokyo");
        assert!((tk[0].lat - 35.68).abs() < 0.05);
        assert!(match_offline_direct("江苏").is_none());
        assert!(match_offline_direct("苏州").is_some());
        assert_eq!(percent_encode("苏州"), "%E8%8B%8F%E5%B7%9E");
    }

    #[test]
    fn parses_open_meteo_geocode_json() {
        let json = r#"{"results":[{"id":1,"name":"义乌","latitude":29.3068,"longitude":120.075,"country":"中国","admin1":"浙江","postcodes":["322000"]},{"id":2,"name":"\u82CF\u5DDE","latitude":31.304,"longitude":120.595,"country":"China","admin1":"Jiangsu"},{"id":3,"name":"Tokyo","latitude":35.6895,"longitude":139.6917,"country":"Japan","admin1":"Tokyo"}]}"#;
        let list = parse_open_meteo_geocode(json);
        assert_eq!(list.len(), 3);
        assert_eq!((list[0].name.as_str(), list[0].sub.as_str()), ("义乌", "浙江, 中国"));
        assert!((list[0].lat - 29.3068).abs() < 0.01);
        assert_eq!(list[1].name, "苏州");
        assert_eq!((list[2].name.as_str(), list[2].sub.as_str()), ("Tokyo", "Japan"));
        assert!(parse_open_meteo_geocode(r#"{"generationtime_ms":0.2}"#).is_empty());
    }
}
