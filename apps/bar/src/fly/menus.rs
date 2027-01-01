//! topbar flyouts: context menus and the output device list.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

/// The right-click menu's items for a network: (label, what it does: 0 connect, 1 disconnect, 2 forget, 3 known networks,
/// `CTX_WAY` + k connect with adapter k of its `ways`, when there is a choice).
pub(super) fn ctx_items(ssid: &str, g: &windows_sys::core::GUID) -> Vec<(String, u8)> {
    NETS.with_borrow(|n| {
        let Some(n) = row_of(n, ssid, g).map(|i| &n[i]) else { return vec![] };
        let off = t!("Disconnect", "断开连接");
        let on = t!("Connect", "连接");
        let mut v = if n.connected { vec![(off.to_string(), 1)] } else if n.ways.len() > 1 { vec![] } else { vec![(on.to_string(), 0)] };
        if n.connected || n.ways.len() > 1 {
            v.extend(n.ways.iter().enumerate().map(|(k, w)| (format!("{on}: {}", w.name), CTX_WAY + k as u8)));
        }
        if n.profile.is_some() {
            v.push((t!("Forget network", "忘记网络").into(), 2));
        }
        v.push((t!("Known networks…", "已知网络…").into(), 3));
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
/// strengths (NativeBar Settings' own filter only: Windows' night light has one).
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
        let order = crate::start_power(nativebar_common::power::can_hibernate(), crate::has_other_accounts());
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
        0 => ("\u{E72E}", t!("Lock", "锁定")),
        1 => ("\u{E708}", t!("Sleep", "睡眠")),
        2 => ("\u{E777}", t!("Restart", "重启")),
        3 => ("\u{E7E8}", t!("Shut down", "关机")),
        5 => ("\u{F3B1}", t!("Sign out", "注销")),
        6 => ("\u{E748}", t!("Switch user", "切换用户")),
        // the pill's clock glyph: Segoe Fluent's power ring is half drawn, so both places share the clock
        _ => (crate::hibernate_glyph(), t!("Hibernate", "休眠")),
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
    let fill = nativebar_ui::ensure_contrast(accent, background, 4.5);
    let white = rgb(255, 255, 255);
    let ink = if nativebar_ui::contrast_ratio(white, fill) >= 4.5 { white } else { rgb(0, 0, 0) };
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

/// A dismissed menu may retain shell actions, device lists or jump-list icons.
/// Action dispatch moves out the selected callback before closing.
pub(super) fn release_menu() {
    MPICK.take();
    MCLOSE.take();
    MHEAD_ACT.take();
    MITEMS.take();
    MHEAD.take();
    MKEYS.take();
    desktop::LOOK.set(None);
}

#[test]
fn dismissed_menu_drops_rows_and_callback_captures_without_running_them() {
    let sentinel = std::rc::Rc::new(());
    let held = sentinel.clone();
    menu_closer(move |_| { drop(held); panic!("unexpected action"); });
    menu_header(|| panic!("unexpected header"));
    MITEMS.set(vec![MItem::new("row")]);
    release_menu();
    assert_eq!(std::rc::Rc::strong_count(&sentinel), 1);
    assert!(MHEAD_ACT.take().is_none() && MITEMS.take().is_empty());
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
            Self::TaskMgr => t!("Task Manager", "任务管理器"),
            Self::BarSettings => t!("Taskbar settings", "任务栏设置"),
            Self::WinSettings => t!("Windows Settings", "Windows 设置"),
            Self::Personalization => t!("Personalization", "个性化"),
            Self::Hardware => t!("Safely Remove Hardware", "安全删除硬件"),
            Self::Lock => t!("Lock the taskbar", "锁定任务栏"),
            Self::ShowDesktop => t!("Show desktop", "显示桌面"),
            Self::CloseBar => t!("Close taskbar", "退出任务栏"),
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
            B::ShowDesktop => nativebar_common::desktop::toggle(),
            B::TaskMgr => open(&wide(&nativebar_common::launch::system_program("taskmgr.exe"))),
            B::Lock => crate::set_locked(!crate::locked()),
            B::BarSettings => crate::open_bar_settings(),
            B::WinSettings => open(&wide("ms-settings:")),
            B::Personalization => open(&wide("ms-settings:personalization")),
            B::Hardware => _ = Command::new(nativebar_common::launch::system_program("rundll32.exe")).args(["shell32.dll,Control_RunDLL", "hotplug.dll"]).spawn(),
            B::CloseBar => crate::close_bar(),
        }
    });
}

pub(crate) fn admin_label() -> &'static str {
    t!("Run as administrator", "以管理员身份运行")
}


mod actions;
pub(in crate::fly) use actions::{app_menu_path, open_mixer, output_title, refresh_app_menu};
pub(crate) use actions::{output_menu, speaker_menu};
#[cfg(test)]
pub(in crate::fly) use actions::{output_items};
