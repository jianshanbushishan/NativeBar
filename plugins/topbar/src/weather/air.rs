//! Keep the index scale with its value, including across restarts and language changes.
use windows::Data::Json::JsonObject;
use windows::core::h;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AirQuality {
    Missing,
    Station { value: u16, at: u64, name: String },
    ChinaEstimate(u16),
    Us(u16),
}

impl AirQuality {
    pub(super) fn expire(&mut self, wall: u64) {
        if let Self::Station { at, .. } = self
            && !super::stations::fresh(*at, wall) {
            *self = Self::Missing;
        }
    }

    pub(crate) fn station_label(&self) -> Option<String> {
        let Self::Station { name, at, .. } = self else { return None };
        let hour = (at / 3600 + 8) % 24;
        Some(tf!("CNEMC {:02}:00 · {}", "CNEMC {:02}:00 · {}", zh: "总站 {:02}:00 · {}", tw: "總站 {:02}:00 · {}", hour, name))
    }

    pub(crate) fn metric(&self) -> (&'static str, String) {
        match self {
            Self::Station { value, .. } => (t!("AQI ", "AQI ", zh: "实测AQI ", tw: "實測AQI "), value.to_string()),
            Self::ChinaEstimate(n) => (t!("CN AQI ", "CN AQI ", zh: "国标AQI ", tw: "國標AQI "), format!("≈{n}")),
            Self::Us(n) => (t!("US AQI ", "US AQI ", zh: "美标AQI ", tw: "美標AQI "), n.to_string()),
            Self::Missing => (t!("AQI ", "AQI ", zh: "空气 ", tw: "空氣 "), "—".into()),
        }
    }

    pub(super) fn encode(&self) -> String {
        match self {
            Self::Missing => "-".into(),
            Self::Station { value, at, name } => format!("obs:{value}:{at}:{name}"),
            Self::ChinaEstimate(n) => format!("cn:{n}"),
            Self::Us(n) => format!("us:{n}"),
        }
    }

    pub(super) fn decode(raw: &str) -> Self {
        if let Some(parts) = raw.strip_prefix("obs:") {
            let mut parts = parts.splitn(3, ':');
            if let (Some(value @ 1..=500), Some(at), Some(name)) = (
                parts.next().and_then(|n| n.parse().ok()), parts.next().and_then(|n| n.parse().ok()), parts.next(),
            ) && super::stations::valid_name(name) {
                return Self::Station { value, at, name: name.into() };
            }
            return Self::Missing;
        }
        let Some((scale, value)) = raw.split_once(':') else { return Self::Missing };
        match (scale, value.parse::<u16>()) {
            ("cn", Ok(n @ 1..=500)) => Self::ChinaEstimate(n),
            ("us", Ok(n @ 0..=500)) => Self::Us(n),
            _ => Self::Missing,
        }
    }

    pub(super) fn open_meteo(root: &JsonObject, fetched: u64) -> Option<Self> {
        let zone = root.GetNamedString(h!("timezone")).ok()?.to_string();
        let mainland = matches!(zone.as_str(), "Asia/Shanghai" | "Asia/Urumqi");
        let current = root.GetNamedObject(h!("current")).ok()?;
        let observed = current.GetNamedNumber(h!("time")).ok()?;
        if !(-60.0..=5400.0).contains(&(fetched as f64 - observed)) { return None; }
        if !mainland {
            return reported(&current, "us_aqi").map(Self::Us);
        }
        // CAMS gives instantaneous samples. Approximate the preceding hour by
        // linear interpolation between its endpoints, never as a station reading.
        let hours = root.GetNamedObject(h!("hourly")).ok()?;
        let times = hours.GetNamedArray(h!("time")).ok()?;
        if times.Size().ok()? != 2 || times.GetNumberAt(1).ok()? != observed || times.GetNumberAt(0).ok()? != observed - 3600.0 {
            return None;
        }
        let mut values = ["pm2_5", "pm10", "nitrogen_dioxide", "sulphur_dioxide", "ozone", "carbon_monoxide"]
            .map(|key| {
                let samples = hours.GetNamedArray(&key.into()).ok()?;
                let (a, b) = (samples.GetNumberAt(0).ok()?, samples.GetNumberAt(1).ok()?);
                (a >= 0.0 && b >= 0.0).then_some((a + b) / 2.0)
            });
        values[5] = values[5].map(|co| co / 1000.0); // µg/m³ -> mg/m³
        china_index(values).map(Self::ChinaEstimate)
    }
}

fn reported(obj: &JsonObject, key: &str) -> Option<u16> {
    let n = obj.GetNamedNumber(&key.into()).ok()?;
    (0.0..=500.0).contains(&n).then(|| n.round() as u16)
}

// HJ 633—2026 §4.2, Table 3. Hourly PM uses the daily breakpoints.
// CO is in tenths of mg/m³, all others in whole µg/m³. SO₂ caps at IAQI 200.
const INDEX: [u32; 8] = [0, 50, 100, 150, 200, 300, 400, 500];
const LIMITS: [&[u32]; 6] = [
    &[0, 35, 60, 115, 150, 250, 350, 500],      // PM2.5
    &[0, 50, 120, 250, 350, 420, 500, 600],     // PM10
    &[0, 100, 200, 700, 1200, 2340, 3090, 3840], // NO₂
    &[0, 150, 500, 650, 800],                    // SO₂
    &[0, 160, 200, 300, 400, 800, 1000, 1200],  // O₃
    &[0, 50, 100, 350, 600, 900, 1200, 1500],   // CO
];

fn sub_index(c: u32, limits: &[u32]) -> u32 {
    for (i, pair) in limits.windows(2).enumerate() {
        if c <= pair[1] {
            let delta = (c - pair[0]) * (INDEX[i + 1] - INDEX[i]);
            return INDEX[i] + delta.div_ceil(pair[1] - pair[0]);
        }
    }
    INDEX[limits.len() - 1]
}

fn china_index(values: [Option<f64>; 6]) -> Option<u16> {
    let mut highest = 1;
    let mut complete = true;
    for (i, value) in values.into_iter().enumerate() {
        if let Some(c) = value.filter(|v| v.is_finite() && *v >= 0.0) {
            let scaled = if i == 5 { c * 10.0 } else { c };
            highest = highest.max(sub_index(scaled.round_ties_even() as u32, LIMITS[i]));
        } else {
            complete = false;
        }
    }
    // §5.3.1: missing measurements permit a partial index only above 100.
    (complete || highest > 100).then_some(highest as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hourly_breakpoints_rounding_and_caps() {
        for limits in LIMITS {
            for (&c, expected) in limits.iter().zip(INDEX) {
                assert_eq!(sub_index(c, limits), expected);
            }
        }
        let estimate = |a: [f64; 6]| china_index(a.map(Some)).unwrap();
        assert_eq!(estimate([25., 47., 27., 8., 52., 0.5]), 47);
        assert_eq!(estimate([77., 114., 56., 10., 1., 1.]), 116);
        assert_eq!(estimate([60.5, 0., 0., 0., 0., 0.]), 100);
        assert_eq!(estimate([0., 0., 0., 801., 0., 0.]), 200);
        assert_eq!(estimate([0., 0., 0., 0., 0., 10.1]), 101);
        assert_eq!(estimate([0., 0., 0., 0., 1500., 0.]), 500);
        assert_eq!(estimate([0.; 6]), 1);
        assert_eq!(china_index([Some(60.), None, None, None, None, None]), None);
        assert_eq!(china_index([Some(61.), None, None, None, None, None]), Some(101));
        assert_eq!(china_index([Some(-1.); 6]), None);
    }

    #[test]
    fn air_scales_and_invalid_cache_fields() {
        for a in [AirQuality::ChinaEstimate(47), AirQuality::Us(77), AirQuality::Missing] {
            assert_eq!(AirQuality::decode(&a.encode()), a);
        }
        for invalid in ["—", "cn:0", "us:501", "bad:123", "cn:NaN"] {
            assert_eq!(AirQuality::decode(invalid), AirQuality::Missing);
        }
    }
}
