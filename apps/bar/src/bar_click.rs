//! topbar: primary bar click dispatch.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

unsafe fn new_desktop_note() {
    if notes::create(true).is_some() {
        InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
    } else if !bar_proc::stopping() && !fly::is_open(fly::Kind::Notes) {
        // Show the loading state or the retry action if the store isn't ready.
        fly::toggle(fly::Kind::Notes);
    }
}

pub(crate) unsafe fn click(h: i32, left: bool, mid: bool) {
    if h <= 0 || !left || mid {
        clear_toggle();
    }
    match h {
        TASKVIEW if left => task_view(),
        TASKVIEW if !left && !mid && (startup::standalone() || !find_other("Shell_TrayWnd").is_null()) => desktops_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), TASKVIEW)),
        LANG if left => lang_menu(BAR.load(Relaxed) as HWND),
        LANG => next_lang(BAR.load(Relaxed) as HWND, false),
        WIFI_I if left => if let Some(k) = tray_click_kind(h) { fly::toggle_click(k); },
        WIFI_I => match net_right_click(quick::has_wifi()) {
            NetRightClick::WifiFlyout => fly::toggle_click(fly::Kind::Wifi),
            NetRightClick::SettingsMenu => {
                let items = vec![
                    fly::MItem::new(t!("Network settings", "网络设置")),
                ];
                fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), WIFI_I), None, items, |_| {
                    open(&wide("ms-settings:network"));
                });
            }
        },
        VOL_I if !left => {
            if mid {
                fly::output_menu(false);
            } else {
                fly::speaker_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), VOL_I));
            }
        }
        VOL_I | BAT_I => if let Some(k) = tray_click_kind(h) { fly::toggle_click(k); },
        CLOCK if left => fly::toggle_click(fly::Kind::Cal),
        CLOCK => clock_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), CLOCK)),
        SHOWDESK if left => nativebar_common::desktop::toggle(),
        GEAR => bar_settings(),
        NOTES_I if left => fly::toggle_click(fly::Kind::Notes),
        NOTES_I if mid => new_desktop_note(),
        NOTES_I => {
            let bar = BAR.load(Relaxed) as HWND;
            let pinned_vis = notes::pinned_count() > 0 && notes::desktop_visible();
            let tog_lbl = if pinned_vis {
                t!("Hide desktop notes", "全部收起桌面便笺")
            } else {
                t!("Show desktop notes", "显示桌面便笺")
            };
            let items = vec![
                fly::MItem::new(t!("New note", "新建便笺")),
                fly::MItem::new(t!("New desktop sticky note", "新建桌面便利贴")),
                fly::MItem::new(tog_lbl).sep(),
                fly::MItem::new(t!("Configure in Studio…", "在 Studio 中设置…")).sep(),
            ];
            fly::menu(tip_cx(&bar_layout(bar), NOTES_I), None, items, |idx| match idx {
                0 => {
                    fly::request_new_note();
                    fly::toggle(fly::Kind::Notes);
                }
                1 => new_desktop_note(),
                2 => {
                    notes::toggle_desktop_visible();
                    InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
                }
                _ => settings::open_studio_at(nativebar_common::ipc::StudioAnchor::ClockFormat),
            });
        }
        POMO_I if left => {
            pomodoro::toggle_run();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
            if fly::is_open(fly::Kind::Start) { fly::invalidate(); }
        }
        POMO_I if mid => {
            pomodoro::reset();
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
            if fly::is_open(fly::Kind::Start) { fly::invalidate(); }
        }
        POMO_I => {
            let bar = BAR.load(Relaxed) as HWND;
            let snap = pomodoro::snapshot();
            let tog = if snap.running {
                t!("Pause", "暂停")
            } else if snap.mode == pomodoro::PomoMode::Break {
                t!("Start break", "开始休息")
            } else {
                t!("Start focus", "开始专注")
            };
            let items = vec![
                fly::MItem::new(tog),
                fly::MItem::new(t!("Reset timer", "重置计时")),
                fly::MItem::new(t!("Focus mode (25 min)", "专注模式 (25 分钟)")).on(snap.mode == pomodoro::PomoMode::Focus).sep(),
                fly::MItem::new(t!("Break mode (5 min)", "休息模式 (5 分钟)")).on(snap.mode == pomodoro::PomoMode::Break),
                fly::MItem::new(t!("Hide from taskbar", "隐藏任务栏番茄钟")).sep(),
            ];
            fly::menu(tip_cx(&bar_layout(bar), POMO_I), None, items, |idx| {
                match idx {
                    0 => pomodoro::toggle_run(),
                    1 => pomodoro::reset(),
                    2 => pomodoro::set_mode(pomodoro::PomoMode::Focus),
                    3 => pomodoro::set_mode(pomodoro::PomoMode::Break),
                    4 => return settings::hide_bar_pomo(),
                    _ => return,
                }
                InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
                if fly::is_open(fly::Kind::Start) { fly::invalidate(); }
            });
        }
        TAPP..=-900 => {
            let slot = (h - TAPP) as usize;
            if slot == 0 {
                if left || !mid {
                    fly_toggle();
                }
            } else if mid || (left && GetAsyncKeyState(VK_CONTROL as i32) < 0) {
                if let Some(k) = bar_idx().get(slot - 1).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|x| x.key.clone()))) {
                    toggle_shown(&k);
                    fly_refresh();
                }
            } else {
                let ti = bar_idx().get(slot - 1).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|x| (x.hwnd, x.uid, x.cb, x.ver))));
                ti.into_iter().for_each(|ti| tray_click(ti, left));
            }
        }
        0 if left => fly::toggle_click(fly::Kind::Start),
        0 => start_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), 0)),
        1.. => {
            if mid && opt(Opt::MidNew) == 2 { return; }
            if mid && opt(Opt::MidNew) == 1 {
                if let Some(button) = button_key(h) {
                    launch_instance(button);
                }
                return;
            }
            let (wins, pin) = BTNS.with_borrow(|b| b.get(h as usize).map(|b| (b.wins.clone(), b.pin))).unwrap_or_default();
            match (wins.first(), left) {
                (None, true) => {
                    clear_toggle();
                    PINS.with_borrow(|pins| {
                        if let Some(pin) = pin.and_then(|i| pins.get(i)) { activate::launch_pin(pin); }
                    });
                }
                (Some(&w), false) => close_window(w),
                (Some(_), true) if wins.len() > 1 => {
                    clear_toggle();
                    if !click_group(&wins) {
                        let bar = BAR.load(Relaxed) as HWND;
                        if !thumbs::show_preview(h, tip_cx(&bar_layout(bar), h)) {
                            app_menu(bar, h);
                        }
                    }
                }
                (Some(&w), true) => {
                    let fg = GetForegroundWindow();
                    let active = fg == w || (
                        BTNS.with_borrow(|buttons| can_infer_active_window(fg, crate::fullscreen::desktop_class(fg), uncombine(), buttons))
                        && same_app_window(fg, w)
                    );
                    toggle_window(w, fg, active && IsIconic(fg) == 0);
                }
                _ => {}
            }
        }
        _ => {}
    }
}

fn can_infer_active_window(fg: HWND, desktop: bool, uncombined: bool, buttons: &[Btn]) -> bool {
    !fg.is_null() && !desktop && !uncombined && fg != BAR.load(Relaxed) as HWND && !second::is_bar(fg)
        && !buttons.iter().any(|b| b.wins.contains(&fg))
}

unsafe fn same_app_window(fg: HWND, w: HWND) -> bool {
    !is_desktop_window(fg) && grouping::same_app(&exe_of(fg), &win_meta(fg), &exe_of(w), &win_meta(w))
}

unsafe fn is_desktop_window(h: HWND) -> bool {
    let mut buf = [0u16; 32];
    let n = windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    let cls = String::from_utf16_lossy(&buf[..n.min(buf.len())]).to_owned();
    matches!(cls.as_str(), "Progman" | "WorkerW" | "NativeBarShellDesktop")
}

/// Which flyout a click on a system-tray icon opens.
pub(crate) fn tray_click_kind(slot: i32) -> Option<fly::Kind> {
    match slot {
        VOL_I | WIFI_I | BAT_I => Some(fly::Kind::Quick),
        _ => None,
    }
}

#[cfg(test)]
mod tray_click_tests {
    use super::*;

    #[test]
    fn tray_click_dispatch_opens_quick_settings() {
        for slot in [VOL_I, WIFI_I, BAT_I] {
            assert_eq!(tray_click_kind(slot), Some(fly::Kind::Quick));
        }
        assert_eq!(tray_click_kind(CLOCK), None);
        assert_eq!(tray_click_kind(NONE), None);
    }
}

#[cfg(test)]
mod window_click_tests {
    use super::*;

    fn button(w: HWND, mon: isize) -> Btn {
        Btn { pin: None, wins: vec![w], mon, title: String::new() }
    }

    #[test]
    fn a_foreground_window_on_another_button_cannot_activate_this_one() {
        let clicked = 1usize as HWND;
        let foreground = 2usize as HWND;
        assert!(!can_infer_active_window(foreground, false, true, &[button(clicked, 0), button(foreground, 0)]));
        assert!(!can_infer_active_window(foreground, false, false, &[button(clicked, 0), button(foreground, 1)]));
    }

    #[test]
    fn only_grouped_buttons_can_infer_membership_of_unlisted_windows() {
        let foreground = 2usize as HWND;
        let buttons = [button(1usize as HWND, 0)];
        assert!(can_infer_active_window(foreground, false, false, &buttons));
        assert!(!can_infer_active_window(foreground, false, true, &buttons));
        assert!(!can_infer_active_window(null_mut(), false, false, &buttons));
    }

    #[test]
    fn the_bar_is_never_the_active_window_of_its_settings_button() {
        let buttons = [button(1usize as HWND, 0)];
        let bar = 2usize as HWND;
        second::BARS.with_borrow_mut(|bars| bars.push((bar, [0; 4])));
        let inferred = can_infer_active_window(bar, false, false, &buttons);
        second::BARS.with_borrow_mut(|bars| { bars.pop(); });
        assert!(!inferred);
    }

    #[test]
    fn the_desktop_is_never_the_active_window_of_the_file_managers_button() {
        let buttons = [button(1usize as HWND, 0)];
        assert!(!can_infer_active_window(2usize as HWND, true, false, &buttons));
    }
}
