//! The two weather sources share a city and cache. Air quality is optional:
//! a failed air request must never discard a successful forecast.
use super::{AirQuality, LocKey, WeatherKind, WeatherSnapshot, now, parse_open_meteo_for, wind_level};
use crate::lunar::civil_from_days;
use windows::Data::Json::JsonObject;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::h;

const FORECAST: &str = "current=temperature_2m,relative_humidity_2m,weather_code,wind_speed_10m&hourly=temperature_2m&daily=temperature_2m_max,temperature_2m_min&forecast_days=2";
const AIR: &str = "current=us_aqi&hourly=pm2_5,pm10,nitrogen_dioxide,sulphur_dioxide,ozone,carbon_monoxide&past_hours=1&forecast_hours=1&timeformat=unixtime";
type Get<'a> = dyn Fn(&str, &str) -> Option<String> + 'a;

pub(super) fn fetch(loc: &LocKey, get: impl Fn(&str, &str) -> Option<String>) -> Option<WeatherSnapshot> {
    // Windows.Data.Json objects stay on this worker and are released before
    // the apartment is torn down.
    let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let result = request(loc, &get, now());
    if initialized { unsafe { CoUninitialize(); } }
    result
}

fn request(loc: &LocKey, get: &Get<'_>, fetched: u64) -> Option<WeatherSnapshot> {
    let (lat, lon) = (loc.lat_x100 as f64 / 100.0, loc.lon_x100 as f64 / 100.0);
    let coords = format!("latitude={lat:.2}&longitude={lon:.2}");
    let body = get("api.open-meteo.com", &format!("/v1/forecast?{coords}&{FORECAST}&timezone=auto"));
    let forecast = body.as_deref().and_then(|json| parse_open_meteo_for(json, &loc.name, loc.lat_x100, loc.lon_x100, loc.preset_idx));
    let zone = body.as_deref().and_then(|json| super::extract_json_str(json, "\"timezone\""));
    let mut station = super::stations::query(loc, zone.as_deref(), fetched, get);
    let air = if station.is_none() {
        get("air-quality-api.open-meteo.com", &format!("/v1/air-quality?{coords}&{AIR}&timezone=auto"))
            .and_then(|body| JsonObject::Parse(&body.into()).ok())
    } else { None };
    // When the forecast failed, the air response can still resolve a custom
    // city's time zone. Don't retry a station query already attempted above.
    if zone.is_none() && super::stations::needs_lookup(loc)
        && let Some(zone) = air.as_ref().and_then(|a| a.GetNamedString(h!("timezone")).ok()) {
        station = super::stations::query(loc, Some(&zone.to_string()), fetched, get);
    }
    let mut snap = forecast.or_else(|| {
        let path = format!("/{lat:.2},{lon:.2}");
        let body = get("wttr.in", &format!("{path}?format=j1"))?;
        let offset = air.as_ref().and_then(|a| a.GetNamedNumber(h!("utc_offset_seconds")).ok())
            .filter(|s| (-43200.0..=50400.0).contains(s)).map(|s| s as i64)
            .or_else(|| station.as_ref().map(|_| 28800))
            .or_else(|| clock_offset(&get("wttr.in", &format!("{path}?format=%25T"))?))?;
        parse_wttr(&body, loc, fetched, offset)
    })?;
    snap.aqi = station.or_else(|| air.as_ref().and_then(|a| AirQuality::open_meteo(a, fetched))).unwrap_or(AirQuality::Missing);
    Some(snap)
}

// wttr.in %T returns the city's local time with a signed UTC offset, e.g. 01:07:01+0800.
fn clock_offset(clock: &str) -> Option<i64> {
    let s = clock.trim();
    let suffix = s.get(s.len().checked_sub(5)?..)?;
    let sign = match suffix.get(..1)? { "+" => 1, "-" => -1, _ => return None };
    let h: u32 = suffix.get(1..3)?.parse().ok()?;
    let m: u32 = suffix.get(3..)?.parse().ok()?;
    let seconds = sign * (h as i64 * 3600 + m as i64 * 60);
    (m < 60 && (-43200..=50400).contains(&seconds)).then_some(seconds)
}

// The observation clock is UTC (12-hour format, no date). Resolve it against
// the fetch time before converting to the selected city's local calendar.
fn observation_minute(clock: &str, fetched: u64) -> Option<i64> {
    let (time, suffix) = clock.trim().split_once(' ')?;
    let (hour, minute) = time.split_once(':')?;
    let hour = hour.parse::<u8>().ok()?;
    let minute = minute.parse::<u8>().ok()?;
    if !(1..=12).contains(&hour) || minute > 59 { return None; }
    let half = match suffix { "AM" => 0, "PM" => 720, _ => return None };
    let at = half + (hour % 12) as i64 * 60 + minute as i64;
    let now = (fetched / 60) as i64;
    let age = (now - at).rem_euclid(1440);
    (age <= 180).then_some(now - age)
}

fn date(minute: i64) -> String {
    let (y, m, d) = civil_from_days(minute.div_euclid(1440) as i32);
    format!("{y:04}-{m:02}-{d:02}")
}

fn number<T: std::str::FromStr>(obj: &JsonObject, key: &str) -> Option<T> {
    obj.GetNamedString(&key.into()).ok()?.to_string().parse().ok()
}

fn temperature(obj: &JsonObject, key: &str) -> Option<i32> {
    let n = number::<i32>(obj, key)?;
    (-100..=70).contains(&n).then_some(n)
}

fn condition(code: u16) -> Option<WeatherKind> {
    match code {
        113 => Some(WeatherKind::Clear),
        116 => Some(WeatherKind::PartlyCloudy),
        119 | 122 | 143 | 149 | 248 | 260 => Some(WeatherKind::Cloudy),
        176 | 200 | 263..=314 | 353..=359 | 386 | 389 => Some(WeatherKind::Rain),
        179 | 182 | 185 | 227 | 230 | 317..=350 | 362..=377 | 392 | 395 => Some(WeatherKind::Snow),
        _ => None,
    }
}

fn parse_wttr(body: &str, loc: &LocKey, fetched: u64, offset: i64) -> Option<WeatherSnapshot> {
    let root = JsonObject::Parse(&body.into()).ok()?;
    let area = root.GetNamedArray(h!("nearest_area")).ok()?.GetObjectAt(0).ok()?;
    let dy = number::<f64>(&area, "latitude")? - loc.lat_x100 as f64 / 100.0;
    let dx = number::<f64>(&area, "longitude")? - loc.lon_x100 as f64 / 100.0;
    if !(0.0..=0.75).contains(&dy.hypot(dx)) { return None; }

    let current = root.GetNamedArray(h!("current_condition")).ok()?.GetObjectAt(0).ok()?;
    let utc = observation_minute(&current.GetNamedString(h!("observation_time")).ok()?.to_string(), fetched)?;
    let local = utc + offset / 60;
    let label = format!("{:02}:{:02}", local.div_euclid(60).rem_euclid(24), local.rem_euclid(60));
    let observed = format!("{}T{label}", date(local));
    let temp = temperature(&current, "temp_C")?;
    let code = number(&current, "weatherCode")?;
    let kind = condition(code)?;
    let desc = if code == 149 { t!("Smoky haze", "烟霾") } else { kind.label() };
    let humidity = number::<u8>(&current, "humidity")?;
    let wind = number::<u16>(&current, "windspeedKmph")?;
    if humidity > 100 || wind > 500 { return None; }

    // Three-hour slots are local, from midnight. Select by date and clock
    // rather than array position, including the rollover to the next day.
    let days = root.GetNamedArray(h!("weather")).ok()?;
    let day = |minute| {
        let wanted = date(minute);
        (0..days.Size().ok()?.min(4)).filter_map(|i| days.GetObjectAt(i).ok())
            .find(|d| d.GetNamedString(h!("date")).is_ok_and(|s| s == wanted.as_str()))
    };
    let now_local = (fetched as i64 + offset) / 60;
    // A cached response from yesterday can have a plausible UTC clock and
    // still include forecasts for today. Only allow yesterday across midnight.
    let first = days.GetObjectAt(0).ok()?.GetNamedString(h!("date")).ok()?.to_string();
    if first != date(local) && first != date(now_local) { return None; }
    let today = day(now_local)?;
    let high = temperature(&today, "maxtempC")?;
    let low = temperature(&today, "mintempC")?;
    if high < low { return None; }
    let slot = |n: i64| {
        let at = (now_local.div_euclid(180) + n) * 180;
        let hour = at.div_euclid(60).rem_euclid(24);
        let hours = day(at)?.GetNamedArray(h!("hourly")).ok()?;
        let entry = (0..hours.Size().ok()?.min(24)).filter_map(|i| hours.GetObjectAt(i).ok())
            .find(|e| number::<i64>(e, "time") == Some(hour * 100))?;
        Some((format!("{hour:02}:00"), temperature(&entry, "tempC")?, kind))
    };
    let slots = [(label, temp, kind), slot(1)?, slot(2)?, slot(3)?];
    Some(WeatherSnapshot {
        city_idx: loc.preset_idx.unwrap_or(0), city: loc.name.clone(),
        lat_x100: loc.lat_x100, lon_x100: loc.lon_x100,
        temp, high, low, kind, desc, aqi: AirQuality::Missing,
        humidity, wind: wind_level(wind as f32), slots, observed, fetched, live: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weather::{decode_cache, encode_cache};

    fn zhuhai() -> LocKey {
        LocKey { name: "珠海".into(), lat_x100: 2227, lon_x100: 11358, preset_idx: None }
    }

    const AIR_SAMPLE: &str = r#"{"timezone":"Asia/Shanghai","utc_offset_seconds":28800,
        "current":{"time":1798650000,"us_aqi":151},
        "hourly":{"time":[1798646400,1798650000],"pm2_5":[21.1,18.9],"pm10":[24.6,22.3],
        "nitrogen_dioxide":[77.8,70.7],"sulphur_dioxide":[26.9,24.6],"carbon_monoxide":[265.0,247.0],"ozone":[15.0,19.0]}}"#;
    const BACKUP: &str = r#"{"nearest_area":[{"latitude":"22.277","longitude":"113.568"}],
        "current_condition":[{"observation_time":"03:48 PM","temp_C":"19","weatherCode":"143","humidity":"95","windspeedKmph":"11"}],
        "weather":[{"date":"2026-12-30","maxtempC":"22","mintempC":"15","hourly":[]},
        {"date":"2026-12-31","maxtempC":"23","mintempC":"19","hourly":[{"time":"0","tempC":"18"},
        {"time":"300","tempC":"17"},{"time":"600","tempC":"16"},{"time":"900","tempC":"20"}]}]}"#;

    #[test]
    fn mainland_uses_hourly_concentrations_even_if_us_aqi_is_provided() {
        let parse = |s: &str| AirQuality::open_meteo(&JsonObject::Parse(&s.into()).unwrap(), 1798650000);
        assert_eq!(parse(AIR_SAMPLE), Some(AirQuality::ChinaEstimate(37)));
        assert_eq!(parse(&AIR_SAMPLE.replace("Shanghai", "Urumqi")), Some(AirQuality::ChinaEstimate(37)));
        assert_eq!(parse(&AIR_SAMPLE.replace("Shanghai", "Singapore")), Some(AirQuality::Us(151)));
        assert_eq!(parse(&AIR_SAMPLE.replace("21.1", "null")), None);
        assert_eq!(parse(&AIR_SAMPLE.replace("265.0,247.0", "10000,10200")), Some(AirQuality::ChinaEstimate(101)));
        assert_eq!(parse(&AIR_SAMPLE.replace("1798646400", "1798642800")), None);
        assert_eq!(parse(&AIR_SAMPLE.replace("1798650000", "1798600000")), None);
    }

    #[test]
    fn weather_survives_air_failure_and_does_not_query_backup_on_success() {
        let sample = r#"{"daily":{"temperature_2m_max":[23],"temperature_2m_min":[19]},"current":{"time":"2026-12-31T00:45","temperature_2m":19.4,"relative_humidity_2m":98,"weather_code":51,"wind_speed_10m":7.1},"hourly":{"time":["2026-12-31T00:00","","","2026-12-31T03:00","","","2026-12-31T06:00","","","2026-12-31T09:00"],"temperature_2m":[19,19,19,20,20,20,21,21,21,22]}}"#;
        for air in [None, Some("{}"), Some(AIR_SAMPLE)] {
            let snap = request(&zhuhai(), &|host, path| {
                if host == super::super::stations::HOST { return None; }
                assert!(path.contains("latitude=22.27&longitude=113.58"));
                match host {
                    "api.open-meteo.com" => Some(sample.into()),
                    "air-quality-api.open-meteo.com" => air.map(String::from),
                    _ => panic!("unnecessary backup request"),
                }
            }, 1798650000).unwrap();
            assert_eq!(snap.temp, 19);
            assert_eq!(snap.aqi, if air == Some(AIR_SAMPLE) { AirQuality::ChinaEstimate(37) } else { AirQuality::Missing });
            let cache = encode_cache(&snap);
            assert_eq!(decode_cache(&cache, &zhuhai()).unwrap().aqi, snap.aqi);
            let old = cache.replace("v5\t", "v3\t").replace("cn:37", "—");
            assert_eq!(decode_cache(&old, &zhuhai()).unwrap().aqi, AirQuality::Missing);
        }
    }

    #[test]
    fn station_precedes_the_model_and_bad_reports_fall_back() {
        let point = r#"[{"Area":"珠海市","TimePoint":"2026-12-31T00:00:00","PositionName":"吉大","Latitude":"22.2618","Longitude":"113.5811","AQI":"23"}]"#;
        let get = |station: &str, allow_model: bool| {
            request(&zhuhai(), &|host, path| match host {
                "api.open-meteo.com" => None,
                super::super::stations::HOST => {
                    assert!(path.ends_with("cityName=%E7%8F%A0%E6%B5%B7%E5%B8%82"));
                    Some(station.into())
                }
                "air-quality-api.open-meteo.com" if allow_model => Some(AIR_SAMPLE.into()),
                "wttr.in" if path.ends_with("j1") => Some(BACKUP.into()),
                _ => panic!("unexpected request to {host}"),
            }, 1798650000).unwrap()
        };
        let mut measured = get(point, false);
        assert_eq!(measured.aqi, AirQuality::Station { value: 23, at: 1798646400, name: "吉大".into() });
        measured.fetched = now();
        assert_eq!(decode_cache(&encode_cache(&measured), &zhuhai()).unwrap().aqi, measured.aqi);
        for bad in [point.replace("2026-12-31", "2026-12-30"), point.replace("\"23\"", "\"NA\""), "[]".into(), "error".into()] {
            assert_eq!(get(&bad, true).aqi, AirQuality::ChinaEstimate(37));
        }
    }

    #[test]
    fn backup_accepts_smoky_haze_without_accepting_unknown_codes() {
        let fetched = (crate::lunar::days_from_civil(2026, 12, 30) as u64 * 24 + 17) * 3600;
        let parse = |code| parse_wttr(&BACKUP.replace("143", code), &zhuhai(), fetched, 28800);
        let snap = parse("149").unwrap();
        assert_eq!(snap.kind, WeatherKind::Cloudy);
        assert_eq!(snap.desc, "Smoky haze");
        assert!(parse("999").is_none());
    }

    #[test]
    fn fallback_uses_city_midnight_and_rejects_wrong_location_or_stale_data() {
        let fetched = (crate::lunar::days_from_civil(2026, 12, 30) as u64 * 24 + 17) * 3600;
        for air in [None, Some(AIR_SAMPLE)] {
            let snap = request(&zhuhai(), &|host, path| match host {
                "api.open-meteo.com" => Some("unavailable".into()),
                super::super::stations::HOST => None,
                "air-quality-api.open-meteo.com" => air.map(String::from),
                "wttr.in" if path.ends_with("j1") => Some(BACKUP.into()),
                "wttr.in" if air.is_none() => Some("01:00:00+0800".into()),
                _ => panic!("unexpected request"),
            }, fetched).unwrap();
            assert_eq!(snap.observed, "2026-12-30T23:48");
            assert_eq!((snap.high, snap.low, snap.temp), (23, 19, 19));
            assert_eq!(snap.slots[1].0, "03:00");
            assert_eq!(snap.slots[3].1, 20);
            assert_eq!(snap.aqi == AirQuality::Missing, air.is_none());
        }
        assert!(parse_wttr(&BACKUP.replace("22.277", "39.9"), &zhuhai(), fetched, 28800).is_none());
        assert!(parse_wttr(BACKUP, &zhuhai(), fetched + 10800, 28800).is_none());
        assert!(parse_wttr(&BACKUP.replace("2026-12-30", "2026-12-29"), &zhuhai(), fetched, 28800).is_none());
        assert_eq!(clock_offset("19:29:01-0330"), Some(-12600));
        assert_eq!(clock_offset("bad"), None);
        assert_eq!(observation_minute("11:59 PM", 86400), Some(1439));
    }

    #[test]
    #[ignore = "manual network check of the public Zhuhai weather endpoints"]
    fn zhuhai_live_sources() {
        for backup in [false, true] {
            let snap = fetch(&zhuhai(), |host, path| {
                if backup && host != "wttr.in" { return None; }
                assert!(backup || host != "wttr.in");
                let start = std::time::Instant::now();
                let body = super::super::winhttp_get(host, path);
                eprintln!("{host} in {:?}: {} bytes", start.elapsed(), body.as_ref().map_or(0, String::len));
                body
            }).unwrap_or_else(|| panic!("missing or invalid forecast (backup={backup})"));
            println!("{snap:?}");
            if !backup { assert!(matches!(snap.aqi, AirQuality::Station { .. } | AirQuality::ChinaEstimate(_))); }
        }
    }
}
