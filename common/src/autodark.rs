//! 3-Mode AutoDark engine: Fixed theme, Follow Windows (`ImmersiveColorSet`), or Built-in
//! Time / Sunrise-Sunset schedule, with visual Day/Night pairing, temporary manual tile override
//! (auto-clearing across the next day/night transition), and echo-guarded global Windows theme sync.

use crate::style::{self, Style};
use std::{
    io,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicU8, AtomicU64, Ordering::Relaxed},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum AutoDarkMode {
    Fixed = 0,
    FollowSystem = 1,
    Schedule = 2,
}

impl AutoDarkMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "1" | "system" | "follow" | "windows" => Self::FollowSystem,
            "2" | "schedule" | "auto" | "time" => Self::Schedule,
            _ => Self::Fixed,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::FollowSystem => "system",
            Self::Schedule => "schedule",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ScheduleKind {
    Custom = 0,
    SunriseSunset = 1,
}

impl ScheduleKind {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "1" | "sun" | "sunrise" => Self::SunriseSunset,
            _ => Self::Custom,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::SunriseSunset => "sun",
        }
    }
}

/// Temporary manual override set from the Quick Settings Light/Dark tile while AutoDark is active.
/// Clears automatically as soon as the natural underlying slot (`natural_is_light`) flips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ManualOverride {
    #[default]
    None,
    Force {
        want_light: bool,
        natural_at_set: bool,
    },
}

impl ManualOverride {
    pub fn resolve(self, natural_is_light: bool) -> (bool, Self) {
        match self {
            Self::None => (natural_is_light, Self::None),
            Self::Force { want_light, natural_at_set } => {
                if natural_is_light != natural_at_set {
                    // Crossed the next scheduled or OS transition: clear temporary override.
                    (natural_is_light, Self::None)
                } else {
                    (want_light, self)
                }
            }
        }
    }

    pub fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoDarkConfig {
    pub mode: AutoDarkMode,
    pub schedule_kind: ScheduleKind,
    pub light_mins: u16,
    pub dark_mins: u16,
    pub sun_lat_x10: i16,
    pub day_style: Style,
    pub night_style: Style,
    pub day_opacity: u8,
    pub night_opacity: u8,
    pub sync_global_apps: bool,
}

impl Default for AutoDarkConfig {
    fn default() -> Self {
        Self {
            mode: AutoDarkMode::Fixed,
            schedule_kind: ScheduleKind::Custom,
            light_mins: 7 * 60,
            dark_mins: 19 * 60,
            sun_lat_x10: 350,
            day_style: Style::Win11Light,
            night_style: Style::Win11Dark,
            day_opacity: 90,
            night_opacity: 88,
            sync_global_apps: false,
        }
    }
}

impl AutoDarkConfig {
    pub fn encode(&self) -> String {
        format!(
            "mode={}\nschedule={}\nlight_mins={}\ndark_mins={}\nsun_lat_x10={}\nday_style={}\nnight_style={}\nday_opacity={}\nnight_opacity={}\nsync_global_apps={}\n",
            self.mode.name(),
            self.schedule_kind.name(),
            self.light_mins.min(1439),
            self.dark_mins.min(1439),
            self.sun_lat_x10.clamp(-600, 600),
            self.day_style.name(),
            self.night_style.name(),
            self.day_opacity.min(100),
            self.night_opacity.min(100),
            u8::from(self.sync_global_apps),
        )
    }

    pub fn decode(text: &str) -> Self {
        let mut cfg = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "mode" => cfg.mode = AutoDarkMode::parse(v),
                "schedule" => cfg.schedule_kind = ScheduleKind::parse(v),
                "light_mins" => if let Ok(n) = v.parse::<u16>() { cfg.light_mins = n.min(1439); },
                "dark_mins" => if let Ok(n) = v.parse::<u16>() { cfg.dark_mins = n.min(1439); },
                "sun_lat_x10" => if let Ok(n) = v.parse::<i16>() { cfg.sun_lat_x10 = n.clamp(-600, 600); },
                "day_style" => cfg.day_style = Style::parse(v),
                "night_style" => cfg.night_style = Style::parse(v),
                "day_opacity" => if let Ok(n) = v.parse::<u8>() { cfg.day_opacity = n.min(100); },
                "night_opacity" => if let Ok(n) = v.parse::<u8>() { cfg.night_opacity = n.min(100); },
                "sync_global_apps" => cfg.sync_global_apps = matches!(v, "1" | "true" | "yes"),
                _ => {}
            }
        }
        cfg
    }

    pub fn effective_bounds(&self, day_of_year: u16) -> (u16, u16) {
        match self.schedule_kind {
            ScheduleKind::Custom => (self.light_mins.min(1439), self.dark_mins.min(1439)),
            ScheduleKind::SunriseSunset => approx_sun_bounds_for_day(day_of_year, self.sun_lat_x10 as f32 / 10.0),
        }
    }

    pub fn is_scheduled_daytime(&self, mins_of_day: u16, day_of_year: u16) -> bool {
        let (light, dark) = self.effective_bounds(day_of_year);
        is_day_in_window(mins_of_day, light, dark)
    }
}

/// Returns `true` when the circular distance between Day and Night schedule times is under 60 minutes.
pub fn schedule_span_too_short(light_mins: u16, dark_mins: u16) -> bool {
    let a = (light_mins % 1440) as i32;
    let b = (dark_mins % 1440) as i32;
    let diff = (a - b).abs();
    diff.min(1440 - diff) < 60
}

pub fn is_day_in_window(mins: u16, light_start: u16, dark_start: u16) -> bool {
    let m = mins % 1440;
    let l = light_start % 1440;
    let d = dark_start % 1440;
    if l == d {
        return true;
    }
    if l < d {
        m >= l && m < d
    } else {
        m >= l || m < d
    }
}

/// Pure zero-network solar declination approximation for local sunrise and sunset minutes (`0..1440`).
/// Defaults smoothly to `(06:30, 18:30)` at extreme polar latitudes.
pub fn approx_sun_bounds_for_day(day_of_year: u16, lat_deg: f32) -> (u16, u16) {
    let doy = day_of_year.clamp(1, 366) as f32;
    let gamma = 2.0 * core::f32::consts::PI * (doy - 81.0) / 365.0;
    let decl = 23.44_f32.to_radians() * gamma.sin();
    let lat = lat_deg.clamp(-60.0, 60.0).to_radians();
    let cos_ha = (-0.833_f32.to_radians().sin() - lat.sin() * decl.sin())
        / (lat.cos() * decl.cos()).max(1e-4);
    if !(-1.0..=1.0).contains(&cos_ha) {
        return (6 * 60 + 30, 18 * 60 + 30);
    }
    let ha_hours = cos_ha.acos().to_degrees() / 15.0;
    // Equation-of-time refinement (~±15 min across the year)
    let eot_min = 9.87 * (2.0 * gamma).sin() - 7.53 * gamma.cos() - 1.5 * gamma.sin();
    let noon_min = 12.0 * 60.0 - eot_min;
    let half_day = ha_hours * 60.0;
    let rise = (noon_min - half_day).round().clamp(180.0, 660.0) as u16;
    let set = (noon_min + half_day).round().clamp(900.0, 1350.0) as u16;
    (rise, set)
}

pub fn format_hhmm(mins: u16) -> String {
    let m = mins % 1440;
    format!("{:02}:{:02}", m / 60, m % 60)
}

pub fn parse_hhmm(s: &str) -> Option<u16> {
    let (h, m) = s.trim().split_once(':')?;
    let h: u16 = h.trim().parse().ok()?;
    let m: u16 = m.trim().parse().ok()?;
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Returns `(minutes_since_midnight, day_of_year_1_based)` in local Windows wall-clock time.
pub fn local_clock_now() -> (u16, u16) {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut st: SYSTEMTIME = unsafe { core::mem::zeroed() };
    unsafe { GetLocalTime(&mut st) };
    let mins = (st.wHour as u16).saturating_mul(60).saturating_add(st.wMinute).min(1439);
    const MONTH_OFFSETS: [u16; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let m_idx = st.wMonth.saturating_sub(1).min(11) as usize;
    let leap = (st.wYear.is_multiple_of(4) && !st.wYear.is_multiple_of(100)) || st.wYear.is_multiple_of(400);
    let extra = u16::from(leap && m_idx >= 2);
    let doy = MONTH_OFFSETS[m_idx] + extra + st.wDay.max(1);
    (mins, doy.clamp(1, 366))
}

static SYS_LIGHT_CACHE: AtomicU8 = AtomicU8::new(0); // 0 unknown, 1 dark, 2 light
static SYS_LIGHT_AT: AtomicU64 = AtomicU64::new(0);

/// Invalidates the cached Windows `AppsUseLightTheme` value so the next read queries the registry.
pub fn refresh_system_theme() {
    SYS_LIGHT_CACHE.store(0, Relaxed);
    SYS_LIGHT_AT.store(0, Relaxed);
}

pub fn windows_apps_use_light() -> bool {
    let now = now_epoch_ms();
    let cached = SYS_LIGHT_CACHE.load(Relaxed);
    if cached != 0 && now.saturating_sub(SYS_LIGHT_AT.load(Relaxed)) < 1000 {
        return cached == 2;
    }
    let light = crate::reg::get_dword(
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )
    .unwrap_or(1)
        != 0;
    SYS_LIGHT_CACHE.store(if light { 2 } else { 1 }, Relaxed);
    SYS_LIGHT_AT.store(now, Relaxed);
    light
}

#[derive(Default)]
struct RuntimeState {
    cfg: AutoDarkConfig,
    loaded: bool,
    manual: ManualOverride,
}

static STATE: LazyLock<Mutex<RuntimeState>> = LazyLock::new(|| Mutex::new(RuntimeState::default()));
static LAST_SELF_WRITE_MS: AtomicU64 = AtomicU64::new(0);

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Marks an outgoing `AppsUseLightTheme`/`SystemUsesLightTheme` registry update initiated by WinRust
/// so incoming `WM_SETTINGCHANGE ("ImmersiveColorSet")` echoes within 1.2s do not clear overrides or oscillate.
pub fn mark_self_theme_write() {
    LAST_SELF_WRITE_MS.store(now_epoch_ms().max(1), Relaxed);
}

pub fn is_self_theme_echo() -> bool {
    let stamped = LAST_SELF_WRITE_MS.load(Relaxed);
    stamped != 0 && now_epoch_ms().saturating_sub(stamped) < 1200
}

fn load_from_disk() -> AutoDarkConfig {
    if let Some(text) = style::read_file("autodark.txt") {
        if !text.trim().is_empty() {
            return AutoDarkConfig::decode(&text);
        }
    }
    // Seamless upgrade from legacy `windows-looks.txt` if present.
    let legacy = style::windows_looks();
    if !legacy.light.is_empty() && !legacy.dark.is_empty() {
        let mut cfg = AutoDarkConfig {
            mode: AutoDarkMode::FollowSystem,
            ..AutoDarkConfig::default()
        };
        if let Some(s) = style::WindowsLooks::builtin_style(&legacy.light) {
            cfg.day_style = s;
        }
        if let Some(s) = style::WindowsLooks::builtin_style(&legacy.dark) {
            cfg.night_style = s;
        }
        return cfg;
    }
    AutoDarkConfig::default()
}

pub fn config() -> AutoDarkConfig {
    let mut g = STATE.lock().unwrap();
    if !g.loaded {
        g.cfg = load_from_disk();
        g.loaded = true;
    }
    g.cfg.clone()
}

pub fn reload() {
    refresh_system_theme();
    let fresh = load_from_disk();
    let mut g = STATE.lock().unwrap();
    if g.cfg.mode != fresh.mode {
        g.manual = ManualOverride::None;
    }
    g.cfg = fresh;
    g.loaded = true;
}

pub fn save_config_quiet(cfg: &AutoDarkConfig) -> io::Result<()> {
    style::write_file("autodark.txt", &cfg.encode())?;
    refresh_system_theme();
    let mut g = STATE.lock().unwrap();
    g.cfg = cfg.clone();
    g.loaded = true;
    g.manual = ManualOverride::None;
    Ok(())
}

pub fn save_config(cfg: &AutoDarkConfig) -> io::Result<()> {
    save_config_quiet(cfg)?;
    style::broadcast();
    Ok(())
}

impl RuntimeState {
    fn apply_preview_opacity(&mut self, pct: u8, natural: bool) {
        let clamped = pct.min(100);
        let (is_day, next_manual) = self.manual.resolve(natural);
        self.manual = next_manual;
        if is_day {
            self.cfg.day_opacity = clamped;
        } else {
            self.cfg.night_opacity = clamped;
        }
    }
}

/// Updates only the active day/night slot opacity in memory for smooth slider dragging (no disk I/O or broadcast).
pub fn preview_active_opacity(pct: u8) {
    let mut g = STATE.lock().unwrap();
    if !g.loaded {
        g.cfg = load_from_disk();
        g.loaded = true;
    }
    let natural = match g.cfg.mode {
        AutoDarkMode::Fixed => return,
        AutoDarkMode::FollowSystem => windows_apps_use_light(),
        AutoDarkMode::Schedule => {
            let (mins, doy) = local_clock_now();
            g.cfg.is_scheduled_daytime(mins, doy)
        }
    };
    g.apply_preview_opacity(pct, natural);
}

pub fn manual_override_active() -> bool {
    STATE.lock().unwrap().manual.is_active()
}

pub fn clear_manual_override() {
    let mut g = STATE.lock().unwrap();
    if g.manual.is_active() {
        g.manual = ManualOverride::None;
        drop(g);
        style::broadcast();
    }
}

/// Evaluates whether the natural (un-overridden) slot is currently Daytime/Light.
fn natural_slot_is_light(cfg: &AutoDarkConfig) -> bool {
    match cfg.mode {
        AutoDarkMode::Fixed => style::bar_style().light(),
        AutoDarkMode::FollowSystem => windows_apps_use_light(),
        AutoDarkMode::Schedule => {
            let (mins, doy) = local_clock_now();
            cfg.is_scheduled_daytime(mins, doy)
        }
    }
}

/// Returns `Some((effective_style, effective_opacity, is_day_slot))` when AutoDark is active
/// (`FollowSystem` or `Schedule`) and `WINRUST_STYLE` env preview override is not set.
pub fn active_look() -> Option<(Style, u8, bool)> {
    if std::env::var_os("WINRUST_STYLE").is_some() {
        return None;
    }
    let mut g = STATE.lock().unwrap();
    if !g.loaded {
        g.cfg = load_from_disk();
        g.loaded = true;
    }
    if g.cfg.mode == AutoDarkMode::Fixed {
        return None;
    }
    let natural = match g.cfg.mode {
        AutoDarkMode::Fixed => return None,
        AutoDarkMode::FollowSystem => windows_apps_use_light(),
        AutoDarkMode::Schedule => {
            let (mins, doy) = local_clock_now();
            g.cfg.is_scheduled_daytime(mins, doy)
        }
    };
    let (is_day, next_manual) = g.manual.resolve(natural);
    g.manual = next_manual;
    let (st, op) = if is_day {
        (g.cfg.day_style, g.cfg.day_opacity)
    } else {
        (g.cfg.night_style, g.cfg.night_opacity)
    };
    Some((st, op, is_day))
}

/// Toggles Light/Dark from the Quick Settings tile:
/// - In `Fixed` mode: switches directly between `day_style` and `night_style`.
/// - In `FollowSystem` or `Schedule` mode: sets/clears a temporary manual override until the next transition.
/// Returns the resulting desired `is_light` state.
pub fn toggle_quick_tile() -> bool {
    refresh_system_theme();
    let cur_light = style::style().light();
    let want_light = !cur_light;
    let cfg = config();
    match cfg.mode {
        AutoDarkMode::Fixed => {
            let target = if want_light { cfg.day_style } else { cfg.night_style };
            style::set_style(target);
        }
        AutoDarkMode::FollowSystem | AutoDarkMode::Schedule => {
            let natural = natural_slot_is_light(&cfg);
            {
                let mut g = STATE.lock().unwrap();
                g.manual = if want_light == natural {
                    ManualOverride::None
                } else {
                    ManualOverride::Force { want_light, natural_at_set: natural }
                };
            }
            style::broadcast();
        }
    }
    want_light
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trips_cleanly() {
        let cfg = AutoDarkConfig {
            mode: AutoDarkMode::Schedule,
            schedule_kind: ScheduleKind::SunriseSunset,
            light_mins: 6 * 60 + 45,
            dark_mins: 18 * 60 + 30,
            sun_lat_x10: 399,
            day_style: Style::Win11Light,
            night_style: Style::Dock,
            day_opacity: 94,
            night_opacity: 82,
            sync_global_apps: true,
        };
        let encoded = cfg.encode();
        assert_eq!(AutoDarkConfig::decode(&encoded), cfg);
        assert!(schedule_span_too_short(420, 450));
        assert!(schedule_span_too_short(1430, 20));
        assert!(!schedule_span_too_short(420, 480));
        assert!(!schedule_span_too_short(1400, 60));
    }

    #[test]
    fn schedule_window_handles_normal_and_overnight_spans() {
        // Normal daytime window 07:00..19:00
        assert!(!is_day_in_window(6 * 60 + 59, 420, 1140));
        assert!(is_day_in_window(7 * 60, 420, 1140));
        assert!(is_day_in_window(14 * 60 + 30, 420, 1140));
        assert!(!is_day_in_window(19 * 60, 420, 1140));
        // Overnight wrap window 20:00..06:00
        assert!(is_day_in_window(22 * 60, 1200, 360));
        assert!(is_day_in_window(3 * 60, 1200, 360));
        assert!(!is_day_in_window(12 * 60, 1200, 360));
    }

    #[test]
    fn manual_override_holds_and_auto_clears_across_next_transition() {
        let ov = ManualOverride::Force { want_light: false, natural_at_set: true };
        let (effective, still) = ov.resolve(true);
        assert!(!effective);
        assert!(still.is_active());

        // When natural daytime ends (natural becomes false), override expires automatically.
        let (effective_after, cleared) = still.resolve(false);
        assert!(!effective_after);
        assert!(!cleared.is_active());
    }

    #[test]
    fn sunrise_sunset_bounds_follow_seasonal_variation() {
        let (summer_rise, summer_set) = approx_sun_bounds_for_day(172, 35.0);
        let (winter_rise, winter_set) = approx_sun_bounds_for_day(355, 35.0);
        assert!(summer_rise < winter_rise, "summer sunrise {summer_rise} vs winter {winter_rise}");
        assert!(summer_set > winter_set, "summer sunset {summer_set} vs winter {winter_set}");
        assert_eq!(parse_hhmm(&format_hhmm(summer_rise)), Some(summer_rise));
    }

    #[test]
    fn preview_active_opacity_updates_only_active_slot_in_memory() {
        let mut rt = RuntimeState {
            cfg: AutoDarkConfig {
                mode: AutoDarkMode::Schedule,
                day_opacity: 90,
                night_opacity: 80,
                ..AutoDarkConfig::default()
            },
            loaded: true,
            manual: ManualOverride::Force { want_light: false, natural_at_set: false },
        };
        rt.apply_preview_opacity(65, false);
        assert_eq!(rt.cfg.night_opacity, 65);
        assert_eq!(rt.cfg.day_opacity, 90);
        rt.manual = ManualOverride::Force { want_light: true, natural_at_set: false };
        rt.apply_preview_opacity(120, false);
        assert_eq!(rt.cfg.day_opacity, 100);
        assert_eq!(rt.cfg.night_opacity, 65);
    }
}
