//! HWND ownership and display state for the current BTNS projection. Only a structural
//! rebuild replaces the projection. Ownership checks use only non-dispatching queries.
use super::*;

thread_local! {
    static MODEL: RefCell<WindowModel> = RefCell::new(WindowModel::default());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    pub index: usize,
    pub mon: isize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Window {
    target: Target,
    member: usize,
    pid: u32,
    iconic: bool,
}

#[derive(Default)]
struct WindowModel {
    windows: HashMap<HWND, Window>,
    foreground: HWND,
    split: bool,
    revision: u64,
}

pub(super) struct Sample {
    pub w: HWND,
    pub pid: u32,
    pub mon: isize,
    pub iconic: bool,
    pub title: Option<String>,
}

impl WindowModel {
    fn rebuild(&mut self, old: &[Btn], next: &[Btn], split: bool, fg: HWND, read: impl Fn(HWND) -> (u32, bool)) {
        let mut windows = HashMap::with_capacity(self.windows.len());
        for (index, b) in next.iter().enumerate() {
            for (member, &w) in b.wins.iter().enumerate() {
                let (pid, iconic) = read(w);
                windows.insert(w, Window { target: Target { index, mon: b.mon }, member, pid, iconic });
            }
        }
        let foreground = if windows.contains_key(&fg) { fg } else { null_mut() };
        if self.split != split || self.foreground != foreground || self.windows != windows
            || old.len() != next.len() || old.iter().zip(next).any(|(a, b)| {
                (a.pin, &a.title, a.mon) != (b.pin, &b.title, b.mon)
            })
        {
            self.revision = self.revision.wrapping_add(1);
        }
        self.windows = windows;
        self.foreground = foreground;
        self.split = split;
    }

    fn target(&self, w: HWND) -> Option<Target> {
        self.windows.get(&w).map(|entry| entry.target)
    }

    fn valid(&self, buttons: &[Btn], s: &Sample) -> bool {
        let Some(entry) = self.windows.get(&s.w) else { return false };
        let Some(b) = buttons.get(entry.target.index) else { return false };
        s.pid != 0 && s.pid == entry.pid && s.mon == entry.target.mon && b.mon == s.mon
            && b.wins.get(entry.member) == Some(&s.w)
            && self.split == s.title.is_some() && (!self.split || b.wins.len() == 1)
    }

    // All samples are checked before the first write. A failed batch must leave the old
    // projection intact so rebuild can detect every difference, even a changed title.
    fn apply(&mut self, buttons: &mut [Btn], updates: Vec<Sample>, focus: Option<HWND>) -> Option<Vec<Target>> {
        if !updates.iter().all(|s| self.valid(buttons, s)) { return None; }
        if let Some(w) = focus.filter(|w| !w.is_null()) {
            if !updates.iter().any(|s| s.w == w) { return None; }
            let entry = self.windows.get(&w)?;
            let b = &buttons[entry.target.index];
            if b.pin.is_some() && entry.member != 0 && !b.wins[..entry.member].iter().enumerate().all(|(i, member)| {
                self.windows.get(member).is_some_and(|m| m.target == entry.target && m.member == i)
            }) { return None; }
        }
        let mut dirty = Vec::new();
        if let Some(w) = focus.filter(|&w| w != self.foreground) {
            let old = self.target(self.foreground);
            let new = self.target(w);
            if old != new { dirty.extend(old); }
            dirty.extend(new);
            self.foreground = w;
        }
        for s in updates {
            let entry = self.windows.get_mut(&s.w)?;
            let target = entry.target;
            let b = &mut buttons[target.index];
            let mut changed = entry.iconic != s.iconic;
            entry.iconic = s.iconic;
            if let Some(title) = s.title {
                if b.title != title {
                    b.title = title;
                    changed = true;
                }
            } else if focus == Some(s.w) && b.pin.is_some() && entry.member != 0 {
                // Only the affected prefix of a pinned group follows z-order. The other
                // windows and the user's preview order never move.
                let prefix = &mut b.wins[..=entry.member];
                prefix.rotate_right(1);
                for (member, w) in prefix.iter().enumerate() {
                    self.windows.get_mut(w).unwrap().member = member;
                }
                changed = true;
            }
            if changed && dirty.last() != Some(&target) { dirty.push(target); }
        }
        Some(dirty)
    }
}

pub(super) fn replace(next: Vec<Btn>) {
    let fg = unsafe { GetForegroundWindow() };
    let split = uncombine();
    MODEL.with_borrow_mut(|model| BTNS.with_borrow(|old| {
        model.rebuild(old, &next, split, fg, |w| unsafe { (pid_of(w), IsIconic(w) != 0) });
    }));
    BTNS.set(next);
}

pub(crate) fn revision() -> u64 { MODEL.with_borrow(|m| m.revision) }

pub(crate) fn foreground() -> HWND { MODEL.with_borrow(|m| m.foreground) }

#[cfg(test)]
pub(crate) fn set_test_foreground(fg: HWND) {
    MODEL.with_borrow_mut(|m| m.foreground = fg);
}

pub(crate) fn target(w: HWND) -> Option<Target> { MODEL.with_borrow(|m| m.target(w)) }

pub(crate) fn minimized(b: &Btn) -> bool {
    MODEL.with_borrow(|m| b.wins.iter().all(|w| m.windows.get(w).is_some_and(|entry| entry.iconic)))
}

pub(super) fn apply(updates: Vec<Sample>, focus: Option<HWND>) -> Option<Vec<Target>> {
    MODEL.with_borrow_mut(|model| BTNS.with_borrow_mut(|b| model.apply(b, updates, focus)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn button(mon: isize, wins: &[usize]) -> Btn {
        Btn { pin: Some(1), wins: wins.iter().map(|&id| id as HWND).collect(), mon, title: String::new() }
    }

    fn sample(w: usize, mon: isize) -> Sample {
        Sample { w: w as HWND, pid: 1, mon, iconic: false, title: None }
    }

    #[test]
    fn focus_moves_between_monitors_and_reindexes_only_pinned_groups() {
        let mut b = [button(0, &[1, 2]), button(-7, &[3, 4, 5])];
        let mut model = WindowModel::default();
        model.rebuild(&[], &b, false, 1 as HWND, |_| (1, false));
        let first = Target { index: 0, mon: 0 };
        let second = Target { index: 1, mon: -7 };
        for (w, want) in [(5, vec![first, second]), (3, vec![second]), (3, vec![])] {
            assert_eq!(model.apply(&mut b, vec![sample(w, -7)], Some(w as HWND)), Some(want));
            for id in 3..=5 { assert!(model.valid(&b, &sample(id, -7))); }
        }
        assert_eq!(b[1].wins, [3 as HWND, 5 as HWND, 4 as HWND]);
        b[0].pin = None;
        assert_eq!(model.apply(&mut b, vec![sample(2, 0)], Some(2 as HWND)), Some(vec![second, first]));
        assert_eq!(b[0].wins, [1 as HWND, 2 as HWND]);
        assert_eq!(model.apply(&mut b, vec![], Some(null_mut())), Some(vec![first]));
    }

    #[test]
    fn title_batch_rejects_reused_moved_or_stale_handles_atomically() {
        let mut b = [button(0, &[1]), button(7, &[2])];
        let mut model = WindowModel::default();
        model.rebuild(&[], &b, true, null_mut(), |_| (1, false));
        let title = || Sample { title: Some("new".into()), ..sample(1, 0) };
        for bad in [Sample { pid: 2, ..title() }, Sample { mon: 7, ..title() },
                    Sample { w: 3 as HWND, ..title() }, sample(1, 0)] {
            assert!(model.apply(&mut b, vec![title(), bad], None).is_none());
            assert!(b[0].title.is_empty());
        }
        b.swap(0, 1);
        assert!(model.apply(&mut b, vec![title()], None).is_none());
        b.swap(0, 1);
        assert_eq!(model.apply(&mut b, vec![title()], None).unwrap().len(), 1);
        assert_eq!(model.apply(&mut b, vec![title()], None), Some(vec![]));
        let version = model.revision;
        model.rebuild(&b, &b, true, null_mut(), |_| (1, false));
        assert_eq!(model.revision, version);
        model.rebuild(&b, &b, true, null_mut(), |_| (1, true));
        assert_ne!(model.revision, version);
    }
}
