//! topbar flyouts: the keyboard in the quick settings, Wi-Fi and Bluetooth panels. Tab goes through everything one can click,
//! the arrows go to the nearest thing in their direction, Enter and Space click it, Left and Right move a slider. A ring
//! shows where the keyboard is; the pointer takes over again as soon as it moves onto something else.

use super::*;

thread_local! { static KEYED: Cell<Option<Act>> = const { Cell::new(None) }; } // what the keys went to last

pub(super) fn clear() { KEYED.set(None); }

const STEP: i32 = 5; // per cent of a slider, for one key

pub(super) fn has(k: Kind) -> bool {
    if k == Kind::Start { return !app_search::showing() && app_search::start_keys_available(); }
    matches!(k, Kind::Quick | Kind::Wifi | Kind::Bt) && PASS.with_borrow(|p| p.is_none())
}

fn inside(a: &RECT, b: &RECT) -> bool {
    a.left >= b.left && a.top >= b.top && a.right <= b.right && a.bottom <= b.bottom && (a.right - a.left) < (b.right - b.left)
}

/// The one of `rs` that `vk` goes to from `now`. A button inside a row (Disconnect) is for Tab alone: the arrows would stop
/// at it on the way to the next row.
fn next(rs: &[RECT], now: Option<usize>, vk: VIRTUAL_KEY, back: bool) -> Option<usize> {
    let last = rs.len().checked_sub(1)?;
    let Some(i) = now else { return Some(if back || matches!(vk, VK_UP | VK_LEFT) { last } else { 0 }) };
    if vk == VK_TAB {
        return Some(if back { i.checked_sub(1).unwrap_or(last) } else if i == last { 0 } else { i + 1 });
    }
    let middle = |r: &RECT| ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let (x, y) = middle(&rs[i]);
    let far = |r: &RECT| {
        let (dx, dy) = (middle(r).0 - x, middle(r).1 - y);
        let (along, beside) = match vk { VK_UP => (-dy, dx), VK_DOWN => (dy, dx), VK_LEFT => (-dx, dy), _ => (dx, dy) };
        (along > 0 && (vk == VK_UP || vk == VK_DOWN || beside.abs() < along)).then_some(along + 2 * beside.abs())
    };
    rs.iter().enumerate()
        .filter(|(j, r)| *j != i && !rs.iter().any(|o| inside(r, o)))
        .filter_map(|(j, r)| Some((far(r)?, j))).min().map(|(_, j)| j)
}

/// What can be reached, from top to bottom: the open menu of a network covers the rest.
fn targets(k: Kind) -> Vec<(RECT, Act)> {
    if k == Kind::Start && asks_power() {
        let (w, h) = start_bento::bento_size();
        return power_rects(w, h);
    }
    let mut v = rects(k);
    if CTX.with_borrow(|c| c.is_some()) { v.retain(|(_, a)| matches!(a, Act::Ctx(_))); }
    v.sort_by_key(|(r, _)| r.top);
    v
}

pub(super) fn power_prompt(choice: Option<u8>) {
    CONFIRM.set(choice.map_or(-1, i32::from));
    OVER.set(choice.map(|_| Act::PowerNo));
    KEYED.set(OVER.get());
}

pub(super) fn pointer_down(k: Kind, target: Option<Act>) {
    clear();
    // Body controls remain clickable while the footer asks for confirmation.
    // Leaving the question armed would disable typing in All apps.
    if k == Kind::Start && asks_power() && !matches!(target, Some(Act::PowerGo(_) | Act::PowerNo)) {
        power_prompt(None);
    }
}

// The pointer may be over the destructive button. Only deliberate keyboard
// navigation to that button makes Enter or Space confirm the current prompt.
fn selection(k: Kind) -> Option<Act> {
    let over = OVER.get();
    if k != Kind::Start { return over; }
    let keyed = KEYED.get().filter(|a| Some(*a) == over);
    if asks_power() { keyed.or(Some(Act::PowerNo)) } else { keyed }
}

/// WM_KEYDOWN. true: the panel is to be painted again.
pub(super) unsafe fn key(k: Kind, vk: VIRTUAL_KEY) -> bool {
    let turn = match vk { VK_LEFT => -STEP, VK_RIGHT => STEP, _ => 0 };
    match OVER.get() {
        Some(Act::VolSlide) if turn != 0 => {
            set_volume((VOL.get().0 + turn).clamp(0, 100));
            return true;
        }
        Some(Act::BrightSlide) if turn != 0 => {
            let v = (BRIGHT.get() + turn).clamp(1, 100); // never 0: a black screen
            BRIGHT.set(v);
            set_brightness(v);
            return true;
        }
        _ if !matches!(vk, VK_TAB | VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT) => return false,
        _ => {}
    }
    navigate(k, vk, GetKeyState(VK_SHIFT as i32) < 0);
    true
}

fn navigate(k: Kind, vk: VIRTUAL_KEY, back: bool) {
    let all = targets(k);
    let rs: Vec<RECT> = all.iter().map(|t| t.0).collect();
    let current = if k == Kind::Start && asks_power() { selection(k) } else { OVER.get() };
    let now = all.iter().position(|t| Some(t.1) == current);
    if let Some(i) = next(&rs, now, vk, back) {
        OVER.set(Some(all[i].1));
        KEYED.set(OVER.get());
    }
}

fn activation(k: Kind, c: u32, lp: LPARAM) -> Option<Act> {
    if !matches!(c, 13 | 32) || !nativebar_ui::focus::first_key_press(lp) { return None; }
    selection(k).filter(|a| !matches!(a, Act::VolSlide | Act::BrightSlide))
}

/// Enter or Space, as WM_CHAR: a network that asks for its password would get the character of a WM_KEYDOWN.
pub(super) unsafe fn click(k: Kind, c: u32, lp: LPARAM) {
    let Some(over) = activation(k, c, lp) else { return };
    if let Some((rc, a)) = targets(k).into_iter().find(|t| t.1 == over) {
        if let Act::PinItem(i) = a { activate_pin_item(start_w(), i); return; }
        run_act(a, rc, (rc.left + rc.right) / 2);
    }
}

/// Around what the keyboard is on.
pub(super) unsafe fn ring(dc: HDC, k: Kind) {
    let Some(at) = KEYED.get().filter(|a| has(k) && OVER.get() == Some(*a)) else { return };
    let Some((rc, _)) = targets(k).into_iter().find(|t| t.1 == at) else { return };
    let round = if rc.right - rc.left <= sc(48) { rc.bottom - rc.top } else { sc(18) };
    let c = pal().text;
    draw::fill_outline_alpha(dc, draw::inset(rc, 1), 0, 0xFF00_0000 | (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF), sc(2) as f32, round);
}

#[test]
fn clicking_all_apps_cancels_power_confirmation_and_allows_typing() {
    power_prompt(Some(2));
    pointer_down(Kind::Start, Some(Act::PowerGo(2)));
    assert!(asks_power());
    pointer_down(Kind::Start, Some(Act::StartAll));
    assert!(app_search::available());
    assert_eq!(activation(Kind::Start, 13, 0), None);
}

#[test]
fn power_prompt_requires_explicit_navigation_before_confirmation() {
    let k = Kind::Start;
    for p in 0..=6 {
        power_prompt(Some(p));
        assert!(has(k));
        assert!(!app_search::available());
        assert_eq!(targets(k).len(), 2);
        assert_eq!(selection(k), Some(Act::PowerNo));
        for back in [false, true] {
            navigate(k, VK_TAB, back);
            assert_eq!(selection(k), Some(Act::PowerGo(p)));
            navigate(k, VK_TAB, back);
            assert_eq!(selection(k), Some(Act::PowerNo));
        }
        navigate(k, VK_LEFT, false);
        for c in [13, 32] {
            assert_eq!(activation(k, c, 1 << 30), None, "held key");
            assert_eq!(activation(k, c, 0), Some(Act::PowerGo(p)));
        }
        navigate(k, VK_RIGHT, false);
        assert_eq!(selection(k), Some(Act::PowerNo));
        clear();
        OVER.set(Some(Act::PowerGo(p)));
        assert_eq!(activation(k, 13, 0), Some(Act::PowerNo), "hover cannot arm Enter");
        power_prompt(None);
        assert_eq!(selection(k), None);
    }
}

#[test]
fn arrows_go_to_the_nearest_and_tab_to_everything() {
    let at = |l, t, w, h| RECT { left: l, top: t, right: l + w, bottom: t + h };
    // two rows of two tiles, the first with a button inside, and a wide slider under them
    let rs = [at(0, 0, 100, 80), at(66, 8, 30, 30), at(110, 0, 100, 80), at(0, 90, 100, 80), at(110, 90, 100, 80), at(0, 200, 210, 40)];
    let to = |i, vk| next(&rs, i, vk, false);
    assert_eq!([None, Some(0), Some(1), Some(5)].map(|i| to(i, VK_TAB)), [0, 1, 2, 0].map(Some));
    assert_eq!([None, Some(0), Some(2)].map(|i| next(&rs, i, VK_TAB, true)), [5, 5, 1].map(Some));
    assert_eq!([VK_RIGHT, VK_DOWN, VK_LEFT, VK_UP].map(|k| to(Some(0), k)), [Some(2), Some(3), None, None]); // over the button inside
    assert_eq!([VK_LEFT, VK_DOWN, VK_UP].map(|k| to(Some(4), k)), [Some(3), Some(5), Some(2)]);
    assert_eq!((to(Some(1), VK_RIGHT), to(Some(5), VK_DOWN), to(None, VK_UP)), (Some(2), None, Some(5)));
    assert_eq!(next(&[], None, VK_TAB, false), None);
}
