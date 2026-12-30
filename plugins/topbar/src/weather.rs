//! Lightweight weather data for the Start Menu card: curated city presets, local disk cache
//! (`%APPDATA%\topbar-weather.txt`), graceful offline fallback, and background Open-Meteo refresh
//! via dynamically-loaded `winhttp.dll` (zero external crate dependencies).

#[cfg(not(test))]
use std::ffi::c_void;
#[cfg(not(test))]
use std::sync::atomic::AtomicBool;
use std::{
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Instant,
};
#[cfg(not(test))]
use std::time::Duration;
#[cfg(not(test))]
use winrust_common::style::{read_or_missing, write_atomic_bytes};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WeatherKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Rain,
    Snow,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct CityPreset {
    pub(crate) name: &'static str,
    pub(crate) lat: f32,
    pub(crate) lon: f32,
    pub(crate) fallback_temp: i32,
    pub(crate) fallback_hi: i32,
    pub(crate) fallback_lo: i32,
    pub(crate) fallback_kind: WeatherKind,
    pub(crate) fallback_aqi: &'static str,
    pub(crate) fallback_hum: u8,
    pub(crate) fallback_wind: &'static str,
    pub(crate) fallback_slots: [i32; 4],
}

pub(crate) const CITIES: &[CityPreset] = &[
    CityPreset {
        name: "杭州 · 西湖", lat: 30.27, lon: 120.15,
        fallback_temp: 14, fallback_hi: 16, fallback_lo: 8, fallback_kind: WeatherKind::PartlyCloudy,
        fallback_aqi: "优 32", fallback_hum: 58, fallback_wind: "东南 2级", fallback_slots: [14, 16, 13, 10],
    },
    CityPreset {
        name: "北京 · 朝阳", lat: 39.92, lon: 116.44,
        fallback_temp: 5, fallback_hi: 7, fallback_lo: -3, fallback_kind: WeatherKind::Clear,
        fallback_aqi: "优 28", fallback_hum: 34, fallback_wind: "北风 3级", fallback_slots: [5, 7, 3, -1],
    },
    CityPreset {
        name: "上海 · 静安", lat: 31.23, lon: 121.45,
        fallback_temp: 15, fallback_hi: 17, fallback_lo: 9, fallback_kind: WeatherKind::Cloudy,
        fallback_aqi: "良 46", fallback_hum: 64, fallback_wind: "东风 2级", fallback_slots: [15, 17, 14, 11],
    },
    CityPreset {
        name: "深圳 · 南山", lat: 22.53, lon: 113.93,
        fallback_temp: 23, fallback_hi: 25, fallback_lo: 18, fallback_kind: WeatherKind::PartlyCloudy,
        fallback_aqi: "优 26", fallback_hum: 68, fallback_wind: "微风 2级", fallback_slots: [23, 25, 22, 20],
    },
    CityPreset {
        name: "成都 · 武侯", lat: 30.64, lon: 104.04,
        fallback_temp: 12, fallback_hi: 14, fallback_lo: 7, fallback_kind: WeatherKind::Cloudy,
        fallback_aqi: "良 52", fallback_hum: 72, fallback_wind: "微风 1级", fallback_slots: [12, 14, 11, 9],
    },
    CityPreset {
        name: "南京 · 玄武", lat: 32.05, lon: 118.80,
        fallback_temp: 11, fallback_hi: 13, fallback_lo: 4, fallback_kind: WeatherKind::Clear,
        fallback_aqi: "优 36", fallback_hum: 51, fallback_wind: "东北 2级", fallback_slots: [11, 13, 10, 6],
    },
    CityPreset {
        name: "武汉 · 武昌", lat: 30.55, lon: 114.32,
        fallback_temp: 13, fallback_hi: 15, fallback_lo: 6, fallback_kind: WeatherKind::PartlyCloudy,
        fallback_aqi: "良 48", fallback_hum: 60, fallback_wind: "东南 2级", fallback_slots: [13, 15, 12, 8],
    },
    CityPreset {
        name: "西安 · 雁塔", lat: 34.22, lon: 108.95,
        fallback_temp: 9, fallback_hi: 11, fallback_lo: 1, fallback_kind: WeatherKind::Clear,
        fallback_aqi: "良 54", fallback_hum: 42, fallback_wind: "西风 2级", fallback_slots: [9, 11, 7, 3],
    },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WeatherSnapshot {
    pub(crate) city_idx: usize,
    pub(crate) city: &'static str,
    pub(crate) temp: i32,
    pub(crate) high: i32,
    pub(crate) low: i32,
    pub(crate) kind: WeatherKind,
    pub(crate) desc: &'static str,
    pub(crate) aqi: String,
    pub(crate) humidity: u8,
    pub(crate) wind: String,
    pub(crate) slots: [(String, i32, WeatherKind); 4],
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
    let lv = match kmh.round() as i32 {
        ..=5 => 1,
        6..=11 => 2,
        12..=19 => 3,
        20..=28 => 4,
        29..=38 => 5,
        _ => 6,
    };
    tf!("Ветер {} б.", "Wind Bft {}", zh: "微风 {}级", tw: "微風 {}級", lv)
}

fn fallback_snapshot(city_idx: usize) -> WeatherSnapshot {
    let idx = city_idx % CITIES.len();
    let c = CITIES[idx];
    let now_lbl = t!("Сейчас", "Now", zh: "现在", tw: "現在").to_string();
    let slot_hours = default_slot_labels();
    let k = c.fallback_kind;
    WeatherSnapshot {
        city_idx: idx,
        city: c.name,
        temp: c.fallback_temp,
        high: c.fallback_hi,
        low: c.fallback_lo,
        kind: k,
        desc: k.label(),
        aqi: c.fallback_aqi.to_string(),
        humidity: c.fallback_hum,
        wind: c.fallback_wind.to_string(),
        slots: [
            (now_lbl, c.fallback_slots[0], k),
            (slot_hours[0].clone(), c.fallback_slots[1], if k == WeatherKind::PartlyCloudy { WeatherKind::Clear } else { k }),
            (slot_hours[1].clone(), c.fallback_slots[2], k),
            (slot_hours[2].clone(), c.fallback_slots[3], WeatherKind::Clear),
        ],
        live: false,
    }
}

fn default_slot_labels() -> [String; 3] {
    let h = unsafe {
        let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
        st.wHour as u32
    };
    [
        format!("{:02}:00", (h + 3) % 24),
        format!("{:02}:00", (h + 6) % 24),
        format!("{:02}:00", (h + 9) % 24),
    ]
}

struct WeatherCache {
    city_idx: usize,
    snap: Option<WeatherSnapshot>,
    last_fetch: Option<Instant>,
    disk_loaded: bool,
}

static STATE: Mutex<WeatherCache> = Mutex::new(WeatherCache {
    city_idx: 0,
    snap: None,
    last_fetch: None,
    disk_loaded: false,
});
#[cfg(not(test))]
static FETCHING: AtomicBool = AtomicBool::new(false);
static GEN: AtomicU64 = AtomicU64::new(0);

pub(crate) fn generation() -> u64 { GEN.load(Relaxed) }

pub(crate) fn current_city_index() -> usize {
    (crate::start_prefs::current().weather_city as usize) % CITIES.len()
}

/// Latitude in tenths of a degree (`i16`) used by AutoDark Sunrise/Sunset schedules.
pub(crate) fn city_lat_x10(idx: usize) -> i16 {
    (CITIES[idx % CITIES.len()].lat * 10.0).round() as i16
}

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

/// Invalidates cached weather after the user selects a new city in Settings or Start Menu.
pub(crate) fn on_city_changed(idx: usize) {
    let idx = idx % CITIES.len();
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    st.city_idx = idx;
    st.snap = None;
    st.last_fetch = None;
    drop(st);
    GEN.fetch_add(1, Relaxed);
    trigger_refresh_if_stale();
}

pub(crate) fn cycle_city() -> usize {
    let cur = crate::start_prefs::current();
    let next = ((cur.weather_city as usize) + 1) % CITIES.len();
    #[cfg(not(test))]
    {
        let mut prefs = cur;
        prefs.weather_city = next as u8;
        let _ = winrust_common::startmenu::save(prefs);
        winrust_common::startmenu::broadcast();
        crate::start_prefs::reload();
        // Keep AutoDark sunrise/sunset latitude synchronized with the unified city location.
        let mut ad = winrust_common::autodark::config();
        let lat_x10 = city_lat_x10(next);
        if ad.sun_lat_x10 != lat_x10 {
            ad.sun_lat_x10 = lat_x10;
            let _ = winrust_common::profile::ConfigPatch::default().autodark(ad).commit();
        }
    }
    on_city_changed(next);
    next
}

pub(crate) fn snapshot() -> WeatherSnapshot {
    let idx = current_city_index();
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !st.disk_loaded {
        st.disk_loaded = true;
        #[cfg(not(test))]
        if let Ok(raw) = read_or_missing(&crate::appdata_file("topbar-weather.txt")) {
            if let Some(loaded) = decode_cache(&raw, idx) {
                st.city_idx = idx;
                st.snap = Some(loaded);
            }
        }
    }
    if st.city_idx != idx {
        st.city_idx = idx;
        st.snap = None;
        st.last_fetch = None;
    }
    st.snap.clone().unwrap_or_else(|| fallback_snapshot(idx))
}

pub(crate) fn trigger_refresh_if_stale() {
    #[cfg(not(test))]
    {
        let idx = current_city_index();
        let should = {
            let st = STATE.lock().unwrap_or_else(|e| e.into_inner());
            st.city_idx != idx || st.last_fetch.is_none_or(|t| t.elapsed() >= Duration::from_secs(1800))
        };
        if !should || FETCHING.swap(true, Relaxed) {
            return;
        }
        std::thread::spawn(move || {
            let res = fetch_open_meteo(idx);
            let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
            st.last_fetch = Some(Instant::now());
            if let Some(snap) = res {
                let encoded = encode_cache(&snap);
                let _ = write_atomic_bytes(&crate::appdata_file("topbar-weather.txt"), encoded.as_bytes());
                if st.city_idx == idx {
                    st.snap = Some(snap);
                    GEN.fetch_add(1, Relaxed);
                }
            }
            drop(st);
            FETCHING.store(false, Relaxed);
        });
    }
}

fn encode_cache(s: &WeatherSnapshot) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{},{},{},{}\n",
        s.city_idx, s.temp, s.high, s.low, s.kind as u8, s.humidity,
        s.wind.replace('\t', " "), s.aqi.replace('\t', " "),
        s.slots[0].1, s.slots[1].1, s.slots[2].1, s.slots[3].1,
    )
}

fn decode_cache(raw: &str, want_city: usize) -> Option<WeatherSnapshot> {
    let line = raw.lines().next()?.trim();
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() < 9 { return None; }
    let city_idx: usize = f[0].parse().ok()?;
    if city_idx != want_city || city_idx >= CITIES.len() { return None; }
    let temp: i32 = f[1].parse().ok()?;
    let high: i32 = f[2].parse().ok()?;
    let low: i32 = f[3].parse().ok()?;
    let kind = match f[4].parse::<u8>().ok()? {
        0 => WeatherKind::Clear,
        1 => WeatherKind::PartlyCloudy,
        2 => WeatherKind::Cloudy,
        3 => WeatherKind::Rain,
        4 => WeatherKind::Snow,
        _ => WeatherKind::PartlyCloudy,
    };
    let humidity: u8 = f[5].parse().ok()?;
    let wind = f[6].to_string();
    let aqi = f[7].to_string();
    let nums: Vec<i32> = f[8].split(',').filter_map(|s| s.parse().ok()).collect();
    if nums.len() < 4 { return None; }
    let now_lbl = t!("Сейчас", "Now", zh: "现在", tw: "現在").to_string();
    let hrs = default_slot_labels();
    Some(WeatherSnapshot {
        city_idx,
        city: CITIES[city_idx].name,
        temp, high, low, kind,
        desc: kind.label(),
        aqi, humidity, wind,
        slots: [
            (now_lbl, nums[0], kind),
            (hrs[0].clone(), nums[1], kind),
            (hrs[1].clone(), nums[2], kind),
            (hrs[2].clone(), nums[3], kind),
        ],
        live: true,
    })
}

/// Pure parser for the Open-Meteo current + hourly response JSON (no serde/JSON crate needed).
pub(crate) fn parse_open_meteo(json: &str, city_idx: usize) -> Option<WeatherSnapshot> {
    let idx = city_idx % CITIES.len();
    let cur_pos = json.find("\"current\":{")?;
    let cur = &json[cur_pos..];
    let temp = extract_num(cur, "\"temperature_2m\":")?.round() as i32;
    let hum = extract_num(cur, "\"relative_humidity_2m\":").unwrap_or(55.0).clamp(0.0, 100.0).round() as u8;
    let code = extract_num(cur, "\"weather_code\":").unwrap_or(1.0).round() as i32;
    let wind_kmh = extract_num(cur, "\"wind_speed_10m\":").unwrap_or(8.0);
    let kind = WeatherKind::from_wmo(code);

    let mut slots_t = [temp, temp + 1, temp - 1, temp - 3];
    if let Some(hpos) = json.find("\"hourly\":{") {
        let hourly = &json[hpos..];
        if let Some(arr) = extract_num_array(hourly, "\"temperature_2m\":[") {
            let now_h = unsafe {
                let mut st: windows_sys::Win32::Foundation::SYSTEMTIME = std::mem::zeroed();
                windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut st);
                st.wHour as usize
            };
            for (k, offset) in [0usize, 3, 6, 9].into_iter().enumerate() {
                if let Some(&v) = arr.get(now_h + offset).or_else(|| arr.get(offset)) {
                    slots_t[k] = v.round() as i32;
                }
            }
        }
    }
    let high = slots_t.iter().copied().max().unwrap_or(temp).max(temp + 1);
    let low = slots_t.iter().copied().min().unwrap_or(temp).min(temp - 2);
    let now_lbl = t!("Сейчас", "Now", zh: "现在", tw: "現在").to_string();
    let hrs = default_slot_labels();
    Some(WeatherSnapshot {
        city_idx: idx,
        city: CITIES[idx].name,
        temp, high, low, kind,
        desc: kind.label(),
        aqi: CITIES[idx].fallback_aqi.to_string(),
        humidity: hum,
        wind: wind_level(wind_kmh),
        slots: [
            (now_lbl, slots_t[0], kind),
            (hrs[0].clone(), slots_t[1], kind),
            (hrs[1].clone(), slots_t[2], kind),
            (hrs[2].clone(), slots_t[3], kind),
        ],
        live: true,
    })
}

fn extract_num(hay: &str, key: &str) -> Option<f32> {
    let p = hay.find(key)? + key.len();
    let rest = hay[p..].trim_start();
    let end = rest.find(|c: char| !matches!(c, '0'..='9' | '-' | '+' | '.')).unwrap_or(rest.len());
    rest[..end].parse::<f32>().ok()
}

fn extract_num_array(hay: &str, key: &str) -> Option<Vec<f32>> {
    let p = hay.find(key)? + key.len();
    let rest = &hay[p..];
    let end = rest.find(']')?;
    let vals: Vec<f32> = rest[..end].split(',').filter_map(|s| s.trim().parse::<f32>().ok()).collect();
    (!vals.is_empty()).then_some(vals)
}

#[cfg(not(test))]
fn fetch_open_meteo(city_idx: usize) -> Option<WeatherSnapshot> {
    let c = CITIES[city_idx % CITIES.len()];
    let path = format!(
        "/v1/forecast?latitude={:.2}&longitude={:.2}&current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m&hourly=temperature_2m&forecast_days=2&timezone=auto",
        c.lat, c.lon,
    );
    let body = winhttp_get("api.open-meteo.com", &path)?;
    parse_open_meteo(&body, city_idx)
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
    let ua = wide("WinRustTopbar/1.0");
    let whost = wide(host);
    let wverb = wide("GET");
    let wpath = wide(path);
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
                        let mut buf = [0u8; 4096];
                        let mut got = 0u32;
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
        let dec = decode_cache(&enc, 0).unwrap();
        assert_eq!((dec.temp, dec.high, dec.low, dec.humidity, dec.kind), (snap.temp, snap.high, snap.low, snap.humidity, snap.kind));
        assert!(decode_cache(&enc, 1).is_none());
    }
}
