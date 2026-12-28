//! topbar: main bar window procedure.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;
pub(super) unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP) { drop_target::bar_press(msg == WM_LBUTTONDOWN); }
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONDOWN) { here::pressed(hwnd); }
    if winrust_common::startmenu::is_changed_message(msg) { fly::start_preferences_changed(); return 0; }
    if msg == i18n::shortcuts::msg() {
        i18n::shortcuts::reload();
        settings::invalidate();
        return 0;
    }
    if msg != 0 && msg == winrust_common::quiet::msg() {
        quiet::reload();
        return 0;
    }
    if msg != 0 && msg == i18n::style::bar_settings_msg() {
        settings::open_studio_at(winrust_common::ipc::StudioAnchor::from_wparam(wp));
        return 0;
    }
    if msg == WM_SETTINGCHANGE {
        clear_clock_date();
        clear_clock_prefs();
        if wp == SPI_SETNONCLIENTMETRICS as usize && BAR.load(Relaxed) == hwnd as isize {
            i18n::style::broadcast();
        }
        if autodark_rt::is_immersive_color_set(lp) && autodark_rt::on_system_theme_change(hwnd) {
            return 0;
        }
    }
    if (msg == WM_THEMECHANGED || (msg == WM_SETTINGCHANGE && wp == 0)) && !winrust_common::autodark::is_self_theme_echo() && i18n::style::refresh_windows_look() {
        if BAR.load(Relaxed) != 0 { relook(true); }
        i18n::style::broadcast();
        fly::invalidate();
        for popup in [SWWND.get(), thumbs::PVWND.get(), TIPWND.get(), TRAYFLY.get()] {
            if !popup.is_null() && IsWindowVisible(popup) != 0 { InvalidateRect(popup, null(), 0); }
        }
    }
    if msg == i18n::style::msg() && BAR.load(Relaxed) == hwnd as isize {
        i18n::style::reload();
        bar_timer::apply_style_change(hwnd);
    }
    if msg != 0 && msg == SH_MSG.get() {
        if wp == 5 && lp != 0 {
            return min_rect(lp as usize, hwnd) as isize; // HSHELL_GETMINRECT
        }
        if wp == HSHELL_APPCOMMAND as usize && !EXPLORER_UP.load(Relaxed) {
            return handle_appcommand(hwnd, appcommand_of(lp)) as isize;
        }
        let w = lp as HWND;
        match wp {
            0x8006 => {
                FLASH.with_borrow_mut(|f| if !f.contains(&w) { f.push(w) });
            }
            4 | 0x8004 => {
                let pid = pid_of(w);
                FLASH.with_borrow_mut(|f| f.retain(|&x| x != w && !(pid != 0 && pid_of(x) == pid)));
            }
            2 => FLASH.with_borrow_mut(|f| f.retain(|&x| x != w)),
            _ => return 0,
        }
        sync_attention(hwnd);
        if shell_hook_checks_fullscreen(wp, lp, FS_WND.get()) { fs_update(hwnd); }
        return 0;
    }
    if msg != 0 && msg == TB_MSG.get() {
        let t = tray()[0];
        if !t.is_null() && t != EXP_TRAY.get() {
            reset_drift_gate();
            appbar_new(hwnd);
            hide_taskbar();
            place(hwnd);
        }
        return 0;
    }
    if msg != 0 && msg == OPEN_BAR_SETTINGS_MSG.get() {
        settings::open_studio_at(winrust_common::ipc::StudioAnchor::from_wparam(wp));
        return 0;
    }
    if msg != 0 && msg == RELOAD_OPTS_MSG.get() { reload_bar_opts(hwnd); return 0; }
    if msg != 0 && msg == SANDBOX_STOP_MSG.get() {
        if winrust_common::ipc::sandbox_remaining_secs().is_some() {
            autodark_rt::stop_sandbox(hwnd);
        }
        return 0;
    }
    match msg {
        msg if msg == winrust_common::fg::WM_FORCE => {
            winrust_common::fg::take_foreground(hwnd);
            return 0;
        }
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_TIMER => bar_timer::on_timer(hwnd, wp),
        EXPLORER_GONE => explorer_gone(hwnd),
        CLOSE_HOST => if wp == 0 { release_host(hwnd); } else { restore_host(); },
        ATTENTION_CHANGED => sync_attention(hwnd),
        DIM_CHANGED => dim::sync(hwnd),
        LANG_READY => lang_ready(hwnd),
        START_CHANGED => {
            fs_update(hwnd);
            dim::wake(hwnd);
            if fly::is_open(fly::Kind::Start) {
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        WIN_START => {
            if wp == 1 || !start_program::open_chosen() { fly::toggle(fly::Kind::Start) }
            dim::wake(hwnd);
        }
        ALT_TAB => { dim::wake(hwnd); alt_tab(wp == 1, lp == 1); }
        WIN_TAB => {
            toggle_task_grid();
            dim::wake(hwnd);
        }
        BAR_TOGGLE => toggle_bar_reveal(hwnd),
        WIN_NUM => win_num(wp),
        WIN_X => start_menu(tip_cx(&bar_layout(hwnd), 0)),
        FOCUS_WIN if IsWindow(wp as HWND) != 0 => {
            bring(wp as HWND);
            SetForegroundWindow(wp as HWND);
        }
        WIN_PANEL => match wp {
            0x41 => { fly::toggle(fly::Kind::Quick); dim::wake(hwnd); }
            0x47 => open_game_bar(),
            0x4E => { fly::toggle(fly::Kind::Cal); dim::wake(hwnd); }
            0x50 => fly::project(),
            _ => {}
        },
        NEXT_LANG => next_lang(hwnd, wp == 1),
        HDR_DONE => quick::hdr_notice(hwnd, wp),
        ALT_UP if wp == 2 => alt_close(SW.with_borrow(|(_, i)| *i)),
        ALT_UP => alt_done(wp == 1),
        VOLUME_READ => handle_volume_read(hwnd),
        BRIGHTNESS_READ => popups::brightness_osd_read(hwnd, wp, lp),
        DESKTOP_CHANGED => popups::show_desktop_osd(hwnd),
        BRIGHTNESS_SET => bar_wheel::on_brightness_set(hwnd, wp as i32),
        TOAST => {
            let fresh: Vec<notif::Note> = notif::FRESH.lock().unwrap().drain(..).collect();
            if !fly::any_open() {
                let text = fresh.iter().map(|n| format!("{}\n{}", n.app, n.text)).collect::<Vec<_>>().join("\n\n");
                if !text.is_empty() && show_tip(text, tip_cx(&bar_layout(hwnd), CLOCK)) {
                    SetTimer(hwnd, 6, 6000, None);
                }
            }
        }
        VOLKEY => {
            if wp == 2 { toggle_mute() } else { add_volume(if wp == 0 { 4 } else { -4 }) }
            popups::show_vol_osd(hwnd);
            InvalidateRect(hwnd, null(), 0);
            if fly::is_open(fly::Kind::Volume) { fly::invalidate(); }
        }
        WM_DROPFILES => on_drop(hwnd, wp as HDROP),
        WM_MOUSEMOVE | WM_MOUSELEAVE | WM_MOUSEWHEEL | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONUP | WM_CAPTURECHANGED => {
            bar_input::on_input(hwnd, msg, wp, lp);
        }
        CALLBACK => {
            if wp == ABN_FULLSCREENAPP as usize {
                fs_update(hwnd);
            } else if wp == ABN_POSCHANGED as usize && work_area_drifted() && may_fix_drift() {
                place(hwnd);
            }
        }
        WM_DPICHANGED => {
            let s = main_bar_scale();
            if (SCALE.get() - s).abs() < 0.001 {
                return 0;
            }
            fly::close_now();
            reset_drift_gate();
            DISPLAY_AT.set(now_ms());
            barmon::apply();
            apply_main_scale(s);
            place(hwnd);
        }
        WM_DISPLAYCHANGE => {
            fly::close_now();
            reset_drift_gate();
            DISPLAY_AT.set(now_ms());
            barmon::apply();
            if !apply_main_scale(main_bar_scale()) {
                second::clear_icons();
            }
            place(hwnd);
        }
        0x0219 if wp == 0x8004 || wp == 0x8003 => { SetTimer(hwnd, EJECT_TIMER, 2000, None); }
        WM_SETTINGCHANGE if wp == SPI_SETWORKAREA as usize => {
            if work_area_drifted() && may_fix_drift() { fix_work_area_drift(hwnd); }
        }
        WM_WTSSESSION_CHANGE => session_changed(hwnd, wp as u32),
        0x0218 if on_power_broadcast(hwnd, wp) => return 1,
        WM_DESTROY => {
            dim::shutdown(hwnd);
            outside_click::shutdown();
            lang::stop();
            desk_icons::reset();
            popups::stop_desktop_watch();
            drop_target::uninstall(hwnd);
            let mut ab: APPBARDATA = zeroed();
            ab.cbSize = size_of::<APPBARDATA>() as u32;
            ab.hWnd = hwnd;
            SHAppBarMessage(ABM_REMOVE, &mut ab);
            let [l, t, r, b] = tray::appbar::on_bar_destroy(barmon::rect());
            set_work_area(RECT { left: l, top: t, right: r, bottom: b });
            second::release();
            release_host(hwnd);
            system_theme::restore();
            show_taskbar(OLD_STATE.get());
            forget_taskbar_state();
            if winrust_common::ipc::sandbox_remaining_secs().is_some() {
                winrust_common::ipc::clear_sandbox_lease();
            }
            announce();
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}

unsafe fn reload_bar_opts(hwnd: HWND) {
    let rd = |f: &str| std::fs::read_to_string(options::appdata_file(f)).ok().and_then(|s| s.trim().parse::<u32>().ok());
    let mut next = OPTS.map(|(_, f)| rd(f).unwrap_or(0));
    next[Opt::Attention as usize] = attention::Mode::from_opt(next[Opt::Attention as usize]) as u32;
    let vals = options::opt_vals();
    let old = std::array::from_fn::<u32, { OPTS.len() }, _>(|i| vals[i].swap(next[i], Relaxed));
    let diff = |o: Opt| old[o as usize] != next[o as usize];
    let clock_changed = settings::clock_format::reload();
    if clock_changed { clear_clock_prefs(); }
    if diff(Opt::Attention) { PostMessageW(hwnd, ATTENTION_CHANGED, 0, 0); }
    if diff(Opt::DimIdle) || diff(Opt::DimStrength) || diff(Opt::DimDelay) { PostMessageW(hwnd, DIM_CHANGED, 0, 0); }
    if diff(Opt::NoStartPins) { fly::pinned_page_option_changed(); }
    if diff(Opt::NoStartSearch) || diff(Opt::NoStartPins) || diff(Opt::HideStartPower) { fly::preview_start_settings(); }
    if diff(Opt::StartAll) { crate::shared::spawn(fly::load_apps); }
    if diff(Opt::StartRecent) && next[Opt::StartRecent as usize] == 0 { fly::clear_windows_recent(); }
    if diff(Opt::CpuWidget) || diff(Opt::MemWidget) || diff(Opt::GpuWidget) || diff(Opt::NetWidget) || diff(Opt::CompactStats) { widgets::poll(); }
    if diff(Opt::AppIconPx) { reload_icons(); }
    let moved = barmon::apply();
    if moved { apply_main_scale(main_bar_scale()); refresh_windows(); }
    if diff(Opt::NeverCombine) || diff(Opt::SideTitles) || diff(Opt::AppIconPx) || diff(Opt::JoinCopies) { refresh_buttons(); }
    second::invalidate();
    if second::follow_settings() | clock_changed | moved || old != next { relook(true); }
}
