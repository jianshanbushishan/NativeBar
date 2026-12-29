//! Studio data is sampled on open and on changes. Rendering must never rescan
//! the filesystem, enumerate monitors, or start a Task Scheduler query.
use super::*;
use std::rc::Rc;
use winrust_common::{autodark, profile, style as st};

pub(super) struct TraySnapshot {
    pub rows: Rc<[(crate::tray::TrayEntry, bool)]>,
    pub counts: (usize, usize, usize),
}

impl TraySnapshot {
    pub fn capture() -> Self {
        let privacy = crate::opt(Opt::PrivacyMode) != 0;
        let rows = crate::tray::snapshot_icons().into_iter().map(|entry| {
            let sensitive = profile::is_tray_key_sensitive(&entry.app);
            (entry, sensitive)
        }).collect();
        Self { rows, counts: crate::tray::live_tray_counts(privacy) }
    }
}

pub(super) struct LiveStatus {
    pub remaining: Option<u64>,
    pub alive: bool,
    pub mem_mb: f32,
    pub pomo: crate::pomodoro::PomoSnapshot,
    pub todos: (usize, usize),
    pub stage_time: String,
    pub preview: String,
    pub day: u16,
}

impl LiveStatus {
    pub fn capture() -> Self {
        let now = unsafe { crate::display_now() };
        let lunar = crate::opt(Opt::ShowLunar) != 0;
        let base = format!("{:02}:{:02}", now.wHour, now.wMinute);
        let (mut stage_time, _) = clock_format::render_with_lunar(&now, (base.clone(), String::new()), lunar);
        if lunar && !crate::vert() {
            if let Some(divider) = stage_time.find("  ") { stage_time.truncate(divider); }
            if let Some(ld) = crate::lunar::from_solar(now.wYear as i32, now.wMonth as i32, now.wDay as i32) {
                let tag = ld.solar_term.or(ld.festival).map(str::to_string)
                    .unwrap_or_else(|| format!("{}{}", ld.month_short, ld.day_name));
                stage_time.push_str(&format!(" · {tag}"));
            }
        }
        let time = if clock_format::seconds() { format!("{base}:{:02}", now.wSecond) } else { base };
        let date = format!("{:04}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
        let (time, date) = clock_format::render_with_lunar(&now, (time, date), lunar);
        let preview = if date.is_empty() { time } else { format!("{time} {date}") };
        Self {
            remaining: ipc::sandbox_remaining_secs(),
            alive: ipc::reshell_is_alive(),
            mem_mb: winrust_common::proc::current_working_set_mb(),
            pomo: crate::pomodoro::snapshot(),
            todos: crate::todo::progress_on((now.wYear as i32, now.wMonth as i32, now.wDay as i32)),
            stage_time, preview,
            day: autodark::local_clock_now().1,
        }
    }
}

pub(super) struct StudioViewModel {
    pub changes: Rc<[modified::ModifiedEntry]>,
    pub presets: Rc<[profile::CustomPreset]>,
    pub tray: TraySnapshot,
    pub live: LiveStatus,
    pub shortcuts: shortcuts::Table,
    pub conflict: bool,
    pub menu: Rc<[crate::barmenu::Entry]>,
    pub block_f1: bool,
    pub drag_previews: bool,
    pub monitors: Rc<[(String, [i32; 4], bool)]>,
    pub chosen: Option<String>,
    pub second: bool,
    pub auto: autodark::AutoDarkConfig,
    pub manual: bool,
    pub style: Style,
    pub pal: st::Pal,
    pub side: Side,
    pub floating: bool,
    pub dock: bool,
    pub opacity: u8,
    pub corners: Corners,
    pub hide: AutoHide,
    pub size: u8,
    pub per_monitor: bool,
    pub align_left: bool,
    pub start_left: bool,
    pub tray_all: bool,
    pub grid: bool,
    pub power: &'static [u8],
    pub reduced_motion: bool,
    pub font: String,
    pub faces: (&'static str, &'static str),
    pub lang: i18n::Lang,
    pub tokens: Tokens,
    pub seconds: bool,
    pub clock: clock_format::Format,
    pub slide: usize,
    pub dim_strength: u32,
    opts: [u32; crate::OPTS.len()],
}

impl StudioViewModel {
    pub fn capture(dpi_scale: f32) -> Self {
        let shortcuts = shortcuts::snapshot();
        let conflict = shortcuts::ALL.iter().any(|&a| {
            shortcuts::conflict_for(a, shortcuts[a as usize], &shortcuts, false).is_some()
        });
        let opts = crate::OPTS.map(|(o, _)| crate::opt(o));
        Self {
            changes: modified::collect_modified().into(),
            presets: profile::list_custom_presets().into(),
            tray: TraySnapshot::capture(),
            live: LiveStatus::capture(),
            shortcuts, conflict,
            menu: crate::barmenu::order().into(),
            block_f1: preferences::get("BlockF1", 0) != 0,
            drag_previews: preferences::get("DragPreviews", 0) != 0,
            monitors: unsafe { crate::barmon::all() }.into(),
            chosen: crate::barmon::chosen(),
            second: second::enabled(),
            auto: autodark::config(),
            manual: autodark::manual_override_active(),
            style: st::bar_style(),
            pal: *st::pal(),
            side: st::side(),
            floating: st::floating(),
            dock: crate::dock(),
            opacity: st::bar_opacity(),
            corners: st::corners(),
            hide: st::autohide_mode(),
            size: st::bar_size(),
            per_monitor: st::alttab_per_monitor(),
            align_left: st::align_left(),
            start_left: st::start_left(),
            tray_all: st::tray_all(),
            grid: crate::start_prefs::grid(),
            power: crate::fly::base_power_order(),
            reduced_motion: !winrust_common::motion::enabled(),
            font: st::custom_ui_font().unwrap_or_default(),
            faces: (st::ui_face(), st::icon_face()),
            lang: lang!(),
            tokens: Tokens::active(dpi_scale, opts[Opt::FontPct as usize]),
            seconds: clock_format::seconds(),
            clock: clock_format::current(),
            slide: crate::anim::slide_speed() as usize,
            dim_strength: crate::dim::strength(),
            opts,
        }
    }

    pub fn opt(&self, o: Opt) -> u32 { self.opts[o as usize] }

    pub fn vertical(&self) -> bool { matches!(self.side, Side::Left | Side::Right) }

    pub fn needs_timer(&self) -> bool {
        self.live.remaining.is_some() || self.live.pomo.running || self.seconds
    }
}
