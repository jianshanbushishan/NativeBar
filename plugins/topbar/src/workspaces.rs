//! Session-local desktops when Explorer's virtual desktop service is absent.
//! Only minimize windows. A watchdog handoff (even a crash) leaves every app reachable.
use super::*;
use i18n::shortcuts::{self as shortcuts, Action};
use std::collections::HashMap;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsZoomed, ShowWindowAsync, SW_RESTORE, SW_SHOWMAXIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE,
};

pub(crate) const COMMAND: u32 = WM_APP + 191;
const LIMIT: usize = 9;
type Window = (HWND, u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Go(usize), Step(isize), Back, New, Close, Move(Window, usize),
}

const KEYS: [(Action, Change); 8] = [
    (Action::Desktop1, Change::Go(0)), (Action::Desktop2, Change::Go(1)),
    (Action::Desktop3, Change::Go(2)), (Action::DesktopPrev, Change::Back),
    (Action::DesktopNew, Change::New), (Action::DesktopClose, Change::Close),
    (Action::DesktopLeft, Change::Step(-1)), (Action::DesktopRight, Change::Step(1)),
];

pub(crate) fn shortcut(table: &shortcuts::Table, mods: u32, vk: u32) -> Option<usize> {
    if shortcuts::is_modifier_vk(vk) { return None; }
    KEYS.iter().position(|&(action, _)| {
        let key = table[action as usize];
        key.matches(mods, vk) && (key != action.default() ||
            !shortcuts::ALL.into_iter().any(|a| a.global() && a.default() != key && table[a as usize] == key))
    })
}

pub(crate) fn swipe(mods: u32, vk: u32, standalone: bool, remote: bool, probe: bool) -> Option<usize> {
    if !standalone || remote || probe || mods != shortcuts::MOD_CONTROL | shortcuts::MOD_WIN
        || !matches!(vk as u16, VK_LEFT | VK_RIGHT) { return None; }
    shortcut(&shortcuts::cached_table(), mods, vk)
}

pub(crate) unsafe fn dispatch(id: usize) {
    if let Some(&(_, change)) = KEYS.get(id) { apply(change); }
}

pub(crate) unsafe fn step(by: isize) { apply(Change::Step(by)); }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size { Normal, Maximized }

#[derive(Clone, Copy)]
struct Member {
    desk: usize,
    seen: bool,
    // None for windows already minimized by the user before switching.
    parked: Option<Size>,
    // ShowWindowAsync can still be queued on the receiving UI thread.
    pending_until: u64,
}

struct Desks {
    active: usize,
    previous: Option<usize>,
    count: usize,
    members: HashMap<Window, Member>,
}

impl Default for Desks {
    fn default() -> Self {
        Self { active: 0, previous: None, count: 1, members: HashMap::new() }
    }
}

type Snapshot = Vec<(Window, Option<Size>)>;

impl Desks {
    fn observe(&mut self, windows: &Snapshot, now: u64) {
        for &(key, size) in windows {
            let m = self.members.entry(key).or_insert(Member {
                desk: self.active, seen: false, parked: None, pending_until: 0,
            });
            m.seen = true;
            if m.desk == self.active {
                if size.is_some() || now >= m.pending_until {
                    m.parked = None;
                    m.pending_until = 0;
                }
            } else if size.is_none() {
                m.pending_until = 0;
            } else if now >= m.pending_until {
                // Alt+Tab, a single-instance app raising itself, or a rejected minimize.
                m.desk = self.active;
                m.parked = None;
                m.pending_until = 0;
            }
        }
        // Clear each mark as we sweep. No per-member scan of the window list,
        // extra hash set, or reliance on timestamps differing between refreshes.
        self.members.retain(|_, m| std::mem::take(&mut m.seen));
    }

    fn change(&mut self, change: Change) -> bool {
        let old = self.active;
        let target = match change {
            Change::Go(i) => i,
            Change::Step(by) => old.saturating_add_signed(by).min(self.count - 1),
            Change::Back => self.previous.unwrap_or(old),
            Change::New if self.count < LIMIT => {
                self.count += 1;
                self.count - 1
            }
            Change::Close if self.count > 1 => {
                self.count -= 1;
                self.active = old.saturating_sub(1);
                for m in self.members.values_mut() {
                    if m.desk == old { m.desk = self.active; }
                    else if m.desk > old { m.desk -= 1; }
                }
                self.previous = self.previous.map(|i| i - usize::from(i > old)).filter(|&i| i != self.active);
                return true;
            }
            Change::Move(key, dest) if dest <= self.count && dest < LIMIT && dest != old => {
                let Some(m) = self.members.get_mut(&key) else { return false };
                if m.desk != old { return false; }
                if dest == self.count { self.count += 1; }
                m.desk = dest;
                return true;
            }
            _ => return false,
        };
        if target == old || target >= self.count { return false; }
        self.previous = Some(old);
        self.active = target;
        true
    }

    // Plan under the borrow, issue Win32 calls outside it. A rapid A → B → A must
    // queue a restore behind a pending minimize even before IsIconic changes.
    fn plan(&mut self, change: Change, windows: &Snapshot, now: u64) -> Option<Snapshot> {
        self.observe(windows, now);
        let visible: Vec<_> = windows.iter().map(|(key, _)| self.members[key].desk == self.active).collect();
        if !self.change(change) { return None; }
        let mut requests = Vec::new();
        for (&(key, size), was_active) in windows.iter().zip(visible) {
            let m = self.members.get_mut(&key).unwrap();
            if m.desk != self.active && was_active {
                if let Some(size) = size.or(m.parked) {
                    m.parked = Some(size);
                    m.pending_until = now + 1000;
                    requests.push((key, None));
                }
            } else if m.desk == self.active && !was_active && let Some(restore) = m.parked {
                m.pending_until = now + 1000;
                requests.push((key, Some(restore)));
            }
        }
        Some(requests)
    }
}

thread_local! {
    static DESKS: RefCell<Desks> = RefCell::new(Desks::default());
}

fn snapshot(wins: &[HWND]) -> Snapshot {
    wins.iter().filter_map(|&w| unsafe {
        let pid = pid_of(w);
        let size = if IsIconic(w) != 0 { None }
            else if IsZoomed(w) != 0 { Some(Size::Maximized) }
            else { Some(Size::Normal) };
        (pid != 0).then_some(((w, pid), size))
    }).collect()
}

pub(crate) fn project(wins: &mut Vec<HWND>) {
    let all = snapshot(wins);
    DESKS.with_borrow_mut(|s| {
        s.observe(&all, unsafe { now_ms() });
        wins.clear();
        wins.extend(all.iter().filter(|(key, _)| s.members[key].desk == s.active).map(|((w, _), _)| *w));
    });
}

pub(crate) fn forget(w: HWND) {
    DESKS.with_borrow_mut(|s| s.members.retain(|&(hw, _), _| hw != w));
}

unsafe fn show((w, pid): Window, size: Option<Size>, focus: bool) {
    if pid_of(w) != pid || IsWindowVisible(w) == 0 { return; }
    let cmd = match size {
        None => SW_SHOWMINNOACTIVE,
        Some(Size::Maximized) => SW_SHOWMAXIMIZED,
        Some(Size::Normal) if focus => SW_RESTORE,
        Some(Size::Normal) => SW_SHOWNOACTIVATE,
    };
    if ShowWindowAsync(w, cmd) == 0 && size.is_none() { forget(w); }
}

pub(crate) unsafe fn release() {
    let desks = DESKS.take();
    for (key, m) in desks.members {
        if m.desk != desks.active && m.parked.is_some() && (IsIconic(key.0) != 0 || m.pending_until > now_ms()) {
            show(key, m.parked, false);
        }
    }
}

unsafe fn apply(change: Change) {
    let mut wins = Vec::<HWND>::new();
    if EnumWindows(Some(collect), &mut wins as *mut _ as LPARAM) == 0 { return; }
    let all = snapshot(&wins);
    let Some(requests) = DESKS.with_borrow_mut(|s| s.plan(change, &all, now_ms())) else { return };
    winrust_common::desktop::reset_workspace();
    for &(key, size) in requests.iter().filter(|(_, size)| size.is_none()) { show(key, size, false); }
    let mut restoring = requests.iter().rev().filter(|(_, size)| size.is_some()).peekable();
    while let Some(&(key, size)) = restoring.next() {
        show(key, size, restoring.peek().is_none());
    }
    let bar = BAR.load(Relaxed) as HWND;
    events::schedule_full(bar);
    popups::show_workspace_name(bar, active_name());
}

pub(crate) fn active_name() -> String {
    default_desktop_name(DESKS.with_borrow(|s| s.active))
}

pub(crate) unsafe fn menu(cx: i32, moving: Option<Window>) {
    let (active, count, totals) = DESKS.with_borrow(|s| {
        let mut totals = [0; LIMIT];
        for m in s.members.values() { totals[m.desk] += 1; }
        (s.active, s.count, totals)
    });
    let mut rows = Vec::new();
    let mut changes = Vec::new();
    for (i, n) in totals.iter().enumerate().take(count) {
        if i == active && moving.is_some() { continue; }
        rows.push(fly::MItem::new(format!("{}  ({n})", default_desktop_name(i))).on(i == active));
        changes.push(moving.map_or(Change::Go(i), |w| Change::Move(w, i)));
    }
    let hint = |a| i18n::shortcuts::cached(a).display();
    if count < LIMIT {
        let mut row = fly::MItem::new(t!("Новый рабочий стол", "New desktop", zh: "新建桌面")).sep();
        if moving.is_none() { row = row.hint(hint(Action::DesktopNew)); }
        rows.push(row);
        changes.push(moving.map_or(Change::New, |w| Change::Move(w, count)));
    }
    if count > 1 && moving.is_none() {
        rows.push(fly::MItem::new(t!("Закрыть этот рабочий стол", "Close this desktop", zh: "关闭此桌面")).hint(hint(Action::DesktopClose)));
        changes.push(Change::Close);
    }
    if moving.is_none() {
        rows.push(fly::MItem::new(tip_text(TASKVIEW)).sep());
    }
    let title = if moving.is_some() { t!("Переместить на", "Move to desktop", zh: "移动到桌面") }
        else { t!("Рабочие столы", "Desktops", zh: "桌面") };
    let head = (null_mut(), "\u{E7C4}", title.to_string(), active_name());
    fly::menu(cx, Some(head), rows, move |i| {
        if DESKS.with_borrow(|s| (s.active, s.count)) != (active, count) { return; }
        if let Some(&change) = changes.get(i) { apply(change); }
        else if moving.is_none() { task_picker(); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use Change::*;
    use Size::*;

    fn w(id: usize) -> Window { (id as HWND, 12) }

    #[test]
    fn switch_restores_only_our_own_minimizations_and_preserves_maximize() {
        let mut d = Desks::default();
        let first = vec![(w(1), Some(Maximized)), (w(2), None), (w(3), Some(Normal))];
        assert_eq!(d.plan(New, &first, 0).unwrap(), [(w(1), None), (w(3), None)]);
        let second = vec![(w(1), None), (w(2), None), (w(3), None), (w(4), Some(Normal))];
        assert_eq!(d.plan(Back, &second, 2).unwrap(),
            [(w(1), Some(Maximized)), (w(3), Some(Normal)), (w(4), None)]);
        assert_eq!(d.members[&w(4)].desk, 1);
        assert_eq!(d.active, 0);
        d.observe(&first, 4);
        assert!(!d.members.contains_key(&w(4)));
        assert!(d.members.values().all(|m| m.parked.is_none()));
    }

    #[test]
    fn successive_snapshots_prune_only_missing_members_even_in_the_same_tick() {
        let mut d = Desks::default();
        let mut all: Snapshot = (1..=512).map(|id| (w(id), None)).collect();
        d.observe(&all, 1);
        assert!(d.change(Move(w(2), 1)));
        all.reverse();
        all.retain(|&((hwnd, _), _)| (hwnd as usize).is_multiple_of(2));
        d.observe(&all, 1);
        assert_eq!(d.members.len(), 256);
        assert_eq!(d.members[&w(2)].desk, 1);
        assert!(!d.members.contains_key(&w(1)));
        d.observe(&Vec::new(), 1);
        assert!(d.members.is_empty());
    }

    #[test]
    fn rapid_reverse_queues_restore_after_minimize_and_can_reverse_again() {
        let mut d = Desks::default();
        let first = vec![(w(1), Some(Normal))];
        assert_eq!(d.plan(New, &first, 0).unwrap(), [(w(1), None)]);
        assert_eq!(d.plan(Back, &first, 1).unwrap(), first);
        assert_eq!(d.plan(Back, &vec![(w(1), None)], 2).unwrap(), [(w(1), None)]);
        d.observe(&first, 1500);
        assert_eq!(d.members[&w(1)].desk, d.active);
    }

    #[test]
    fn external_restore_and_recycled_handles_join_current_workspace() {
        let mut d = Desks::default();
        d.plan(New, &vec![(w(1), Some(Normal)), (w(2), None)], 0);
        d.observe(&vec![(w(1), None), (w(2), None)], 1);
        let recycled = (w(2).0, 101);
        let current = vec![(w(1), Some(Normal)), (recycled, None)];
        d.observe(&current, 5);
        assert_eq!(d.members[&w(1)].desk, 1);
        assert_eq!(d.members[&recycled].desk, 1);
        assert!(!d.members.contains_key(&w(2)));
        assert!(!d.change(Move(w(2), 2)));
        assert_eq!(d.count, 2);
    }

    #[test]
    fn moving_one_window_and_closing_first_desktop_never_closes_apps() {
        let mut d = Desks::default();
        let first = vec![(w(1), Some(Maximized)), (w(2), Some(Normal))];
        assert_eq!(d.plan(Move(w(1), 1), &first, 0).unwrap(), [(w(1), None)]);
        assert_eq!(d.active, 0);
        let current = vec![(w(1), None), (w(2), Some(Normal))];
        assert_eq!(d.plan(Close, &current, 5).unwrap(), [(w(1), Some(Maximized))]);
        assert_eq!((d.active, d.count), (0, 1));
        assert!(d.members.values().all(|m| m.desk == 0));
        assert!(!d.change(Close));
    }

    #[test]
    fn closing_middle_desktop_merges_left_and_renumbers_the_right() {
        let mut d = Desks::default();
        let all = vec![(w(1), None), (w(2), None), (w(3), None)];
        d.observe(&all, 0);
        assert!(d.change(Move(w(2), 1)));
        assert!(d.change(Move(w(3), 2)));
        assert!(d.change(Go(2)));
        assert!(d.change(Step(-1)));
        assert!(d.change(Close));
        assert_eq!(d.members[&w(2)].desk, 0);
        assert_eq!(d.members[&w(3)].desk, 1);
        assert!(d.change(Back));
        assert_eq!(d.active, 1);
        assert!(!d.change(Step(1)));
        while d.change(New) {}
        assert_eq!(d.count, LIMIT);
        assert!(!d.change(Go(LIMIT)));
    }

    #[test]
    fn desktop_keys_respect_disabled_remapped_and_preexisting_global_shortcuts() {
        let mut table = shortcuts::ALL.map(|a| a.default());
        let mods = shortcuts::MOD_CONTROL | shortcuts::MOD_WIN;
        let key = b'D' as u32;
        assert_eq!(KEYS[shortcut(&table, mods, key).unwrap()].1, New);
        table[Action::ShellOpenSettings as usize] = Action::DesktopNew.default();
        assert_eq!(shortcut(&table, mods, key), None);
        table[Action::DesktopNew as usize] = shortcuts::NONE;
        assert_eq!(shortcut(&table, mods, key), None);
        table[Action::DesktopNew as usize] = shortcuts::Shortcut::new(mods, b'J' as u32);
        assert_eq!(KEYS[shortcut(&table, mods, b'J' as u32).unwrap()].1, New);
        for (standalone, remote, probe) in [(false, false, false), (true, true, false), (true, false, true)] {
            assert_eq!(swipe(mods, VK_LEFT as u32, standalone, remote, probe), None);
        }
    }
}
