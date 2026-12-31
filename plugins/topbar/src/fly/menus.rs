//! topbar flyouts: context menus and the output device list.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

/// The right-click menu's items for a network: (label, what it does: 0 connect, 1 disconnect, 2 forget, 3 known networks,
/// `CTX_WAY` + k connect with adapter k of its `ways`, when there is a choice).
pub(super) fn ctx_items(ssid: &str, g: &windows_sys::core::GUID) -> Vec<(String, u8)> {
    NETS.with_borrow(|n| {
        let Some(n) = row_of(n, ssid, g).map(|i| &n[i]) else { return vec![] };
        let off = t!("Отключиться", "Disconnect", ar: "قطع الاتصال", ja: "切断", pt: "Desconectar", zh: "断开连接", es: "Desconectar", de: "Trennen", fr: "Déconnecter", tr: "Bağlantıyı kes", tw: "中斷連線", uk: "Відключитися", pl: "Rozłącz");
        let on = t!("Подключиться", "Connect", ar: "اتصال", ja: "接続", pt: "Conectar", zh: "连接", es: "Conectar", de: "Verbinden", fr: "Connecter", tr: "Bağlan", tw: "連線", uk: "Підключитися", pl: "Połącz");
        let mut v = if n.connected { vec![(off.to_string(), 1)] } else if n.ways.len() > 1 { vec![] } else { vec![(on.to_string(), 0)] };
        if n.connected || n.ways.len() > 1 {
            v.extend(n.ways.iter().enumerate().map(|(k, w)| (format!("{on}: {}", w.name), CTX_WAY + k as u8)));
        }
        if n.profile.is_some() {
            v.push((t!("Забыть сеть", "Forget network", ar: "نسيان الشبكة", ja: "ネットワークを削除", pt: "Esquecer rede", zh: "忘记网络", es: "Olvidar red", de: "Netzwerk entfernen", fr: "Oublier le réseau", tr: "Ağı unut", tw: "忘記網路", uk: "Забути мережу", pl: "Zapomnij sieć").into(), 2));
        }
        v.push((t!("Известные сети…", "Known networks…", ar: "الشبكات المعروفة…", ja: "既知のネットワーク…", pt: "Redes conhecidas…", zh: "已知网络…", es: "Redes conocidas…", de: "Bekannte Netzwerke …", fr: "Réseaux connus…", tr: "Bilinen ağlar…", tw: "已知網路…", uk: "Відомі мережі…", pl: "Znane sieci…").into(), 3));
        v
    })
}

pub(super) fn ctx_rects() -> Vec<(RECT, Act)> {
    CTX.with_borrow(|c| match c {
        Some((ssid, g, x, y, _)) => {
            let items = ctx_items(ssid, g);
            (0..items.len() as i32).map(|j| (RECT { left: x + sc(6), top: y + sc(6 + CTX_ROW * j), right: x + sc(ctx_w(&items) - 6), bottom: y + sc(6 + CTX_ROW * (j + 1)) }, Act::Ctx(j as u8))).collect()
        }
        None => vec![],
    })
}

pub(super) fn r(l: i32, t: i32, rr: i32, b: i32) -> RECT {
    RECT { left: sc(l), top: sc(t), right: sc(rr), bottom: sc(b) }
}

/// The tile's corner button: Wi-Fi's network list, settings for Bluetooth, VPN and the hotspot, the night light's
/// strengths (WinRust Settings' own filter only: Windows' night light has one).
pub(super) fn more(tile: u8) -> Option<Act> {
    match tile {
        0 => Some(Act::WifiMore),
        1 => Some(Act::BtMore),
        6 => Some(Act::Settings("ms-settings:network-mobilehotspot")),
        7 if crate::quick::night_strengths() => Some(Act::NightMenu),
        9 => Some(Act::Settings("ms-settings:network-vpn")),
        10 => Some(Act::AutoDarkSettings),
        _ => None,
    }
}

static POWER_ORDER: OnceLock<Vec<u8>> = OnceLock::new();

pub(super) fn preload_power() {
    crate::shared::spawn(|| {
        let order = crate::start_power(winrust_common::power::can_hibernate(), crate::has_other_accounts());
        if POWER_ORDER.set(order).is_ok() { crate::start_prefs::notify(); }
    });
}

/// Only universal commands are shown until the capability probe completes.
pub(crate) fn base_power_order() -> &'static [u8] {
    POWER_ORDER.get().map(Vec::as_slice).unwrap_or(&[0, 5, 1, 2, 3])
}

/// Start's visible power buttons, filtered live by `Opt::HideStartPower`.
pub(super) fn power_order() -> Vec<u8> {
    crate::visible_start_power(base_power_order(), crate::opt(Opt::HideStartPower))
}

/// A power button's icon and what it is called.
pub(crate) fn power_face(p: u8) -> (&'static str, &'static str) {
    match p {
        0 => ("\u{E72E}", t!("Заблокировать", "Lock", ar: "قفل", ja: "ロック", pt: "Bloquear", zh: "锁定", es: "Bloquear", tw: "鎖定", uk: "Заблокувати", fr: "Verrouiller", de: "Sperren", tr: "Kilitle", pl: "Zablokuj")),
        1 => ("\u{E708}", t!("Сон", "Sleep", ar: "السكون", ja: "スリープ", pt: "Suspender", zh: "睡眠", es: "Suspender", tw: "睡眠", uk: "Сон", fr: "Mettre en veille", de: "Energie sparen", tr: "Uyku", pl: "Uśpij")),
        2 => ("\u{E777}", t!("Перезагрузка", "Restart", ar: "إعادة التشغيل", ja: "再起動", pt: "Reiniciar", zh: "重启", es: "Reiniciar", tw: "重新啟動", uk: "Перезавантаження", fr: "Redémarrer", de: "Neu starten", tr: "Yeniden başlat", pl: "Uruchom ponownie")),
        3 => ("\u{E7E8}", t!("Завершение работы", "Shut down", ar: "إيقاف التشغيل", ja: "シャットダウン", pt: "Desligar", zh: "关机", es: "Apagar", tw: "關機", uk: "Завершити роботу", fr: "Arrêter", de: "Herunterfahren", tr: "Kapat", pl: "Zamknij system")),
        5 => ("\u{F3B1}", t!("Выход", "Sign out", ar: "تسجيل الخروج", ja: "サインアウト", pt: "Sair", zh: "注销", es: "Cerrar sesión", tw: "登出", uk: "Вихід", fr: "Se déconnecter", de: "Abmelden", tr: "Oturumu kapat", pl: "Wyloguj się")),
        6 => ("\u{E748}", t!("Сменить пользователя", "Switch user", ar: "تبديل المستخدم", ja: "ユーザーの切り替え", pt: "Trocar usuário", zh: "切换用户", es: "Cambiar de usuario", de: "Benutzer wechseln", fr: "Changer d’utilisateur", tr: "Kullanıcı değiştir", tw: "切換使用者", cs: "Přepnout uživatele", ko: "사용자 전환", uk: "Змінити користувача", pl: "Przełącz użytkownika")),
        // the pill's clock glyph: Segoe Fluent's power ring is half drawn, so both places share the clock
        _ => (crate::hibernate_glyph(), t!("Гибернация", "Hibernate", ar: "الإسبات", ja: "休止状態", pt: "Hibernar", zh: "休眠", es: "Hibernar", tw: "休眠", uk: "Гібернація", fr: "Mettre en veille prolongée", de: "Ruhezustand", tr: "Hazırda beklet", pl: "Hibernuj")),
    }
}

/// Menu flyout above the bar, centered on screen x `cx`. `pick` gets the index of the chosen item (not called on cancel).
/// A right click while a menu is open replaces it.
pub fn menu(cx: i32, head: Option<(HICON, &'static str, String, String)>, items: Vec<MItem>, pick: impl FnOnce(usize) + 'static) {
    show_menu(cx, head, items, None, pick);
}

pub(super) mod desktop;

/// Both menu painters use the taskbar accent, adjusted against the menu's own background.
pub(super) fn menu_highlight(accent: u32, background: u32) -> (u32, u32) {
    let fill = winrust_ui::ensure_contrast(accent, background, 4.5);
    let white = rgb(255, 255, 255);
    let ink = if winrust_ui::contrast_ratio(white, fill) >= 4.5 { white } else { rgb(0, 0, 0) };
    (fill, ink)
}

fn show_menu(cx: i32, head: Option<(HICON, &'static str, String, String)>, items: Vec<MItem>, desktop: Option<desktop::Look>, pick: impl FnOnce(usize) + 'static) {
    MENU_ADD.set((0, MENU_ADD.get().0));
    let old = detach_for_replace();
    desktop::LOOK.set(desktop);
    MITEMS.set(items);
    MHEAD.set(head);
    MHEAD_ACT.set(None);
    MPICK.set(Some(Box::new(pick)));
    MCLOSE.set(None);
    MKEYS.set((String::new(), Vec::new()));
    MENU_X.set(cx); // center x along a horizontal bar, center y along a side bar
    open_panel_replacing(Kind::Menu, old);
}

/// Moves the mark of the current choice in the open menu to row `on`.
pub fn mark_menu(on: usize) {
    MITEMS.with_borrow_mut(|items| items.iter_mut().enumerate().for_each(|(i, it)| it.on = i == on));
    unsafe { invalidate() };
}

pub(super) fn pick_menu(i: usize) {
    let pick = MPICK.take();
    close();
    MCLOSE.take();
    MHEAD_ACT.take();
    if let Some(pick) = pick { pick(i); }
}

/// What the × of a closable row of the menu just opened does: gets that row's index. The menu closes, nothing is picked.
pub fn menu_closer(close: impl FnOnce(usize) + 'static) {
    MCLOSE.set(Some(Box::new(close)));
}

/// What clicking the header of the menu just opened does (nothing unless set). The menu closes immediately, nothing is picked.
pub fn menu_header(act: impl FnOnce() + 'static) {
    MHEAD_ACT.set(Some(Box::new(act)));
}

pub(super) fn menu_head_rect(w: i32) -> RECT {
    r(6, 6, w - 6, MHEAD_H)
}

/// The × of a closable menu row, at its right end (logical px; the row runs from `t` to `b`).
pub(super) fn close_box(w: i32, t: i32, b: i32) -> RECT {
    let s = (b - t - 8).clamp(14, 28);
    r(w - 12 - s, (t + b - s) / 2, w - 12, (t + b + s) / 2)
}

/// Letters that pick an item of the menu just opened, by its index ("" = none, two letters = typed one after the other).
pub fn menu_keys(keys: Vec<&'static str>) {
    // shown after the name: the letters were there but nothing told which (#321)
    MITEMS.with_borrow_mut(|items| {
        for (it, k) in items.iter_mut().zip(&keys).filter(|(_, k)| !k.is_empty()) {
            it.label += &format!(" ({})", k.to_uppercase());
        }
    });
    MKEYS.set((String::new(), keys));
}

/// (top, bottom) of each menu item in logical px, and the panel height.
pub(super) fn menu_rows() -> (Vec<(i32, i32)>, i32) {
    let mut y = if MHEAD.with_borrow(|h| h.is_some()) { mhead_h() + 9 } else { 6 };
    // a long menu on a small or scaled screen gets lower rows instead of running off it
    let row = MITEMS.with_borrow(|m| {
        let count = |f: fn(&MItem) -> bool| m.iter().filter(|i| f(i)).count() as i32;
        let (heads, seps, subs) = (count(|i| i.head && !i.disabled), count(|i| i.sep), count(|i| !i.sub.is_empty()));
        let room = (unsafe { GetSystemMetrics(SM_CYSCREEN) } - bar_h() - sc(24)) * 100 / sc(100).max(1);
        ((room - y - 6 - MCAPTION * heads - 9 * seps - MSUB * subs) / (m.len() as i32 - heads).max(1)).clamp(22, mrow())
    });
    let rows = MITEMS.with_borrow(|m| {
        m.iter()
            .map(|it| {
                if it.sep {
                    y += 9;
                }
                let h = if it.head && !it.disabled { MCAPTION } else if it.sub.is_empty() { row } else { row + MSUB };
                y += h;
                (y - h, y)
            })
            .collect()
    });
    (rows, y + 6)
}

/// Height of a section caption row (logical px).
const MCAPTION: i32 = 28;

/// Makes the next menu `add` logical px wider than the usual width (long jump list tasks).
pub fn widen_next_menu(add: i32) {
    MENU_ADD.set((add, MENU_ADD.get().1));
}
/// Fixed taskbar right-click menu entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BarMenuItem {
    TaskMgr,
    BarSettings,
    WinSettings,
    Personalization,
    Hardware,
    Lock,
    ShowDesktop,
    CloseBar,
}

impl BarMenuItem {
    pub(super) const ALL: [Self; 8] = [
        Self::TaskMgr,
        Self::BarSettings,
        Self::WinSettings,
        Self::Personalization,
        Self::Hardware,
        Self::Lock,
        Self::ShowDesktop,
        Self::CloseBar,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::TaskMgr => t!("Диспетчер задач", "Task Manager", zh: "任务管理器", tw: "工作管理員", ja: "タスク マネージャー"),
            Self::BarSettings => t!("Настройки панели", "Taskbar settings", zh: "任务栏设置", tw: "工作列設定", ja: "タスクバーの設定"),
            Self::WinSettings => t!("Параметры Windows", "Windows Settings", zh: "Windows 设置", tw: "Windows 設定", ja: "Windows の設定"),
            Self::Personalization => t!("Персонализация", "Personalization", zh: "个性化", tw: "個人化", ja: "個人用設定"),
            Self::Hardware => t!("Безопасное извлечение устройств", "Safely Remove Hardware", zh: "安全删除硬件", tw: "安全地移除硬體", ja: "ハードウェアの安全な取り外し"),
            Self::Lock => t!("Закрепить панель задач", "Lock the taskbar", zh: "锁定任务栏", tw: "鎖定工作列", ja: "タスクバーを固定する"),
            Self::ShowDesktop => t!("Показать рабочий стол", "Show desktop", zh: "显示桌面", tw: "顯示桌面", ja: "デスクトップを表示"),
            Self::CloseBar => t!("Закрыть панель", "Close taskbar", zh: "退出任务栏", tw: "結束工作列", ja: "タスクバーを閉じる"),
        }
    }

    fn hint(self) -> String {
        match self {
            Self::WinSettings => {
                let k = i18n::shortcuts::get(i18n::shortcuts::Action::ShellOpenSettings);
                if k.is_none() { "Win+I".into() } else { k.format() }
            }
            Self::ShowDesktop => "Win+D".into(),
            Self::TaskMgr => "Ctrl+Shift+Esc".into(),
            _ => String::new(),
        }
    }

    fn sep_before(self) -> bool {
        matches!(self, Self::WinSettings | Self::Lock | Self::CloseBar)
    }
}

/// Right-click menu of an empty spot of the bar.
pub fn context_menu(x: i32) {
    use BarMenuItem as B;
    let ids = B::ALL;
    let mut items: Vec<MItem> = Vec::with_capacity(ids.len());
    for i in ids {
        let mut it = MItem::new(i.label());
        if matches!(i, B::Lock) {
            it = it.on(crate::locked());
        }
        if i.sep_before() {
            it = it.sep();
        }
        let hint = i.hint();
        if !hint.is_empty() {
            it = it.hint(hint);
        }
        if matches!(i, B::CloseBar) {
            it = it.danger();
        }
        items.push(it);
    }
    let look = desktop::Look::load(&ids);
    widen_next_menu(48);
    show_menu(x, None, items, Some(look), move |i| unsafe {
        let Some(&choice) = ids.get(i) else { return };
        // The isolated preview can show the confirmation, but never perform a command.
        if PREVIEW.load(Relaxed) && choice != B::CloseBar { return; }
        match choice {
            B::ShowDesktop => winrust_common::desktop::toggle(),
            B::TaskMgr => open(&wide(&winrust_common::launch::system_program("taskmgr.exe"))),
            B::Lock => crate::set_locked(!crate::locked()),
            B::BarSettings => crate::open_bar_settings(),
            B::WinSettings => open(&wide("ms-settings:")),
            B::Personalization => open(&wide("ms-settings:personalization")),
            B::Hardware => _ = Command::new(winrust_common::launch::system_program("rundll32.exe")).args(["shell32.dll,Control_RunDLL", "hotplug.dll"]).spawn(),
            B::CloseBar => crate::close_bar(),
        }
    });
}

pub(crate) fn admin_label() -> &'static str {
    t!("Запуск от имени администратора", "Run as administrator", ar: "تشغيل كمسؤول", ja: "管理者として実行", pt: "Executar como administrador", zh: "以管理员身份运行", es: "Ejecutar como administrador", de: "Als Administrator ausführen", fr: "Exécuter en tant qu’administrateur", tr: "Yönetici olarak çalıştır", tw: "以系統管理員身分執行", ko: "관리자 권한으로 실행", uk: "Запуск від імені адміністратора", pl: "Uruchom jako administrator")
}


mod actions;
pub(in crate::fly) use actions::{app_menu_path, open_mixer, output_title};
pub(crate) use actions::{output_menu, speaker_menu};
#[cfg(test)]
pub(in crate::fly) use actions::{output_items};
