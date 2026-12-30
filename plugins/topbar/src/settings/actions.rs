//! WinRust Studio action dispatch, GPO `NoSetTaskbar` guard, live opacity previews, and unified Location sync.

use super::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use winrust_common::{
    autodark::{self, AutoDarkMode, ScheduleKind},
    ipc,
    shortcuts,
    style as st,
};

pub(super) unsafe fn apply_window_frame(h: HWND) {
    let dark = i32::from(!st::bar_style().light());
    let _ = DwmSetWindowAttribute(h, 20, &dark as *const i32 as *const _, 4);
    i18n::reload_lang();
    let title = window_title();
    let prev = crate::win_title(h);
    SetWindowTextW(h, wide(title).as_ptr());
    winrust_common::icons::apply(h, ICON_RES);
    if prev != title && IsWindowVisible(h) != 0 {
        events::sync_own_window(None);
    }
}

/// Returns `false` for navigation, disclosure, language switch, and safety restore actions
/// that remain available even when Windows Group Policy sets `NoSetTaskbar`.
pub(super) fn is_mutating(act: &StudioAction) -> bool {
    !matches!(
        act,
        StudioAction::SelectPillar(_)
            | StudioAction::JumpAnchor(_)
            | StudioAction::ToggleModifiedOnly
            | StudioAction::ToggleExpand(_)
            | StudioAction::ToggleCustomStartGrid
            | StudioAction::SetTrayFilter(_)
            | StudioAction::SetShortcutGroup(_)
            | StudioAction::FocusSearch
            | StudioAction::ClearSearch
            | StudioAction::FocusTraySearch
            | StudioAction::ClearTraySearch
            | StudioAction::FocusShortcutSearch
            | StudioAction::ClearShortcutSearch
            | StudioAction::FocusLocationInput
            | StudioAction::ClearLocationInput
            | StudioAction::DismissStatus
            | StudioAction::StartWatchdog
            | StudioAction::LaunchInstaller
            | StudioAction::PauseAndRestore
            | StudioAction::SetLang(_)
    )
}

/// Applies an in-memory taskbar opacity preview during slider drag (no disk write or broadcast).
pub(super) unsafe fn preview_opacity_pct(pct: u8) {
    let clamped = pct.min(100);
    autodark::preview_active_opacity(clamped);
    st::preview_bar_opacity(clamped);
    repaint_bar_opacity();
}

/// Applies an in-memory Start Menu or Calendar opacity preview during slider drag.
pub(super) fn preview_flyout_opacity(o: Opt, pct: u8) {
    crate::options::set_opt_memory(o, crate::encode_flyout_opacity(pct));
}

/// Persist taskbar opacity and the active AutoDark slot in the same transaction.
pub(super) fn opacity_patch(pct: u8) -> ConfigPatch {
    let clamped = pct.min(100);
    let mut cfg = autodark::config();
    if cfg.mode != AutoDarkMode::Fixed {
        let is_day = autodark::active_look()
            .map(|(_, _, d)| d)
            .unwrap_or_else(|| st::bar_style().light());
        if is_day {
            cfg.day_opacity = clamped;
        } else {
            cfg.night_opacity = clamped;
        }
        return ConfigPatch::default().opacity(clamped).autodark(cfg);
    }
    ConfigPatch::default().opacity(clamped)
}

pub(super) fn opt_needs_relayout(o: Opt) -> bool {
    if matches!(o, Opt::FitContent | Opt::SideTitles) {
        return true;
    }
    crate::fit_mode() && matches!(o, Opt::Spacing | Opt::NoTaskView | Opt::NoClock | Opt::NeverCombine)
}

pub(super) unsafe fn dispatch_action(studio: &std::cell::RefCell<StudioState>, h: HWND, id: u32, act: StudioAction) {
    if !matches!(act, StudioAction::PauseAndRestore | StudioAction::ResetAll) {
        studio.borrow_mut().armed_confirm = None;
    }
    if studio.borrow().pending_save.is_some()
        && (is_mutating(&act) || matches!(act, StudioAction::PauseAndRestore | StudioAction::SetLang(_)))
    {
        return;
    }
    if is_mutating(&act) && bar_settings_locked() {
        studio.borrow_mut().set_status(
            t!(
                "Параметры панели заблокированы политикой Windows",
                "Taskbar settings are locked by Windows Group Policy",
                zh: "任务栏设置已被 Windows 组策略锁定"
            ),
            false,
        );
        return;
    }
    let submit = |patch| save::edit(studio, patch);
    let patch = ConfigPatch::default();
    match act {
        StudioAction::SelectPillar(idx) => {
            let mut s = studio.borrow_mut();
            s.active_pillar = idx.min(TAB_COUNT - 1);
            s.show_modified_only = false;
            s.anchor_highlight = None;
            s.search_query.clear();
            s.active_input = ActiveInput::None;
            s.scroll.offset = 0;
            s.recording_action = None;
        }
        StudioAction::JumpAnchor(anchor) => {
            let mut s = studio.borrow_mut();
            s.active_pillar = anchor.pillar_index().min(TAB_COUNT - 1);
            s.show_modified_only = false;
            s.anchor_highlight = Some(anchor);
            s.pending_scroll_anchor = Some(anchor);
            s.search_query.clear();
            s.active_input = ActiveInput::None;
            s.recording_action = None;
        }
        StudioAction::ToggleModifiedOnly => {
            let mut s = studio.borrow_mut();
            s.show_modified_only = !s.show_modified_only;
            s.search_query.clear();
            s.active_input = ActiveInput::None;
            s.scroll.offset = 0;
        }
        StudioAction::ToggleExpand(which) => {
            let mut s = studio.borrow_mut();
            match which {
                0 => s.expand_appearance = !s.expand_appearance,
                1 => s.expand_layout = !s.expand_layout,
                2 => s.expand_start = !s.expand_start,
                _ => s.expand_system = !s.expand_system,
            }
        }
        StudioAction::RevertModified(key) => submit(modified::revert_key(key)),
        StudioAction::UndoLast => {
            let prev = studio.borrow().undo_stack.last().cloned();
            if let Some(patch) = prev { save::start(studio, save::Request::Undo(patch)); }
        }
        StudioAction::FocusSearch => studio.borrow_mut().active_input = ActiveInput::GlobalSearch,
        StudioAction::ClearSearch => {
            let mut s = studio.borrow_mut();
            s.search_query.clear();
            s.scroll.offset = 0;
        }
        StudioAction::FocusTraySearch => studio.borrow_mut().active_input = ActiveInput::TraySearch,
        StudioAction::ClearTraySearch => {
            let mut s = studio.borrow_mut();
            s.tray_search.clear();
            s.scroll.offset = 0;
        }
        StudioAction::FocusShortcutSearch => studio.borrow_mut().active_input = ActiveInput::ShortcutSearch,
        StudioAction::ClearShortcutSearch => {
            let mut s = studio.borrow_mut();
            s.shortcut_search.clear();
            s.scroll.offset = 0;
        }
        StudioAction::FocusLocationInput => studio.borrow_mut().active_input = ActiveInput::LocationInput,
        StudioAction::ClearLocationInput => {
            studio.borrow_mut().location_input.clear();
        }
        StudioAction::SubmitLocationInput => {
            let q = studio.borrow().location_input.trim().to_string();
            if q.is_empty() { return; }
            if let Some(c) = crate::weather::match_offline_direct(&q) {
                {
                    let mut s = studio.borrow_mut();
                    s.location_input.clear();
                    s.active_input = ActiveInput::None;
                }
                if let Some(idx) = c.preset_idx {
                    let mut cfg = autodark::config();
                    cfg.sun_lat_x10 = crate::weather::city_lat_x10(idx);
                    submit(patch.start_weather_city(idx as u8).autodark(cfg));
                } else {
                    let lat_x100 = (c.lat * 100.0).round().clamp(-9000.0, 9000.0) as i32;
                    let lon_x100 = (c.lon * 100.0).round().clamp(-18000.0, 18000.0) as i32;
                    let mut cfg = autodark::config();
                    cfg.sun_lat_x10 = (c.lat * 10.0).round().clamp(-600.0, 600.0) as i16;
                    submit(patch.start_custom_city(c.name, lat_x100, lon_x100).autodark(cfg));
                }
                return;
            }
            let (searching, online, _) = crate::weather::geocode_results_for(&q);
            if let Some(c) = online.into_iter().next() {
                let lat_x100 = (c.lat * 100.0).round().clamp(-9000.0, 9000.0) as i32;
                let lon_x100 = (c.lon * 100.0).round().clamp(-18000.0, 18000.0) as i32;
                let mut cfg = autodark::config();
                cfg.sun_lat_x10 = (c.lat * 10.0).round().clamp(-600.0, 600.0) as i16;
                {
                    let mut s = studio.borrow_mut();
                    s.location_input.clear();
                    s.active_input = ActiveInput::None;
                }
                submit(patch.start_custom_city(c.name, lat_x100, lon_x100).autodark(cfg));
                return;
            }
            if !searching {
                crate::weather::request_geocode(&q);
            }
            wnd::start_geocode_timer(h);
            studio.borrow_mut().set_status(
                t!("Поиск города в сети…", "Searching city online…", zh: "正在联网查找城市…"),
                true,
            );
        }
        StudioAction::DismissStatus => studio.borrow_mut().status_msg = None,
        StudioAction::SetGlassPreset(bar, start, cal) => {
            let p = opacity_patch(bar)
                .opt(Opt::StartOpacity, crate::encode_flyout_opacity(start))
                .opt(Opt::CalOpacity, crate::encode_flyout_opacity(cal));
            submit(p);
        }
        StudioAction::StepOpacity(delta) if delta != 0 => {
            let next = (st::bar_opacity() as i32 + delta as i32).clamp(0, 100) as u8;
            submit(opacity_patch(next));
        }
        StudioAction::StepOpacity(_) => {}
        StudioAction::StepFlyoutOpacity(o, delta) if delta != 0 => {
            let cur = if o == Opt::StartOpacity { crate::start_opacity() } else { crate::cal_opacity() };
            let next = (cur as i32 + delta as i32).clamp(crate::MIN_FLYOUT_OPACITY as i32, 100) as u8;
            submit(patch.opt(o, crate::encode_flyout_opacity(next)));
        }
        StudioAction::StepFlyoutOpacity(_, _) => {}
        StudioAction::SetAutoDarkMode(mode) => {
            let mut cfg = autodark::config();
            cfg.mode = mode;
            if mode == AutoDarkMode::Schedule {
                cfg.schedule_kind = ScheduleKind::SunriseSunset;
                cfg.sun_lat_x10 = crate::weather::current_lat_x10();
            }
            submit(patch.autodark(cfg));
        }
        StudioAction::SetScheduleKind(kind) => {
            let mut cfg = autodark::config();
            cfg.schedule_kind = kind;
            if kind == ScheduleKind::SunriseSunset {
                cfg.sun_lat_x10 = crate::weather::current_lat_x10();
            }
            submit(patch.autodark(cfg));
        }
        StudioAction::CycleDayStyle => {
            let mut cfg = autodark::config();
            let pos = st::ALL.iter().position(|&s| s == cfg.day_style).unwrap_or(2);
            cfg.day_style = st::ALL[(pos + 1) % st::ALL.len()];
            submit(patch.autodark(cfg));
        }
        StudioAction::CycleNightStyle => {
            let mut cfg = autodark::config();
            let pos = st::ALL.iter().position(|&s| s == cfg.night_style).unwrap_or(3);
            cfg.night_style = st::ALL[(pos + 1) % st::ALL.len()];
            submit(patch.autodark(cfg));
        }
        StudioAction::StepLightMins(delta) => {
            let mut cfg = autodark::config();
            cfg.light_mins = ((cfg.light_mins as i32 + delta as i32).rem_euclid(1440)) as u16;
            submit(patch.autodark(cfg));
        }
        StudioAction::StepDarkMins(delta) => {
            let mut cfg = autodark::config();
            cfg.dark_mins = ((cfg.dark_mins as i32 + delta as i32).rem_euclid(1440)) as u16;
            submit(patch.autodark(cfg));
        }
        StudioAction::ToggleAutoDarkOverride => {
            let cfg = autodark::config();
            if cfg.mode == AutoDarkMode::Fixed {
                let target = if st::bar_style().light() { cfg.night_style } else { cfg.day_style };
                submit(patch.style(target));
                return;
            }
            let is_day = autodark::toggle_quick_tile();
            crate::autodark_rt::sync_windows_global_theme(is_day);
            apply_window_frame(h);
            repaint_live_bar();
        }
        StudioAction::ToggleSyncGlobalApps => {
            let mut cfg = autodark::config();
            cfg.sync_global_apps = !cfg.sync_global_apps;
            submit(patch.autodark(cfg));
        }
        StudioAction::SetStyle(style) => {
            let mut cfg = autodark::config();
            let mut p = patch.style(style);
            if cfg.mode != AutoDarkMode::Fixed {
                cfg.mode = AutoDarkMode::Fixed;
                p = p.autodark(cfg);
            }
            submit(p);
        }
        StudioAction::ApplyColorPreset(idx) => {
            if let Some(&preset) = st::COLOR_PRESETS.get(idx) {
                st::remember_preset(preset);
                let mut cfg = autodark::config();
                let mut p = patch.color_preset(preset);
                if cfg.mode != AutoDarkMode::Fixed {
                    cfg.mode = AutoDarkMode::Fixed;
                    p = p.autodark(cfg);
                }
                submit(p);
            }
        }
        StudioAction::ToggleQuickLightDark => {
            let next = *st::quick_toggle_preset();
            st::remember_preset(next);
            let mut cfg = autodark::config();
            let mut p = patch.color_preset(next);
            if cfg.mode != AutoDarkMode::Fixed {
                cfg.mode = AutoDarkMode::Fixed;
                p = p.autodark(cfg);
            }
            submit(p);
        }
        StudioAction::SetCorners(c) => submit(patch.corners(c)),
        StudioAction::PickColor(idx) => {
            let p = st::pal();
            if let Some(c) = ask_color(h, if idx == 0 { p.bg } else { p.accent }) {
                submit(patch.color(idx, c));
            }
        }
        StudioAction::ResetColors => submit(patch.colors([u32::MAX; 8])),
        StudioAction::FixColorContrast => {
            let p = st::pal();
            submit(patch.color(4, winrust_ui::ensure_contrast(p.accent, p.bg, 4.6)));
        }
        StudioAction::SetSide(side) => submit(patch.side(side)),
        StudioAction::ToggleFloating => submit(patch.floating(!st::floating())),
        StudioAction::SetAutoHide(mode) => submit(patch.autohide(mode)),
        StudioAction::SetBarSize(n) => submit(patch.bar_size(n)),
        StudioAction::SetMonitor(dev) => submit(patch.user_file("topbar-bar-monitor.txt", (!dev.is_empty()).then(|| dev.into_bytes()))),
        StudioAction::ToggleSecondBars => submit(patch.user_file("topbar-primary-only.txt", second::enabled().then(|| vec![b'1']))),
        StudioAction::SetAlignLeft(left) => submit(patch.align_left(left)),
        StudioAction::ToggleStartLeft => submit(patch.start_left(!st::start_left())),
        StudioAction::SetStartGrid(cols, rows) => {
            studio.borrow_mut().custom_start_grid = false;
            submit(patch.start_pin_cols(cols).start_pin_rows(rows));
        }
        StudioAction::SetStartPinCols(cols) => submit(patch.start_pin_cols(cols)),
        StudioAction::SetStartPinRows(rows) => submit(patch.start_pin_rows(rows)),
        StudioAction::ToggleCustomStartGrid => {
            studio.borrow_mut().custom_start_grid = true;
        }
        StudioAction::ToggleStartWidget(idx) => {
            let sp = crate::start_prefs::current();
            let p = match idx {
                0 => patch.start_weather(!sp.show_weather),
                1 => patch.start_poetry(!sp.show_poetry),
                2 => patch.start_pomo(!sp.show_pomo),
                3 => patch.start_todo(!sp.show_todo),
                4 => patch.start_media(!sp.show_media),
                5 => patch.start_note(!sp.show_note),
                _ => patch,
            };
            submit(p);
        }
        StudioAction::ToggleStartPowerBit(pid) => {
            let next = crate::toggle_power_bit(crate::opt(Opt::HideStartPower), pid);
            submit(patch.opt(Opt::HideStartPower, next));
        }
        StudioAction::SetClockHour(hour) => {
            let f = clock_format::current();
            submit(clock_format::Format { hour, ..f }.patch());
        }
        StudioAction::ToggleClockSeconds => submit(clock_format::current().with_seconds(!clock_format::seconds()).patch()),
        StudioAction::ToggleClockWeekday => {
            let f = clock_format::current();
            submit(clock_format::Format { weekday: !f.weekday, ..f }.patch());
        }
        StudioAction::ToggleTrayAll => submit(patch.tray_all(!st::tray_all())),
        StudioAction::SetTrayFilter(f) => studio.borrow_mut().tray_filter = f,
        StudioAction::CollapseAllTrayToOverflow => submit(pillar_modules::collapse_patch()),
        StudioAction::SetTrayRule(key, rule) => submit(patch.tray_rule(&key, Some(rule))),
        StudioAction::SetShortcutGroup(g) => studio.borrow_mut().shortcut_group = g,
        StudioAction::RecordShortcut(act) => {
            let mut s = studio.borrow_mut();
            s.recording_action = if s.recording_action == Some(act) { None } else { Some(act) };
        }
        StudioAction::ResetShortcut(act) => {
            save::start(studio, save::Request::Resolve(act, act.default()));
        }
        StudioAction::ResetAllShortcuts => {
            save::start(studio, save::Request::Reset(4));
        }
        StudioAction::ResolveShortcutConflict(target, other, swap) => {
            let previous = studio.borrow().last_overwritten_shortcut;
            let key = if swap {
                previous.filter(|(a, _)| *a == target).map(|(_, sc)| sc).unwrap_or_else(|| target.default())
            } else {
                shortcuts::NONE
            };
            save::start(studio, save::Request::Resolve(other, key));
        }
        StudioAction::ToggleOpt(o) => submit(patch.opt(o, u32::from(crate::opt(o) == 0))),
        StudioAction::SetOpt(o, v) => submit(patch.opt(o, v)),
        StudioAction::SetLocation(idx) => {
            let idx = idx % crate::weather::CITIES.len();
            let mut cfg = autodark::config();
            cfg.sun_lat_x10 = crate::weather::city_lat_x10(idx);
            {
                let mut s = studio.borrow_mut();
                s.location_input.clear();
                if s.active_input == ActiveInput::LocationInput {
                    s.active_input = ActiveInput::None;
                }
            }
            submit(patch.start_weather_city(idx as u8).autodark(cfg));
        }
        StudioAction::SetCustomLocation(name, lat_x100, lon_x100) => {
            let mut cfg = autodark::config();
            cfg.sun_lat_x10 = ((lat_x100 as f32) / 10.0).round().clamp(-600.0, 600.0) as i16;
            {
                let mut s = studio.borrow_mut();
                s.location_input.clear();
                if s.active_input == ActiveInput::LocationInput {
                    s.active_input = ActiveInput::None;
                }
            }
            submit(patch.start_custom_city(name, lat_x100, lon_x100).autodark(cfg));
        }
        StudioAction::SetCustomFont(face) => submit(patch.font(&face)),
        StudioAction::SetLang(l) => save::start(studio, save::Request::Language(l)),
        StudioAction::ToggleRunAsAdmin => studio.borrow_mut().login_task.toggle(),
        StudioAction::StartWatchdog => {
            let candidate = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("reshell.exe")))
                .filter(|p| p.is_file())
                .unwrap_or_else(|| PathBuf::from(winrust_common::launch::program_files_dir()).join(r"topbar\reshell.exe"));
            if candidate.is_file() && winrust_common::launch::executable_args(&candidate, &[]) {
                studio.borrow_mut().set_status(t!("Автозащита запущена", "Crash recovery started", zh: "崩溃自动保护已启动"), true);
            } else {
                studio.borrow_mut().set_status(t!("Не найден reshell.exe", "reshell.exe not found", zh: "未找到保护程序 reshell.exe"), false);
            }
        }
        StudioAction::LaunchInstaller => {
            let candidate = winrust_common::install::self_exe();
            let fallback = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("plugin-launcher.exe")));
            let target = candidate.is_file().then_some(candidate).or_else(|| fallback.filter(|p| p.is_file()));
            if let Some(exe) = target {
                if winrust_common::launch::executable_args(&exe, &[]) {
                    studio.borrow_mut().set_status(t!("Установщик открыт", "Installer opened", zh: "已打开正式安装向导"), true);
                } else {
                    studio.borrow_mut().set_status(t!("Не удалось запустить установщик", "Could not launch installer", zh: "无法启动安装向导"), false);
                }
            } else {
                studio.borrow_mut().set_status(t!("Установщик не найден", "Installer executable not found", zh: "未找到安装向导程序"), false);
            }
        }
        StudioAction::PauseAndRestore => {
            let armed = {
                let mut s = studio.borrow_mut();
                if s.armed_confirm == Some(id) {
                    s.armed_confirm = None;
                    true
                } else {
                    s.armed_confirm = Some(id);
                    false
                }
            };
            if armed {
                let bar = BAR.load(Relaxed) as HWND;
                DestroyWindow(h);
                if ipc::sandbox_remaining_secs().is_some() {
                    if !bar.is_null() {
                        crate::autodark_rt::stop_sandbox(bar);
                    }
                } else {
                    crate::power::close_bar_confirmed();
                }
            }
        }
        StudioAction::ResetAll => {
            let armed = {
                let mut s = studio.borrow_mut();
                if s.armed_confirm == Some(id) {
                    s.armed_confirm = None;
                    true
                } else {
                    s.armed_confirm = Some(id);
                    false
                }
            };
            if armed {
                save::start(studio, save::Request::Reset(6));
            }
        }
    }
}
