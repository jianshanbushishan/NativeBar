//! topbar flyouts: slider, launch, quick settings, and action dispatch.

use super::*;

pub(super) fn slide_pick(a: Act, last: i32, x: i32, rect: RECT) -> (i32, Option<i32>) {
    let span = slider_span(rect);
    if a == Act::VolSlide { crate::slider::volume_at(last, x, span) } else { crate::slider::brightness_at(last, x, span) }
}

pub(super) unsafe fn slide(a: Act, x: i32, rect: RECT) -> bool {
    let last = if a == Act::VolSlide { crate::slider::shown_volume(VOL.get()) } else { BRIGHT.get() };
    let (v, write) = slide_pick(a, last, x, rect);
    if a != Act::VolSlide {
        BRIGHT.set(v);
    }
    if let Some(v) = write {
        // brightness writes each level the pointer passes, not only on release (#558)
        if a == Act::VolSlide { set_volume(v); } else { set_brightness(v); }
        return true;
    }
    false
}

pub(super) unsafe fn run_act(a: Act, rect: RECT, x: i32) {

    match a {
        Act::VolSlide | Act::BrightSlide => {
            if a == Act::BrightSlide {
                BRIGHT_READ.with_borrow_mut(ReadSlot::invalidate);
            } else {
                begin_volume_drag();
            }
            DRAG.set(if a == Act::VolSlide { 1 } else { 2 });
            SetCapture(FH.get());
            slide(a, x, rect);
        }
        Act::WifiMore => toggle_on(Kind::Wifi, second_bar()),
        Act::BtMore => toggle_on(Kind::Bt, second_bar()),
        Act::BtSwitch => match BT_ON.get().or_else(crate::quick::bluetooth) {
            Some(on) => {
                let next = !on;
                BT_ON.set(Some(next));
                NOTE.set(String::new());
                if next {
                    BT_READY.set(false);
                } else {
                    BT_DEVS.set(Vec::new());
                    BT_BUSY.set(None);
                }
                crate::quick::set(false, next);
                resize_state_panel(FH.get(), Kind::Bt);
                InvalidateRect(FH.get(), null(), 0);
            }
            None => {
                crate::quick::refresh();
                open(&wide("ms-settings:bluetooth"));
                close();
            }
        },
        Act::BtScan => {
            BT_SCAN_SPIN.set(now_ms());
            bt_devices_changed();
            InvalidateRect(FH.get(), null(), 0);
        }
        Act::BtDev(i) => {
            let dev = BT_DEVS.with_borrow(|d| d.get(i).cloned());
            if let Some(d) = dev.filter(|d| !d.connected) && BT_BUSY.with_borrow(|b| b.as_ref().is_none_or(|(id, _, _)| *id != d.id)) {
                bt_toggle_conn(d, true);
                InvalidateRect(FH.get(), null(), 0);
            }
        }
        Act::BtOff(i) => {
            let dev = BT_DEVS.with_borrow(|d| d.get(i).cloned());
            if let Some(d) = dev.filter(|d| d.connected) && BT_BUSY.with_borrow(|b| b.as_ref().is_none_or(|(id, _, _)| *id != d.id)) {
                bt_toggle_conn(d, false);
                InvalidateRect(FH.get(), null(), 0);
            }
        }
        Act::WifiScan => {
            SCAN_SPIN.set(now_ms());
            SCAN_NETWORKS.set(true);
            NET_READ.with_borrow_mut(ReadSlot::request);
            deliver_reads(FH.get(), Kind::Wifi); // the 1 s timer then shows what the scan finds
            InvalidateRect(FH.get(), null(), 0);
        }
        Act::WifiSwitch => wifi_radio(!wifi_on()),
        Act::Tile(i) => match i {
            0 => wifi_radio(!wifi_on()),
            5 => {
                close();
                keys(&[VK_LWIN, VK_CONTROL, b'L' as u16]); // live captions
            }
            1 => match crate::quick::bluetooth() {
                Some(on) => crate::quick::set(false, !on),
                None => {
                    // no answer from the radio list (still reading, or Windows hides it from us): do not sit silent, show Windows' page
                    crate::quick::refresh();
                    NOTE.set(t!("No Bluetooth state, opening Settings", "无法获取蓝牙状态，正在打开设置").into());
                    open(&wide("ms-settings:bluetooth"));
                    close();
                }
            },
            2 => {
                NET_READ.with_borrow_mut(ReadSlot::invalidate);
                crate::quick::set(true, !crate::quick::airplane().unwrap_or(false));
            }
            3 => {
                let (nar, mag) = (crate::quick::running("Narrator.exe"), crate::quick::running("Magnify.exe"));
                let (sticky, filter) = (crate::quick::sticky_keys(), crate::quick::filter_keys());
                let items = vec![
                    MItem::new(t!("Narrator", "讲述人")).hint("Win+Ctrl+Enter").on(nar),
                    MItem::new(t!("Magnifier", "放大镜")).hint("Win +/Esc").on(mag),
                    MItem::new(t!("Sticky keys", "粘滞键")).on(sticky).sep(),
                    MItem::new(t!("Filter keys", "筛选键")).on(filter),
                ];
                tile_menu(None, items, move |i| match i {
                    0 => keys(&[VK_LWIN, VK_CONTROL, VK_RETURN]),
                    1 => keys(if mag { &[VK_LWIN, VK_ESCAPE] } else { &[VK_LWIN, VK_OEM_PLUS] }),
                    2 => crate::quick::set_keys(false, !sticky),
                    _ => crate::quick::set_keys(true, !filter),
                });
            }
            4 => {
                crate::quick::set_energy_saver(!crate::quick::energy_saver());
                quick_changed();
            }
            6 => match crate::quick::hotspot() {
                Some(on) => crate::quick::set_hotspot(!on),
                None => {
                    NOTE.set(t!("No internet connection to share, opening Settings", "没有可共享的互联网连接，正在打开设置").into());
                    open(&wide("ms-settings:network-mobilehotspot"));
                    close();
                }
            },
            7 => {
                let on = !crate::quick::night_light().unwrap_or(false);
                if crate::quick::night_strengths() {
                    // NativeBar Settings takes a moment to switch its own filter: not on the panel's thread
                    crate::shared::spawn(move || {
                        crate::quick::set_night_light(on);
                        radios_changed();
                    });
                } else if !crate::quick::set_night_light(on) {
                    open(&wide("ms-settings:nightlight")); // no state of its own yet (never set up) or an unknown layout
                    close();
                } else {
                    quick_changed();
                }
            }
                8 => project(),
            9 => {
                if !crate::quick::toggle_vpn() {
                    NOTE.set(t!("No VPN set up, opening Settings", "未设置 VPN，正在打开设置").into());
                    open(&wide("ms-settings:network-vpn"));
                    close();
                }
            }
                10 => {
                    let want_light = nativebar_common::autodark::toggle_quick_tile();
                    crate::autodark_rt::sync_windows_global_theme(want_light);
                    let bar = crate::BAR.load(Relaxed) as HWND;
                    if !bar.is_null() {
                        crate::bar_timer::apply_style_change(bar);
                    }
                    quick_changed();
                    invalidate();
                }
            11 => crate::quiet::toggle(),
            _ => {}
        },
        Act::AutoDarkSettings => {
            close();
            crate::settings::open_studio_at(nativebar_common::ipc::StudioAnchor::AutoDark);
        }
        Act::NightMenu => {
            let now = if crate::quick::night_light() == Some(true) { crate::quick::night_kelvin() } else { 0 };
            let mut items = vec![MItem::new(t!("Off", "关")).on(now == 0)];
            items.extend(crate::quick::NIGHT_STEPS.iter().map(|&k| MItem::new(night_step_label(k)).on(now == k)));
            items[1].sep = true;
            // NativeBar Settings takes a moment to switch it: not on the panel's thread
            tile_menu(None, items, |i| {
                let k = i.checked_sub(1).and_then(|i| crate::quick::NIGHT_STEPS.get(i).copied()).unwrap_or(0);
                crate::shared::spawn(move || _ = crate::quick::set_night_kelvin(k));
            });
        }
        Act::Media(j) => {
            if crate::quick::MEDIA.lock().unwrap().is_some() {
                crate::quick::media(j);
            }
        }
        Act::Mute => toggle_mute(),
        Act::Mixer => {
            close();
            open_mixer();
        }
        Act::Outputs => output_menu(true),
        Act::Menu(i) => pick_menu(i as usize),
        Act::MenuClose(i) => {
            let selected = MCLOSE.take();
            close();
            if let Some(shut) = selected {
                shut(i as usize);
            }
        }
        Act::MenuHead => {
            let selected = MHEAD_ACT.take();
            close_now(); // drop the menu at once so its fade does not sit over what the header opens (#713)
            if let Some(act) = selected {
                act();
            }
        }
        Act::Settings(u) => {
            open(&wide(u));
            close();
        }
        a @ (Act::NotesNew | Act::NotesExport | Act::NotesRetry | Act::NotesSearchToggle | Act::NotesSearchInput | Act::NotesFilterAll
            | Act::NotesFilterColor(_) | Act::NotesOpen(_) | Act::NotesPin(_) | Act::NotesCopy(_)
            | Act::NotesDelete(_) | Act::NotesUndo | Act::NotesToggleAllDesktop | Act::NotesBack
            | Act::NotesTitleInput | Act::NotesBodyInput | Act::NotesUndoText | Act::NotesRedoText
            | Act::NotesHelpToggle | Act::NotesFormat(_) | Act::NotesSetColor(_)) => {
            notes_panel::run_act(FH.get(), a);
        }
        other => actions_panel::run_panel_act(other, rect, x),
    }
}
