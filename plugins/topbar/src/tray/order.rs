//! topbar: tray icon clicks, bar vs overflow ordering, and persisted overflow order.

use super::*;

thread_local! {
    pub(super) static OVER_ORDER: RefCell<OverflowOrder> = RefCell::new(OverflowOrder::read(appdata_file("topbar-overflow-order.txt")));
    static LAST_CLICK: Cell<(usize, u32, u32)> = const { Cell::new((0, 0, 0)) }; // (icon window, icon id, tick) of the last left click
}


pub(super) fn packed_position(pt: POINT) -> usize {
    ((pt.x as u32 & 0xffff) | (pt.y as u32) << 16) as usize
}

pub(super) unsafe fn post_icon(hwnd: HWND, uid: u32, cb: u32, ver: u32, ev: u32) {
    let mut pt = POINT::default();
    if ver >= 4 { GetCursorPos(&mut pt); }
    post_icon_at(hwnd, uid, cb, ver, ev, pt);
}

pub(super) unsafe fn post_icon_at(hwnd: HWND, uid: u32, cb: u32, ver: u32, ev: u32, pt: POINT) {
    if ver >= 4 {
        PostMessageW(hwnd, cb, packed_position(pt), (ev | (uid & 0xffff) << 16) as isize);
    } else {
        PostMessageW(hwnd, cb, uid as usize, ev as isize);
    }
}

/// Posts the same messages explorer would for a click on the icon; the app shows its own window or menu.
pub(crate) unsafe fn tray_click(t: (HWND, u32, u32, u32), left: bool) {
    let (hwnd, uid, cb, ver) = t;
    if cb == 0 || hwnd.is_null() {
        return;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, &mut pid);
    AllowSetForegroundWindow(pid); // so the app can bring its popup menu to the front
    let post = |ev| post_icon(hwnd, uid, cb, ver, ev);
    // what Explorer sends: the raw button messages always, plus NIN_SELECT / WM_CONTEXTMENU from version 3 on
    // (Explorer sends these for version 3 icons too, and icons that only show their menu on WM_CONTEXTMENU missed
    // the right click when it was sent only for version 4). Many apps open only on the button-up or the double click
    // (Steam), so NIN_SELECT alone left them dead (#115).
    let now = windows_sys::Win32::System::SystemInformation::GetTickCount();
    let prev = if left { LAST_CLICK.replace((hwnd as usize, uid, now)) } else { (0, 0, 0) };
    let double = left && (prev.0, prev.1) == (hwnd as usize, uid) && now.wrapping_sub(prev.2) <= GetDoubleClickTime();
    if double {
        LAST_CLICK.set((0, 0, 0)); // a third click starts a new pair
    }
    match (left, ver >= 3) {
        (true, v3) => {
            [WM_LBUTTONDOWN, WM_LBUTTONUP].into_iter().for_each(post);
            if v3 { post(0x400); } // NIN_SELECT
            if double { post(WM_LBUTTONDBLCLK); }
        }
        (false, v3) => {
            [WM_RBUTTONDOWN, WM_RBUTTONUP].into_iter().for_each(post);
            if v3 { post(WM_CONTEXTMENU); }
        }
    }
}

fn with_tray<R>(f: impl FnOnce(&[TIcon], &[String], bool) -> R) -> R {
    let all = show_all_icons();
    SHOWN.with_borrow(|shown| TAPPS.with_borrow(|icons| f(icons, shown.as_deref().unwrap_or_default(), all)))
}

use winrust_common::profile::TrayRule;

/// Resolve the executable first, then the GUID, then Windows' promoted list
/// or Show All. The returned key is the rule that actually controls the icon.
fn configured<'a>(
    icon: &'a TIcon, shown: &[String], all: bool, lookup: impl Fn(&str) -> Option<TrayRule>,
) -> (&'a str, TrayRule, usize) {
    let rank = shown.iter().position(|k| *k == icon.key);
    let default = if all || rank.is_some() { TrayRule::Bar } else { TrayRule::Overflow };
    let (key, rule) = if let Some(rule) = lookup(&icon.key) {
        (&icon.key, rule)
    } else if icon.guid != [0; 16] {
        // A bulk edit of one visible GUID must not override a sibling's Hidden rule.
        (&icon.overflow_key, lookup(&icon.overflow_key).unwrap_or(default))
    } else {
        (&icon.key, default)
    };
    (key, rule, rank.unwrap_or(usize::MAX))
}

fn placement(icon: &TIcon, shown: &[String], all: bool) -> (TrayRule, usize) {
    if icon.hidden || (opt(Opt::PrivacyMode) != 0 && winrust_common::profile::is_tray_key_sensitive(&icon.key)) {
        return (TrayRule::Hidden, usize::MAX);
    }
    let (_, rule, rank) = configured(icon, shown, all, winrust_common::profile::tray_rule_for);
    (rule, rank)
}

/// Count actual icons in the preview. Dormant rules have no on-screen slot,
/// and icons already hidden by their owner or a rule are not hidden by privacy.
pub(crate) fn live_tray_counts(privacy: bool) -> (usize, usize, usize) {
    with_tray(|icons, shown, all| counts(icons, shown, all, winrust_common::profile::tray_rule_for,
        |key| privacy && winrust_common::profile::is_tray_key_sensitive(key)))
}

fn counts(
    icons: &[TIcon], shown: &[String], all: bool,
    lookup: impl Fn(&str) -> Option<TrayRule>, private: impl Fn(&str) -> bool,
) -> (usize, usize, usize) {
    let (mut bar, mut drawer, mut masked) = (0, 0, 0);
    for icon in icons.iter().filter(|i| !i.hidden) {
        let (_, rule, _) = configured(icon, shown, all, &lookup);
        if rule == TrayRule::Hidden { continue; }
        if private(&icon.key) { masked += 1; }
        else if rule == TrayRule::Bar { bar += 1; }
        else { drawer += 1; }
    }
    (bar, drawer, masked)
}

pub(crate) struct TrayEntry {
    pub key: String,
    pub app: String,
    pub title: String,
    pub rule: TrayRule,
    pub online: bool,
}

impl TrayEntry {
    pub(crate) fn can_collapse(&self) -> bool { self.online && self.rule == TrayRule::Bar }
}

fn entries(
    icons: &[TIcon], shown: &[String], all: bool, saved: &std::collections::HashMap<String, TrayRule>,
    private: impl Fn(&str) -> bool,
) -> Vec<TrayEntry> {
    use winrust_common::profile::normalize_tray_key;
    let mut rows = std::collections::BTreeMap::new();
    for icon in icons {
        let (key, base, _) = configured(icon, shown, all, |k| saved.get(&normalize_tray_key(k)).copied());
        let key = normalize_tray_key(key);
        if key.is_empty() { continue; }
        let app = normalize_tray_key(&icon.key);
        let masked = private(&app);
        let rule = if masked || icon.hidden { TrayRule::Hidden } else { base };
        // Several instances can share an executable. A hidden instance must not
        // obscure another instance which actually occupies a slot.
        if rows.get(&key).is_some_and(|row: &TrayEntry| row.rule != TrayRule::Hidden || rule == TrayRule::Hidden) { continue; }
        let title = if masked || icon.tip.trim().is_empty() {
            app.trim_end_matches(".exe").to_owned()
        } else {
            icon.tip.lines().next().unwrap_or(&app).trim().to_owned()
        };
        rows.insert(key.clone(), TrayEntry { key, app, title, rule, online: true });
    }
    for (key, &rule) in saved {
        rows.entry(key.clone()).or_insert_with(|| TrayEntry {
            key: key.clone(), app: key.clone(), title: key.trim_end_matches(".exe").to_string(), rule, online: false,
        });
    }
    rows.into_values().collect()
}

/// Studio lists inactive rules for editing, but only active Bar entries may be collapsed.
pub(crate) fn snapshot_icons() -> Vec<TrayEntry> {
    let saved = winrust_common::profile::tray_rules();
    let privacy = opt(Opt::PrivacyMode) != 0;
    with_tray(|icons, shown, all| entries(icons, shown, all, &saved, |key| {
        privacy && winrust_common::profile::is_tray_key_sensitive(key)
    }))
}

/// Indices into TAPPS of the icons kept on the bar; the rest live in the chevron flyout ("every icon" keeps none there unless explicitly set to Overflow).
pub(crate) fn bar_idx() -> Vec<usize> {
    with_tray(|t, shown, all| {
        if shown.is_empty() {
            return (0..t.len()).filter(|&i| placement(&t[i], shown, all).0 == TrayRule::Bar).collect();
        }
        let mut ranked: Vec<_> = t.iter().enumerate().filter_map(|(i, icon)| {
            let (where_to, rank) = placement(icon, shown, all);
            (where_to == TrayRule::Bar).then_some((rank, i))
        }).collect();
        ranked.sort_unstable();
        ranked.into_iter().map(|(_, i)| i).collect()
    })
}

/// Puts `key` where `target` is: before it when moving left, after it when moving right.
pub(super) fn move_key(list: &mut Vec<String>, key: &str, target: &str) {
    let find = |l: &[String], k: &str| l.iter().position(|x| x == k);
    let (Some(from), Some(to)) = (find(list, key), find(list, target)) else { return };
    let k = list.remove(from);
    list.insert(to, k);
}

fn move_registered(cur: &mut Vec<String>, keys: impl IntoIterator<Item = String>, key: &str, target: &str) {
    for k in keys {
        if !cur.contains(&k) { cur.push(k); }
    }
    move_key(cur, key, target);
}

/// A tray icon dragged onto another one on the bar.
pub(crate) fn drag_shown(key: &str, target: &str) {
    let mut cur = SHOWN.with_borrow(|s| s.clone()).unwrap_or_default();
    // "show every icon": what is on the bar need not be in the list yet
    let keys: Vec<String> = TAPPS.with_borrow(|t| bar_idx().into_iter().map(|i| t[i].key.clone()).collect());
    move_registered(&mut cur, keys, key, target);
    let _ = std::fs::write(appdata_file("topbar-tray.txt"), cur.join("\n"));
    SHOWN.set(Some(cur));
    unsafe { crate::settings::tray_changed(); }
}

/// Windows 11 keeps a "show on the taskbar" choice per icon (Settings, Personalization, Taskbar, other system tray icons):
/// the bar starts from it until the user makes choices of their own here. Exe names, lowercase, as `TIcon::key`.
/// Windows 10 has only the global "Always show all icons", which `style::tray_all` follows.
pub(crate) fn windows_promoted() -> Option<Vec<String>> {
    if !winrust_common::win11() {
        return None;
    }
    use winrust_common::reg;
    const KEY: &str = r"HKCU\Control Panel\NotifyIconSettings";
    let shown: Vec<String> = reg::subkeys(KEY)
        .into_iter()
        .map(|id| format!(r"{KEY}\{id}"))
        .filter(|k| reg::get_dword(k, "IsPromoted") == Some(1))
        .filter_map(|k| reg::get_text(&k, "ExecutablePath"))
        .filter_map(|p| p.rsplit('\\').next().map(str::to_lowercase))
        .collect();
    (!shown.is_empty()).then_some(shown)
}
/// True when the chevron has something to show: at least one tray icon lives only in its flyout.
pub(crate) fn chevron_shown() -> bool {
    with_tray(|icons, shown, all| icons.iter().any(|x| placement(x, shown, all).0 == TrayRule::Overflow))
}

/// Bar slots of the tray: the icons kept on the bar, plus the chevron when it is shown.
pub(crate) fn tray_count() -> usize {
    // Layout needs only the slot count. Leave both saved orders untouched.
    with_tray(|icons, shown, all| {
        let mut count = 0;
        let mut overflow = false;
        for icon in icons {
            match placement(icon, shown, all).0 {
                TrayRule::Bar => count += 1,
                TrayRule::Overflow => overflow = true,
                TrayRule::Hidden => {}
            }
        }
        count + usize::from(overflow)
    })
}

/// Bar slot of tray icon `k` (0-based among the icons kept on the bar): the chevron takes slot 0 when it is shown.
pub(crate) fn tray_slot(k: usize, chevron: bool) -> usize {
    k + usize::from(chevron)
}

// Overflow fixtures need an overflow even on machines configured to show every icon.
#[cfg(test)]
thread_local! {
    pub(crate) static TEST_SHOW_ALL: Cell<Option<bool>> = const { Cell::new(None) };
}

fn show_all_icons() -> bool {
    #[cfg(test)]
    if let Some(all) = TEST_SHOW_ALL.get() { return all; }
    i18n::style::tray_all()
}

pub(super) struct OverflowOrder { pub(super) file: PathBuf, pub(super) keys: Vec<String> }

impl OverflowOrder {
    pub(super) fn read(file: PathBuf) -> Self {
        let keys = std::fs::read_to_string(&file).unwrap_or_default().lines().map(str::to_owned).collect();
        Self { file, keys }
    }
}

/// No restart-stable identity exists for identical non-GUID instances. Keep those distinct only for this run.
pub(super) fn overflow_key(icons: &mut [TIcon], exe: &str, uid: u32, guid: [u8; 16], hwnd: HWND) -> String {
    if guid != [0; 16] { return format!("{:032x}", u128::from_be_bytes(guid)); }
    if exe.is_empty() { return format!("\0{uid}:{:x}", hwnd as usize); }
    let base = if exe.rsplit('\\').next() == Some("intelgraphicssoftware.exe") { exe.to_owned() } else { format!("{uid}:{exe}") };
    let instance = |h: HWND| format!("{base}\0{:x}", h as usize);
    let mut ambiguous = false;
    for t in icons {
        if t.overflow_key.split('\0').next() == Some(base.as_str()) {
            ambiguous = true;
            if t.overflow_key == base {
                t.overflow_key = instance(t.hwnd);
                OVER_ORDER.with_borrow_mut(|order| {
                    if let Some(old) = order.keys.iter_mut().find(|k| **k == base) { old.clone_from(&t.overflow_key); }
                });
            }
        }
    }
    if ambiguous { return instance(hwnd); }
    // All previous instances may have exited between drags. Claim their first position, discard stale handles.
    OVER_ORDER.with_borrow_mut(|order| {
        let mut first = true;
        order.keys.retain_mut(|k| {
            if k.split('\0').next() != Some(base.as_str()) { return true; }
            k.truncate(base.len());
            std::mem::replace(&mut first, false)
        });
    });
    base
}

pub(crate) fn drag_overflow(keys: impl IntoIterator<Item = String>, key: &str, target: &str) {
    // Keep places for absent apps. HWND-qualified keys can order indistinguishable instances now, never across restarts.
    let keys: Vec<_> = keys.into_iter().collect();
    OVER_ORDER.with_borrow_mut(|order| {
        let mut seen = std::collections::HashSet::new();
        order.keys.retain_mut(|k| {
            if let Some((base, _)) = k.split_once('\0') {
                if !keys.contains(k) {
                    if base.is_empty() || keys.iter().any(|live| live.split_once('\0').is_some_and(|(b, _)| b == base)) { return false; }
                    k.truncate(base.len()); // last instance disappeared: keep its durable place
                }
            }
            seen.insert(k.clone())
        });
        move_registered(&mut order.keys, keys, key, target);
        let mut saved = Vec::new();
        for k in &order.keys {
            let base = k.split('\0').next().unwrap_or_default();
            if !base.is_empty() && !saved.contains(&base) { saved.push(base); }
        }
        let _ = std::fs::write(&order.file, saved.join("\n"));
    });
    unsafe { crate::settings::tray_changed(); }
}

/// Indices into TAPPS of the icons only the flyout shows (everything not kept on the bar).
pub(crate) fn over_idx() -> Vec<usize> {
    with_tray(|t, shown, all| {
        let mut cells: Vec<_> = (0..t.len()).filter(|&i| placement(&t[i], shown, all).0 == TrayRule::Overflow).collect();
        OVER_ORDER.with_borrow(|order| {
            if !order.keys.is_empty() {
                cells.sort_by_key(|&i| order.keys.iter().position(|k| *k == t[i].overflow_key).unwrap_or(usize::MAX));
            }
        });
        cells
    })
}

/// Adds `key` to the shown list, or removes it when it is already there.
pub(super) fn flip_shown(cur: &mut Vec<String>, key: &str) {
    match cur.iter().position(|k| k == key) {
        Some(p) => drop(cur.remove(p)),
        None => cur.push(key.to_string()),
    }
}

/// Refresh after a successful reset or undo. Never rewrite the transaction's result.
pub(crate) fn reload_shown() {
    SHOWN.set(std::fs::read_to_string(appdata_file("topbar-tray.txt")).ok()
        .map(|s| s.lines().map(str::to_owned).collect()).or_else(windows_promoted));
    OVER_ORDER.set(OverflowOrder::read(appdata_file("topbar-overflow-order.txt")));
}

pub(crate) fn toggle_shown(key: &str) {
    let mut cur = SHOWN.with_borrow(|s| s.clone()).unwrap_or_else(|| TAPPS.with_borrow(|t| bar_idx().into_iter().map(|i| t[i].key.clone()).collect()));
    flip_shown(&mut cur, key);
    let _ = std::fs::write(appdata_file("topbar-tray.txt"), cur.join("\n"));
    SHOWN.set(Some(cur));
    unsafe { crate::settings::tray_changed(); }
}


#[cfg(test)]
mod studio_tests {
    use super::*;
    use std::collections::HashMap;
    use TrayRule::{Bar, Hidden, Overflow};

    fn icon(app: &str, hidden: bool) -> TIcon {
        TIcon {
            hwnd: null_mut(), uid: 0, guid: [0; 16], pid: 0, icon: null_mut(), cb: 0, ver: 0,
            hidden, standard_tip: false, tip: "Sensitive tooltip".into(), key: app.into(), overflow_key: String::new(),
        }
    }

    #[test]
    fn collapse_only_targets_live_bar_icons_and_respects_privacy_and_saved_rules() {
        let saved = HashMap::from([
            ("hidden.exe".into(), Hidden), ("drawer.exe".into(), Overflow),
            ("offline.exe".into(), Bar), ("private.exe".into(), Bar),
        ]);
        let icons = [
            icon("promoted.exe", true), icon("promoted.exe", false), icon("default.exe", false),
            icon("hidden.exe", false), icon("drawer.exe", false), icon("private.exe", false), icon("owner.exe", true),
        ];
        let shown = ["promoted.exe".into(), "drawer.exe".into()];
        let masked = |key: &str| matches!(key, "private.exe" | "hidden.exe" | "owner.exe");
        for all in [true, false] {
            let rows = entries(&icons, &shown, all, &saved, masked);
            let targets: Vec<_> = rows.iter().filter(|e| e.can_collapse()).map(|e| e.key.as_str()).collect();
            let expected = if all { vec!["default.exe", "promoted.exe"] } else { vec!["promoted.exe"] };
            assert_eq!(targets, expected);
            let private = rows.iter().find(|e| e.key == "private.exe").unwrap();
            assert_eq!(private.rule, Hidden);
            assert_eq!(private.title, "private");
            assert_eq!(counts(&icons, &shown, all, |k| saved.get(k).copied(), masked),
                if all { (2, 1, 1) } else { (1, 2, 1) });
        }
        assert!(entries(&icons, &shown, false, &saved, |_| false).iter()
            .any(|e| e.key == "private.exe" && e.can_collapse()));
    }

    #[test]
    fn collapse_a_visible_guid_without_unhiding_its_sibling() {
        let guid_icon = |id| TIcon {
            guid: [id; 16], overflow_key: format!("{id:032x}"), ..icon("shared.exe", false)
        };
        let icons = [guid_icon(1), guid_icon(2)];
        let mut saved = HashMap::from([(icons[0].overflow_key.clone(), Hidden)]);
        let rows = entries(&icons, &[], true, &saved, |_| false);
        for row in rows.into_iter().filter(TrayEntry::can_collapse) { saved.insert(row.key, Overflow); }
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[&icons[0].overflow_key], Hidden);
        assert_eq!(saved[&icons[1].overflow_key], Overflow);
        assert_eq!(counts(&icons, &[], true, |k| saved.get(k).copied(), |_| false), (0, 1, 0));
        saved.insert("shared.exe".into(), Bar);
        assert_eq!(counts(&icons, &[], true, |k| saved.get(k).copied(), |_| false), (2, 0, 0));
    }
}
