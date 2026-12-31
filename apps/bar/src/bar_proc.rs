//! topbar: main bar window procedure.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

const DRAIN: u32 = WM_APP + 179;
const CLOSE_TIMER: usize = 0x53E;
static STOP_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Setup refreshes this short lease while waiting. If Setup disappears, editing
/// resumes automatically without a polling timer or a late surprise shutdown.
pub(crate) fn stopping() -> bool {
    unsafe { now_ms() < STOP_UNTIL.load(Relaxed) }
}

fn can_exit(saving: bool, notes_flushed: bool, pins_flushed: bool, launches_done: bool, usage_flushed: bool) -> bool {
    !saving && notes_flushed && pins_flushed && launches_done && usage_flushed
}

unsafe fn close_if_saved(hwnd: HWND) -> bool {
    let desks_ready = !startup::standalone() || workspaces::flush_ready(hwnd);
    if !can_exit(settings::saving(), crate::notes::flush_ready(), fly::pin_writes_ready(),
        activate::launches_done(), nativebar_common::usage::flush_ready()) || !desks_ready { return false; }
    crate::notes::close_if_idle(|| DestroyWindow(hwnd) != 0)
}

pub(super) unsafe fn request_close(hwnd: HWND) {
    if close_if_saved(hwnd) { return; }
    // The expired trial is retried by the existing scheduler. Do not renew
    // a permanent edit lock if the user needs to fix a failed note save.
    if i18n::ipc::sandbox_remaining_secs() != Some(0) && SetTimer(hwnd, CLOSE_TIMER, 100, None) != 0 {
        STOP_UNTIL.store(now_ms() + 12_000, Relaxed);
    } else {
        cancel_close(hwnd);
    }
}

unsafe fn cancel_close(hwnd: HWND) {
    KillTimer(hwnd, CLOSE_TIMER);
    // A manual close may already have released the tray host. Allow a retry.
    if CLOSING.swap(false, std::sync::atomic::Ordering::Release) { restore_host(); }
}

unsafe fn place_after_display_change(hwnd: HWND) {
    place(hwnd);
    // place() publishes the new secondary bars. An earlier DPI refresh may have
    // grouped windows using the old monitor origins, and same-DPI changes skip it.
    if opt(Opt::OwnMonitor) != 0 { events::schedule_full(hwnd); }
}

pub(super) unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg >= 0xC000 && msg == i18n::ipc::drain_bar_msg() && wp == std::process::id() as usize {
        // SendMessage can re-enter a Studio action. Defer all state inspection
        // and destruction until we are back in the normal message loop.
        STOP_UNTIL.store(now_ms() + 1500, Relaxed);
        PostMessageW(hwnd, DRAIN, 0, 0);
        return 1;
    }
    if msg == DRAIN {
        if stopping() { close_if_saved(hwnd); }
        return 0;
    }
    if msg == WM_TIMER && wp == CLOSE_TIMER {
        if stopping() { close_if_saved(hwnd); }
        else { cancel_close(hwnd); }
        return 0;
    }
    if msg == settings::SAVE_READY || (msg == WM_TIMER && wp == settings::SAVE_TIMER) {
        settings::finish_save(hwnd);
        return 0;
    }
    if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP) { drop_target::bar_press(msg == WM_LBUTTONDOWN); }
    if msg == crate::start_prefs::READY { fly::start_preferences_changed(); settings::invalidate(); return 0; }
    if nativebar_common::startmenu::is_changed_message(msg) { crate::start_prefs::refresh(); return 0; }
    if msg == i18n::shortcuts::msg() {
        i18n::shortcuts::reload();
        settings::invalidate();
        return 0;
    }
    if msg != 0 && msg == nativebar_common::quiet::msg() {
        quiet::reload();
        return 0;
    }
    if msg == WM_SETTINGCHANGE || msg == WM_TIMECHANGE {
        bar_timer::wake();
        clear_clock_date();
        clear_clock_prefs();
        if msg == WM_TIMECHANGE { return 0; }
        if wp == SPI_SETNONCLIENTMETRICS as usize && BAR.load(Relaxed) == hwnd as isize {
            i18n::style::broadcast();
        }
        if wp == SPI_SETHIGHCONTRAST as usize {
            notes::refresh_opacity();
            fly::refresh_open_opacity();
        }
        if autodark_rt::is_immersive_color_set(lp) && autodark_rt::on_system_theme_change(hwnd) {
            return 0;
        }
    }
    if (msg == WM_THEMECHANGED || (msg == WM_SETTINGCHANGE && wp == 0)) && !nativebar_common::autodark::is_self_theme_echo() && i18n::style::refresh_windows_look() {
        if BAR.load(Relaxed) != 0 { relook(true); }
        i18n::style::broadcast();
        notes::retheme_desktop();
        fly::invalidate();
        for popup in [thumbs::PVWND.get(), TIPWND.get(), TRAYFLY.get()] {
            if !popup.is_null() && IsWindowVisible(popup) != 0 { InvalidateRect(popup, null(), 0); }
        }
    }
    if msg == i18n::style::msg() && BAR.load(Relaxed) == hwnd as isize {
        if wp == std::process::id() as usize { return 0; } // published by our settings writer
        i18n::style::reload();
        bar_timer::apply_style_change(hwnd);
        notes::retheme_desktop();
        settings::invalidate(); // style reload also forgets the cached UI language
    }
    if msg != 0 && msg == SH_MSG.get() {
        if wp == 5 && lp != 0 {
            return min_rect(lp as usize, hwnd) as isize; // HSHELL_GETMINRECT
        }
        if wp == HSHELL_APPCOMMAND as usize && !EXPLORER_UP.load(Relaxed) {
            return handle_appcommand(hwnd, appcommand_of(lp)) as isize;
        }
        let w = lp as HWND;
        let before = FLASH.with_borrow(Vec::len);
        match wp {
            0x8006 => {
                FLASH.with_borrow_mut(|f| if !f.contains(&w) { f.push(w) });
            }
            4 | 0x8004 => {
                if before != 0 {
                    let pid = pid_of(w);
                    FLASH.with_borrow_mut(|f| f.retain(|&x| x != w && !(pid != 0 && pid_of(x) == pid)));
                }
            }
            2 => FLASH.with_borrow_mut(|f| f.retain(|&x| x != w)),
            _ => return 0,
        }
        if before != FLASH.with_borrow(Vec::len) { sync_attention(hwnd); }
        if shell_hook_checks_fullscreen(wp, lp, FS_WND.get()) { fs_update(hwnd); }
        return 0;
    }
    if msg != 0 && msg == TB_MSG.get() {
        if CLOSING.load(Relaxed) { return 0; }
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
        settings::open_studio_at(nativebar_common::ipc::StudioAnchor::from_wparam(wp));
        return 0;
    }
    if msg != 0 && msg == RELOAD_OPTS_MSG.get() { reload_bar_opts(hwnd); return 0; }
    if msg != 0 && msg == SANDBOX_STOP_MSG.get() {
        if nativebar_common::ipc::sandbox_remaining_secs().is_some() {
            autodark_rt::stop_sandbox(hwnd);
        }
        return 0;
    }
    match msg {
        msg if msg == nativebar_common::fg::WM_FORCE => {
            nativebar_common::fg::take_foreground(hwnd);
            return 0;
        }
        WM_CLOSE => {
            if startup::standalone() { CLOSING.store(true, Relaxed); }
            request_close(hwnd);
        }
        WM_ENDSESSION if wp != 0 => {
            i18n::shell_mode::notify_logoff();
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        pins::STARTUP_READY => pins::publish_startup(hwnd),
        file_browser::MESSAGE if startup::standalone() => file_browser::on_message(hwnd, wp),
        activate::LAUNCH_READY => activate::finish_launch(hwnd),
        bar_timer::RESCHEDULE => bar_timer::pulse(hwnd, true),
        WM_TIMER if wp == icon_service::TIMER => icon_service::drain(hwnd),
        WM_TIMER => bar_timer::on_timer(hwnd, wp),
        icon_service::READY => icon_service::ready(hwnd),
        EXPLORER_GONE => explorer_gone(hwnd),
        CLOSE_HOST => if wp == 0 { release_host(hwnd); } else { restore_host(); },
        ATTENTION_CHANGED => sync_attention(hwnd),
        LANG_READY if wp == 1 => refresh_lang(),
        LANG_READY => lang_ready(hwnd),
        START_CHANGED => {
            fs_update(hwnd);
            if fly::is_open(fly::Kind::Start) {
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        WIN_START if wp == 1 => fly::search_apps(),
        WIN_START => {
            fly::toggle(fly::Kind::Start);
        }
        WIN_TAB => task_picker(),
        workspaces::COMMAND if startup::standalone() => workspaces::dispatch(wp),
        workspaces::READY if startup::standalone() => {
            workspaces::ready(hwnd);
            window_picker::refresh();
        }
        snap::WINDOW_COMMAND if startup::standalone() => snap::dispatch(wp, lp),
        BAR_TOGGLE => toggle_bar_reveal(hwnd),
        BAR_NOTES => fly::toggle(fly::Kind::Notes),
        NOTES_READY => {
            notes::on_loaded();
            InvalidateRect(hwnd, null(), 0);
        }
        NOTES_SYNC => notes::flush_deferred_sync(),
        NOTES_STATUS => fly::notes_changed(),
        WIN_NUM => win_num(wp),
        WIN_X => start_menu(tip_cx(&bar_layout(hwnd), 0)),
        WIN_PANEL => match wp {
            0x41 => fly::toggle(fly::Kind::Quick),
            0x4E => fly::toggle(fly::Kind::Cal),
            0x50 => fly::project(),
            _ => {}
        },
        NEXT_LANG => next_lang(hwnd, wp == 1),
        HDR_DONE => quick::hdr_notice(hwnd, wp),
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
            if fly::is_open(fly::Kind::Quick) { fly::invalidate(); }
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
            place_after_display_change(hwnd);
        }
        WM_DISPLAYCHANGE => {
            fly::close_now();
            reset_drift_gate();
            DISPLAY_AT.set(now_ms());
            barmon::apply();
            if !apply_main_scale(main_bar_scale()) {
                second::clear_icons();
            }
            place_after_display_change(hwnd);
        }
        WM_DEVICECHANGE if matches!(wp, 7 | 0x8000 | 0x8003 | 0x8004) => {
            buttons::note_device_change();
            SetTimer(hwnd, EJECT_TIMER, 2000, None);
        }
        WM_SETTINGCHANGE if wp == SPI_SETWORKAREA as usize => {
            if work_area_drifted() && may_fix_drift() { fix_work_area_drift(hwnd); }
        }
        WM_WTSSESSION_CHANGE => session_changed(hwnd, wp as u32),
        0x0218 if on_power_broadcast(hwnd, wp) => { bar_timer::wake(); return 1; }
        WM_DESTROY => {
            if startup::standalone() {
                window_picker::close();
                workspaces::release();
            }
            notes::close_all_desktop();
            icon_service::shutdown();
            KillTimer(hwnd, 1);
            lang::stop();
            desk_icons::reset();
            popups::stop_desktop_watch();
            drop_target::uninstall(hwnd);
            let mut ab: APPBARDATA = zeroed();
            ab.cbSize = size_of::<APPBARDATA>() as u32;
            ab.hWnd = hwnd;
            tray::appbar::send_explorer_appbar(ABM_REMOVE, &mut ab);
            let [l, t, r, b] = tray::appbar::on_bar_destroy(barmon::rect());
            set_work_area(RECT { left: l, top: t, right: r, bottom: b });
            second::release();
            release_host(hwnd);
            system_theme::restore();
            show_taskbar(OLD_STATE.get());
            forget_taskbar_state();
            if nativebar_common::ipc::sandbox_remaining_secs().is_some() {
                nativebar_common::ipc::clear_sandbox_lease();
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
    let next = OPTS.map(|(_, f)| rd(f).unwrap_or(0));
    let options = OPTS.iter().filter_map(|&(o, _)| {
        let n = next[o as usize];
        (opt(o) != n).then_some((o, n))
    }).collect();
    let user_files = vec!["nativebar-clock.txt", "nativebar-bar-monitor.txt", "nativebar-primary-only.txt"];
    settings::apply_settings(hwnd, &i18n::profile::Applied { options, user_files, ..Default::default() });
    settings::invalidate();
}

#[cfg(test)]
mod tests {
    #[test]
    fn shutdown_waits_for_every_writer_and_in_flight_launch() {
        for pending in 0..32 {
            let ready = |mask| pending & mask == 0;
            assert_eq!(super::can_exit(!ready(1), ready(2), ready(4), ready(8), ready(16)), pending == 0);
        }
    }
}
