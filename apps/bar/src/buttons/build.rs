use super::*;
use std::collections::HashMap;

pub(crate) fn refresh_buttons() {
    let mut wins: Vec<HWND> = Vec::new();
    // A failed enumeration is not a snapshot. Retain the previous button and
    // workspace membership until the next refresh.
    if unsafe { EnumWindows(Some(collect), &mut wins as *mut _ as LPARAM) } == 0 { return; }
    if startup::standalone() { workspaces::project(&mut wins); }
    OVERLAYS.with_borrow_mut(|icons| icons.retain(|&(w, icon)| unsafe {
        if IsWindow(w) != 0 { return true; }
        DestroyIcon(icon);
        false
    }));
    progress::forget_closed();
    model::replace(build_buttons(wins));
    icon_service::prune();
}

thread_local! {
    // every window in the order it first appeared: the previews keep it, whatever was focused since (#832)
    pub(super) static SEEN: std::cell::RefCell<Vec<isize>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn note_seen(seen: &mut Vec<isize>, wins: &[isize]) {
    // z-order, top first: the oldest is usually at the bottom
    super::order::refresh(seen, wins, wins.iter().rev());
}

pub(crate) fn in_seen_order(wins: &mut [HWND]) {
    SEEN.with_borrow(|s| wins.sort_by_key(|&w| s.iter().position(|&x| x == w as isize)));
}

pub(super) fn build_buttons(wins: Vec<HWND>) -> Vec<Btn> {
    SEEN.with_borrow_mut(|s| note_seen(s, &wins.iter().map(|&w| w as isize).collect::<Vec<_>>()));
    let split = uncombine();
    let ordered = if split {
        ORDER.with_borrow_mut(|o| {
            super::order::refresh(o, &wins, wins.iter());
            o.clone()
        })
    } else {
        wins
    };
    let mut btns = vec![Btn { pin: None, wins: vec![], mon: 0, title: String::new() }];
    PINS.with_borrow(|pins| btns.extend((0..pins.len()).map(|i| Btn { pin: Some(i), wins: vec![], mon: 0, title: String::new() })));
    let mut loose: Vec<HWND> = Vec::new();
    let mut group_keys = HashMap::new();
    let mut anchors: Vec<(DragButton, DragButton)> = Vec::new();
    // AUMID-less pins already standing for a window's AppUserModelID: a browser's web apps must not all collapse into
    // the first pin (#508)
    let mut claimed: Vec<(usize, String)> = Vec::new();
    let explorer = file_explorer_exe();
    let explorer_pinned = PINS.with_borrow(|p| p.iter().any(|p| p.target == explorer));
    let browser = crate::file_browser::cached();
    let redirected = browser.as_ref().and_then(|b| PINS.with_borrow(|p| b.pin(p, &explorer)));
    for w in ordered {
        let exe = unsafe { exe_of(w) };
        let manager = browser.as_ref().is_some_and(|b| b.matches(&exe));
        let pin_exe = as_pinned_exe(&exe, &explorer, explorer_pinned && !manager);
        let id = unsafe { win_meta(w) };
        // pins of one exe (two browser profiles, #132) tell their windows apart by AppUserModelID; a pin without one
        // stands for a single web app, never for all of them (#508)
        let pin = PINS.with_borrow(|p| {
            let keys = pinmatch::candidates(p.iter().enumerate().map(|(i, p)| (p.target.as_str(), (i, p.aumid.as_str()))), pin_exe, &id);
            if keys.is_empty() {
                return pin_for_other_exe(p, pin_exe, &id).or(if manager { redirected } else { None });
            }
            // An explicit AppUserModelID mismatch must not be undone by the
            // Explorer fallback, even for a manager with several profiles.
            pinmatch::pick_pin(&keys, &mut claimed, &id)
        });
        match pin {
            Some(i) if !split || btns[1 + i].wins.is_empty() => {
                btns[1 + i].wins.push(w);
                if split {
                    btns[1 + i].title = unsafe { win_title(w) };
                }
            }
            Some(i) => {
                btns.push(Btn { pin: None, wins: vec![w], mon: 0, title: unsafe { win_title(w) } });
                PINS.with_borrow(|p| {
                    if let Some(p) = p.get(i) {
                        anchors.push((DragButton::Window(w as isize), DragButton::Pin(p.lnk.clone())));
                    }
                });
            }
            None => {
                loose.push(w);
                // Reuse the same PID and app metadata sample for unpinned windows.
                // Explorer substitution is for pin matching only.
                if !split && let Some(key) = group_key(&exe, &id) { group_keys.insert(w, key); }
            }
        }
    }
    if split {
        for w in loose {
            btns.push(Btn { pin: None, wins: vec![w], mon: 0, title: unsafe { win_title(w) } });
        }
    } else {
        // EnumWindows lists by z-order, so clicking a window would jump its button to the front: keep the order they first appeared in
        ORDER.with_borrow_mut(|o| {
            super::order::refresh(o, &loose, loose.iter());
            append_groups(&mut btns, o, &group_keys);
        });
    }
    // one key per button after Start, read once: sorting asked for both keys of every comparison (a pin's key copies its path)
    let slots: Vec<Option<DragButton>> = btns.iter().skip(1).map(key_for_button).collect();
    let keys: Vec<&DragButton> = slots.iter().flatten().collect();
    BUTTON_ORDER.with_borrow_mut(|order| {
        super::drag::keep_places(order, &btns);
        order.retain(|key| keys.contains(&key));
        for &key in &keys {
            if !order.contains(key) {
                if let Some((_, anchor)) = anchors.iter().find(|(k, _)| k == key) {
                    if let Some(pos) = order.iter().position(|x| x == anchor) {
                        let mut ins = pos + 1;
                        while order.get(ins).is_some_and(|k| anchors.iter().any(|(ak, aa)| ak == k && aa == anchor)) {
                            ins += 1;
                        }
                        order.insert(ins, key.clone());
                        continue;
                    }
                }
                order.push(key.clone());
            }
        }
        let rest = in_order(btns.split_off(1), &slots, order);
        btns.extend(rest);
    });
    let mut primary = btns.len();
    if opt(Opt::OwnMonitor) != 0 && second::enabled() {
        // Asked by geometry, never by the bar window's current monitor: a bar that slides away (fullscreen, auto-hide)
        // can end up at the other monitor's edge, which made the secondary bar think it had no windows (pins only).
        let main = unsafe { mon_id(crate::barmon::hmon()) };
        // a display without a taskbar has no bar to show its windows: they go on the primary one
        let of = |w: HWND| match unsafe { mon_id(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST)) } {
            m if m == main || second::has_bar(m) => m,
            _ => main,
        };
        (btns, primary) = by_monitor(btns, main, of);
    }
    PRIMARY_N.set(primary);
    btns
}

/// Preserve the user's order, including within a group. Unknown identities
/// (such as a shared host with no AppUserModelID) need independent buttons.
fn append_groups(btns: &mut Vec<Btn>, order: &[HWND], keys: &HashMap<HWND, String>) {
    let mut groups = HashMap::new();
    for &w in order {
        let next = btns.len();
        let index = keys.get(&w).map_or(next, |key| *groups.entry(key).or_insert(next));
        if index == next {
            btns.push(Btn { pin: None, wins: vec![w], mon: 0, title: String::new() });
        } else {
            btns[index].wins.push(w);
        }
    }
}

#[cfg(test)]
#[test]
fn unpinned_groups_follow_saved_order_and_leave_unknown_hosts_separate() {
    let [a, b, c, d, e] = [1, 2, 3, 4, 5].map(std::ptr::without_provenance_mut);
    let keys = HashMap::from([(a, "browser|A".into()), (b, "browser|B".into()), (c, "browser|A".into())]);
    let mut buttons = vec![Btn { pin: Some(0), wins: vec![], mon: 0, title: String::new() }];
    append_groups(&mut buttons, &[c, d, b, e, a], &keys);
    let groups: Vec<_> = buttons.into_iter().map(|b| b.wins).collect();
    assert_eq!(groups, [vec![], vec![c, a], vec![d], vec![b], vec![e]]);
}

/// `items` stably sorted by where their keys stand in `order`, each key looked up once; a missing or unknown key goes last.
fn in_order<T, K: PartialEq>(items: Vec<T>, keys: &[Option<K>], order: &[K]) -> Vec<T> {
    let rank = |k: &Option<K>| k.as_ref().and_then(|k| order.iter().position(|x| x == k)).unwrap_or(usize::MAX);
    let mut ranked: Vec<(usize, T)> = keys.iter().map(rank).zip(items).collect();
    ranked.sort_by_key(|r| r.0);
    ranked.into_iter().map(|r| r.1).collect()
}

/// A monitor's identity that survives display changes and bar moves: the origin of its rectangle in virtual-screen
/// coordinates (unlike HMONITOR, which Windows may re-create). 0 marks the main bar's entries in `by_monitor`, so a
/// monitor sitting at the origin (the primary one, when the bar is elsewhere) gets a value of its own.
pub(crate) unsafe fn mon_id(mon: HMONITOR) -> isize {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut mi) == 0 {
        return 0;
    }
    let id = ((mi.rcMonitor.left as i64) << 32 | (mi.rcMonitor.top as i64 & 0xffff_ffff)) as isize;
    if id == 0 { isize::MIN + 1 } else { id }
}

/// One entry per button and monitor, so every index-based click, menu and preview sees only that bar's windows (#350).
/// The primary bar's entries come first (their number is returned); Start and pins stay on it even without windows.
pub(crate) fn by_monitor(btns: Vec<Btn>, main: isize, of: impl Fn(HWND) -> isize) -> (Vec<Btn>, usize) {
    // Resolve each window once. Sorting secondary entries by monitor, then source button,
    // preserves bar order even when a group's windows alternate between displays.
    let mut secondary = std::collections::BTreeMap::new();
    let mut out = Vec::with_capacity(btns.len());
    for (i, mut b) in btns.into_iter().enumerate() {
        b.wins.retain(|&w| {
            let mon = of(w);
            if mon == main {
                return true;
            }
            let entry = secondary.entry((mon, i)).or_insert_with(|| Btn {
                pin: b.pin, wins: Vec::new(), mon, title: b.title.clone(),
            });
            entry.wins.push(w);
            false
        });
        // Secondary bars draw Start and idle pins from the primary entries.
        if i == 0 || b.pin.is_some() || !b.wins.is_empty() {
            b.mon = 0;
            out.push(b);
        }
    }
    let primary = out.len();
    out.extend(secondary.into_values());
    (out, primary)
}

/// How many of BTNS the primary bar shows.
pub(crate) fn primary_n() -> usize {
    PRIMARY_N.get().min(BTNS.with_borrow(|b| b.len()))
}

#[cfg(test)]
#[test]
fn monitor_split_resolves_each_window_once_and_preserves_groups() {
    let h = |n: usize| n as HWND;
    let button = |wins| Btn { pin: None, wins, mon: 0, title: String::new() };
    let calls = Cell::new(0);
    let buttons = vec![button(vec![]), button(vec![h(3), h(2), h(1), h(4)]), button(vec![h(5)])];
    let (out, primary) = by_monitor(buttons, 1, |w| {
        calls.set(calls.get() + 1);
        match w as usize { 1 => 1, 2 | 5 => -2, _ => 3 }
    });
    assert_eq!(calls.get(), 5);
    assert_eq!(primary, 2);
    let groups: Vec<_> = out.into_iter().map(|b| (b.mon, b.wins)).collect();
    assert_eq!(groups, [(0, vec![]), (0, vec![h(1)]), (-2, vec![h(2)]), (-2, vec![h(5)]), (3, vec![h(3), h(4)])]);
}

#[cfg(test)]
#[test]
fn button_order_looks_each_key_up_once_and_keeps_ties_in_place() {
    struct Key<'a>(u32, &'a Cell<usize>);
    impl PartialEq for Key<'_> {
        fn eq(&self, o: &Self) -> bool { self.1.set(self.1.get() + 1); self.0 == o.0 }
    }
    let eqs = Cell::new(0);
    let ids: Vec<u32> = (0..40).map(|i| i * 17 % 40).collect(); // a shuffled bar order
    let order: Vec<Key> = ids.iter().map(|&i| Key(i, &eqs)).collect();
    let mut keys: Vec<Option<Key>> = (0..40).map(|i| Some(Key(i, &eqs))).collect();
    keys[5] = None;
    keys[9] = Some(Key(99, &eqs)); // not in the order
    let out = in_order((0..40).collect::<Vec<u32>>(), &keys, &order);
    let mut want: Vec<u32> = ids.iter().copied().filter(|&i| i != 5 && i != 9).collect();
    want.extend([5, 9]); // the keyless ones last, in their old order
    assert_eq!(out, want);
    // exactly one scan per key (to its place, or the whole order for an unknown one), none per sort comparison
    let scans: usize = ids.iter().enumerate().filter(|&(_, &i)| i != 5 && i != 9).map(|(at, _)| at + 1).sum();
    assert_eq!(eqs.get(), scans + order.len());
}
