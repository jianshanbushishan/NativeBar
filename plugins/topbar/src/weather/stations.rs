//! CNEMC hourly monitoring stations. Use the published point AQI without
//! averaging indices or substituting a city aggregate for a nearby station.
use super::{AirQuality, LocKey, MAINLAND_CITIES, PRESET_META, percent_encode, to_x100};
use crate::lunar::{days_from_civil, civil_from_days};
use windows::Data::Json::{JsonArray, JsonObject};
use windows::core::h;

pub(super) const HOST: &str = "air.cnemc.cn";
pub(super) const CITY_LIST: &str = "/CityData/GetAllCityRealTimeAQIModels";
pub(super) const MAX_AGE: u64 = 2 * 3600;
const MAX_KM: f64 = 25.0;

pub(super) fn fresh(at: u64, wall: u64) -> bool {
    at.is_multiple_of(3600) && wall.checked_sub(at).is_some_and(|age| age < MAX_AGE)
}

pub(super) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 128 && !name.chars().any(char::is_control)
}

fn timestamp(s: &str) -> Option<u64> {
    // TimePoint is the end of the observation hour in China Standard Time.
    if s.len() != 19 || !s.ends_with(":00:00") || s.get(10..11)? != "T"
        || s.get(4..5)? != "-" || s.get(7..8)? != "-" { return None; }
    let year: i32 = s.get(..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    let hour: u32 = s.get(11..13)?.parse().ok()?;
    if !(2000..=2200).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    if civil_from_days(days) != (year, month as i32, day as i32) { return None; }
    Some((days as u64 * 24 + hour as u64 - 8) * 3600)
}

fn distance_km(loc: &LocKey, row: &JsonObject) -> Option<f64> {
    let lat = row.GetNamedString(h!("Latitude")).ok()?.to_string().parse::<f64>().ok()?;
    let lon = row.GetNamedString(h!("Longitude")).ok()?.to_string().parse::<f64>().ok()?;
    let y = loc.lat_x100 as f64 / 100.0;
    let x = loc.lon_x100 as f64 / 100.0;
    let km = 111.2 * (lat - y).hypot((lon - x) * y.to_radians().cos());
    km.is_finite().then_some(km)
}

pub(super) fn needs_lookup(loc: &LocKey) -> bool { known_area(loc).is_none() }

// The offline list and presets have canonical Chinese names even when the
// user searched in English. Look up by coordinates, never by UI language.
fn known_area(loc: &LocKey) -> Option<String> {
    let city = if let Some(i) = loc.preset_idx {
        PRESET_META.get(i)?.0
    } else {
        MAINLAND_CITIES.iter().find(|&&(_, _, _, lat, lon)| {
            (to_x100(lat, 9000.0), to_x100(lon, 18000.0)) == (loc.lat_x100, loc.lon_x100)
        })?.0
    };
    Some(if city == "大理" { "大理白族自治州".into() } else { format!("{city}市") })
}

// Custom locations may be stored in any language. Resolve a nearby CNEMC
// city locally from the public index instead of sending arbitrary user text.
fn lookup_area(loc: &LocKey, body: &str) -> Option<String> {
    let cities = JsonArray::Parse(&body.into()).ok()?;
    let mut best = None;
    let mut radius = 50.0;
    for i in 0..cities.Size().ok()?.min(512) {
        let Ok(row) = cities.GetObjectAt(i) else { continue };
        let Some(km) = distance_km(loc, &row) else { continue };
        if km > 50.0 { continue; }
        let Ok(area) = row.GetNamedString(h!("Area")) else { continue };
        let area = area.to_string();
        if !valid_name(&area) { continue; }
        if loc.name.trim_end_matches('市') == area.trim_end_matches('市') { return Some(area); }
        if km < radius {
            best = Some(area);
            radius = km;
        }
    }
    best
}

fn nearest(loc: &LocKey, area: &str, body: &str, wall: u64) -> Option<AirQuality> {
    let stations = JsonArray::Parse(&body.into()).ok()?;
    let read = |i| {
        let row = stations.GetObjectAt(i).ok()?;
        if row.GetNamedString(h!("Area")).ok()? != area { return None; }
        let km = distance_km(loc, &row)?;
        if km > MAX_KM { return None; }
        let at = timestamp(&row.GetNamedString(h!("TimePoint")).ok()?.to_string())?;
        let value: u16 = row.GetNamedString(h!("AQI")).ok()?.to_string().parse().ok()?;
        let name = row.GetNamedString(h!("PositionName")).ok()?.to_string();
        if !fresh(at, wall) || !(1..=500).contains(&value) || !valid_name(&name) { return None; }
        Some((km, at, AirQuality::Station { value, at, name }))
    };
    (0..stations.Size().ok()?.min(128)).filter_map(read)
        .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
        .map(|(_, _, reading)| reading)
}

pub(super) fn query(
    loc: &LocKey, zone: Option<&str>, wall: u64, get: &dyn Fn(&str, &str) -> Option<String>,
) -> Option<AirQuality> {
    let area = match known_area(loc) {
        Some(name) => name,
        None if matches!(zone, Some("Asia/Shanghai" | "Asia/Urumqi")) => lookup_area(loc, &get(HOST, CITY_LIST)?)?,
        None => return None,
    };
    let path = format!("/CityData/GetAQIDataPublishLive?cityName={}", percent_encode(&area));
    nearest(loc, &area, &get(HOST, &path)?, wall)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: u64 = 1798646400;
    const SAMPLE: &str = r#"[
        {"Area":"珠海市","TimePoint":"2026-12-31T00:00:00","PositionName":"唐家","Latitude":"22.4252","Longitude":"113.6284","AQI":"66"},
        {"Area":"珠海市","TimePoint":"2026-12-31T00:00:00","PositionName":"吉大","Latitude":"22.2618","Longitude":"113.5811","AQI":"23"}
    ]"#;
    fn loc() -> LocKey {
        LocKey { name: "Zhuhai".into(), lat_x100: 2227, lon_x100: 11358, preset_idx: None }
    }

    #[test]
    fn point_selection_and_fallback() {
        let read = |body: &str| nearest(&loc(), "珠海市", body, AT + 4800);
        let mut point = read(SAMPLE).unwrap();
        assert_eq!(point, AirQuality::Station { value: 23, name: "吉大".into(), at: AT });
        assert!(point.station_label().unwrap().contains("00:00"));
        assert_eq!(AirQuality::decode(&point.encode()), point);
        point.expire(AT + MAX_AGE);
        assert_eq!(point, AirQuality::Missing);
        let invalid = SAMPLE.replace("\"23\"", "\"NA\"");
        assert!(matches!(read(&invalid), Some(AirQuality::Station { value: 66, .. })));
        for bad in ["0", "501", "NA", "-1"] {
            assert!(read(&invalid.replace("\"66\"", &format!("\"{bad}\""))).is_none());
        }
        assert!(read(&SAMPLE.replace("珠海市", "中山市")).is_none());
        assert!(read(&SAMPLE.replace("22.", "23.")).is_none());
        assert!(nearest(&loc(), "珠海市", SAMPLE, AT - 1).is_none());
        assert!(nearest(&loc(), "珠海市", SAMPLE, AT + MAX_AGE).is_none());
        assert_eq!(timestamp("2026-12-31T00:00:00"), Some(AT));
        assert_eq!(timestamp("2026-02-29T00:00:00"), None);
    }

    #[test]
    fn resolves_only_mainland_cities() {
        assert_eq!(known_area(&loc()).as_deref(), Some("珠海市"));
        let mut city = LocKey { name: "Singapore".into(), lat_x100: 135, lon_x100: 10382, preset_idx: None };
        assert!(query(&city, Some("Asia/Singapore"), AT, &|_, _| panic!("not mainland")).is_none());
        city.preset_idx = Some(1);
        assert_eq!(known_area(&city).as_deref(), Some("北京市"));
        let mut custom = loc();
        custom.lat_x100 = 2226;
        let result = query(&custom, Some("Asia/Shanghai"), AT, &|host, path| {
            assert_eq!(host, HOST);
            if path == CITY_LIST {
                return Some(r#"[{"Area":"珠海市","Latitude":"22.2202","Longitude":"113.4817"}]"#.into());
            }
            assert!(path.ends_with("%E7%8F%A0%E6%B5%B7%E5%B8%82"));
            Some(SAMPLE.into())
        });
        assert!(matches!(result, Some(AirQuality::Station { value: 23, .. })));
    }
}
