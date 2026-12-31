//! Standalone desktops when Explorer's virtual desktop service is absent.
//! Only minimize windows. A watchdog handoff (even a crash) leaves every app reachable.
use super::*;
use i18n::shortcuts::{self as shortcuts, Action};
use std::{collections::HashMap, sync::Arc};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsZoomed, ShowWindowAsync, SW_RESTORE, SW_SHOWMAXIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE,
};

mod store;
use store::{Desk, Layout, Job, Lookup, Reply};

pub(crate) const COMMAND: u32 = WM_APP + 191;
pub(crate) const READY: u32 = WM_APP + 195;
pub(crate) const LIMIT: usize = 9;
const TRANSITION_MS: u64 = 1000;
type Window = (HWND, u32);

pub(crate) struct Overview {
    pub generation: u64,
    pub active: usize,
    pub names: Vec<String>,
    pub colors: Vec<usize>,
    // Z order, with each all-desktops window represented once.
    pub windows: Vec<(Window, usize, bool, bool)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Go(usize), Step(isize), Back, New, Close, Move(Window, usize),
    All(Window), Assign(Window), Unassign(Window), Rename(String), Color(usize), Reorder(usize),
}

const KEYS: [(Action, Edit); 8] = [
    (Action::Desktop1, Edit::Go(0)), (Action::Desktop2, Edit::Go(1)),
    (Action::Desktop3, Edit::Go(2)), (Action::DesktopPrev, Edit::Back),
    (Action::DesktopNew, Edit::New), (Action::DesktopClose, Edit::Close),
    (Action::DesktopLeft, Edit::Step(-1)), (Action::DesktopRight, Edit::Step(1)),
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
    if CLOSING.load(Relaxed) || bar_proc::stopping() { return; }
    if let Some((_, edit)) = KEYS.get(id) { perform(edit.clone()); }
}

pub(crate) unsafe fn step(by: isize) { perform(Edit::Step(by)); }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Size { Normal, Maximized }

#[derive(Default)]
struct Member {
    desk: usize,
    all: bool,
    seen: bool,
    generation: u64,
    // A resolved empty key is an inaccessible process, not a reason to spin.
    exe: Option<Arc<str>>,
    pending_assignment: Option<usize>,
    placed: bool,
    // None for windows already minimized by the user before switching.
    parked: Option<Size>,
    pending_until: u64,
    // On a fast reversal the old state can already look like the requested
    // state, while both opposite ShowWindowAsync calls are still queued.
    reversing: bool,
}

impl Member {
    fn visible(&self, active: usize) -> bool { self.all || self.desk == active }
}

#[derive(Default)]
struct Desks {
    active: usize,
    previous: Option<usize>,
    layout: Layout,
    last: [Option<Window>; LIMIT],
    members: HashMap<Window, Member>,
    owners: HashMap<HWND, u32>,
    order: Vec<Window>,
    lookup_from: Option<usize>,
    verify_at: Option<u64>,
    generation: u64,
    dirty: bool,
    notice: Option<String>,
}

type Snapshot = Vec<(Window, Option<Size>)>;

#[derive(Default)]
struct Plan {
    requests: Snapshot,
    focus: Option<Window>,
    switched: bool,
    projection_changed: bool,
}

impl Desks {
    fn verification_due(&self, now: u64) -> bool {
        self.verify_at.is_some_and(|at| now >= at)
    }

    fn name(&self, i: usize) -> String {
        let name = &self.layout.desks[i].name;
        if name.is_empty() { default_desktop_name(i) } else { name.clone() }
    }

    fn overview(&self) -> Overview {
        Overview {
            generation: self.generation,
            active: self.active,
            names: (0..self.layout.desks.len()).map(|i| self.name(i)).collect(),
            colors: self.layout.desks.iter().map(|d| d.color).collect(),
            windows: self.order.iter().filter_map(|&key| {
                let m = self.members.get(&key)?;
                let rule = m.exe.as_deref().is_some_and(|exe| self.layout.rules.contains_key(exe));
                Some((key, m.desk, m.all, rule))
            }).collect(),
        }
    }

    fn remember(&mut self, key: Window) {
        if self.members.get(&key).is_some_and(|m| m.visible(self.active)) {
            self.last[self.active] = Some(key);
        }
    }

    fn inactive_owner(&self, w: HWND) -> Option<u32> {
        let &pid = self.owners.get(&w)?;
        (!self.members.get(&(w, pid))?.visible(self.active)).then_some(pid)
    }

    // Native menus and drag loops dispatch events. A window first observed
    // after the menu opened cannot be the one whose card the user picked,
    // even if the process has already reused its HWND.
    fn visible_at(&self, key: Window, generation: u64) -> bool {
        self.members.get(&key).is_some_and(|m| m.generation <= generation && m.visible(self.active))
    }

    fn forget(&mut self, w: HWND) {
        let Some(pid) = self.owners.remove(&w) else { return };
        self.members.remove(&(w, pid));
        // Keep order stable until the next snapshot. Both consumers skip
        // removed keys, so a close never has to restart a lookup batch.
        for last in &mut self.last {
            if last.is_some_and(|(hw, _)| hw == w) { *last = None; }
        }
    }

    // A real activation of a parked window follows it to its home desk. Ignore
    // foreground transitions while our asynchronous minimize is still pending.
    fn observe(&mut self, windows: &Snapshot, now: u64, front: Window) -> Option<usize> {
        let mut follow = None;
        self.order.clear();
        self.owners.clear();
        self.lookup_from = None;
        self.verify_at = None;
        let has_rules = !self.layout.rules.is_empty();
        for &(key, size) in windows {
            self.owners.insert(key.0, key.1);
            self.order.push(key);
            let m = self.members.entry(key).or_insert_with(|| {
                self.generation += 1;
                Member { desk: self.active, generation: self.generation, ..Default::default() }
            });
            m.seen = true;
            if self.lookup_from.is_none() && m.exe.is_none() && (has_rules || m.pending_assignment.is_some()) {
                self.lookup_from = Some(self.order.len() - 1);
            }
            let visible = m.visible(self.active);
            if visible != size.is_some() || now >= m.pending_until { m.reversing = false; }
            if visible {
                if (size.is_some() && !m.reversing) || now >= m.pending_until {
                    m.parked = None;
                    m.pending_until = 0;
                }
                if key == front && size.is_some() { self.last[self.active] = Some(key); }
            } else if size.is_none() {
                if !m.reversing { m.pending_until = 0; }
            } else if now >= m.pending_until {
                // Only follow a genuine restore. A window that never
                // acknowledged the minimize must not undo a desktop switch.
                if key == front && m.pending_until == 0 {
                    follow = Some(m.desk);
                } else {
                    // A rejected minimize or background restore stays accessible.
                    // Don't reapply a launch rule on each enumeration.
                    m.desk = self.active;
                }
                m.parked = None;
                m.pending_until = 0;
            }
            // A successful ShowWindowAsync only confirms delivery. If no
            // transition event follows, the next status sweep must recheck it.
            if m.pending_until > now {
                self.verify_at = Some(self.verify_at.unwrap_or(u64::MAX).min(m.pending_until));
            }
        }
        self.members.retain(|_, m| std::mem::take(&mut m.seen));
        for last in &mut self.last {
            if last.is_some_and(|key| !self.members.contains_key(&key)) { *last = None; }
        }
        follow
    }

    // Keep the index mapping identical for window ownership, launch rules,
    // queued assignments and the 'previous desktop' shortcut.
    fn remap(&mut self, map: impl Fn(usize) -> usize) {
        self.active = map(self.active);
        self.previous = self.previous.map(&map).filter(|&i| i != self.active);
        for m in self.members.values_mut() {
            m.desk = map(m.desk);
            m.pending_assignment = m.pending_assignment.map(&map);
        }
        for desk in self.layout.rules.values_mut() { *desk = map(*desk); }
        self.dirty = true;
    }

    fn assign(&mut self, exe: &str, desk: usize) {
        let text = if exe.is_empty() {
            t!("App unavailable", "无法识别应用")
        } else if self.layout.rules.contains_key(exe) {
            // A lookup may have been in flight when the user chose Assign.
            // Do not turn a stale menu label into a removal or reassignment.
            t!("This app already has a rule", "此应用已有分配规则")
        } else if self.layout.rules.len() >= store::RULES {
            t!("App rule limit reached", "应用规则已达上限")
        } else {
            if self.layout.rules.is_empty() {
                // The first rule must not gather existing windows onto this
                // desk. Do this once, not on every refresh without rules.
                for m in self.members.values_mut() { m.placed = true; }
                self.lookup_from = Some(0);
            }
            self.layout.rules.insert(exe.to_owned(), desk);
            self.dirty = true;
            self.notice = Some(tf!("App assigned to {}", "应用已分配到{}", self.name(desk)));
            return;
        };
        self.notice = Some(text.to_string());
    }

    fn change(&mut self, edit: Edit) -> bool {
        let old = self.active;
        let count = self.layout.desks.len();
        let target = match edit {
            Edit::Go(i) => i,
            Edit::Step(by) => old.saturating_add_signed(by).min(count - 1),
            Edit::Back => self.previous.unwrap_or(old),
            Edit::New if count < LIMIT => {
                self.layout.desks.push(Desk::new(count));
                self.dirty = true;
                count
            }
            Edit::Close if count > 1 => {
                self.layout.desks.remove(old);
                self.last[old..].rotate_left(1);
                self.last[LIMIT - 1] = None;
                self.remap(|i| if i >= old { i.saturating_sub(1) } else { i });
                return true;
            }
            Edit::Reorder(to) if to < count && to != old => {
                let moved = self.layout.desks.remove(old);
                self.layout.desks.insert(to, moved);
                if old < to { self.last[old..=to].rotate_left(1); }
                else { self.last[to..=old].rotate_right(1); }
                self.remap(|i| if i == old { to } else if i > old && i <= to { i - 1 }
                    else if i < old && i >= to { i + 1 } else { i });
                return true;
            }
            Edit::Rename(name) => {
                let name = store::name(&name);
                if self.layout.desks[old].name == name { return false; }
                self.layout.desks[old].name = name;
                self.dirty = true;
                return true;
            }
            Edit::Color(color) if color < store::COLORS => {
                if self.layout.desks[old].color == color { return false; }
                self.layout.desks[old].color = color;
                self.dirty = true;
                return true;
            }
            Edit::Move(key, dest) if dest <= count && dest < LIMIT => {
                let Some(m) = self.members.get_mut(&key) else { return false };
                if m.desk == dest && !m.all { return false; }
                if dest == count {
                    self.layout.desks.push(Desk::new(count));
                    self.dirty = true;
                }
                m.desk = dest;
                m.all = false;
                m.placed = true;
                return true;
            }
            Edit::All(key) => {
                let Some(m) = self.members.get_mut(&key) else { return false };
                m.all = !m.all;
                m.desk = old;
                m.placed = true;
                self.notice = Some(if m.all { t!("On all desktops", "已在所有桌面显示") }
                    else { t!("Only on this desktop", "仅在此桌面显示") }.to_string());
                return true;
            }
            Edit::Unassign(key) => {
                let Some(exe) = self.members.get(&key).and_then(|m| m.exe.as_deref()) else { return false };
                if self.layout.rules.remove(exe).is_none() { return false; }
                self.dirty = true;
                self.notice = Some(t!("App rule removed", "已移除应用规则").into());
                return true;
            }
            Edit::Assign(key) => {
                let Some(m) = self.members.get_mut(&key) else { return false };
                m.placed = true;
                if let Some(exe) = m.exe.clone().filter(|s| !s.is_empty()) {
                    self.assign(&exe, old);
                } else {
                    m.exe = None;
                    m.pending_assignment = Some(old);
                    self.lookup_from = Some(0);
                }
                return true;
            }
            _ => return false,
        };
        if target == old || target >= self.layout.desks.len() { return false; }
        self.previous = Some(old);
        self.active = target;
        true
    }

    fn lookups(&mut self) -> Vec<Lookup> {
        let Some(start) = self.lookup_from.take() else { return Vec::new() };
        let mut batch = Vec::new();
        for (i, &(hwnd, pid)) in self.order.iter().enumerate().skip(start) {
            let Some(m) = self.members.get(&(hwnd, pid)) else { continue };
            if m.exe.is_some() || (self.layout.rules.is_empty() && m.pending_assignment.is_none()) { continue; }
            if batch.len() == store::BATCH {
                self.lookup_from = Some(i);
                break;
            }
            batch.push(Lookup { hwnd: hwnd as usize, pid, generation: m.generation });
        }
        batch
    }

    // A batch of cached names, misses or same-desk matches needs no desktop
    // enumeration. Only actual moves need a fresh minimize/restore snapshot.
    fn needs_placement(&self, results: &[(Lookup, Arc<str>)]) -> bool {
        results.iter().any(|(id, exe)| {
            let Some(&target) = self.layout.rules.get(exe.as_ref()) else { return false };
            self.members.get(&(id.hwnd as HWND, id.pid)).is_some_and(|m|
                m.generation == id.generation && !m.placed && target != m.desk)
        })
    }

    fn resolved(&mut self, results: Vec<(Lookup, Arc<str>)>, front: Window) -> bool {
        let mut follow = None;
        let mut assignments = Vec::new();
        for (id, exe) in results {
            let key = (id.hwnd as HWND, id.pid);
            let Some(m) = self.members.get_mut(&key) else { continue };
            if m.generation != id.generation { continue; }
            m.exe = Some(exe.clone());
            if let Some(desk) = m.pending_assignment.take() {
                assignments.push((exe, desk));
            } else if !m.placed {
                m.placed = true;
                if let Some(&target) = self.layout.rules.get(exe.as_ref()) && target != m.desk {
                    m.desk = target;
                    if key == front && m.parked.is_none() { follow = Some(target); }
                }
            }
        }
        // Newly requested rules must not change placement halfway through
        // a previously issued batch, regardless of the windows' Z order.
        for (exe, desk) in assignments { self.assign(&exe, desk); }
        if let Some(i) = follow {
            self.change(Edit::Go(i));
            self.remember(front);
        }
        true
    }

    // A rapid A → B → A must queue a restore behind a pending minimize even
    // before IsIconic changes. A window minimized by the user has no such debt.
    fn plan(&mut self, windows: &Snapshot, now: u64, change: impl FnOnce(&mut Self) -> bool) -> Option<Plan> {
        let old = self.active;
        let count = self.layout.desks.len();
        let visible: Vec<_> = windows.iter().map(|(key, _)| self.members[key].visible(old)).collect();
        if !change(self) { return None; }
        let switched = old != self.active || self.layout.desks.len() < count;
        let mut plan = Plan { switched, ..Default::default() };
        let mut fallback = None;
        for (&(key, size), was_active) in windows.iter().zip(visible) {
            let m = self.members.get_mut(&key).unwrap();
            plan.projection_changed |= m.visible(self.active) != was_active;
            if !m.visible(self.active) && was_active {
                if let Some(size) = m.parked.or(size) {
                    m.reversing = m.parked.is_some() && m.pending_until > now;
                    m.parked = Some(size);
                    m.pending_until = now + TRANSITION_MS;
                    plan.requests.push((key, None));
                }
            } else if m.visible(self.active) {
                if !was_active && let Some(restore) = m.parked {
                    m.reversing = size.is_some();
                    m.pending_until = now + TRANSITION_MS;
                    plan.requests.push((key, Some(restore)));
                    fallback.get_or_insert(key);
                }
                if self.last[self.active] == Some(key) && (m.parked.is_some() || size.is_some()) {
                    plan.focus = Some(key);
                }
            }
        }
        plan.focus = if plan.switched { plan.focus.or(fallback) } else { fallback };
        if !plan.requests.is_empty() {
            self.verify_at = Some(self.verify_at.unwrap_or(u64::MAX).min(now + TRANSITION_MS));
        }
        Some(plan)
    }
}

// At most one worker and one coalesced dirty layout. A queued assignment keeps
// its original destination across a switch, reorder or merge during lookup.
#[derive(Default)]
struct Runtime {
    desks: Desks,
    loaded: bool,
    writable: bool,
    worker: Option<std::sync::mpsc::Receiver<Reply>>,
    saving: bool,
    deferred: Vec<Edit>,
}

impl Runtime {
    fn failed(&mut self) {
        self.loaded = true;
        self.saving = false;
        self.deferred.clear();
        self.desks.lookup_from = Some(0);
        for m in self.desks.members.values_mut() { m.pending_assignment = None; }
        self.desks.notice = Some(t!("Desktop worker unavailable", "桌面后台任务不可用").to_string());
    }

    fn take_reply(&mut self) -> Option<Reply> {
        use std::sync::mpsc::TryRecvError;
        let result = match self.worker.as_ref()?.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Reply::Disconnected,
        };
        self.worker = None;
        Some(result)
    }

    fn next(&mut self) {
        let bar = BAR.load(Relaxed);
        if self.worker.is_some() || bar == 0 { return; }
        let d = &mut self.desks;
        if self.loaded && !self.writable && d.dirty {
            d.dirty = false;
            d.notice = Some(t!("Desktop settings are read-only", "桌面设置为只读").to_string());
        }
        let job = if !self.loaded {
            Job::Load
        } else if std::mem::take(&mut d.dirty) {
            self.saving = true;
            Job::Save(d.layout.clone())
        } else {
            let batch = d.lookups();
            if batch.is_empty() { return; }
            Job::Resolve(batch)
        };
        self.worker = job.start(bar);
        if self.worker.is_none() { self.failed(); }
    }

    fn flushed(&self) -> bool {
        !self.saving && !self.desks.dirty && self.deferred.is_empty()
            && self.desks.members.values().all(|m| m.pending_assignment.is_none())
    }
}

thread_local! {
    static STATE: RefCell<Runtime> = RefCell::new(Runtime::default());
}

pub(crate) fn start() { STATE.with_borrow_mut(Runtime::next); }
pub(crate) fn verification_due(now: u64) -> bool {
    STATE.with_borrow(|r| r.desks.verification_due(now))
}

pub(crate) unsafe fn flush_ready(hwnd: HWND) -> bool {
    // The queue may have been full when the worker posted READY. Drain a
    // completed reply during the existing shutdown handshake, without waiting.
    if !STATE.with_borrow(Runtime::flushed) { ready(hwnd); }
    STATE.with_borrow(Runtime::flushed)
}
pub(crate) fn active_index() -> usize { STATE.with_borrow(|r| r.desks.active) }
pub(crate) fn active_name() -> String { STATE.with_borrow(|r| r.desks.name(r.desks.active)) }
pub(crate) fn overview() -> Overview { STATE.with_borrow(|r| r.desks.overview()) }

pub(crate) fn visible(key: Window) -> bool {
    visible_at(key, u64::MAX)
}

pub(crate) fn generation() -> u64 { STATE.with_borrow(|r| r.desks.generation) }
pub(crate) fn visible_at(key: Window, generation: u64) -> bool {
    STATE.with_borrow(|r| r.desks.visible_at(key, generation))
}

pub(crate) fn foreground(w: HWND, pid: u32) {
    STATE.with_borrow_mut(|r| r.desks.remember((w, pid)));
}

pub(crate) fn forget(w: HWND) {
    STATE.with_borrow_mut(|r| r.desks.forget(w));
}

pub(crate) unsafe fn inactive_minimized(w: HWND) -> bool {
    STATE.with_borrow(|r| r.desks.inactive_owner(w))
        .is_some_and(|pid| pid_of(w) == pid && IsIconic(w) != 0)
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

unsafe fn current() -> Option<Snapshot> {
    let mut wins = Vec::<HWND>::new();
    (EnumWindows(Some(collect), &mut wins as *mut _ as LPARAM) != 0).then(|| snapshot(&wins))
}

unsafe fn front_window() -> Window {
    let w = GetForegroundWindow();
    (w, pid_of(w))
}

pub(crate) fn project(wins: &mut Vec<HWND>) {
    let all = snapshot(wins);
    let (now, front) = unsafe { (now_ms(), front_window()) };
    let switch = STATE.with_borrow_mut(|r| {
        let d = &mut r.desks;
        let follow = d.observe(&all, now, front);
        let switch = follow.and_then(|target| d.plan(&all, now, |s| {
            let changed = s.change(Edit::Go(target));
            s.remember(front);
            changed
        }));
        wins.clear();
        wins.extend(all.iter().filter(|(key, _)| d.members[key].visible(d.active)).map(|((w, _), _)| *w));
        r.next();
        switch
    });
    if let Some(plan) = switch { unsafe { apply(plan, false); } }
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
    let desks = STATE.take().desks;
    for (key, m) in desks.members {
        if !m.visible(desks.active) && m.parked.is_some() && (IsIconic(key.0) != 0 || m.pending_until > now_ms()) {
            show(key, m.parked, false);
        }
    }
}

unsafe fn apply(plan: Plan, refresh: bool) {
    if plan.switched { window_picker::close(); }
    if plan.switched || !plan.requests.is_empty() { nativebar_common::desktop::reset_workspace(); }
    for &(key, size) in plan.requests.iter().filter(|(_, size)| size.is_none()) {
        show(key, size, false);
    }
    // Queue the remembered foreground last. Never raise a user-minimized window.
    for &(key, size) in plan.requests.iter().rev().filter(|(_, size)| size.is_some()) {
        if Some(key) != plan.focus { show(key, size, false); }
    }
    if let Some(key) = plan.focus {
        if let Some(&(_, size)) = plan.requests.iter().find(|&&(w, size)| w == key && size.is_some()) {
            show(key, size, true);
        } else if pid_of(key.0) == key.1 && IsIconic(key.0) == 0 && IsWindowVisible(key.0) != 0 {
            SetForegroundWindow(key.0);
        }
    }
    let bar = BAR.load(Relaxed) as HWND;
    if refresh { events::schedule_full(bar); }
    if plan.switched {
        InvalidateRect(bar, null(), 0);
        second::invalidate();
    }
    let notice = STATE.with_borrow_mut(|r| r.desks.notice.take());
    if let Some(text) = notice.or_else(|| plan.switched.then(active_name)) {
        popups::show_workspace_name(bar, text);
    }
}

pub(crate) unsafe fn perform(edit: Edit) {
    if !STATE.with_borrow(|r| r.loaded) {
        STATE.with_borrow_mut(|r| {
            if r.deferred.len() < 32 { r.deferred.push(edit); }
            r.next();
        });
        return;
    }
    // Metadata edits need no fresh window list, DWM probes or taskbar rebuild.
    if matches!(edit, Edit::Rename(_) | Edit::Color(_) | Edit::Reorder(_)
        | Edit::Assign(_) | Edit::Unassign(_)) {
        if let Edit::Assign((w, pid)) | Edit::Unassign((w, pid)) = edit
            && (pid_of(w) != pid || IsWindowVisible(w) == 0) { return; }
        let switched = matches!(edit, Edit::Reorder(_));
        let changed = STATE.with_borrow_mut(|r| {
            if !r.desks.change(edit) { return false; }
            r.next();
            true
        });
        if changed { apply(Plan { switched, ..Default::default() }, false); }
        return;
    }
    let Some(windows) = current() else { return };
    let (now, front) = (now_ms(), front_window());
    let plan = STATE.with_borrow_mut(|r| {
        let d = &mut r.desks;
        d.observe(&windows, now, front);
        let plan = d.plan(&windows, now, |s| s.change(edit))?;
        r.next();
        Some(plan)
    });
    if let Some(plan) = plan { apply(plan, true); }
}

pub(crate) unsafe fn ready(hwnd: HWND) {
    let Some(mut reply) = STATE.with_borrow_mut(Runtime::take_reply) else { return };
    let placement = if let Reply::Resolved(results) = &mut reply {
        if STATE.with_borrow(|r| r.desks.needs_placement(results)) {
            Some((current(), now_ms(), front_window()))
        } else {
            // Never persist a rule from an assignment whose window has since
            // closed or changed owner, even when no full enumeration is needed.
            for (id, exe) in results {
                let w = id.hwnd as HWND;
                if !exe.is_empty() && (pid_of(w) != id.pid || IsWindowVisible(w) == 0) {
                    *exe = Arc::default();
                }
            }
            None
        }
    } else { None };
    let (plan, deferred) = STATE.with_borrow_mut(|r| {
        let d = &mut r.desks;
        let mut plan = Plan::default();
        match reply {
            Reply::Loaded(layout) => {
                r.loaded = true;
                r.writable = layout.is_some();
                if let Some(layout) = layout {
                    if !layout.rules.is_empty() { d.lookup_from = Some(0); }
                    d.layout = layout;
                }
                else { d.notice = Some(t!("Cannot read desktop settings", "无法读取桌面设置").to_string()); }
            }
            Reply::Saved(ok) => {
                r.saving = false;
                if !ok { d.notice = Some(t!("Cannot save desktop settings", "无法保存桌面设置").to_string()); }
            }
            Reply::Resolved(results) => {
                if let Some((Some(all), now, front)) = placement {
                    let follow = d.observe(&all, now, front);
                    plan = d.plan(&all, now, |s| {
                        s.resolved(results, front);
                        if let Some(target) = follow {
                            s.change(Edit::Go(target));
                            s.remember(front);
                        }
                        true
                    }).unwrap_or_default();
                } else if placement.is_none() {
                    d.resolved(results, (null_mut(), 0));
                } else {
                    // Enumeration failure isn't an empty workspace. Retain existing
                    // membership and retry discovery on a subsequent real refresh.
                    for m in d.members.values_mut() { m.pending_assignment = None; }
                    d.notice = Some(t!("Cannot refresh windows", "无法刷新窗口").to_string());
                    if d.dirty { r.next(); }
                    return (plan, Vec::new());
                }
            }
            Reply::Disconnected => {
                r.failed();
                if r.desks.dirty { r.next(); }
                return (plan, Vec::new());
            }
        }
        r.next();
        (plan, std::mem::take(&mut r.deferred))
    });
    if plan.projection_changed || plan.switched { events::schedule_full(hwnd); }
    apply(plan, false);
    for edit in deferred { perform(edit); }
}

pub(crate) unsafe fn menu(cx: i32, moving: Option<Window>) {
    let view = overview();
    let (active, count) = (view.active, view.names.len());
    let mut totals = [0; LIMIT];
    for (_, desk, all, _) in view.windows {
        if all { totals.iter_mut().for_each(|n| *n += 1); }
        else { totals[desk] += 1; }
    }
    let mut rows = Vec::new();
    let mut changes = Vec::new();
    for (i, n) in totals.iter().enumerate().take(count) {
        if i == active && moving.is_some() { continue; }
        rows.push(fly::MItem::new(format!("{}  ({n})", view.names[i])).on(i == active));
        changes.push(moving.map_or(Edit::Go(i), |w| Edit::Move(w, i)));
    }
    let hint = |a| i18n::shortcuts::cached(a).display();
    if count < LIMIT {
        let mut row = fly::MItem::new(t!("New desktop", "新建桌面")).sep();
        if moving.is_none() { row = row.hint(hint(Action::DesktopNew)); }
        rows.push(row);
        changes.push(moving.map_or(Edit::New, |w| Edit::Move(w, count)));
    }
    if count > 1 && moving.is_none() {
        rows.push(fly::MItem::new(t!("Close this desktop", "关闭此桌面")).hint(hint(Action::DesktopClose)));
        changes.push(Edit::Close);
    }
    if moving.is_none() {
        rows.push(fly::MItem::new(tip_text(TASKVIEW)).sep());
    }
    let title = if moving.is_some() { t!("Move to desktop", "移动到桌面") }
        else { t!("Desktops", "桌面") };
    let head = (null_mut(), "\u{E7C4}", title.to_string(), active_name());
    fly::menu(cx, Some(head), rows, move |i| {
        if STATE.with_borrow(|r| (r.desks.active, r.desks.layout.desks.len())) != (active, count) { return; }
        if moving.is_some_and(|key| !visible_at(key, view.generation)) { return; }
        if let Some(edit) = changes.get(i) { perform(edit.clone()); }
        else if moving.is_none() { task_picker(); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use Edit::*;
    use Size::*;

    impl Desks {
        fn scan(&mut self, all: &Snapshot, now: u64) {
            self.observe(all, now, w(0));
        }

        fn edit(&mut self, edit: Edit, all: &Snapshot, now: u64) -> Option<Snapshot> {
            self.scan(all, now);
            self.plan(all, now, |s| s.change(edit)).map(|p| p.requests)
        }
    }

    fn w(id: usize) -> Window { (id as HWND, 12) }

    #[test]
    fn open_menu_rejects_same_process_handle_reuse_but_tolerates_unrelated_new_windows() {
        let mut d = Desks::default();
        let mut all = vec![(w(1), Some(Normal))];
        d.scan(&all, 0);
        let old = d.overview().generation;
        all.push((w(2), Some(Normal)));
        d.scan(&all, 1);
        assert!(d.visible_at(w(1), old));
        d.forget(w(1).0);
        d.scan(&all, 2);
        assert!(!d.visible_at(w(1), old));
        assert!(d.visible_at(w(1), d.generation));
        d.change(New);
        assert!(!d.visible_at(w(1), d.generation));
    }

    #[test]
    fn missed_minimize_is_reconciled_once_and_acknowledgment_cancels_the_check() {
        let mut d = Desks::default();
        let mut all = vec![(w(1), Some(Normal)), (w(2), Some(Maximized))];
        d.edit(New, &all, 200);
        all[0].1 = None;
        d.scan(&all, 240);
        assert!(!d.verification_due(1199));
        assert!(d.verification_due(1200));
        assert_eq!(d.observe(&all, 1700, w(2)), None);
        assert_eq!(d.members[&w(2)].desk, d.active);
        assert!(!d.verification_due(60_000));
        d.edit(Back, &all, 2000);
        all[0].1 = Some(Normal);
        all[1].1 = None;
        d.scan(&all, 2100);
        assert!(!d.verification_due(60_000));
    }

    #[test]
    fn background_window_closure_preserves_the_lookup_cursor_and_drops_its_cached_owner() {
        let mut d = Desks::default();
        d.layout.rules.insert(r"c:\work\app.exe".into(), 0);
        let all = (1..=store::BATCH + 1).map(|id| (w(id), None)).collect();
        d.scan(&all, 0);
        assert!(d.inactive_owner(w(1).0).is_none());
        d.change(New);
        assert_eq!(d.inactive_owner(w(1).0), Some(12));
        d.change(All(w(2)));
        assert!(d.inactive_owner(w(2).0).is_none());
        assert_eq!(d.lookups().len(), store::BATCH);
        d.forget(w(1).0);
        assert!(d.inactive_owner(w(1).0).is_none());
        assert_eq!(d.overview().windows.len(), store::BATCH);
        assert_eq!(d.lookups()[0].hwnd, store::BATCH + 1);
    }

    #[test]
    fn switch_restores_only_our_own_minimizations_and_preserves_maximize() {
        let mut d = Desks::default();
        let first = vec![(w(1), Some(Maximized)), (w(2), None), (w(3), Some(Normal))];
        assert_eq!(d.edit(New, &first, 0).unwrap(), [(w(1), None), (w(3), None)]);
        let second = vec![(w(1), None), (w(2), None), (w(3), None), (w(4), Some(Normal))];
        assert_eq!(d.edit(Back, &second, 2).unwrap(),
            [(w(1), Some(Maximized)), (w(3), Some(Normal)), (w(4), None)]);
        assert_eq!(d.members[&w(4)].desk, 1);
        assert_eq!(d.active, 0);
        d.scan(&first, 4);
        assert!(!d.members.contains_key(&w(4)));
        assert!(d.members.values().all(|m| m.parked.is_none()));
    }

    #[test]
    fn successive_snapshots_prune_only_missing_members_even_in_the_same_tick() {
        let mut d = Desks::default();
        let mut all: Snapshot = (1..=512).map(|id| (w(id), None)).collect();
        d.scan(&all, 1);
        assert!(d.change(Move(w(2), 1)));
        all.reverse();
        all.retain(|&((hwnd, _), _)| (hwnd as usize).is_multiple_of(2));
        d.scan(&all, 1);
        assert_eq!(d.members.len(), 256);
        assert_eq!(d.members[&w(2)].desk, 1);
        assert!(!d.members.contains_key(&w(1)));
        d.scan(&Vec::new(), 1);
        assert!(d.members.is_empty());
    }

    #[test]
    fn rapid_reverse_queues_restore_after_minimize_and_can_reverse_again() {
        let mut d = Desks::default();
        let first = vec![(w(1), Some(Normal))];
        assert_eq!(d.edit(New, &first, 0).unwrap(), [(w(1), None)]);
        assert_eq!(d.edit(Back, &first, 1).unwrap(), first);
        assert_eq!(d.edit(Back, &vec![(w(1), None)], 2).unwrap(), [(w(1), None)]);
        d.scan(&first, 1500);
        assert_eq!(d.members[&w(1)].desk, d.active);
    }

    #[test]
    fn external_restore_and_recycled_handles_join_current_workspace() {
        let mut d = Desks::default();
        d.edit(New, &vec![(w(1), Some(Normal)), (w(2), None)], 0);
        d.scan(&vec![(w(1), None), (w(2), None)], 1);
        let recycled = (w(2).0, 101);
        let current = vec![(w(1), Some(Normal)), (recycled, None)];
        d.scan(&current, 5);
        assert_eq!(d.members[&w(1)].desk, 1);
        assert_eq!(d.members[&recycled].desk, 1);
        assert!(!d.members.contains_key(&w(2)));
        assert!(!d.change(Move(w(2), 2)));
        assert_eq!(d.layout.desks.len(), 2);
    }

    #[test]
    fn moving_one_window_and_closing_first_desktop_never_closes_apps() {
        let mut d = Desks::default();
        let first = vec![(w(1), Some(Maximized)), (w(2), Some(Normal))];
        assert_eq!(d.edit(Move(w(1), 1), &first, 0).unwrap(), [(w(1), None)]);
        assert_eq!(d.active, 0);
        let current = vec![(w(1), None), (w(2), Some(Normal))];
        assert_eq!(d.edit(Close, &current, 5).unwrap(), [(w(1), Some(Maximized))]);
        assert_eq!((d.active, d.layout.desks.len()), (0, 1));
        assert!(d.members.values().all(|m| m.desk == 0));
        assert!(!d.change(Close));
    }

    #[test]
    fn closing_middle_desktop_merges_left_and_renumbers_the_right() {
        let mut d = Desks::default();
        let all = vec![(w(1), None), (w(2), None), (w(3), None)];
        d.scan(&all, 0);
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
        assert_eq!(d.layout.desks.len(), LIMIT);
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

    #[test]
    fn reorder_and_merge_carry_identity_focus_previous_rules_and_pending_edits() {
        let mut d = Desks::default();
        let all = vec![(w(2), None), (w(3), None), (w(1), None)];
        d.scan(&all, 0);
        assert!(d.change(Move(w(2), 1)));
        assert!(d.change(Move(w(3), 2)));
        assert!(d.change(Go(1)));
        d.remember(w(2));
        assert!(d.change(Rename("专注".into())));
        assert!(d.change(Color(5)));
        assert!(!d.change(Color(6)));
        let app = r"d:\apps\work.exe";
        d.layout.rules.insert(app.into(), 1);
        assert!(d.change(Assign(w(2))));
        assert!(d.change(Reorder(0)));
        let view = d.overview();
        assert_eq!((view.active, view.names[0].as_str(), view.colors[0]), (0, "专注", 5));
        assert_eq!(view.windows, [(w(2), 0, false, false), (w(3), 2, false, false), (w(1), 1, false, false)]);
        assert_eq!(d.last[0], Some(w(2)));
        assert_eq!(d.previous, Some(1));
        assert_eq!(d.layout.rules[app], 0);
        assert_eq!(d.members[&w(2)].pending_assignment, Some(0));
        assert!(d.change(Reorder(2)));
        assert_eq!(d.layout.rules[app], 2);
        assert_eq!(d.previous, Some(0));
        assert!(d.change(Close));
        assert_eq!(d.layout.rules[app], 1);
        assert_eq!(d.members[&w(2)].pending_assignment, Some(1));
        assert_eq!(d.members[&w(2)].desk, 1);
        assert!(d.change(Back));
        assert_eq!(d.active, 0);
    }

    #[test]
    fn all_desktops_toggle_and_move_never_restore_a_user_minimized_window() {
        let mut d = Desks::default();
        let all = vec![(w(1), Some(Normal)), (w(2), None)];
        for edit in [All(w(1)), All(w(2)), New, All(w(2)), Back] {
            assert!(d.edit(edit, &all, 0).unwrap().is_empty());
        }
        assert!(d.members[&w(1)].all);
        assert_eq!(d.members[&w(2)].desk, 1);
        assert!(!d.members[&w(2)].all);
        assert_eq!(d.edit(Move(w(1), 1), &all, 0).unwrap(), [(w(1), None)]);
        assert!(!d.members[&w(1)].all);
        assert_eq!(d.edit(Go(1), &vec![(w(1), None), (w(2), None)], 1).unwrap(), [(w(1), Some(Normal))]);
    }

    #[test]
    fn switch_prefers_remembered_foreground_over_z_order_and_follows_alt_tab_once() {
        let mut d = Desks::default();
        let first = vec![(w(1), Some(Normal)), (w(2), Some(Maximized)), (w(3), None)];
        d.observe(&first, 0, w(2));
        d.plan(&first, 0, |d| d.change(New)).unwrap();
        // An old foreground event racing our queued minimize must not bounce us back.
        assert_eq!(d.observe(&first, 1, w(2)), None);
        let parked = vec![(w(1), None), (w(2), None), (w(3), None)];
        d.scan(&parked, 2);
        let plan = d.plan(&parked, 3, |d| d.change(Back)).unwrap();
        assert_eq!(plan.focus, Some(w(2)));
        assert_eq!(plan.requests, [(w(1), Some(Normal)), (w(2), Some(Maximized))]);
        d.edit(Go(1), &first, 4);
        d.scan(&parked, 5);
        let alt_tab = vec![(w(1), Some(Normal)), (w(2), None), (w(3), None)];
        assert_eq!(d.observe(&alt_tab, 6, w(1)), Some(0));
        let plan = d.plan(&alt_tab, 6, |d| {
            d.change(Go(0));
            d.remember(w(1));
            true
        }).unwrap();
        assert_eq!(plan.focus, Some(w(1)));
        assert_eq!(plan.requests, [(w(2), Some(Maximized))]);
        assert_eq!(d.observe(&alt_tab, 7, w(1)), None);
        assert_eq!(d.members[&w(1)].desk, 0);
    }

    #[test]
    fn async_assignment_is_keyed_by_full_exe_and_ignores_recycled_windows() {
        let mut d = Desks::default();
        d.change(New);
        let original = vec![(w(1), Some(Normal))];
        d.scan(&original, 0);
        assert!(d.lookups().is_empty());
        assert!(d.change(Assign(w(1))));
        let id = d.lookups()[0];
        d.change(Go(0));
        let exe = r"c:\apps\editor.exe";
        d.resolved(vec![(id, exe.into())], w(0));
        assert_eq!(d.layout.rules[exe], 1);
        assert!(d.overview().windows[0].3);
        let all = vec![(w(2), Some(Normal)), (w(3), Some(Normal)), (w(4), Some(Normal))];
        d.scan(&all, 0);
        let ids = d.lookups();
        d.scan(&all[1..].to_vec(), 0);
        d.scan(&all, 0);
        let plan = d.plan(&all, 1, |d| d.resolved(vec![
            (ids[0], exe.into()), (ids[1], r"d:\other\editor.exe".into()), (ids[2], exe.into()),
        ], w(0))).unwrap();
        assert_eq!(plan.requests, [(w(4), None)]);
        assert!(d.members[&w(2)].exe.is_none());
        assert_eq!(d.members[&w(3)].desk, 0);
        assert_eq!(d.members[&w(4)].desk, 1);
        assert!(d.change(Move(w(4), 0)));
        assert!(d.change(Assign(w(4))));
        assert_eq!(d.layout.rules[exe], 1);
        assert!(d.change(Unassign(w(4))));
        assert!(d.layout.rules.is_empty());
    }

    #[test]
    fn assigning_a_minimized_window_updates_the_projection_without_restoring_it() {
        let mut d = Desks::default();
        let exe = r"c:\apps\editor.exe";
        d.change(New);
        d.layout.rules.insert(exe.into(), 0);
        let windows = vec![(w(1), None)];
        d.scan(&windows, 0);
        let id = d.lookups()[0];
        let p = d.plan(&windows, 1, |d| d.resolved(vec![(id, exe.into())], w(0))).unwrap();
        assert!(p.projection_changed && !p.switched && p.requests.is_empty());
        assert!(d.members[&w(1)].parked.is_none());
    }

    #[test]
    fn an_assignment_queued_before_resolution_cannot_remove_an_existing_rule() {
        let mut d = Desks::default();
        let exe = r"c:\apps\editor.exe";
        d.layout.rules.insert(exe.into(), 0);
        d.scan(&vec![(w(1), Some(Normal))], 0);
        d.change(Assign(w(1)));
        let id = d.lookups()[0];
        d.resolved(vec![(id, exe.into())], w(0));
        assert_eq!(d.layout.rules.get(exe), Some(&0));
        assert!(d.change(Unassign(w(1))));
        assert!(d.layout.rules.is_empty());
    }

    #[test]
    fn resolution_batches_are_bounded_and_manual_moves_win_a_race_with_lookup() {
        let mut d = Desks::default();
        d.change(New);
        let all = (1..=500).map(|id| (w(id), Some(Normal))).collect();
        let exe = r"c:\work\app.exe";
        d.layout.rules.insert(exe.into(), 0);
        d.scan(&all, 0);
        let items = d.lookups();
        assert_eq!(items.len(), store::BATCH);
        d.change(Move(w(1), 2));
        d.resolved(items.into_iter().map(|id| (id, exe.into())).collect(), w(2));
        assert_eq!(d.members[&w(1)].desk, 2);
        assert_eq!(d.active, 0);
        assert_eq!(d.last[0], Some(w(2)));
        assert_eq!(d.lookups()[0].hwnd, store::BATCH + 1);
    }

    #[test]
    fn resolved_misses_and_same_desk_matches_do_not_need_another_enumeration() {
        let mut d = Desks::default();
        let all = (1..=500).map(|id| (w(id), Some(Normal))).collect();
        d.scan(&all, 0);
        assert_eq!(d.lookup_from, None);
        let exe = r"c:\work\app.exe";
        d.layout.rules.insert(exe.into(), 0);
        d.scan(&all, 1);
        let mut seen = Vec::new();
        loop {
            let batch = d.lookups();
            if batch.is_empty() { break; }
            let results: Vec<_> = batch.into_iter().map(|id| {
                seen.push(id.hwnd);
                let path = if id.hwnd.is_multiple_of(2) { exe } else { r"d:\other\app.exe" };
                (id, Arc::<str>::from(path))
            }).collect();
            assert!(!d.needs_placement(&results));
            d.resolved(results, w(0));
        }
        assert_eq!(seen, (1..=500).collect::<Vec<_>>());
        d.scan(&all, 2);
        assert_eq!(d.lookup_from, None);
        d.change(New);
        d.scan(&vec![(w(501), Some(Normal))], 3);
        let req = d.lookups()[0];
        assert!(d.needs_placement(&[(req, exe.into())]));
        d.change(All(w(501)));
        assert!(!d.needs_placement(&[(req, exe.into())]));
        d.scan(&Vec::new(), 4);
        assert!(!d.needs_placement(&[(req, exe.into())]));
    }

    #[test]
    fn in_flight_batch_cannot_reclassify_other_windows_with_a_new_rule() {
        let mut d = Desks::default();
        d.layout.rules.insert(r"c:\apps\other.exe".into(), 0);
        d.scan(&vec![(w(1), None), (w(2), None)], 0);
        d.change(Assign(w(1)));
        let batch = d.lookups();
        d.change(New);
        d.members.get_mut(&w(2)).unwrap().desk = 1;
        let path = r"c:\apps\editor.exe";
        let results: Vec<_> = batch.into_iter().map(|id| (id, path.into())).collect();
        assert!(!d.needs_placement(&results));
        d.resolved(results, w(2));
        assert_eq!(d.layout.rules[path], 0);
        assert_eq!(d.members[&w(2)].desk, 1);
        assert_eq!(d.active, 1);
    }

    #[test]
    fn repeated_reversals_keep_maximize_and_do_not_follow_a_late_restore() {
        let mut d = Desks::default();
        let maximized = vec![(w(1), Some(Maximized))];
        let iconic = vec![(w(1), None)];
        d.edit(New, &maximized, 0);
        assert_eq!(d.edit(Back, &maximized, 1).unwrap(), maximized);
        // A refresh before either queued request completes must not cancel
        // the restore debt. We may switch away again between the two.
        d.scan(&maximized, 2);
        assert_eq!(d.edit(Back, &iconic, 3).unwrap(), iconic);
        d.scan(&iconic, 4);
        assert_eq!(d.observe(&maximized, 5, w(1)), None);
        assert_eq!(d.active, 1);
        assert_eq!(d.edit(Back, &iconic, 6).unwrap(), maximized);
        d.scan(&maximized, 7);
        assert!(d.members[&w(1)].parked.is_none());
    }

    #[test]
    fn closing_first_desk_restores_successor_focus_even_when_index_stays_zero() {
        let mut d = Desks::default();
        d.change(New);
        let shown = vec![(w(1), Some(Normal)), (w(2), Some(Maximized))];
        d.observe(&shown, 0, w(2));
        d.edit(Back, &shown, 1);
        let minimized = vec![(w(1), None), (w(2), None)];
        d.scan(&minimized, 2);
        let plan = d.plan(&minimized, 2, |d| d.change(Close)).unwrap();
        assert!(plan.switched);
        assert_eq!(d.active, 0);
        assert_eq!(plan.focus, Some(w(2)));
    }

    #[test]
    fn duplicate_preference_edits_do_not_queue_another_save() {
        let mut d = Desks::default();
        assert!(d.change(Rename("Work".into())));
        assert!(d.change(Color(2)));
        d.dirty = false;
        assert!(!d.change(Color(2)));
        assert!(!d.change(Rename(" Work ".into())));
        assert!(!d.dirty);
    }

    #[test]
    fn disconnected_worker_does_not_permanently_block_shutdown() {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let mut r = Runtime { worker: Some(rx), saving: true, ..Default::default() };
        assert!(r.take_reply().is_none());
        assert!(!r.flushed());
        drop(tx);
        assert!(matches!(r.take_reply(), Some(Reply::Disconnected)));
        r.failed();
        assert!(r.flushed());
        assert!(r.worker.is_none());
        assert!(r.desks.notice.is_some());
    }
}
