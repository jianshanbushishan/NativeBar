//! A draft contains absolute values. Project it over every newly captured model
//! until the worker acknowledges it. Only the last value of each field is needed.
use super::*;
use nativebar_common::{autodark::{self, AutoDarkConfig}, style as st};
use view::StudioViewModel;

#[derive(Clone, Default)]
pub(super) struct Draft {
    opacity: Option<u8>,
    auto: Option<AutoDarkConfig>,
    opts: Vec<(Opt, u32)>,
    pub(super) clock: Option<clock_format::Format>,
    tray: HashMap<String, TrayRule>,
    floating: Option<bool>,
    second: Option<bool>,
    start_left: Option<bool>,
    tray_all: Option<bool>,
    cols: Option<u8>,
    rows: Option<u8>,
    widgets: [Option<bool>; 5],
    // Absolute, independent settings that need no read-modify-write.
    patch: ConfigPatch,
}

impl Draft {
    pub(super) fn opt(&mut self, o: Opt, value: u32) {
        self.opts.retain(|&(key, _)| key != o);
        self.opts.push((o, value));
    }

    pub(super) fn desktop_opacity(&self) -> Option<u32> {
        self.opts.iter().find(|(o, _)| *o == Opt::DesktopNotesOpacity).map(|&(_, value)| value)
    }

    fn bar(&mut self, v: &StudioViewModel, pct: u8) {
        self.opacity = Some(pct);
        if let Some(cfg) = active_opacity(v.auto.clone(), pct) { self.auto = Some(cfg); }
    }

    /// Returns false for commands requiring exclusive access (e.g. reset/undo).
    pub fn update(&mut self, v: &StudioViewModel, action: &StudioAction) -> bool {
        use StudioAction::*;
        let step = |cur: u8, delta: i16, min: u8| (cur as i32 + delta as i32).clamp(min as i32, 100) as u8;
        match *action {
            SetGlassPreset(bar, start, cal) => {
                self.bar(v, bar);
                self.opt(Opt::StartOpacity, crate::encode_flyout_opacity(start));
                self.opt(Opt::CalOpacity, crate::encode_flyout_opacity(cal));
            }
            SetOpacity(id, pct) => match slider_option(id) {
                Some(o) => self.opt(o, crate::encode_flyout_opacity(pct)),
                None if id == SLIDER_BAR => self.bar(v, pct),
                None => return false,
            },
            StepOpacity(delta) => self.bar(v, step(v.opacity, delta, 0)),
            StepFlyoutOpacity(o, delta) => {
                let cur = match o {
                    Opt::StartOpacity => v.start_opacity,
                    Opt::CalOpacity => v.cal_opacity,
                    Opt::NotesOpacity => v.notes_opacity,
                    Opt::DesktopNotesOpacity => v.desktop_notes_opacity,
                    _ => return false,
                };
                self.opt(o, crate::encode_flyout_opacity(step(cur, delta, crate::MIN_FLYOUT_OPACITY)));
            }
            StepLightMins(_) | StepDarkMins(_) | ToggleSyncGlobalApps | CycleDayStyle | CycleNightStyle
            | SetAutoDarkMode(_) | SetScheduleKind(_) => {
                let mut cfg = v.auto.clone();
                let shift = |cur: u16, delta: i16| (cur as i32 + delta as i32).rem_euclid(1440) as u16;
                let cycle = |style| {
                    let pos = st::ALL.iter().position(|&s| s == style).unwrap_or(0);
                    st::ALL[(pos + 1) % st::ALL.len()]
                };
                match *action {
                    StepLightMins(delta) => cfg.light_mins = shift(cfg.light_mins, delta),
                    StepDarkMins(delta) => cfg.dark_mins = shift(cfg.dark_mins, delta),
                    ToggleSyncGlobalApps => cfg.sync_global_apps = !cfg.sync_global_apps,
                    CycleDayStyle => cfg.day_style = cycle(cfg.day_style),
                    CycleNightStyle => cfg.night_style = cycle(cfg.night_style),
                    SetAutoDarkMode(mode) => {
                        cfg.mode = mode;
                        if mode == AutoDarkMode::Schedule {
                            cfg.schedule_kind = ScheduleKind::SunriseSunset;
                            cfg.sun_lat_x10 = v.location_lat_x10;
                        }
                    }
                    SetScheduleKind(kind) => {
                        cfg.schedule_kind = kind;
                        if kind == ScheduleKind::SunriseSunset { cfg.sun_lat_x10 = v.location_lat_x10; }
                    }
                    _ => unreachable!(),
                }
                self.auto = Some(cfg);
            }
            ToggleOpt(o) => self.opt(o, u32::from(v.opt(o) == 0)),
            SetOpt(o, value) => self.opt(o, value),
            ToggleStartPowerBit(pid) => self.opt(Opt::HideStartPower, crate::toggle_power_bit(v.opt(Opt::HideStartPower), pid)),
            SetClockHour(hour) => self.clock = Some(clock_format::Format { hour, ..v.clock }),
            ToggleClockSeconds => self.clock = Some(v.clock.with_seconds(!v.seconds)),
            ToggleClockWeekday => self.clock = Some(clock_format::Format { weekday: !v.clock.weekday, ..v.clock }),
            ToggleFloating => self.floating = Some(!v.floating),
            ToggleSecondBars => self.second = Some(!v.second),
            ToggleStartLeft => self.start_left = Some(!v.start_left),
            ToggleTrayAll => self.tray_all = Some(!v.tray_all),
            SetTrayRule(ref key, rule) => { self.tray.insert(key.clone(), rule); }
            SetStartGrid(cols, rows) => { self.cols = Some(cols); self.rows = Some(rows); }
            SetStartPinCols(cols) => self.cols = Some(cols),
            SetStartPinRows(rows) => self.rows = Some(rows),
            ToggleStartWidget(idx) => {
                let mut sp = v.start_prefs;
                if let Some(on) = widget(&mut sp, idx as usize) { self.widgets[idx as usize] = Some(!*on); }
            }
            SetSide(side) => self.patch = std::mem::take(&mut self.patch).side(side),
            SetCorners(c) => self.patch = std::mem::take(&mut self.patch).corners(c),
            SetAutoHide(mode) => self.patch = std::mem::take(&mut self.patch).autohide(mode),
            SetBarSize(n) => self.patch = std::mem::take(&mut self.patch).bar_size(n),
            SetAlignLeft(on) => self.patch = std::mem::take(&mut self.patch).align_left(on),
            SetMonitor(ref dev) => self.patch = std::mem::take(&mut self.patch)
                .user_file("nativebar-bar-monitor.txt", (!dev.is_empty()).then(|| dev.as_bytes().to_vec())),
            SetCustomFont(ref face) => self.patch = std::mem::take(&mut self.patch).font(face),
            _ => return false,
        }
        true
    }

    pub fn show(&self, v: &mut StudioViewModel) {
        if let Some(n) = self.opacity { v.opacity = n; }
        if let Some(cfg) = &self.auto { v.auto = cfg.clone(); }
        for &(o, n) in &self.opts {
            v.opts[o as usize] = n;
            if o == Opt::StartOpacity { v.start_opacity = n as u8; }
            if o == Opt::CalOpacity { v.cal_opacity = n as u8; }
            if o == Opt::NotesOpacity { v.notes_opacity = n as u8; }
            if o == Opt::DesktopNotesOpacity { v.desktop_notes_opacity = n as u8; }
        }
        if let Some(f) = self.clock { v.clock = f; v.seconds = clock_format::shows_seconds(f); }
        if let Some(on) = self.floating { v.floating = on; }
        if let Some(on) = self.second { v.second = on; }
        if let Some(on) = self.start_left { v.start_left = on; }
        if let Some(on) = self.tray_all { v.tray_all = on; }
        if let Some(n) = self.cols { v.start_prefs.pin_cols = n; }
        if let Some(n) = self.rows { v.start_prefs.pin_rows = n; }
        for (i, value) in self.widgets.iter().enumerate() {
            if let Some(on) = value { *widget(&mut v.start_prefs, i).unwrap() = *on; }
        }
        if !self.tray.is_empty() && let Some(rows) = std::rc::Rc::get_mut(&mut v.tray.rows) {
            for row in rows { if let Some(rule) = self.tray.get(&row.key) { row.rule = *rule; } }
        }
    }

    pub fn patch(&self) -> ConfigPatch {
        let mut p = self.patch.clone();
        if let Some(n) = self.opacity { p = p.opacity(n); }
        if let Some(cfg) = &self.auto { p = p.autodark(cfg.clone()); }
        for &(o, n) in &self.opts { p = p.opt(o, n); }
        if let Some(f) = self.clock { p = p.user_file(clock_format::FILE, Some(f.encode())); }
        for (key, &rule) in &self.tray { p = p.tray_rule(key, Some(rule)); }
        if let Some(on) = self.floating { p = p.floating(on); }
        if let Some(on) = self.second { p = p.user_file("nativebar-primary-only.txt", (!on).then(|| vec![b'1'])); }
        if let Some(on) = self.start_left { p = p.start_left(on); }
        if let Some(on) = self.tray_all { p = p.tray_all(on); }
        if let Some(n) = self.cols { p = p.start_pin_cols(n); }
        if let Some(n) = self.rows { p = p.start_pin_rows(n); }
        if let Some(on) = self.widgets[0] { p = p.start_weather(on); }
        if let Some(on) = self.widgets[1] { p = p.start_poetry(on); }
        if let Some(on) = self.widgets[2] { p = p.start_pomo(on); }
        if let Some(on) = self.widgets[3] { p = p.start_todo(on); }
        if let Some(on) = self.widgets[4] { p = p.start_media(on); }
        p
    }
}

fn widget(sp: &mut view::StartPrefsView, idx: usize) -> Option<&mut bool> {
    Some(match idx {
        0 => &mut sp.show_weather,
        1 => &mut sp.show_poetry,
        2 => &mut sp.show_pomo,
        3 => &mut sp.show_todo,
        4 => &mut sp.show_media,
        _ => return None,
    })
}

pub(super) fn active_opacity(mut cfg: AutoDarkConfig, pct: u8) -> Option<AutoDarkConfig> {
    if cfg.mode == AutoDarkMode::Fixed { return None; }
    let day = autodark::active_look().map(|(_, _, day)| day).unwrap_or_else(|| st::bar_style().light());
    if day { cfg.day_opacity = pct; } else { cfg.night_opacity = pct; }
    Some(cfg)
}
