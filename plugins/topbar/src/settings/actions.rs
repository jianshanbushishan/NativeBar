//! WinRust Studio action dispatch, GPO `NoSetTaskbar` guard, and AutoDark-aware opacity updates.

use super::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use winrust_common::{
    autodark::{self, AutoDarkMode},
    ipc,
    profile::ProfileSnapshot,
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

/// Persist opacity and the active AutoDark slot in the same transaction.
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
    if studio.borrow().pending_save.is_some() && (is_mutating(&act) || matches!(act,
        StudioAction::PauseAndRestore | StudioAction::SetLang(_) | StudioAction::ExportProfile | StudioAction::CopyShareCode
    )) { return; }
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
        StudioAction::DismissStatus => studio.borrow_mut().status_msg = None,
        StudioAction::ApplyPreset(preset) => {
            save::start(studio, save::Request::Profile(ConfigPatch::preset(preset)));
        }
        StudioAction::SaveCustomPreset => {
            let n = studio.borrow().view().presets.len() + 1;
            let name = tf!("Мой пресет #{n}", "My Preset #{n}", zh: "我的方案 #{n}");
            let sub = format!("{} · {}%", side_name(st::side()), st::bar_opacity());
            let snap = ProfileSnapshot::capture(capture_bar_opts());
            save::start(studio, save::Request::SavePreset(name, sub, Box::new(snap)));
        }
        StudioAction::ApplyCustomPreset(pid) => {
            let list = studio.borrow().view().presets.clone();
            if let Some(cp) = list.iter().find(|p| p.id == pid) {
                save::start(studio, save::Request::Profile(ConfigPatch::profile(&cp.snapshot)));
            }
        }
        StudioAction::DeleteCustomPreset(pid) => save::start(studio, save::Request::DeletePreset(pid)),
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
            let pending = studio.borrow().pending_import.clone();
            if let Some((_, snap)) = pending {
                save::start(studio, save::Request::Profile(ConfigPatch::profile(&snap)));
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
            submit(patch.autodark(cfg));
        }
        StudioAction::SetScheduleKind(kind) => {
            let mut cfg = autodark::config();
            cfg.schedule_kind = kind;
            submit(patch.autodark(cfg));
        }
        StudioAction::SetSunLat(lat_x10) => {
            let mut cfg = autodark::config();
            cfg.sun_lat_x10 = lat_x10.clamp(-600, 600);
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
        StudioAction::StepOpacity(delta) if delta != 0 => {
            let next = (st::bar_opacity() as i32 + delta as i32).clamp(0, 100) as u8;
            submit(opacity_patch(next));
        }
        StudioAction::StepOpacity(_) => {}
        StudioAction::SetCorners(c) => submit(patch.corners(c)),
        StudioAction::ToggleOpt(o) => submit(patch.opt(o, u32::from(option_value(o) == 0))),
        StudioAction::SetOpt(o, v) => submit(patch.opt(o, v)),
        StudioAction::SetDimStrength(v) => submit(patch.opt(Opt::DimStrength, if v == crate::dim::DEFAULT_STRENGTH { 0 } else { v })),
        StudioAction::SetDimDelay(v) => submit(patch.opt(Opt::DimDelay, v)),
        StudioAction::PickColor(idx) => {
            let p = st::pal();
            if let Some(c) = ask_color(h, if idx == 0 { p.bg } else { p.accent }) { submit(patch.color(idx, c)); }
        }
        StudioAction::ResetColors => submit(patch.colors([u32::MAX; 8])),
        StudioAction::FixColorContrast => {
            let p = st::pal();
            submit(patch.color(4, winrust_ui::ensure_contrast(p.accent, p.bg, 4.6)));
        }
        StudioAction::SetSide(side) => submit(patch.side(side)),
        StudioAction::ToggleFloating => submit(patch.floating(!st::floating())),
        StudioAction::SetAutoHide(mode) => submit(patch.autohide(mode)),
        StudioAction::SetHideDelay(ms) => submit(patch.opt(Opt::HideDelay, if ms == 2000 { 0 } else { ms })),
        StudioAction::SetHideSlide(v) => submit(patch.opt(Opt::HideSlide, v)),
        StudioAction::SetBarSize(n) => submit(patch.bar_size(n)),
        StudioAction::SetMonitor(dev) => submit(patch.user_file("topbar-bar-monitor.txt", (!dev.is_empty()).then(|| dev.into_bytes()))),
        StudioAction::ToggleSecondBars => submit(patch.user_file("topbar-primary-only.txt", second::enabled().then(|| vec![b'1']))),
        StudioAction::ToggleAltTabMon => submit(patch.alttab_per_monitor(!st::alttab_per_monitor())),
        StudioAction::SetAlignLeft(left) => submit(patch.align_left(left)),
        StudioAction::ToggleStartLeft => submit(patch.start_left(!st::start_left())),
        StudioAction::ToggleTrayAll => submit(patch.tray_all(!st::tray_all())),
        StudioAction::SetTrayFilter(f) => studio.borrow_mut().tray_filter = f,
        StudioAction::CollapseAllTrayToOverflow => submit(pillar_modules::collapse_patch()),
        StudioAction::ToggleTraySensitive(key) => submit(patch.toggle_sensitive(&key)),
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
            submit(patch.opt(Opt::HideStartPower, next));
        }
        StudioAction::SetTrayRule(key, rule) => submit(patch.tray_rule(&key, Some(rule))),
        StudioAction::SetClockHour(hour) => {
            let f = clock_format::current();
            submit(clock_format::Format { hour, ..f }.patch());
        }
        StudioAction::SetClockDate(date) => {
            let f = clock_format::current();
            submit(clock_format::Format { date, ..f }.patch());
        }
        StudioAction::ToggleClockSeconds => submit(clock_format::current().with_seconds(!clock_format::seconds()).patch()),
        StudioAction::ToggleClockWeekday => {
            let f = clock_format::current();
            submit(clock_format::Format { weekday: !f.weekday, ..f }.patch());
        }
        StudioAction::ToggleClockDateFirst => {
            let f = clock_format::current();
            submit(clock_format::Format { date_first: !f.date_first, ..f }.patch());
        }
        StudioAction::ToggleClockInline => {
            let f = clock_format::current();
            submit(clock_format::Format { inline: !f.inline, ..f }.patch());
        }
        StudioAction::TogglePref(name, default) => {
            let cur = preferences::get(name, u32::from(default)) != 0;
            submit(preferences::patch(name, u32::from(!cur)));
        }
        StudioAction::SetShortcutGroup(g) => studio.borrow_mut().shortcut_group = g,
        StudioAction::RecordShortcut(act) => {
            let mut s = studio.borrow_mut();
            s.recording_action = if s.recording_action == Some(act) { None } else { Some(act) };
        }
        StudioAction::ResetShortcut(act) => {
            save::start(studio, save::Request::Resolve(act, act.default()));
        }
        StudioAction::ResetAllShortcuts => {
            save::start(studio, save::Request::Reset(7));
        }
        StudioAction::ResolveShortcutConflict(target, other, swap) => {
            let previous = studio.borrow().last_overwritten_shortcut;
            let key = if swap {
                previous.filter(|(a, _)| *a == target).map(|(_, sc)| sc).unwrap_or_else(|| target.default())
            } else { shortcuts::NONE };
            save::start(studio, save::Request::Resolve(other, key));
        }
        StudioAction::ToggleBarMenuItem(item) => submit(patch.toggle_menu(item)),
        StudioAction::ShiftBarMenuItem(item, up) => submit(patch.shift_menu(item, up)),
        StudioAction::ResetBarMenu => submit(crate::barmenu::patch(&crate::barmenu::default_order())),
        StudioAction::SetCustomFont(face) => submit(patch.font(&face)),
        StudioAction::SetLang(l) => save::start(studio, save::Request::Language(l)),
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
            if armed { save::start(studio, save::Request::Reset(p)); }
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
                save::start(studio, save::Request::Reset(8));
            }
        }
    }
}
