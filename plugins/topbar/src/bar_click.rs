//! topbar: primary bar click dispatch.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

pub(crate) unsafe fn click(h: i32, left: bool, mid: bool) {
    if h <= 0 || !left || mid {
        clear_toggle();
    }
    match h {
        SEARCH if left && lead_keys().iter().filter(|&&k| k == SEARCH).count() > 1 => {
            fly::toggle_click(fly::Kind::Start);
            let bar = BAR.load(Relaxed) as HWND;
            let (mut r, mut c): (RECT, RECT) = (zeroed(), zeroed());
            GetWindowRect(bar, &mut r);
            GetClientRect(bar, &mut c);
            if fly::is_open(fly::Kind::Start) {
                if let Some(x) = layout(c.right).lead_pos(SEARCH) {
                    fly::move_over_pill(r.left + x);
                }
            }
        }
        SEARCH if left => fly::toggle_click(fly::Kind::Start),
        TASKVIEW if left && !find_other("Shell_TrayWnd").is_null() => keys(&[VK_LWIN, VK_TAB]),
        TASKVIEW if !left && !mid && !find_other("Shell_TrayWnd").is_null() => desktops_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), TASKVIEW)),
        TASKVIEW if left => toggle_task_grid(),
        LANG if left => lang_menu(BAR.load(Relaxed) as HWND),
        LANG => next_lang(BAR.load(Relaxed) as HWND, false),
        WIFI_I if left => if let Some(k) = tray_click_kind(WIFI_I, opt(Opt::ClassicFlyouts) != 0) { fly::toggle_click(k); },
        WIFI_I => match net_right_click(quick::has_wifi()) {
            NetRightClick::WifiFlyout => fly::toggle_click(fly::Kind::Wifi),
            NetRightClick::SettingsMenu => {
                let items = vec![
                    fly::MItem::new(t!("Параметры сети", "Network settings", ar: "إعدادات الشبكة", ja: "ネットワーク設定", pt: "Configurações de rede", zh: "网络设置", es: "Configuración de red", de: "Netzwerkeinstellungen", fr: "Paramètres réseau", tr: "Ağ ayarları", tw: "網路設定", uk: "Параметри мережі", pl: "Ustawienia sieci")),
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
        VOL_I | BAT_I => if let Some(k) = tray_click_kind(h, opt(Opt::ClassicFlyouts) != 0) { fly::toggle_click(k); },
        CLOCK if left => fly::toggle_click(fly::Kind::Cal),
        CLOCK => clock_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), CLOCK)),
        SHOWDESK if left => winrust_common::desktop::toggle(),
        POW_R | POW_S | POW_H if left => power_click(h),
        POW_R => restart_menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), POW_R)),
        KEYB if left => fly::touch_keyboard(),
        TRASH if left => { open(&wide("shell:RecycleBinFolder")); }
        TRASH => {
            let items = vec![fly::MItem::new(t!("Очистить корзину", "Empty Recycle Bin", ar: "إفراغ سلة المحذوفات", ja: "ごみ箱を空にする", pt: "Esvaziar Lixeira", zh: "清空回收站", es: "Vaciar la Papelera", de: "Papierkorb leeren", fr: "Vider la Corbeille", tr: "Geri Dönüşüm Kutusunu boşalt", tw: "清理資源回收筒", ko: "휴지통 비우기", uk: "Очистити Кошик", pl: "Opróżnij Kosz"))];
            fly::menu(tip_cx(&bar_layout(BAR.load(Relaxed) as HWND), TRASH), None, items, |_| {
                crate::shared::spawn(|| _ = unsafe { windows_sys::Win32::UI::Shell::SHEmptyRecycleBinW(null_mut(), null(), 0) });
            });
        }
        GEAR => bar_settings(),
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
        0 if left => if !start_program::open_chosen() { fly::toggle_click(fly::Kind::Start) },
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
                    let launch = PINS.with_borrow_mut(|pins| pin.and_then(|i| pins.get_mut(i)).map(|p| {
                        p.target = fix_msix_pin(&p.lnk, &p.target).unwrap_or(std::mem::take(&mut p.target));
                        (p.lnk.clone(), p.target.clone())
                    }));
                    if let Some((lnk, target)) = launch {
                        let hidden = hidden_window_of(&target);
                        let tray = app_has_tray_icon(&target, 0);
                        if hidden_pin_action(hidden.is_some(), tray, hidden.is_some_and(|(_, tray_main)| tray_main)) == PinAction::ShowHidden {
                            if let Some((w, _)) = hidden {
                                let cmd = if IsIconic(w) != 0 { SW_RESTORE } else { SW_SHOW };
                                ShowWindowAsync(w, cmd);
                                here::bring_here(w);
                            }
                        } else {
                            open(&lnk);
                        }
                    }
                }
                (Some(&w), false) => close_window(w),
                (Some(_), true) if wins.len() > 1 => {
                    clear_toggle();
                    if !click_group(&wins) {
                        let bar = BAR.load(Relaxed) as HWND;
                        if opt(Opt::MenuClick) != 0 || !thumbs::show_preview(h, tip_cx(&bar_layout(bar), h)) {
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
    !is_desktop_window(fg) && grouping::same_app(&exe_of(fg), &win_meta(fg).0, &exe_of(w), &win_meta(w).0)
}

unsafe fn is_desktop_window(h: HWND) -> bool {
    let mut buf = [0u16; 32];
    let n = windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
    let cls = String::from_utf16_lossy(&buf[..n.min(buf.len())]).to_owned();
    cls == "Progman" || cls == "WorkerW"
}

/// Which flyout a click on a system-tray icon opens.
pub(crate) fn tray_click_kind(slot: i32, classic: bool) -> Option<fly::Kind> {
    match slot {
        VOL_I => Some(if classic { fly::Kind::Volume } else { fly::Kind::Quick }),
        WIFI_I => Some(if classic { fly::Kind::Wifi } else { fly::Kind::Quick }),
        BAT_I => Some(fly::Kind::Quick),
        _ => None,
    }
}

#[cfg(test)]
mod tray_click_tests {
    use super::*;

    #[test]
    fn tray_click_dispatch_separates_flyouts_only_in_classic_mode() {
        for slot in [VOL_I, WIFI_I, BAT_I] {
            assert_eq!(tray_click_kind(slot, false), Some(fly::Kind::Quick));
        }
        assert_eq!(tray_click_kind(VOL_I, true), Some(fly::Kind::Volume));
        assert_eq!(tray_click_kind(WIFI_I, true), Some(fly::Kind::Wifi));
        assert_eq!(tray_click_kind(BAT_I, true), Some(fly::Kind::Quick));
        assert_eq!(tray_click_kind(CLOCK, true), None);
        assert_eq!(tray_click_kind(NONE, false), None);
    }
}

#[cfg(test)]
mod window_click_tests {
    use super::*;

    fn button(w: HWND, mon: isize) -> Btn {
        Btn { pin: None, wins: vec![w], icon: null_mut(), mon, title: String::new() }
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
