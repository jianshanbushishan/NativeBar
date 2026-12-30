//! Studio data is sampled on open and on changes. Rendering must never rescan
//! the filesystem, enumerate monitors, or start a Task Scheduler query.
use super::*;
use std::rc::Rc;
use winrust_common::{autodark, style as st};

pub(super) struct TraySnapshot {
    pub rows: Rc<[crate::tray::TrayEntry]>,
}

impl TraySnapshot {
    pub fn capture() -> Self {
        Self { rows: crate::tray::snapshot_icons().into() }
    }
}

pub(super) struct LiveStatus {
    pub remaining: Option<u64>,
    pub alive: bool,
    pub mem_mb: f32,
    pub preview: String,
    pub day: u16,
}

impl LiveStatus {
    pub fn capture() -> Self {
        let now = unsafe { crate::display_now() };
        let lunar = crate::opt(Opt::ShowLunar) != 0;
        let base = format!("{:02}:{:02}", now.wHour, now.wMinute);
        let time = if clock_format::seconds() { format!("{base}:{:02}", now.wSecond) } else { base };
        let date = format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
        let (time, date) = clock_format::render_with_lunar(&now, (time, date), lunar);
        let preview = if date.is_empty() { time } else { format!("{time} · {date}") };
        Self {
            remaining: ipc::sandbox_remaining_secs(),
            alive: ipc::reshell_is_alive(),
            mem_mb: winrust_common::proc::current_working_set_mb(),
            preview,
            day: autodark::local_clock_now().1,
        }
    }
}

pub(super) struct StudioViewModel {
    pub changes: Rc<[modified::ModifiedEntry]>,
    pub tray: TraySnapshot,
    pub live: LiveStatus,
    pub shortcuts: shortcuts::Table,
    pub conflict: bool,
    pub monitors: Rc<[(String, [i32; 4], bool)]>,
    pub chosen: Option<String>,
    pub second: bool,
    pub auto: autodark::AutoDarkConfig,
    pub manual: bool,
    pub style: Style,
    pub pal: st::Pal,
    pub side: Side,
    pub floating: bool,
    pub opacity: u8,
    pub start_opacity: u8,
    pub cal_opacity: u8,
    pub corners: Corners,
    pub hide: AutoHide,
    pub size: u8,
    pub align_left: bool,
    pub start_left: bool,
    pub tray_all: bool,
    pub start_prefs: winrust_common::startmenu::StartPrefs,
    pub weather_city: usize,
    pub active_color_preset: Option<usize>,
    pub power: &'static [u8],
    pub reduced_motion: bool,
    pub font: String,
    pub faces: (&'static str, &'static str),
    pub lang: i18n::Lang,
    pub tokens: Tokens,
    pub seconds: bool,
    pub clock: clock_format::Format,
    opts: [u32; crate::OPTS.len()],
}

impl StudioViewModel {
    pub fn capture(dpi_scale: f32) -> Self {
        let shortcuts = shortcuts::snapshot();
        let conflict = shortcuts::ALL.iter().any(|&a| {
            shortcuts::conflict_for(a, shortcuts[a as usize], &shortcuts, false).is_some()
        });
        let opts = crate::OPTS.map(|(o, _)| crate::opt(o));
        let start_prefs = crate::start_prefs::current();
        let weather_city = (start_prefs.weather_city as usize) % crate::weather::CITIES.len();
        Self {
            changes: modified::collect_modified().into(),
            tray: TraySnapshot::capture(),
            live: LiveStatus::capture(),
            shortcuts, conflict,
            monitors: unsafe { crate::barmon::all() }.into(),
            chosen: crate::barmon::chosen(),
            second: second::enabled(),
            auto: autodark::config(),
            manual: autodark::manual_override_active(),
            style: st::bar_style(),
            pal: *st::pal(),
            side: st::side(),
            floating: st::floating(),
            opacity: st::bar_opacity(),
            start_opacity: crate::start_opacity(),
            cal_opacity: crate::cal_opacity(),
            corners: st::corners(),
            hide: st::autohide_mode(),
            size: st::bar_size(),
            align_left: st::align_left(),
            start_left: st::start_left(),
            tray_all: st::tray_all(),
            start_prefs,
            weather_city,
            active_color_preset: st::match_preset(st::bar_style(), st::custom_colors()),
            power: crate::fly::base_power_order(),
            reduced_motion: !winrust_common::motion::enabled(),
            font: st::custom_ui_font().unwrap_or_default(),
            faces: (st::ui_face(), st::icon_face()),
            lang: lang!(),
            tokens: Tokens::active(dpi_scale, opts[Opt::FontPct as usize]),
            seconds: clock_format::seconds(),
            clock: clock_format::current(),
            opts,
        }
    }

    pub fn opt(&self, o: Opt) -> u32 { self.opts[o as usize] }

    pub fn vertical(&self) -> bool { matches!(self.side, Side::Left | Side::Right) }

    pub fn needs_timer(&self) -> bool {
        self.live.remaining.is_some() || self.seconds
    }
}
