//! Unified `.wrprofile` configuration snapshot (`WRP2`), curated workspace presets, and 3-state
//! visual system tray rules (`Bar` / `Overflow` / `Hidden` with automatic legacy migration).

use crate::{
    autodark::{self, AutoDarkConfig, AutoDarkMode, ScheduleKind},
    shortcuts,
    style::{self, AutoHide, Corners, Side, Style},
    t,
};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

pub mod bar_options;
mod workspace;
pub use workspace::{Applied, ConfigPatch, InstallProfile, prepare_trial, trial_option_path};

pub use crate::custom_presets::{
    CustomPreset, delete_custom_preset, is_default_sensitive_tray_key, is_tray_key_sensitive,
    list_custom_presets, reload_tray_privacy, save_custom_preset, toggle_tray_key_sensitive,
};

/// Curated commercial workspace presets selectable from Setup and WinRust Studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkspacePreset {
    Win11Pro,
    FloatingDock,
    DevTopbar,
    OledStealth,
}

pub const PRESETS: [WorkspacePreset; 4] = [
    WorkspacePreset::Win11Pro,
    WorkspacePreset::FloatingDock,
    WorkspacePreset::DevTopbar,
    WorkspacePreset::OledStealth,
];

impl WorkspacePreset {
    pub fn id(self) -> &'static str {
        match self {
            Self::Win11Pro => "win11-pro",
            Self::FloatingDock => "floating-dock",
            Self::DevTopbar => "dev-topbar",
            Self::OledStealth => "oled-stealth",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        PRESETS.into_iter().find(|p| p.id().eq_ignore_ascii_case(s.trim()))
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Win11Pro => t!(
                "Windows 11 Про",
                "Win11 Native Pro",
                zh: "Win11 原生专业",
                tw: "Win11 原生專業",
                ja: "Win11 ネイティブ Pro",
                de: "Win11 Native Pro",
                fr: "Win11 Natif Pro",
                es: "Win11 Nativo Pro",
                pt: "Win11 Nativo Pro",
                uk: "Windows 11 Про",
                pl: "Win11 Native Pro"
            ),
            Self::FloatingDock => t!(
                "Плавающая капсула",
                "Floating Capsule Dock",
                zh: "悬浮胶囊 Dock",
                tw: "懸浮膠囊 Dock",
                ja: "フローティング カプセル",
                de: "Schwebendes Kapsel-Dock",
                fr: "Dock capsule flottant",
                es: "Dock cápsula flotante",
                pt: "Dock cápsula flutuante",
                uk: "Плавуча капсула",
                pl: "Pływająca kapsuła"
            ),
            Self::DevTopbar => t!(
                "Панель разработчика",
                "Dev Telemetry Topbar",
                zh: "开发者遥测顶栏",
                tw: "開發者遙測頂欄",
                ja: "開発者テレメトリ上部バー",
                de: "Entwickler-Topbar",
                fr: "Barre supérieure développeur",
                es: "Barra superior de telemetría",
                pt: "Barra superior dev",
                uk: "Панель розробника",
                pl: "Górny pasek dewelopera"
            ),
            Self::OledStealth => t!(
                "OLED Стелс",
                "OLED Stealth Minimal",
                zh: "OLED 极简护屏",
                tw: "OLED 極簡護屏",
                ja: "OLED ステルス最小",
                de: "OLED Stealth Minimal",
                fr: "OLED Furtif Minimal",
                es: "OLED Sigilo Minimal",
                pt: "OLED Furtivo Minimal",
                uk: "OLED Стелс",
                pl: "OLED Stealth Minimal"
            ),
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Win11Pro => t!(
                "По центру снизу · превью DWM · авто-переключение темы",
                "Bottom centered · DWM previews · AutoDark ready",
                zh: "底部居中 · DWM 实时预览 · 支持日夜自动切换",
                tw: "底部置中 · DWM 即時預覽 · 支援日夜自動切換",
                ja: "下部中央 · DWM プレビュー · 自動ダーク対応"
            ),
            Self::FloatingDock => t!(
                "Сжатие по значкам · умное скрытие под окнами",
                "Shrink-to-fit capsule · Smart hide under windows",
                zh: "宽度随图标自适应收缩 · 被窗口遮挡时智能隐藏",
                tw: "寬度隨圖示自適應收縮 · 被視窗遮擋時智慧隱藏",
                ja: "アイコン幅に自動収縮 · ウィンドウ重なり時のみ隠す"
            ),
            Self::DevTopbar => t!(
                "Сверху (значки стола смещаются) · CPU/RAM/GPU/Сеть",
                "Top edge (desktop icon avoidance) · CPU/RAM/GPU/Net",
                zh: "顶部常驻·桌面图标避让·CPU波形/内存/GPU/网速",
                tw: "頂部常駐·桌面圖示避讓·CPU波形/記憶體/GPU/網速",
                ja: "上端配置 (デスクトップアイコン自動回避) · CPU/RAM/GPU/通信速度"
            ),
            Self::OledStealth => t!(
                "Плоская тёмная панель · автозатемнение OLED в простое",
                "Pure flat dark · Idle auto-dimming burn-in guard",
                zh: "纯黑无边框扁平态 · 空闲自动降亮防烧屏",
                tw: "純黑無邊框扁平態 · 閒置自動降亮防烙印",
                ja: "フラット純黒 · アイドル時 OLED 減光保護"
            ),
        }
    }
}

/// 3-state visibility policy for each registered system tray icon (`Shell_NotifyIcon`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TrayRule {
    Bar = 0,
    Overflow = 1,
    Hidden = 2,
}

impl TrayRule {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "0" | "bar" | "pin" | "shown" => Some(Self::Bar),
            "1" | "overflow" | "drawer" => Some(Self::Overflow),
            "2" | "hidden" | "hide" => Some(Self::Hidden),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Overflow => "overflow",
            Self::Hidden => "hidden",
        }
    }
}

fn user_winrust_dir() -> PathBuf {
    if let Some(root) = crate::ipc::sandbox_config_root() { return root.join(r"user\WinRust"); }
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(crate::launch::program_data_dir()))
        .join("WinRust")
}

pub fn tray_rules_path() -> PathBuf {
    user_winrust_dir().join("tray-rules.txt")
}

fn legacy_hide_tray_path() -> Option<PathBuf> {
    if let Some(p) = trial_option_path("topbar-hide-tray-icons.txt") { return Some(p); }
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("topbar-hide-tray-icons.txt"))
}

pub fn normalize_tray_key(key: &str) -> String {
    key.trim().to_lowercase()
}

pub fn parse_tray_rules(text: &str) -> HashMap<String, TrayRule> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let nk = normalize_tray_key(k);
            if !nk.is_empty() {
                if let Some(rule) = TrayRule::parse(v) {
                    map.insert(nk, rule);
                }
            }
        }
    }
    map
}

pub fn format_tray_rules(map: &HashMap<String, TrayRule>) -> String {
    let mut pairs: Vec<(&String, &TrayRule)> = map.iter().collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = String::new();
    for (k, r) in pairs {
        out.push_str(&format!("{k}={}\n", r.name()));
    }
    out
}

static TRAY_CACHE: LazyLock<Mutex<Option<HashMap<String, TrayRule>>>> =
    LazyLock::new(|| Mutex::new(None));

fn load_tray_rules_from_disk() -> HashMap<String, TrayRule> {
    let path = tray_rules_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        return parse_tray_rules(&text);
    }
    // One-time transparent migration from legacy `%APPDATA%\topbar-hide-tray-icons.txt`
    legacy_hide_tray_path().and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| legacy_tray_rules(&s)).unwrap_or_default()
}

fn legacy_tray_rules(text: &str) -> HashMap<String, TrayRule> {
    text.lines().map(|line| normalize_tray_key(line.split('#').next().unwrap_or("")))
        .filter(|key| !key.is_empty()).map(|key| (key, TrayRule::Hidden)).collect()
}

pub fn tray_rules() -> HashMap<String, TrayRule> {
    let mut g = TRAY_CACHE.lock().unwrap();
    g.get_or_insert_with(load_tray_rules_from_disk).clone()
}

pub fn reload_tray_rules() {
    *TRAY_CACHE.lock().unwrap() = Some(load_tray_rules_from_disk());
}

pub fn tray_rule_for(key: &str) -> Option<TrayRule> {
    let key = key.trim();
    if key.is_empty() { return None; }
    let mut g = TRAY_CACHE.lock().unwrap();
    let rules = g.get_or_insert_with(load_tray_rules_from_disk);
    if rules.is_empty() { return None; }
    // Most lookups are already normalized exe names or lowercase GUID hex.
    if key.is_ascii() && !key.bytes().any(|b| b.is_ascii_uppercase()) {
        rules.get(key).copied()
    } else {
        rules.get(&key.to_lowercase()).copied()
    }
}

fn apply_tray_rules_batch<'a>(
    map: &mut HashMap<String, TrayRule>,
    entries: impl IntoIterator<Item = (&'a str, Option<TrayRule>)>,
) -> bool {
    let mut changed = false;
    for (key, rule) in entries {
        let nk = normalize_tray_key(key);
        if nk.is_empty() {
            continue;
        }
        match rule {
            Some(r) => {
                if map.insert(nk, r) != Some(r) {
                    changed = true;
                }
            }
            None => {
                if map.remove(&nk).is_some() {
                    changed = true;
                }
            }
        }
    }
    changed
}

pub fn set_tray_rules_batch<'a>(
    entries: impl IntoIterator<Item = (&'a str, Option<TrayRule>)>,
) -> io::Result<()> {
    let patch = entries.into_iter().fold(ConfigPatch::default(), |p, (k, r)| p.tray_rule(k, r));
    patch.commit_tray()
}

pub fn set_tray_rule(key: &str, rule: Option<TrayRule>) -> io::Result<()> {
    set_tray_rules_batch([(key, rule)])
}

/// Missing numeric options mean default only within the exporting version's coverage.
/// A legacy WR1 backup knows just five bar fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotScope { Wr1, LegacyWrp2, Full }

/// Complete, integrity-sealed `.wrprofile` document (`WRP2`), superseding the legacy 5-byte `.wrbar`
/// while retaining backward-compatible `WR1` import.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileSnapshot {
    pub scope: SnapshotScope,
    /// None means the exporter did not include this field. All MAX means clear.
    pub colors: Option<[u32; 8]>,
    pub corners: Option<Corners>,
    pub style: Style,
    pub opacity: u8,
    pub side: Side,
    pub autohide: AutoHide,
    pub floating: bool,
    pub bar_size: u8,
    pub icon_size: u8,
    pub align_left: bool,
    pub start_left: bool,
    pub tray_all: bool,
    pub alttab_per_monitor: bool,
    pub autodark: AutoDarkConfig,
    /// Taskbar-owned extended key-value options (`topbar` `Opt` names -> `u32`).
    pub bar_opts: Vec<(String, u32)>,
    pub tray_rules: Vec<(String, TrayRule)>,
    pub shortcuts: Vec<(String, String)>,
}

const PROFILE_SHARE_PREFIX: &str = "WINRUST-PROFILE-1:";

impl Default for ProfileSnapshot {
    fn default() -> Self {
        Self {
            scope: SnapshotScope::Full,
            colors: Some([u32::MAX; 8]),
            corners: Some(Corners::Style),
            style: Style::Win11Dark,
            opacity: 88,
            side: Side::Bottom,
            autohide: AutoHide::Off,
            floating: false,
            bar_size: 1,
            icon_size: 60,
            align_left: !crate::win11(),
            start_left: false,
            tray_all: false,
            alttab_per_monitor: false,
            autodark: AutoDarkConfig::default(),
            bar_opts: Vec::new(),
            tray_rules: Vec::new(),
            shortcuts: Vec::new(),
        }
    }
}

impl ProfileSnapshot {
    /// Captures live shared style, AutoDark, tray rules, shortcuts, plus caller-supplied `bar_opts`.
    pub fn capture(bar_opts: Vec<(String, u32)>) -> Self {
        let mut tray_vec: Vec<(String, TrayRule)> = tray_rules().into_iter().collect();
        tray_vec.sort_by(|a, b| a.0.cmp(&b.0));

        let table = shortcuts::snapshot();
        let sc_vec: Vec<(String, String)> = shortcuts::ALL
            .into_iter()
            .filter(|a| table[*a as usize] != a.default())
            .map(|a| (a.id().to_string(), table[a as usize].format()))
            .collect();

        let mut opts = bar_opts;
        opts.retain(|(_, v)| *v != 0);
        opts.sort_by(|a, b| a.0.cmp(&b.0));

        Self {
            scope: SnapshotScope::Full,
            colors: Some(style::custom_colors().unwrap_or([u32::MAX; 8])),
            corners: Some(style::corners()),
            style: style::bar_style(),
            opacity: style::bar_opacity(),
            side: style::side(),
            autohide: style::autohide_mode(),
            floating: style::floating(),
            bar_size: style::bar_size(),
            icon_size: style::icon_size(),
            align_left: style::align_left(),
            start_left: style::start_left(),
            tray_all: style::tray_all(),
            alttab_per_monitor: style::alttab_per_monitor(),
            autodark: autodark::config(),
            bar_opts: opts,
            tray_rules: tray_vec,
            shortcuts: sc_vec,
        }
    }

    pub fn for_preset(preset: WorkspacePreset) -> Self {
        let mut snap = Self::default();
        match preset {
            WorkspacePreset::Win11Pro => {
                snap.style = Style::Win11Dark;
                snap.opacity = 88;
                snap.side = Side::Bottom;
                snap.autohide = AutoHide::Off;
                snap.floating = false;
                snap.align_left = false;
                snap.autodark = AutoDarkConfig {
                    mode: AutoDarkMode::Fixed,
                    day_style: Style::Win11Light,
                    night_style: Style::Win11Dark,
                    day_opacity: 90,
                    night_opacity: 88,
                    ..AutoDarkConfig::default()
                };
            }
            WorkspacePreset::FloatingDock => {
                snap.style = Style::Dock;
                snap.opacity = 84;
                snap.side = Side::Bottom;
                snap.autohide = AutoHide::Smart;
                snap.floating = true;
                snap.align_left = false;
                snap.bar_opts = vec![
                    ("FitContent".into(), 1),
                    ("IndicatorStyle".into(), 1),
                    ("Spacing".into(), 3),
                ];
            }
            WorkspacePreset::DevTopbar => {
                snap.style = Style::Normal;
                snap.opacity = 94;
                snap.side = Side::Top;
                snap.autohide = AutoHide::Off;
                snap.floating = false;
                snap.bar_size = 0;
                snap.align_left = true;
                snap.alttab_per_monitor = true;
                snap.bar_opts = vec![
                    ("CompactStats".into(), 1),
                    ("CpuWidget".into(), 2),
                    ("GpuWidget".into(), 1),
                    ("IndicatorStyle".into(), 2),
                    ("MemWidget".into(), 1),
                    ("NetWidget".into(), 1),
                    ("NeverCombine".into(), 1),
                    ("Spacing".into(), 1),
                ];
            }
            WorkspacePreset::OledStealth => {
                snap.style = Style::Win11Dark;
                snap.opacity = 96;
                snap.side = Side::Bottom;
                snap.autohide = AutoHide::Smart;
                snap.floating = false;
                snap.bar_size = 0;
                snap.start_left = true;
                snap.bar_opts = vec![
                    ("CpuWidget".into(), 1),
                    ("DimIdle".into(), 1),
                    ("FlatBar".into(), 1),
                    ("IndicatorStyle".into(), 1),
                ];
            }
        }
        snap
    }

    fn encode_body(&self) -> String {
        let mut s = String::from("WRP2\n");
        match self.scope {
            SnapshotScope::Full => s.push_str("coverage=full\n"),
            SnapshotScope::Wr1 => s.push_str("coverage=wr1\n"),
            SnapshotScope::LegacyWrp2 => {}
        }
        if let Some(colors) = self.colors {
            s.push_str(&format!("colors={}\n", style::colors_text(&colors, ";")));
        }
        if let Some(corners) = self.corners {
            s.push_str(&format!("corners={}\n", corners.name()));
        }
        s.push_str(&format!("style={}\n", self.style.name()));
        s.push_str(&format!("opacity={}\n", self.opacity.min(100)));
        s.push_str(&format!("side={}\n", self.side.name()));
        s.push_str(&format!("autohide={}\n", self.autohide as u8));
        s.push_str(&format!("floating={}\n", u8::from(self.floating)));
        s.push_str(&format!("bar_size={}\n", self.bar_size.min(3)));
        s.push_str(&format!("icon_size={}\n", self.icon_size));
        s.push_str(&format!("align_left={}\n", u8::from(self.align_left)));
        s.push_str(&format!("start_left={}\n", u8::from(self.start_left)));
        s.push_str(&format!("tray_all={}\n", u8::from(self.tray_all)));
        s.push_str(&format!("alttab_per_monitor={}\n", u8::from(self.alttab_per_monitor)));
        s.push_str(&format!("autodark.mode={}\n", self.autodark.mode.name()));
        s.push_str(&format!("autodark.schedule={}\n", self.autodark.schedule_kind.name()));
        s.push_str(&format!("autodark.light_mins={}\n", self.autodark.light_mins.min(1439)));
        s.push_str(&format!("autodark.dark_mins={}\n", self.autodark.dark_mins.min(1439)));
        s.push_str(&format!("autodark.sun_lat_x10={}\n", self.autodark.sun_lat_x10.clamp(-600, 600)));
        s.push_str(&format!("autodark.day_style={}\n", self.autodark.day_style.name()));
        s.push_str(&format!("autodark.night_style={}\n", self.autodark.night_style.name()));
        s.push_str(&format!("autodark.day_opacity={}\n", self.autodark.day_opacity.min(100)));
        s.push_str(&format!("autodark.night_opacity={}\n", self.autodark.night_opacity.min(100)));
        s.push_str(&format!("autodark.sync_global_apps={}\n", u8::from(self.autodark.sync_global_apps)));
        for (k, v) in &self.bar_opts {
            if *v != 0 {
                s.push_str(&format!("opt.{k}={v}\n"));
            }
        }
        for (k, r) in &self.tray_rules {
            s.push_str(&format!("tray.{k}={}\n", r.name()));
        }
        for (id, key) in &self.shortcuts {
            s.push_str(&format!("key.{id}={key}\n"));
        }
        s
    }

    pub fn encode(&self) -> String {
        let body = self.encode_body();
        let digest = crate::install::sha256_hex(body.as_bytes());
        format!("{body}sha256={digest}\n")
    }

    pub fn decode(text: &str) -> io::Result<Self> {
        let bad = || io::Error::from(io::ErrorKind::InvalidData);
        let trimmed = text.trim_start_matches('\u{FEFF}').trim();
        if trimmed.starts_with("WR1 ") {
            return decode_legacy_wr1(trimmed);
        }
        let Some((body_raw, seal_line)) = trimmed.rsplit_once("\nsha256=") else {
            return Err(bad());
        };
        let normalized_body: String = body_raw
            .lines()
            .map(|l| format!("{}\n", l.trim_end_matches('\r')))
            .collect();
        let expected_hash = crate::install::sha256_hex(normalized_body.as_bytes());
        if !seal_line.trim().eq_ignore_ascii_case(&expected_hash) {
            return Err(bad());
        }
        let mut lines = normalized_body.lines();
        if lines.next() != Some("WRP2") {
            return Err(bad());
        }
        let mut snap = Self {
            scope: SnapshotScope::LegacyWrp2,
            colors: None,
            corners: None,
            ..Self::default()
        };
        for line in lines {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "coverage" => snap.scope = match v {
                    "full" => SnapshotScope::Full,
                    "wr1" => SnapshotScope::Wr1,
                    _ => return Err(bad()),
                },
                "colors" => snap.colors = Some(style::parse_colors(v)),
                "corners" => snap.corners = Some(style::CORNERS.into_iter().find(|c| c.name() == v).ok_or_else(bad)?),
                "style" => snap.style = Style::parse(v),
                "opacity" => snap.opacity = v.parse::<u8>().map_err(|_| bad())?.min(100),
                "side" => snap.side = Side::parse(v),
                "autohide" => snap.autohide = match v.parse::<u8>().unwrap_or(0) {
                    1 => AutoHide::Always,
                    2 => AutoHide::Smart,
                    _ => AutoHide::Off,
                },
                "floating" => snap.floating = v == "1",
                "bar_size" => snap.bar_size = v.parse::<u8>().map_err(|_| bad())?.min(3),
                "icon_size" => snap.icon_size = v.parse::<u8>().map_err(|_| bad())?,
                "align_left" => snap.align_left = v == "1",
                "start_left" => snap.start_left = v == "1",
                "tray_all" => snap.tray_all = v == "1",
                "alttab_per_monitor" => snap.alttab_per_monitor = v == "1",
                "autodark.mode" => snap.autodark.mode = AutoDarkMode::parse(v),
                "autodark.schedule" => snap.autodark.schedule_kind = ScheduleKind::parse(v),
                "autodark.light_mins" => snap.autodark.light_mins = v.parse::<u16>().unwrap_or(420).min(1439),
                "autodark.dark_mins" => snap.autodark.dark_mins = v.parse::<u16>().unwrap_or(1140).min(1439),
                "autodark.sun_lat_x10" => snap.autodark.sun_lat_x10 = v.parse::<i16>().map_err(|_| bad())?.clamp(-600, 600),
                "autodark.day_style" => snap.autodark.day_style = Style::parse(v),
                "autodark.night_style" => snap.autodark.night_style = Style::parse(v),
                "autodark.day_opacity" => snap.autodark.day_opacity = v.parse::<u8>().unwrap_or(90).min(100),
                "autodark.night_opacity" => snap.autodark.night_opacity = v.parse::<u8>().unwrap_or(88).min(100),
                "autodark.sync_global_apps" => snap.autodark.sync_global_apps = v == "1",
                _ if k.starts_with("opt.") => {
                    if let Ok(n) = v.parse::<u32>() {
                        snap.bar_opts.push((k[4..].to_string(), n));
                    }
                }
                _ if k.starts_with("tray.") => {
                    if let Some(r) = TrayRule::parse(v) {
                        snap.tray_rules.push((normalize_tray_key(&k[5..]), r));
                    }
                }
                _ if k.starts_with("key.") => {
                    snap.shortcuts.push((k[4..].to_string(), v.to_string()));
                }
                _ => {}
            }
        }
        Ok(snap)
    }

    pub fn to_share_code(&self) -> String {
        format!("{PROFILE_SHARE_PREFIX}{}", b64url_encode(self.encode().as_bytes()))
    }

    pub fn from_share_code(code: &str) -> io::Result<Self> {
        let bad = || io::Error::from(io::ErrorKind::InvalidData);
        let compact: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        let start = compact.find(PROFILE_SHARE_PREFIX).ok_or_else(bad)? + PROFILE_SHARE_PREFIX.len();
        let payload: String = compact[start..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '/' | '='))
            .collect();
        let bytes = b64url_decode(&payload).ok_or_else(bad)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| bad())?;
        Self::decode(text)
    }

    /// Compatibility entry points for callers that only own the shared settings.
    /// Studio uses ConfigPatch directly so the numeric options join the same commit.
    pub fn apply_shared(&self) -> io::Result<()> {
        ConfigPatch::shared(self, false).commit().map(|_| ())
    }

    pub fn restore_shared(&self) -> io::Result<()> {
        self.apply_shared()
    }

    pub fn apply_preset_style(&self) -> io::Result<()> {
        ConfigPatch::shared(self, true).commit().map(|_| ())
    }

    pub fn write_to_path(&self, path: &Path) -> io::Result<()> {
        style::write_atomic_bytes(path, self.encode().as_bytes())
    }

    pub fn read_from_path(path: &Path) -> io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Self::decode(&text)
    }
}

fn decode_legacy_wr1(trimmed: &str) -> io::Result<ProfileSnapshot> {
    let bad = || io::Error::from(io::ErrorKind::InvalidData);
    let mut lines = trimmed.lines();
    let header = lines.next().ok_or_else(bad)?.trim_end_matches('\r');
    let hash = lines.next().ok_or_else(bad)?.trim();
    if crate::install::sha256_hex(header.as_bytes()) != hash {
        return Err(bad());
    }
    let mut parts = header.split_ascii_whitespace();
    if parts.next() != Some("WR1") {
        return Err(bad());
    }
    let mut vals = [0u8; 5];
    for slot in &mut vals {
        *slot = parts.next().and_then(|p| p.parse().ok()).ok_or_else(bad)?;
    }
    let [size, icon, opacity, edge, hide] = vals;
    if !style::BAR_SIZES.contains(&size)
        || !style::ICON_SIZES.contains(&icon)
        || opacity > 100
        || edge as usize >= style::SIDES.len()
        || hide as usize >= style::AUTOHIDES.len()
    {
        return Err(bad());
    }
    Ok(ProfileSnapshot {
        scope: SnapshotScope::Wr1,
        colors: None,
        corners: None,
        bar_size: size,
        icon_size: icon,
        opacity,
        side: style::SIDES[edge as usize],
        autohide: style::AUTOHIDES[hide as usize],
        ..ProfileSnapshot::default()
    })
}

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64url_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = ((chunk[0] as u32) << 16)
            | ((chunk.get(1).copied().unwrap_or(0) as u32) << 8)
            | chunk.get(2).copied().unwrap_or(0) as u32;
        out.push(B64URL[((n >> 18) & 63) as usize] as char);
        out.push(B64URL[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64URL[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(B64URL[(n & 63) as usize] as char);
        }
    }
    out
}

fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let val = |b: u8| -> Option<u32> {
        match b {
            b'A'..=b'Z' => Some((b - b'A') as u32),
            b'a'..=b'z' => Some((b - b'a' + 26) as u32),
            b'0'..=b'9' => Some((b - b'0' + 52) as u32),
            b'-' | b'+' => Some(62),
            b'_' | b'/' => Some(63),
            _ => None,
        }
    };
    let bytes: Vec<u8> = s.bytes().filter(|&b| b != b'=').collect();
    if bytes.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in bytes {
        acc = ((acc << 6) | val(b)?) & 0x00FF_FFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1u32 << bits) - 1;
        }
    }
    if bits > 0 && acc != 0 {
        return None;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrp2_snapshot_and_share_code_round_trip_and_reject_tampering() {
        let mut snap = ProfileSnapshot::for_preset(WorkspacePreset::DevTopbar);
        snap.autodark.mode = AutoDarkMode::Schedule;
        snap.autodark.sun_lat_x10 = -244;
        snap.corners = Some(Corners::Square);
        let mut colors = [u32::MAX; 8];
        colors[0] = style::rgb(11, 22, 33);
        colors[7] = style::rgb(255, 255, 255);
        snap.colors = Some(colors);
        snap.autodark.sync_global_apps = true;
        snap.tray_rules = vec![
            ("clash-verge.exe".into(), TrayRule::Bar),
            ("steam.exe".into(), TrayRule::Overflow),
            ("teamchat.exe".into(), TrayRule::Hidden),
        ];
        snap.shortcuts = vec![("topbar.toggle".into(), "Ctrl+Alt+B".into())];

        let text = snap.encode();
        let decoded = ProfileSnapshot::decode(&text).unwrap();
        assert_eq!(decoded, snap);

        let share = snap.to_share_code();
        assert_eq!(ProfileSnapshot::from_share_code(&share).unwrap(), snap);

        let tampered = text.replace("opacity=94", "opacity=50");
        assert!(ProfileSnapshot::decode(&tampered).is_err(), "tampered body must fail SHA-256 seal");
    }

    #[test]
    fn legacy_wr1_backup_still_imports_cleanly() {
        let body = "WR1 0 80 70 1 1";
        let legacy = format!("{body}\n{}\n", crate::install::sha256_hex(body.as_bytes()));
        let imported = ProfileSnapshot::decode(&legacy).unwrap();
        assert_eq!(imported.bar_size, 0);
        assert_eq!(imported.icon_size, 80);
        assert_eq!(imported.opacity, 70);
        assert_eq!(imported.side, Side::Top);
        assert_eq!(imported.autohide, AutoHide::Smart);
    }

    #[test]
    fn tray_rules_parse_and_format_deterministically() {
        let parsed = parse_tray_rules("# comment\nSteam.exe = overflow\nclash.exe=bar\nchat.exe=hidden\n");
        assert_eq!(parsed.get("steam.exe"), Some(&TrayRule::Overflow));
        assert_eq!(parsed.get("clash.exe"), Some(&TrayRule::Bar));
        assert_eq!(parsed.get("chat.exe"), Some(&TrayRule::Hidden));
        let formatted = format_tray_rules(&parsed);
        assert_eq!(parse_tray_rules(&formatted), parsed);
    }

    #[test]
    fn tray_rules_batch_updates_and_skips_noops() {
        let mut map = HashMap::new();
        assert!(apply_tray_rules_batch(&mut map, [
            ("Steam.exe", Some(TrayRule::Bar)),
            ("   ", Some(TrayRule::Hidden)),
            ("clash.exe", Some(TrayRule::Overflow)),
        ]));
        assert_eq!(map.len(), 2);
        assert_eq!(map.get("steam.exe"), Some(&TrayRule::Bar));
        assert!(!apply_tray_rules_batch(&mut map, [("steam.exe", Some(TrayRule::Bar))]));
        assert!(apply_tray_rules_batch(&mut map, [
            ("steam.exe", Some(TrayRule::Overflow)),
            ("clash.exe", None),
        ]));
        assert_eq!(map.get("steam.exe"), Some(&TrayRule::Overflow));
        assert!(!map.contains_key("clash.exe"));
    }
}
