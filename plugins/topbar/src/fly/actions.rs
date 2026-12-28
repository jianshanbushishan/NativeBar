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

/// Starts the i-th app of the filtered Start list and counts the launch (search ranks by it). false = no such row.
pub(super) unsafe fn launch(i: usize) -> bool {
    let Some(app) = filtered().get(i).and_then(|&ai| lock_apps().get(ai).cloned()) else { return false };
    if let Some(g) = app.path_str.strip_prefix(GROUP) {
        let mut open = lock_open_group();
        *open = if *open == g { String::new() } else { g.to_string() };
        drop(open);
        OPEN_GROUP_GEN.set(OPEN_GROUP_GEN.get().wrapping_add(1));
        clamp_start_scroll(size(Kind::Start).0);
        InvalidateRect(FH.get(), null(), 0);
        return false; // the panel stays
    }
    note_windows_recent_launch(&app);
    if app.is_store {
        bump_name(&app.name); // open() counts only .lnk files
    }
    launch_from_start(&app.path);
    true
}

pub(super) unsafe fn run_act(a: Act, rect: RECT, x: i32) {

    match a {
        Act::VolSlide | Act::BrightSlide => {
            if a == Act::BrightSlide {
                BRIGHT_READ.with_borrow_mut(ReadSlot::invalidate);
            } else {
                read_volume();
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
                    NOTE.set(t!("Нет данных о Bluetooth, открываю параметры", "No Bluetooth state, opening Settings", ar: "لا توجد حالة Bluetooth، جارٍ فتح الإعدادات", ja: "Bluetooth の状態を取得できません。設定を開きます", pt: "Sem estado do Bluetooth, abrindo as Configurações", zh: "无法获取蓝牙状态，正在打开设置", es: "Sin estado de Bluetooth; abriendo Configuración", de: "Kein Bluetooth-Status, Einstellungen werden geöffnet", fr: "État Bluetooth indisponible, ouverture des Paramètres", tr: "Bluetooth durumu alınamadı, Ayarlar açılıyor", tw: "無法取得藍牙狀態，正在開啟設定", uk: "Немає даних про Bluetooth, відкриваю параметри", pl: "Brak informacji o stanie Bluetooth, otwieranie Ustawień").into());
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
                    MItem::new(t!("Экранный диктор", "Narrator", ar: "الراوي", ja: "ナレーター", pt: "Narrador", zh: "讲述人", es: "Narrador", de: "Sprachausgabe", fr: "Narrateur", tr: "Ekran Okuyucusu", tw: "朗讀程式", uk: "Екранний диктор", pl: "Narrator")).hint("Win+Ctrl+Enter").on(nar),
                    MItem::new(t!("Экранная лупа", "Magnifier", ar: "المكبّر", ja: "拡大鏡", pt: "Lupa", zh: "放大镜", es: "Lupa", de: "Bildschirmlupe", fr: "Loupe", tr: "Büyüteç", tw: "放大鏡", uk: "Екранна лупа", pl: "Lupa")).hint("Win +/Esc").on(mag),
                    MItem::new(t!("Залипание клавиш", "Sticky keys", ar: "المفاتيح الثابتة", ja: "固定キー機能", pt: "Teclas de Aderência", zh: "粘滞键", es: "Teclas especiales", de: "Einrastfunktion", fr: "Touches rémanentes", tr: "Yapışkan Tuşlar", tw: "相黏鍵", uk: "Залипання клавіш", pl: "Klawisze trwałe")).on(sticky).sep(),
                    MItem::new(t!("Фильтрация ввода", "Filter keys", ar: "مفاتيح التصفية", ja: "フィルター キー機能", pt: "Teclas de Filtro", zh: "筛选键", es: "Teclas filtro", de: "Anschlagverzögerung", fr: "Touches filtres", tr: "Filtre Tuşları", tw: "篩選鍵", uk: "Фільтрація вводу", pl: "Klawisze filtru")).on(filter),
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
                    NOTE.set(t!("Нет подключения к интернету для раздачи, открываю параметры", "No internet connection to share, opening Settings", ar: "لا يوجد اتصال بالإنترنت للمشاركة، جارٍ فتح الإعدادات", ja: "共有できるインターネット接続がありません。設定を開きます", pt: "Sem conexão com a internet para compartilhar, abrindo as Configurações", zh: "没有可共享的互联网连接，正在打开设置", es: "No hay conexión a internet para compartir, abriendo Configuración", de: "Keine Internetverbindung zum Teilen, Einstellungen werden geöffnet", fr: "Aucune connexion Internet à partager, ouverture des Paramètres", tr: "Paylaşılacak internet bağlantısı yok, Ayarlar açılıyor", tw: "沒有可分享的網際網路連線，正在開啟設定", uk: "Немає підключення до інтернету для роздачі, відкриваю параметри", pl: "Brak połączenia z internetem do udostępnienia, otwieranie Ustawień").into());
                    open(&wide("ms-settings:network-mobilehotspot"));
                    close();
                }
            },
            7 => {
                let on = !crate::quick::night_light().unwrap_or(false);
                if crate::quick::night_strengths() {
                    // WinRust Settings takes a moment to switch its own filter: not on the panel's thread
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
                    NOTE.set(t!("VPN не настроен, открываю параметры", "No VPN set up, opening Settings", ar: "لم تُعدّ VPN، جارٍ فتح الإعدادات", ja: "VPN が設定されていません。設定を開きます", pt: "Nenhuma VPN configurada, abrindo Configurações", zh: "未设置 VPN，正在打开设置", es: "No hay ninguna VPN configurada, abriendo Configuración", de: "Kein VPN eingerichtet, Einstellungen werden geöffnet", fr: "Aucun VPN configuré, ouverture des Paramètres", tr: "VPN ayarlanmamış, Ayarlar açılıyor", tw: "未設定 VPN，正在開啟設定", uk: "VPN не налаштовано, відкриваю параметри", pl: "Nie skonfigurowano VPN, otwieranie Ustawień").into());
                    open(&wide("ms-settings:network-vpn"));
                    close();
                }
            }
                10 => {
                    let want_light = winrust_common::autodark::toggle_quick_tile();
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
            crate::settings::open_studio_at(winrust_common::ipc::StudioAnchor::AutoDark);
        }
        Act::NightMenu => {
            let now = if crate::quick::night_light() == Some(true) { crate::quick::night_kelvin() } else { 0 };
            let mut items = vec![MItem::new(t!("Выкл.", "Off", ar: "إيقاف", ja: "オフ", pt: "Desligado", zh: "关", es: "Desactivado", de: "Aus", fr: "Désactivé", tr: "Kapalı", tw: "關閉", uk: "Вимк.", pl: "Wył.")).on(now == 0)];
            items.extend(crate::quick::NIGHT_STEPS.iter().map(|&k| MItem::new(night_step_label(k)).on(now == k)));
            items[1].sep = true;
            // WinRust Settings takes a moment to switch it: not on the panel's thread
            tile_menu(None, items, |i| {
                let k = i.checked_sub(1).and_then(|i| crate::quick::NIGHT_STEPS.get(i).copied()).unwrap_or(0);
                crate::shared::spawn(move || _ = crate::quick::set_night_kelvin(k));
            });
        }
        Act::VpnQuit => crate::quick::quit_vpn(),
        Act::VpnApp => {
            match crate::quick::vpn_app() {
                Some(p) => {
                    open(&wide(&p.to_string_lossy()));
                    focus_when_shown("Mullvad VPN");
                }
                None => open(&wide("ms-settings:network-vpn")),
            }
            close();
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
            close();
            MHEAD_ACT.take();
            if let Some(shut) = MCLOSE.take() {
                shut(i as usize);
            }
        }
        Act::MenuHead => {
            close_now(); // drop the menu at once so its fade does not sit over what the header opens (#713)
            MCLOSE.take();
            if let Some(act) = MHEAD_ACT.take() {
                act();
            }
        }
        Act::Settings(u) => {
            open(&wide(u));
            close();
        }
        Act::Keyboard => touch_keyboard(), // the panel stays open: the keys go to its search field
        other => actions_panel::run_panel_act(other, rect, x),
    }
}
