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
            | StudioAction::SetTrayFilter(_)
            | StudioAction::SetShortcutGroup(_)
            | StudioAction::FocusSearch
            | StudioAction::ClearSearch
            | StudioAction::DismissStatus
            | StudioAction::ExportProfile
            | StudioAction::CopyShareCode
            | StudioAction::PauseAndRestore
            | StudioAction::SetLang(_)
            | StudioAction::TogglePomodoro
            | StudioAction::ResetPomodoro
            | StudioAction::OpenCalendarFlyout
    )
}

/// Updates bar opacity, keeping the active AutoDark day/night slot synchronized when AutoDark is
/// not in `Fixed` mode so slider drags and steppers visibly move the live bar.
pub(super) fn apply_opacity_pct(pct: u8) {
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
        let _ = autodark::save_config(&cfg);
    }
    st::set_bar_opacity(clamped);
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
            s.anchor_highlight = None;
            s.search_query.clear();
            s.search_focused = false;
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
            s.anchor_highlight = Some(anchor);
            s.pending_scroll_anchor = Some(anchor);
            s.search_query.clear();
            s.search_focused = false;
            s.recording_action = None;
        }
        StudioAction::TogglePreviewCollapse => {
            let mut s = studio.borrow_mut();
            s.preview_collapsed = !s.preview_collapsed;
        }
        StudioAction::ToggleShareDrawer => {
            let mut s = studio.borrow_mut();
            s.share_drawer_open = !s.share_drawer_open;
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
        StudioAction::FocusSearch => studio.borrow_mut().search_focused = true,
        StudioAction::ClearSearch => {
            let mut s = studio.borrow_mut();
            s.search_query.clear();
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
                        studio.borrow_mut().push_undo();
                        let _ = snap.apply_shared();
                        apply_bar_opts(&snap.bar_opts);
                        apply_window_frame(h);
                        second::invalidate();
                        relook(true);
                        studio.borrow_mut().set_status(t!("Профиль импортирован", "Profile imported successfully", zh: "配置快照导入成功"), true);
                    }
                    Err(_) => studio.borrow_mut().set_status(t!("Неверный файл профиля или контрольная сумма", "Invalid profile or SHA-256 checksum mismatch", zh: "导入失败：格式无效或 SHA-256 校验未通过"), false),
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
                    studio.borrow_mut().push_undo();
                    let _ = snap.apply_shared();
                    apply_bar_opts(&snap.bar_opts);
                    apply_window_frame(h);
                    second::invalidate();
                    relook(true);
                    studio.borrow_mut().set_status(t!("Код профиля успешно применён", "Share code applied", zh: "分享码配置已应用"), true);
                }
                Err(_) => studio.borrow_mut().set_status(t!("В буфере нет корректного кода WINRUST-PROFILE-1", "Clipboard does not contain a valid WINRUST-PROFILE-1 code", zh: "剪贴板中未找到有效的 WINRUST-PROFILE-1 分享码"), false),
            }
        }
        StudioAction::SetAutoDarkMode(mode) => {
            let mut cfg = autodark::config();
            cfg.mode = mode;
            let _ = autodark::save_config(&cfg);
            if let Some((_, _, is_day)) = autodark::active_look() {
                crate::autodark_rt::sync_windows_global_theme(is_day);
            }
            apply_window_frame(h);
            relook(false);
        }
        StudioAction::SetScheduleKind(kind) => {
            let mut cfg = autodark::config();
            cfg.schedule_kind = kind;
            let _ = autodark::save_config(&cfg);
            relook(false);
        }
        StudioAction::CycleDayStyle => {
            let mut cfg = autodark::config();
            let pos = st::ALL.iter().position(|&s| s == cfg.day_style).unwrap_or(2);
            cfg.day_style = st::ALL[(pos + 1) % st::ALL.len()];
            let _ = autodark::save_config(&cfg);
            apply_window_frame(h);
            relook(false);
        }
        StudioAction::CycleNightStyle => {
            let mut cfg = autodark::config();
            let pos = st::ALL.iter().position(|&s| s == cfg.night_style).unwrap_or(3);
            cfg.night_style = st::ALL[(pos + 1) % st::ALL.len()];
            let _ = autodark::save_config(&cfg);
            apply_window_frame(h);
            relook(false);
        }
        StudioAction::StepLightMins(delta) => {
            let mut cfg = autodark::config();
            cfg.light_mins = ((cfg.light_mins as i32 + delta as i32).rem_euclid(1440)) as u16;
            let _ = autodark::save_config(&cfg);
            relook(false);
        }
        StudioAction::StepDarkMins(delta) => {
            let mut cfg = autodark::config();
            cfg.dark_mins = ((cfg.dark_mins as i32 + delta as i32).rem_euclid(1440)) as u16;
            let _ = autodark::save_config(&cfg);
            relook(false);
        }
        StudioAction::ToggleAutoDarkOverride => {
            let is_day = autodark::toggle_quick_tile();
            crate::autodark_rt::sync_windows_global_theme(is_day);
            apply_window_frame(h);
            relook(false);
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
            let mut cfg = autodark::config();
            if cfg.mode != AutoDarkMode::Fixed {
                cfg.mode = AutoDarkMode::Fixed;
                let _ = autodark::save_config(&cfg);
            }
            st::set_style(style);
            apply_window_frame(h);
            relook(false);
        }
        StudioAction::StepOpacity(delta) if delta != 0 => {
            let next = (st::bar_opacity() as i32 + delta as i32).clamp(0, 100) as u8;
            apply_opacity_pct(next);
            relook(false);
        }
        StudioAction::StepOpacity(_) => {}
        StudioAction::SetCorners(c) => {
            let _ = st::try_set_corners(c);
            relook(false);
        }
        StudioAction::ToggleOpt(o) => {
            flip(o);
            if matches!(o, Opt::CpuWidget | Opt::MemWidget | Opt::GpuWidget | Opt::NetWidget | Opt::CompactStats) {
                crate::widgets::poll();
            }
            if matches!(o, Opt::NeverCombine | Opt::SideTitles) {
                refresh_buttons();
            }
            second::invalidate();
            relook(true);
        }
        StudioAction::SetOpt(o, v) => {
            crate::set_opt(o, v);
            if matches!(o, Opt::CpuWidget | Opt::NetWidget) {
                crate::widgets::poll();
            }
            second::invalidate();
            relook(true);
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
                relook(false);
            }
        }
        StudioAction::ResetColors => {
            studio.borrow_mut().push_undo();
            st::reset_custom();
            relook(false);
        }
        StudioAction::FixColorContrast => {
            studio.borrow_mut().push_undo();
            let p = st::pal();
            let fixed = winrust_ui::ensure_contrast(p.accent, p.bg, 4.6);
            st::set_custom_color(4, Some(fixed));
            relook(false);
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
            relook(true);
        }
        StudioAction::SetIconSize(n) => {
            st::set_icon_size(n);
            reload_icons();
            second::invalidate();
            relook(false);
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
            relook(true);
        }
        StudioAction::ToggleStartLeft => {
            st::set_start_left(!st::start_left());
            relook(true);
        }
        StudioAction::ToggleTrayAll => {
            st::set_tray_all(!st::tray_all());
            fly_refresh();
            second::invalidate();
            relook(true);
        }
        StudioAction::SetTrayFilter(f) => studio.borrow_mut().tray_filter = f,
        StudioAction::CollapseAllTrayToOverflow => {
            studio.borrow_mut().push_undo();
            let keys: Vec<String> = crate::tray::snapshot_icons().into_iter().map(|(k, _)| k).collect();
            let saved_keys: Vec<String> = profile::tray_rules().into_iter().filter(|(_, r)| *r == profile::TrayRule::Bar).map(|(k, _)| k).collect();
            for k in keys.into_iter().chain(saved_keys) {
                let _ = profile::set_tray_rule(&k, Some(profile::TrayRule::Overflow));
            }
            fly_refresh();
            second::invalidate();
            relook(true);
            studio.borrow_mut().set_status(t!("Все значки перенесены в меню", "Moved all tray icons to drawer", zh: "已将全部托盘图标移入抽屉"), true);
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
            relook(false);
        }
        StudioAction::SetTrayRule(key, rule) => {
            let _ = profile::set_tray_rule(&key, Some(rule));
            fly_refresh();
            second::invalidate();
            relook(true);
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
            clock_format::save(clock_format::Format { seconds: !f.seconds, ..f });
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
            st::broadcast();
            relook(false);
        }
        StudioAction::SetLang(l) => {
            i18n::set_lang(l);
            st::broadcast();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        }
        StudioAction::SetResetTarget(t) => studio.borrow_mut().reset_target = t.min(7),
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
