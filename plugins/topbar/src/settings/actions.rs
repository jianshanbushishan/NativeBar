//! WinRust Studio action dispatch, GPO `NoSetTaskbar` guard, and AutoDark-aware opacity updates.

use super::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use winrust_common::{
    autodark::{self, AutoDarkMode},
    ipc,
    profile::{self, ProfileSnapshot},
    shortcuts,
    style as st,
};

pub(super) unsafe fn apply_window_frame(h: HWND) {
    let dark = i32::from(!st::bar_style().light());
    let _ = DwmSetWindowAttribute(h, 20, &dark as *const i32 as *const _, 4);
    let title = if crate::opt(Opt::PrivacyMode) != 0 {
        t!("WinRust Studio · Приватность", "WinRust Studio · Privacy On", zh: "WinRust Studio · 演示隐私中")
    } else {
        "WinRust Studio"
    };
    SetWindowTextW(h, wide(title).as_ptr());
}

/// Returns `false` for navigation, read-only export, language switch, and safety restore actions
/// that remain available even when Windows Group Policy sets `NoSetTaskbar`.
pub(super) fn is_mutating(act: &StudioAction) -> bool {
    !matches!(
        act,
        StudioAction::SelectPillar(_)
            | StudioAction::SelectSubTab(_)
            | StudioAction::JumpAnchor(_)
            | StudioAction::TogglePreviewCollapse
            | StudioAction::ToggleShareDrawer
            | StudioAction::ToggleModifiedOnly
            | StudioAction::SetTrayFilter(_)
            | StudioAction::SetShortcutGroup(_)
            | StudioAction::FocusSearch
            | StudioAction::ClearSearch
            | StudioAction::FocusTraySearch
            | StudioAction::ClearTraySearch
            | StudioAction::FocusShortcutSearch
            | StudioAction::ClearShortcutSearch
            | StudioAction::CancelImportProfile
            | StudioAction::DismissStatus
            | StudioAction::ExportProfile
            | StudioAction::CopyShareCode
            | StudioAction::StartWatchdog
            | StudioAction::LaunchInstaller
            | StudioAction::PauseAndRestore
            | StudioAction::SetLang(_)
            | StudioAction::TogglePomodoro
            | StudioAction::ResetPomodoro
            | StudioAction::OpenCalendarFlyout
    )
}

/// Applies an in-memory opacity preview during slider drag (no disk write or broadcast).
pub(super) unsafe fn preview_opacity_pct(pct: u8) {
    let clamped = pct.min(100);
    autodark::preview_active_opacity(clamped);
    st::preview_bar_opacity(clamped);
    repaint_bar_opacity();
}

/// Persists bar opacity without broadcasting a style reload, keeping the active AutoDark day/night slot synced.
pub(super) unsafe fn apply_opacity_pct(pct: u8) {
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
        let _ = autodark::save_config_quiet(&cfg);
    }
    st::set_bar_opacity(clamped);
    repaint_bar_opacity();
}

fn opt_needs_relayout(o: Opt) -> bool {
    if matches!(o, Opt::FitContent | Opt::SideTitles | Opt::FloatDock | Opt::DockSpace | Opt::HideDelay) {
        return true;
    }
    crate::fit_mode() && matches!(
        o,
        Opt::Spacing | Opt::NoTaskView | Opt::RecycleBin | Opt::NoClock | Opt::PomoPill | Opt::TodoPill
            | Opt::CpuWidget | Opt::MemWidget | Opt::GpuWidget | Opt::NetWidget | Opt::CompactStats
            | Opt::AppIconPx | Opt::NeverCombine
    )
}

pub(super) unsafe fn dispatch_action(studio: &std::cell::RefCell<StudioState>, h: HWND, id: u32, act: StudioAction) {
    if !matches!(act, StudioAction::PauseAndRestore | StudioAction::ResetPillar(_) | StudioAction::ResetAll) {
        studio.borrow_mut().armed_confirm = None;
    }
    if bar_settings_locked() && is_mutating(&act) {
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
        StudioAction::SelectSubTab(sub) => {
            let mut s = studio.borrow_mut();
            let p = s.active_pillar.min(TAB_COUNT - 1);
            s.sub_tabs[p] = sub;
            s.scroll.offset = 0;
            s.anchor_highlight = None;
        }
        StudioAction::JumpAnchor(anchor) => {
            let mut s = studio.borrow_mut();
            let p = anchor.pillar_index().min(TAB_COUNT - 1);
            s.active_pillar = p;
            s.sub_tabs[p] = anchor.sub_tab_index();
            s.show_modified_only = false;
            s.anchor_highlight = Some(anchor);
            s.pending_scroll_anchor = Some(anchor);
            s.search_query.clear();
            s.active_input = ActiveInput::None;
            s.recording_action = None;
        }
        StudioAction::TogglePreviewCollapse => {
            let mut s = studio.borrow_mut();
            s.preview_collapsed = !s.preview_collapsed;
        }
        StudioAction::ToggleShareDrawer => {
            let mut s = studio.borrow_mut();
            s.share_drawer_open = !s.share_drawer_open;
            if !s.share_drawer_open {
                s.share_error = None;
                s.pending_import = None;
            }
        }
        StudioAction::ToggleModifiedOnly => {
            let mut s = studio.borrow_mut();
            s.show_modified_only = !s.show_modified_only;
            s.search_query.clear();
            s.active_input = ActiveInput::None;
            s.scroll.offset = 0;
        }
        StudioAction::RevertModified(key) => {
            studio.borrow_mut().push_undo();
            modified::revert_key(key);
            apply_window_frame(h);
            studio.borrow_mut().set_status(t!("Настройка сброшена", "Reverted to default", zh: "已还原为默认值"), true);
        }
        StudioAction::UndoLast => {
            let prev = studio.borrow_mut().undo_stack.pop();
            if let Some(snap) = prev {
                let _ = snap.apply_shared();
                apply_bar_opts(&snap.bar_opts);
                apply_window_frame(h);
                second::invalidate();
                relook(true);
                studio.borrow_mut().set_status(t!("Отменено", "Undid last change", zh: "已撤销上一步更改"), true);
            }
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
        StudioAction::DismissStatus => studio.borrow_mut().status_msg = None,
        StudioAction::ApplyPreset(preset) => {
            studio.borrow_mut().push_undo();
            let snap = ProfileSnapshot::for_preset(preset);
            let _ = snap.apply_shared();
            apply_bar_opts(&snap.bar_opts);
            apply_window_frame(h);
            second::invalidate();
            relook(true);
            studio.borrow_mut().set_status(tf!("Применён пресет: {}", "Applied preset: {}", zh: "已应用预设：{}", preset.title()), true);
        }
        StudioAction::SaveCustomPreset => {
            let n = profile::list_custom_presets().len() + 1;
            let name = tf!("Мой пресет #{n}", "My Preset #{n}", zh: "我的方案 #{n}");
            let sub = format!("{} · {}%", side_name(st::side()), st::bar_opacity());
            let snap = ProfileSnapshot::capture(capture_bar_opts());
            match profile::save_custom_preset(&name, &sub, snap) {
                Ok(_) => studio.borrow_mut().set_status(tf!("Сохранён пресет: {name}", "Saved preset: {name}", zh: "已保存自定义方案：{name}"), true),
                Err(_) => studio.borrow_mut().set_status(t!("Не удалось сохранить пресет", "Failed to save custom preset", zh: "保存自定义方案失败"), false),
            }
        }
        StudioAction::ApplyCustomPreset(pid) => {
            if let Some(cp) = profile::list_custom_presets().into_iter().find(|p| p.id == pid) {
                studio.borrow_mut().push_undo();
                let _ = cp.snapshot.apply_shared();
                apply_bar_opts(&cp.snapshot.bar_opts);
                apply_window_frame(h);
                second::invalidate();
                relook(true);
                studio.borrow_mut().set_status(tf!("Применён пресет: {}", "Applied preset: {}", zh: "已应用方案：{}", cp.name), true);
            }
        }
        StudioAction::DeleteCustomPreset(pid) => {
            let _ = profile::delete_custom_preset(&pid);
            studio.borrow_mut().set_status(t!("Пресет удалён", "Custom preset deleted", zh: "已删除自定义方案"), true);
        }
        StudioAction::ExportProfile => {
            if let Some(path) = pick_file(h, true, "WinRust Profile (*.wrprofile)\0*.wrprofile\0All (*.*)\0*.*\0", "wrprofile", "WinRust.wrprofile") {
                let snap = ProfileSnapshot::capture(capture_bar_opts());
                match snap.write_to_path(std::path::Path::new(&path)) {
                    Ok(()) => studio.borrow_mut().set_status(t!("Профиль экспортирован", "Profile exported (.wrprofile)", zh: "配置快照已导出 (.wrprofile)"), true),
                    Err(_) => studio.borrow_mut().set_status(t!("Ошибка записи файла", "Failed to write profile file", zh: "导出失败：无法写入文件"), false),
                }
            }
        }
        StudioAction::ImportProfile => {
            if let Some(path) = pick_file(h, false, "WinRust Profile (*.wrprofile;*.wrbar)\0*.wrprofile;*.wrbar\0All (*.*)\0*.*\0", "wrprofile", "") {
                match ProfileSnapshot::read_from_path(std::path::Path::new(&path)) {
                    Ok(snap) => {
                        let mut s = studio.borrow_mut();
                        s.share_drawer_open = true;
                        s.share_error = None;
                        s.pending_import = Some((t!("Файл", "File", zh: "文件").into(), snap));
                    }
                    Err(_) => {
                        let mut s = studio.borrow_mut();
                        s.share_drawer_open = true;
                        s.pending_import = None;
                        s.share_error = Some(t!("Неверный файл или SHA-256", "Invalid file or SHA-256 mismatch", zh: "校验失败：文件格式无效或 SHA-256 不匹配").into());
                    }
                }
            }
        }
        StudioAction::CopyShareCode => {
            let code = ProfileSnapshot::capture(capture_bar_opts()).to_share_code();
            let ok = crate::shared::set_clip_text(h, &code);
            let mut s = studio.borrow_mut();
            if ok {
                s.set_status(t!("Код профиля скопирован в буфер обмена", "Share code copied to clipboard", zh: "WINRUST-PROFILE-1 分享码已复制"), true);
            } else {
                s.set_status(t!("Не удалось открыть буфер обмена", "Could not access clipboard", zh: "无法访问系统剪贴板"), false);
            }
        }
        StudioAction::PasteShareCode => {
            let text = crate::shared::get_clip_text_capped(h, 64 * 1024).unwrap_or_default();
            match ProfileSnapshot::from_share_code(&text) {
                Ok(snap) => {
                    let mut s = studio.borrow_mut();
                    s.share_drawer_open = true;
                    s.share_error = None;
                    s.pending_import = Some((t!("Буфер", "Clipboard", zh: "剪贴板").into(), snap));
                }
                Err(_) => {
                    let mut s = studio.borrow_mut();
                    s.share_drawer_open = true;
                    s.pending_import = None;
                    s.share_error = Some(t!("Неверный код WINRUST-PROFILE-1", "No valid WINRUST-PROFILE-1 code in clipboard", zh: "校验失败：剪贴板中未找到有效的 WINRUST-PROFILE-1 分享码").into());
                }
            }
        }
        StudioAction::ConfirmImportProfile => {
            let pending = studio.borrow_mut().pending_import.take();
            if let Some((_, snap)) = pending {
                studio.borrow_mut().push_undo();
                let _ = snap.apply_shared();
                apply_bar_opts(&snap.bar_opts);
                apply_window_frame(h);
                second::invalidate();
                relook(true);
                let mut s = studio.borrow_mut();
                s.share_drawer_open = false;
                s.share_error = None;
                s.set_status(t!("Профиль применён", "Profile applied successfully", zh: "配置快照已应用"), true);
            }
        }
        StudioAction::CancelImportProfile => {
            let mut s = studio.borrow_mut();
            s.pending_import = None;
            s.share_error = None;
        }
        StudioAction::SetAutoDarkMode(mode) => {
            let mut cfg = autodark::config();
            cfg.mode = mode;
            let _ = autodark::save_config(&cfg);
            if let Some((_, _, is_day)) = autodark::active_look() {
                crate::autodark_rt::sync_windows_global_theme(is_day);
            }
            apply_window_frame(h);
            repaint_live_bar();
        }
        StudioAction::SetScheduleKind(kind) => {
            let mut cfg = autodark::config();
            cfg.schedule_kind = kind;
            let _ = autodark::save_config(&cfg);
            repaint_live_bar();
        }
        StudioAction::SetSunLat(lat_x10) => {
            let mut cfg = autodark::config();
            cfg.sun_lat_x10 = lat_x10.clamp(-600, 600);
            let _ = autodark::save_config(&cfg);
            repaint_live_bar();
        }
        StudioAction::CycleDayStyle => {
            let mut cfg = autodark::config();
            let pos = st::ALL.iter().position(|&s| s == cfg.day_style).unwrap_or(2);
            cfg.day_style = st::ALL[(pos + 1) % st::ALL.len()];
            let _ = autodark::save_config(&cfg);
            apply_window_frame(h);
            repaint_live_bar();
        }
        StudioAction::CycleNightStyle => {
            let mut cfg = autodark::config();
            let pos = st::ALL.iter().position(|&s| s == cfg.night_style).unwrap_or(3);
            cfg.night_style = st::ALL[(pos + 1) % st::ALL.len()];
            let _ = autodark::save_config(&cfg);
            apply_window_frame(h);
            repaint_live_bar();
        }
        StudioAction::StepLightMins(delta) => {
            let mut cfg = autodark::config();
            cfg.light_mins = ((cfg.light_mins as i32 + delta as i32).rem_euclid(1440)) as u16;
            let _ = autodark::save_config(&cfg);
            repaint_live_bar();
        }
        StudioAction::StepDarkMins(delta) => {
            let mut cfg = autodark::config();
            cfg.dark_mins = ((cfg.dark_mins as i32 + delta as i32).rem_euclid(1440)) as u16;
            let _ = autodark::save_config(&cfg);
            repaint_live_bar();
        }
        StudioAction::ToggleAutoDarkOverride => {
            let is_day = autodark::toggle_quick_tile();
            crate::autodark_rt::sync_windows_global_theme(is_day);
            apply_window_frame(h);
            repaint_live_bar();
        }
        StudioAction::ToggleSyncGlobalApps => {
            let mut cfg = autodark::config();
            cfg.sync_global_apps = !cfg.sync_global_apps;
            let _ = autodark::save_config(&cfg);
            if cfg.sync_global_apps {
                crate::autodark_rt::sync_windows_global_theme(st::bar_style().light());
            }
        }
        StudioAction::SetStyle(style) => {
            let was_dock = crate::dock();
            let mut cfg = autodark::config();
            if cfg.mode != AutoDarkMode::Fixed {
                cfg.mode = AutoDarkMode::Fixed;
                let _ = autodark::save_config_quiet(&cfg);
            }
            st::set_style(style);
            apply_window_frame(h);
            if crate::dock() != was_dock { relook(true); } else { repaint_live_bar(); }
        }
        StudioAction::StepOpacity(delta) if delta != 0 => {
            let next = (st::bar_opacity() as i32 + delta as i32).clamp(0, 100) as u8;
            apply_opacity_pct(next);
        }
        StudioAction::StepOpacity(_) => {}
        StudioAction::SetCorners(c) => {
            let _ = st::try_set_corners(c);
            if crate::dock() { relook(false); } else { repaint_live_bar(); }
        }
        StudioAction::ToggleOpt(o) => {
            flip(o);
            if matches!(o, Opt::CpuWidget | Opt::MemWidget | Opt::GpuWidget | Opt::NetWidget | Opt::CompactStats) {
                crate::widgets::poll();
            }
            if matches!(o, Opt::NeverCombine | Opt::SideTitles) {
                refresh_buttons();
            }
            if matches!(o, Opt::NoIconContrast) {
                crate::icon_contrast::clear_cache();
            }
            if matches!(o, Opt::AppIconPx) {
                reload_icons_if_needed();
            }
            if matches!(o, Opt::PrivacyMode) {
                fly_refresh();
                apply_window_frame(h);
            }
            if opt_needs_relayout(o) {
                second::invalidate();
                relook(true);
            } else {
                repaint_live_bar();
            }
        }
        StudioAction::SetOpt(o, v) => {
            crate::set_opt(o, v);
            if matches!(o, Opt::CpuWidget | Opt::NetWidget) {
                crate::widgets::poll();
            }
            if matches!(o, Opt::AppIconPx) {
                reload_icons_if_needed();
            }
            if opt_needs_relayout(o) {
                second::invalidate();
                relook(true);
            } else {
                repaint_live_bar();
            }
        }
        StudioAction::SetDimStrength(v) => {
            crate::set_opt(Opt::DimStrength, if v == crate::dim::DEFAULT_STRENGTH { 0 } else { v });
        }
        StudioAction::SetDimDelay(v) => crate::set_opt(Opt::DimDelay, v),
        StudioAction::PickColor(idx) => {
            let p = st::pal();
            let cur = if idx == 0 { p.bg } else { p.accent };
            if let Some(c) = ask_color(h, cur) {
                st::set_custom_color(idx, Some(c));
                repaint_live_bar();
            }
        }
        StudioAction::ResetColors => {
            studio.borrow_mut().push_undo();
            st::reset_custom();
            repaint_live_bar();
        }
        StudioAction::FixColorContrast => {
            studio.borrow_mut().push_undo();
            let p = st::pal();
            let fixed = winrust_ui::ensure_contrast(p.accent, p.bg, 4.6);
            st::set_custom_color(4, Some(fixed));
            repaint_live_bar();
            studio.borrow_mut().set_status(t!("Контраст акцента исправлен (AA)", "Accent contrast adjusted to AA", zh: "已自动修正强调色至 AA 达标"), true);
        }
        StudioAction::SetSide(side) => {
            st::set_side(side);
            refresh_buttons();
            second::invalidate();
            relook(true);
        }
        StudioAction::ToggleFloating => {
            st::set_floating(!st::floating());
            relook(true);
        }
        StudioAction::SetAutoHide(mode) => {
            st::set_autohide_mode(mode);
            relook(true);
        }
        StudioAction::SetHideDelay(ms) => {
            crate::set_opt(Opt::HideDelay, if ms == 2000 { 0 } else { ms });
            relook(true);
        }
        StudioAction::SetHideSlide(v) => crate::set_opt(Opt::HideSlide, v),
        StudioAction::SetBarSize(n) => {
            st::set_bar_size(n);
            reload_icons_if_needed();
            relook(true);
        }
        StudioAction::SetMonitor(dev) => {
            crate::barmon::set_chosen(&dev);
            crate::refresh_windows();
            relook(true);
        }
        StudioAction::ToggleSecondBars => {
            second::set_enabled(!second::enabled());
            relook(true);
        }
        StudioAction::ToggleAltTabMon => st::set_alttab_per_monitor(!st::alttab_per_monitor()),
        StudioAction::SetAlignLeft(left) => {
            st::set_align_left(left);
            if crate::fit_mode() { relook(false); second::invalidate(); } else { repaint_live_bar(); }
        }
        StudioAction::ToggleStartLeft => {
            st::set_start_left(!st::start_left());
            if crate::fit_mode() { relook(false); second::invalidate(); } else { repaint_live_bar(); }
        }
        StudioAction::ToggleTrayAll => {
            st::set_tray_all(!st::tray_all());
            fly_refresh();
            if crate::fit_mode() { relook(false); second::invalidate(); } else { repaint_live_bar(); }
        }
        StudioAction::SetTrayFilter(f) => studio.borrow_mut().tray_filter = f,
        StudioAction::CollapseAllTrayToOverflow => {
            studio.borrow_mut().push_undo();
            let keys: Vec<String> = crate::tray::snapshot_icons().into_iter().map(|(k, _)| k).collect();
            let saved_keys: Vec<String> = profile::tray_rules().into_iter().filter(|(_, r)| *r == profile::TrayRule::Bar).map(|(k, _)| k).collect();
            let all_keys: Vec<String> = keys.into_iter().chain(saved_keys).collect();
            let _ = profile::set_tray_rules_batch(all_keys.iter().map(|k| (k.as_str(), Some(profile::TrayRule::Overflow))));
            fly_refresh();
            if crate::fit_mode() { relook(false); second::invalidate(); } else { repaint_live_bar(); }
            studio.borrow_mut().set_status(t!("Все значки перенесены в меню", "Moved all tray icons to drawer", zh: "已将全部托盘图标移入抽屉"), true);
        }
        StudioAction::ToggleTraySensitive(key) => {
            let _ = profile::toggle_tray_key_sensitive(&key);
            if crate::opt(Opt::PrivacyMode) != 0 {
                fly_refresh();
                if crate::fit_mode() { relook(false); second::invalidate(); } else { repaint_live_bar(); }
            }
        }
        StudioAction::TogglePomodoro => {
            crate::pomodoro::toggle_run();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        }
        StudioAction::ResetPomodoro => {
            crate::pomodoro::reset();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        }
        StudioAction::OpenCalendarFlyout => {
            let bar = BAR.load(Relaxed) as HWND;
            if !bar.is_null() {
                fly::toggle(fly::Kind::Cal);
            }
        }
        StudioAction::ToggleStartPowerBit(pid) => {
            let next = crate::toggle_power_bit(crate::opt(Opt::HideStartPower), pid);
            crate::set_opt(Opt::HideStartPower, next);
            fly::preview_start_settings();
            if crate::fit_mode() { relook(false); second::invalidate(); } else { repaint_live_bar(); }
        }
        StudioAction::SetTrayRule(key, rule) => {
            let _ = profile::set_tray_rule(&key, Some(rule));
            fly_refresh();
            if crate::fit_mode() { relook(false); second::invalidate(); } else { repaint_live_bar(); }
        }
        StudioAction::SetClockHour(hour) => {
            let f = clock_format::current();
            clock_format::save(clock_format::Format { hour, ..f });
        }
        StudioAction::SetClockDate(date) => {
            let f = clock_format::current();
            clock_format::save(clock_format::Format { date, ..f });
        }
        StudioAction::ToggleClockSeconds => {
            let f = clock_format::current();
            let want = !clock_format::seconds();
            if !clock_format::custom_time() && crate::SHOW_SECONDS.get() != want {
                crate::set_system_clock_seconds(want);
            }
            clock_format::save(clock_format::Format { seconds: want, ..f });
        }
        StudioAction::ToggleClockWeekday => {
            let f = clock_format::current();
            clock_format::save(clock_format::Format { weekday: !f.weekday, ..f });
        }
        StudioAction::ToggleClockDateFirst => {
            let f = clock_format::current();
            clock_format::save(clock_format::Format { date_first: !f.date_first, ..f });
        }
        StudioAction::ToggleClockInline => {
            let f = clock_format::current();
            clock_format::save(clock_format::Format { inline: !f.inline, ..f });
        }
        StudioAction::TogglePref(name, default) => {
            let cur = preferences::get(name, u32::from(default)) != 0;
            preferences::put(name, u32::from(!cur));
        }
        StudioAction::SetShortcutGroup(g) => studio.borrow_mut().shortcut_group = g,
        StudioAction::RecordShortcut(act) => {
            let mut s = studio.borrow_mut();
            s.recording_action = if s.recording_action == Some(act) { None } else { Some(act) };
        }
        StudioAction::ResetShortcut(act) => {
            let _ = shortcuts::set(act, act.default());
            studio.borrow_mut().recording_action = None;
        }
        StudioAction::ResetAllShortcuts => {
            studio.borrow_mut().push_undo();
            let _ = shortcuts::reset_all();
            studio.borrow_mut().recording_action = None;
            studio.borrow_mut().set_status(t!("Клавиши сброшены", "All shortcuts reset to defaults", zh: "全部快捷键已恢复默认"), true);
        }
        StudioAction::ResolveShortcutConflict(target, other, swap) => {
            let prev_opt = {
                let mut s = studio.borrow_mut();
                s.push_undo();
                s.last_overwritten_shortcut.take()
            };
            let new_other = if swap {
                prev_opt
                    .filter(|(a, _)| *a == target)
                    .map(|(_, sc)| sc)
                    .unwrap_or_else(|| target.default())
            } else {
                shortcuts::NONE
            };
            let _ = shortcuts::set(other, new_other);
            studio.borrow_mut().set_status(
                if swap { t!("Клавиши поменяны местами", "Shortcuts swapped", zh: "已互换冲突快捷键") }
                else { t!("Конфликт устранён", "Conflict resolved", zh: "已替换原快捷键绑定") },
                true,
            );
        }
        StudioAction::ToggleBarMenuItem(item) => {
            let mut entries = crate::barmenu::order();
            if entries.iter().any(|e| matches!(e, crate::barmenu::Entry::Item(x) if *x == item)) {
                entries.retain(|e| !matches!(e, crate::barmenu::Entry::Item(x) if *x == item));
            } else {
                entries.push(crate::barmenu::Entry::Item(item));
            }
            crate::barmenu::save(&entries);
        }
        StudioAction::ShiftBarMenuItem(item, up) => {
            let mut entries = crate::barmenu::order();
            let _ = crate::barmenu::shifted(&mut entries, item, up);
            crate::barmenu::save(&entries);
        }
        StudioAction::ResetBarMenu => crate::barmenu::save(&crate::barmenu::default_order()),
        StudioAction::SetCustomFont(face) => {
            let _ = st::set_custom_ui_font(&face);
            repaint_live_bar();
        }
        StudioAction::SetLang(l) => {
            i18n::set_lang(l);
            st::broadcast();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        }
        StudioAction::ToggleRunAsAdmin => studio.borrow_mut().login_task.toggle(),
        StudioAction::SetResetTarget(t) => studio.borrow_mut().reset_target = t.min(7),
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
        StudioAction::ResetPillar(p) => {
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
                studio.borrow_mut().push_undo();
                reset::reset_pillar(p);
                apply_window_frame(h);
                studio.borrow_mut().set_status(t!("Раздел сброшен", "Pillar reset to defaults", zh: "当前分类已恢复默认"), true);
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
                studio.borrow_mut().push_undo();
                reset::reset_everything();
                apply_window_frame(h);
                studio.borrow_mut().set_status(t!("Все настройки сброшены", "All settings reset to defaults", zh: "全部设置已恢复出厂默认"), true);
            }
        }
    }
}
