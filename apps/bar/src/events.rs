//! topbar: window events and the keyboard hook helpers.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    static PENDING: RefCell<Changes> = RefCell::new(Changes::default());
    static LAST_VIEW: Cell<BarHistory> = const { Cell::new(BarHistory { last: None, pomo_visible: false }) };
    static TASKBAR_SHOWS: Cell<(u64, u32)> = const { Cell::new((0, 0)) };
    pub(super) static APP_FG: Cell<HWND> = const { Cell::new(null_mut()) }; // last foreground window that is not ours: the language button acts on it
}

/// Timer 8 coalesces a burst. Structural changes always supersede incremental work,
/// even when an earlier focus event has already posted the timer.
#[derive(Default)]
struct Changes {
    full: bool,
    focus: Option<HWND>,
    updates: std::collections::HashSet<HWND>,
}

impl Changes {
    fn queue(&mut self, ev: u32, w: HWND, known: bool) {
        if self.full { return; }
        match ev {
            0x0003 if known => self.focus = Some(w),
            0x800C | 0x0016 | 0x0017 | 0x000B if known => { self.updates.insert(w); }
            _ => self.full = true,
        }
    }
}

pub(crate) unsafe fn schedule_full(hwnd: HWND) {
    PENDING.with_borrow_mut(|pending| pending.full = true);
    arm_changes(hwnd);
}

/// A move can change a window's monitor without changing its title or focus.
pub(crate) unsafe fn window_move_ended(w: HWND) {
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() && opt(Opt::OwnMonitor) != 0 && buttons::model::target(w).is_some() {
        PENDING.with_borrow_mut(|p| p.queue(0x000B, w, true));
        arm_changes(bar);
    }
}

unsafe fn arm_changes(hwnd: HWND) {
    if !WIN_DIRTY.get() && SetTimer(hwnd, 8, 30, None) != 0 { WIN_DIRTY.set(true); }
}

/// Foreground highlight target: own-process chrome (bar, flyouts, menus) clears the active
/// button highlight, while a listed own-process app window (NativeBar Studio) keeps its own.
fn foreground_target(w: HWND, own_process: bool, listed: bool) -> HWND {
    if own_process && !listed { null_mut() } else { w }
}

/// Immediately reconciles taskbar buttons for an own-process top-level window (NativeBar Studio).
/// `SetWinEventHook` sets `WINEVENT_SKIPOWNPROCESS` for show/hide/destroy/minimize so internal
/// popups never wake the bar; Studio calls here directly on open, close, minimize/restore, and
/// title updates so its taskbar button appears and vanishes without delay or fallback-icon ghosts.
pub(crate) unsafe fn sync_own_window(closed: Option<HWND>) {
    if let Some(w) = closed {
        icon_service::forget_window(w);
        drop_target::note_window(w, false);
    }
    let bar = BAR.load(Relaxed) as HWND;
    if bar.is_null() || CLOSING.load(Relaxed) {
        return;
    }
    PENDING.take();
    if WIN_DIRTY.replace(false) {
        KillTimer(bar, 8);
    }
    refresh_windows();
    keep_in_place(bar);
    repaint_if_changed(bar, false);
}

/// True only when timer 8 needs to reconsider the geometry and the full view.
pub(crate) unsafe fn apply_pending(hwnd: HWND) -> bool {
    let mut changes = PENDING.take();
    if !changes.full {
        if changes.focus.is_some() {
            // The foreground may already have moved again during the coalescing delay.
            let w = GetForegroundWindow();
            let target = foreground_target(w, pid_of(w) == std::process::id(), buttons::model::target(w).is_some());
            changes.focus = Some(target);
            if !target.is_null() { changes.updates.insert(target); }
        }
        if let Some(dirty) = buttons::update_known(&changes.updates, changes.focus) {
            window_picker::titles(&changes.updates);
            paint::invalidate_apps(hwnd, &dirty);
            return false;
        }
    }
    refresh_windows();
    true
}

/// The app window the user is typing in: the foreground window, or, while our own bar / panel / menu holds the
/// foreground (after a right click, a closed Start...), the last app window that had it.
pub(super) unsafe fn app_window() -> HWND {
    let fg = GetForegroundWindow();
    let mut pid = 0u32;
    GetWindowThreadProcessId(fg, &mut pid);
    if !fg.is_null() && pid != std::process::id() {
        APP_FG.set(fg);
        return fg;
    }
    let last = APP_FG.get();
    if IsWindow(last) != 0 { last } else { fg }
}

type PomoDisplay = (pomodoro::PomoMode, u32, bool, bool);

/// Only the main bar has the network, volume and battery group. A simultaneous
/// clock change still needs to reach the clocks on the other monitors.
#[derive(Clone, Copy)]
struct BarView {
    shared: u64,
    network: NetworkIcon,
    volume: (&'static str, bool),
    battery: Option<(i32, bool, u32)>,
    pomo: Option<PomoDisplay>,
    notes_badge: bool,
    clock: u64,
}

#[derive(Clone, Copy)]
struct BarHistory {
    last: Option<BarView>,
    pomo_visible: bool,
}

impl BarHistory {
    fn presented(&mut self, pomo: Option<(i32, i32)>) {
        self.pomo_visible = pomo.is_some();
        // The full frame has already removed the pill. Don't invalidate it again on the next tick.
        if !self.pomo_visible && let Some(last) = &mut self.last { last.pomo = None; }
    }

    fn update(&mut self, mut view: BarView, countdown: impl FnOnce() -> PomoDisplay) -> Damage {
        view.pomo = self.pomo_visible.then(countdown);
        view.damage(self.last.replace(view))
    }
}

/// Keep the actual primary-bar slot across partial repaints. Sampling on every tick would
/// repeat tray enumeration and label layout even when the countdown has no room.
pub(crate) fn primary_frame_presented(pomo: Option<(i32, i32)>) {
    let mut history = LAST_VIEW.get();
    history.presented(pomo);
    LAST_VIEW.set(history);
}

#[derive(Debug, PartialEq, Eq)]
enum Damage {
    All,
    Local { status: bool, clocks: bool },
}

impl BarView {
    fn damage(self, last: Option<Self>) -> Damage {
        let Some(old) = last.filter(|v| v.shared == self.shared) else { return Damage::All };
        let status = old.network != self.network || old.volume != self.volume || old.battery != self.battery
            || old.pomo != self.pomo || old.notes_badge != self.notes_badge;
        Damage::Local { status, clocks: old.clock != self.clock }
    }
}

/// Repaints (GDI+, the costly part) only when something shown changed.
pub(super) unsafe fn repaint_if_changed(hwnd: HWND, tick: bool) {
    // An unavailable WinEvent hook must not leave a stale highlight until the next
    // reconciliation. Check a single HWND and coalesce any repair with timer 8.
    if tick && !WIN_DIRTY.get() {
        let w = GetForegroundWindow();
        let front = if buttons::model::target(w).is_some() { w } else { null_mut() };
        if PENDING.with_borrow(|p| p.full || !p.updates.is_empty() || p.focus.is_some()) {
            arm_changes(hwnd); // retry after a failed SetTimer
        } else if front != buttons::model::foreground() {
            PENDING.with_borrow_mut(|p| p.queue(0x0003, front, true));
            arm_changes(hwnd);
        }
    }
    let (pct, ac) = BAT.get();
    let view = BarView {
        shared: view_sig(),
        network: net().into(),
        volume: volume_icon(VOL.get()),
        battery: (pct >= 0).then(|| (pct, ac, battery_color(pct, ac, SAVER.load(Relaxed), icon_ink()))),
        pomo: None,
        notes_badge: notes::pinned_count() > 0 && notes::desktop_visible(),
        clock: if bar_timer::clock_visible() { key_of(clock_texts_on(vert())) } else { 0 },
    };
    let mut history = LAST_VIEW.get();
    let damage = history.update(view, || {
        let s = pomodoro::bar_snapshot();
        (s.mode, s.remaining, s.running, s.remaining < s.total)
    });
    LAST_VIEW.set(history);
    match damage {
        Damage::All => {
            InvalidateRect(hwnd, null(), 0);
            second::invalidate();
        }
        Damage::Local { status, clocks } => {
            if status { InvalidateRect(hwnd, null(), 0); }
            if clocks { paint::apps_damage::invalidate_clocks((!status).then_some(hwnd)); }
        }
    }
}

/// Pure filter deciding whether a WinEvent for a window can change taskbar buttons.
pub(crate) fn win_event_relevant(ev: u32, known: bool, top: bool, visible: bool, tool_only: bool, uncombine: bool) -> bool {
    match ev {
        0x8001 | 0x8003 | 0x8017 => known, // destroyed, hidden, cloaked: only relevant if already on the bar
        0x800C => if known { uncombine } else { top && visible && !tool_only }, // title set
        0x8000 | 0x8002 | 0x8018 => known || (top && visible && !tool_only), // created, shown, uncloaked
        _ => known || top, // minimize start/end
    }
}

/// Centers Windows' `OpenWith.exe` dialog once when it opens (it can spawn off-screen without Explorer as the shell).
/// If the user later drags the dialog, it stays where they put it until closed and reopened.
unsafe fn center_open_with_once(ev: u32, w: HWND) {
    use std::sync::atomic::AtomicUsize;
    static LAST_HWND: AtomicUsize = AtomicUsize::new(0);
    let key = w as usize;
    if ev == 0x8001 {
        if LAST_HWND.load(Relaxed) == key {
            LAST_HWND.store(0, Relaxed);
        }
        return;
    }
    if !matches!(ev, 0x0003 | 0x8002 | 0x8018) || LAST_HWND.load(Relaxed) == key || GetAncestor(w, GA_PARENT) != GetDesktopWindow() {
        return;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(w, &mut pid);
    if pid != 0 && i18n::proc::exe_name(pid).is_some_and(|n| n.eq_ignore_ascii_case("openwith.exe")) && i18n::place::reposition_dialog(w as _, true) {
        LAST_HWND.store(key, Relaxed);
    }
}

// Explorer can show its taskbar again after each hide. Allow three fast refreshes per
// one-second window, then let the regular timer sweep handle the rest of the burst.
fn allow_taskbar_refresh(now: u64) -> bool {
    let (start, count) = TASKBAR_SHOWS.get();
    if count == 0 || now.saturating_sub(start) >= 1_000 {
        TASKBAR_SHOWS.set((now, 1));
    } else if count < 3 {
        TASKBAR_SHOWS.set((start, count + 1));
    } else {
        return false;
    }
    true
}

fn needs_refresh(ev: u32, relevant: bool, pending: bool, closing: bool, taskbar_show: impl FnOnce() -> bool) -> bool {
    !pending && (relevant || (ev == 0x8002 && !closing && taskbar_show()))
}

/// Window events (WINEVENT_OUTOFCONTEXT: delivered on the bar's thread inside GetMessageW). Instead of enumerating every
/// window twice a second, the bar looks again ~30 ms after something that can change a button happened.
pub(super) unsafe extern "system" fn win_event(_: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK, ev: u32, w: HWND, id: i32, child: i32, _: u32, _: u32) {
    if id != 0 || child != 0 || w.is_null() {
        return; // only whole windows (not carets, cursors, parts of controls)
    }
    center_open_with_once(ev, w);
    if ev == 0x8001 && startup::standalone() {
        workspaces::forget(w);
        snap::forget(w);
        window_picker::removed(w);
    }
    let bar = BAR.load(Relaxed) as HWND;
    let known = buttons::model::target(w).is_some();
    if ev == 0x8001 && (!known || bar.is_null()) {
        // Keep a listed window's cached icon alive until timer 8 removes its button so
        // an intermediate paint never flashes IDI_APPLICATION; `icon_service::prune` cleans it up.
        icon_service::forget_window(w);
    }
    if ev == 0x8001 || (ev == 0x8003 && IsWindowVisible(w) == 0) {
        drop_target::note_window(w, false); // gone or hidden: a drag can bring it no more
    }
    if bar.is_null() {
        return;
    }
    let top = || GetAncestor(w, GA_PARENT) == GetDesktopWindow();
    let relevant = match ev {
        0x0003 => {
            let mut pid = 0;
            GetWindowThreadProcessId(w, &mut pid);
            if w == GetForegroundWindow() {
                if startup::standalone() { workspaces::foreground(w, pid); }
                tray_foreground_changed(w, pid);
                update_remote_fg(w);
                drop_target::note_window(w, true); // the activation history a drag's bring picks from
            }
            if pid == std::process::id() {
                if known {
                    // Own listed app window (NativeBar Studio): keep APP_FG on the last external app,
                    // dismiss open flyouts, and highlight Studio's own taskbar button.
                    fly::on_external_foreground();
                    clear_bar_reveal();
                    fs_update(bar);
                    PENDING.with_borrow_mut(|p| p.queue(ev, w, true));
                    arm_changes(bar);
                } else if !buttons::model::foreground().is_null() {
                    // Own menus/dialogs temporarily remove the highlight, but retain APP_FG.
                    PENDING.with_borrow_mut(|p| p.queue(ev, null_mut(), true));
                    arm_changes(bar);
                }
                return;
            }
            if crate::run::suppressing_stock_start() && crate::run::is_stock_start(w) {
                let prev = APP_FG.get();
                let valid_prev = !prev.is_null() && IsWindow(prev) != 0 && IsWindowVisible(prev) != 0 && !crate::run::is_stock_start(prev);
                let target = fly::current_hwnd().or_else(|| valid_prev.then_some(prev));
                if let Some(target) = target.filter(|&t| t != w) {
                    crate::run::allow_fg(target);
                    force_fg(target);
                }
            } else {
                APP_FG.set(w);
                fly::on_external_foreground();
            }
            clear_bar_reveal();
            fs_update(bar); // EVENT_SYSTEM_FOREGROUND: the active button and fullscreen may change
            refresh_lang();
            true
        }
        _ if PENDING.with_borrow(|pending| pending.full) => return,
        // A parked browser or terminal may update its title several times a
        // second. Only a restore or a real membership change needs a rescan.
        0x800C if !known && startup::standalone() && workspaces::inactive_minimized(w) => return,
        _ => {
            let top = if known { false } else { top() };
            let visible = if top { IsWindowVisible(w) != 0 } else { false };
            let tool_only = if visible {
                let ex = GetWindowLongW(w, GWL_EXSTYLE) as u32;
                ex & WS_EX_TOOLWINDOW != 0 && ex & WS_EX_APPWINDOW == 0
            } else {
                false
            };
            let titles = uncombine() || (ev == 0x800C && known && window_picker::shows(w));
            win_event_relevant(ev, known, top, visible, tool_only, titles)
        }
    };
    // A taskbar can be a tool window with no button. Timer 8 also re-hides the bars we replace.
    if needs_refresh(ev, relevant, PENDING.with_borrow(|pending| pending.full), CLOSING.load(Relaxed), || {
        let mut cls = [0u16; 32];
        let n = GetClassNameW(w, cls.as_mut_ptr(), cls.len() as i32).max(0) as usize;
        matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
            && ours_to_hide().contains(&w) && allow_taskbar_refresh(now_ms())
    }) {
        let incremental = matches!(ev, 0x0003 | 0x800C | 0x0016 | 0x0017) && known;
        PENDING.with_borrow_mut(|pending| pending.queue(ev, w, incremental));
        arm_changes(bar);
    }
}

/// Shared layout signature. Incremental window changes already dirtied their
/// physical button cells. Only a changed projection needs a complete bar redraw.
pub(super) unsafe fn view_sig() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    buttons::model::revision().hash(&mut h);
    if startup::standalone() { workspaces::active_index().hash(&mut h); }
    let p = pal();
    (uncombine(), EXPLORER_UP.load(Relaxed)).hash(&mut h);
    (style().name(), p.bg, p.text, p.accent, i18n::style::bar_opacity(), i18n::style::icon_size(), i18n::style::custom_colors()).hash(&mut h);
    PINS.with_borrow(|pins| pins.iter().for_each(|p| p.revision.hash(&mut h)));
    // Icon pixels are invalidated directly by the tray host, independently of layout.
    TAPPS.with_borrow(|t| t.iter().for_each(|x| (x.hwnd as usize, x.uid, x.guid, x.hidden).hash(&mut h)));
    h.finish()
}

/// Builds one atomic press-then-reverse-release batch so a mid-chord focus change never leaves a modifier stuck down.
pub(super) fn build_chord_inputs(vks: &[u16]) -> Vec<INPUT> {
    let ext = |vk: u16| if matches!(vk, VK_LWIN | VK_RWIN | VK_RMENU | VK_RCONTROL | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) { KEYEVENTF_EXTENDEDKEY } else { 0 };
    let mut seq = Vec::with_capacity(vks.len() * 2);
    for &v in vks { seq.push(key_input(v, ext(v), 0)); }
    for &v in vks.iter().rev() { seq.push(key_input(v, KEYEVENTF_KEYUP | ext(v), 0)); }
    seq
}

/// Presses the keys in order, releases them in reverse (e.g. Win+A) in one atomic `SendInput` batch.
pub(super) unsafe fn keys(vks: &[u16]) {
    let seq = build_chord_inputs(vks);
    if !seq.is_empty() {
        SendInput(seq.len() as u32, seq.as_ptr(), size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_moves_validate_only_the_moved_window_first() {
        let mut changes = Changes::default();
        let w = 12 as HWND;
        changes.queue(0x000B, w, true);
        changes.queue(0x000B, w, true);
        assert!(!changes.full && changes.updates.len() == 1 && changes.updates.contains(&w));
    }

    #[test]
    fn coalesced_focus_and_titles_yield_to_structural_changes() {
        let mut changes = Changes::default();
        for i in 1..=100 {
            changes.queue(0x0003, i as HWND, true);
            changes.queue(0x800C, 2usize as HWND, true);
        }
        assert_eq!(changes.focus, Some(100usize as HWND));
        assert_eq!(changes.updates.len(), 1);
        changes.queue(0x0016, 2usize as HWND, true);
        changes.queue(0x0017, 3usize as HWND, true);
        assert_eq!(changes.updates.len(), 2);
        assert!(!changes.full);
        changes.queue(0x8001, 2usize as HWND, true);
        changes.queue(0x0003, 1usize as HWND, true);
        assert!(changes.full);
        let mut unknown = Changes::default();
        unknown.queue(0x0003, 3usize as HWND, false);
        assert!(unknown.full);
    }

    #[test]
    fn status_damage_tracks_visible_arcs_glyphs_and_route_changes() {
        let view = |q, volume| BarView {
            shared: 42, network: link(q, true, false).into(), volume: volume_icon((volume, false)),
            battery: None, pomo: None, notes_badge: false, clock: 10,
        };
        let idle = Damage::Local { status: false, clocks: false };
        let primary = Damage::Local { status: true, clocks: false };
        for (lo, hi) in [(1, 33), (34, 66), (67, 100)] {
            let old = view(lo, lo);
            assert_eq!(view(hi, hi).damage(Some(old)), idle);
            if hi < 100 {
                assert_eq!(view(hi + 1, hi).damage(Some(old)), primary);
                assert_eq!(view(hi, hi + 1).damage(Some(old)), primary);
            }
        }
        let old = view(75, 0);
        for network in [link(75, true, true), link(75, false, false), Link::Offline] {
            assert_eq!(BarView { network: network.into(), ..old }.damage(Some(old)), primary);
        }
        let muted = BarView { volume: volume_icon((0, true)), ..old };
        assert_eq!(muted.damage(Some(old)), primary);
        assert_eq!(BarView { volume: volume_icon((98, true)), ..old }.damage(Some(muted)), idle);
        assert_eq!(view(75, 1).damage(Some(old)), primary);
    }

    #[test]
    fn clock_damage_survives_simultaneous_primary_status_updates() {
        let old = BarView {
            shared: 42, network: NetworkIcon::Cable, volume: volume_icon((20, false)),
            battery: None, pomo: None, notes_badge: false, clock: 10,
        };
        assert_eq!(old.damage(None), Damage::All);
        let new = BarView { clock: 11, ..old };
        assert_eq!(new.damage(Some(old)), Damage::Local { status: false, clocks: true });
        let plugged = BarView { battery: Some((75, true, GOOD)), ..new };
        assert_eq!(plugged.damage(Some(old)), Damage::Local { status: true, clocks: true });
        assert_eq!(BarView { shared: 43, ..plugged }.damage(Some(old)), Damage::All);
    }

    #[test]
    fn hidden_pomo_skips_countdown_damage_until_its_slot_returns() {
        let base = BarView {
            shared: 7, network: NetworkIcon::Cable, volume: volume_icon((50, false)),
            battery: None, pomo: None, notes_badge: false, clock: 99,
        };
        let idle = Damage::Local { status: false, clocks: false };
        let primary = Damage::Local { status: true, clocks: false };
        let timer = |remaining| (pomodoro::PomoMode::Focus, remaining, true, true);
        let mut history = BarHistory { last: None, pomo_visible: false };
        history.presented(Some((100, 144)));
        assert_eq!(history.update(base, || timer(120)), Damage::All);
        assert_eq!(history.update(base, || timer(119)), primary);

        history.presented(None);
        for _ in 0..3 {
            assert_eq!(history.update(base, || unreachable!("no slot to paint")), idle);
        }
        let minute = BarView { clock: 100, ..base };
        assert_eq!(history.update(minute, || unreachable!()), Damage::Local { status: false, clocks: true });

        history.presented(Some((180, 224)));
        assert_eq!(history.update(minute, || timer(114)), primary);
        assert_eq!(history.update(minute, || timer(114)), idle);
        assert_eq!(history.update(minute, || timer(113)), primary);
    }

    #[test]
    fn visible_pomo_countdown_tick_marks_primary_status_dirty() {
        let base = BarView {
            shared: 7,
            network: NetworkIcon::Cable,
            volume: volume_icon((50, false)),
            battery: None,
            pomo: Some((pomodoro::PomoMode::Focus, 1500, true, false)),
            notes_badge: false,
            clock: 99,
        };
        assert_eq!(base.damage(Some(base)), Damage::Local { status: false, clocks: false });
        for rem in [1499, 1498, 1497] {
            let next = BarView { pomo: Some((pomodoro::PomoMode::Focus, rem, true, true)), ..base };
            let prev = BarView { pomo: Some((pomodoro::PomoMode::Focus, rem + 1, true, rem + 1 < 1500)), ..base };
            assert_eq!(next.damage(Some(prev)), Damage::Local { status: true, clocks: false });
        }
        let paused = BarView { pomo: Some((pomodoro::PomoMode::Focus, 1497, false, true)), ..base };
        let running = BarView { pomo: Some((pomodoro::PomoMode::Focus, 1497, true, true)), ..base };
        assert_eq!(paused.damage(Some(running)), Damage::Local { status: true, clocks: false });
        let brk = BarView { pomo: Some((pomodoro::PomoMode::Break, 300, false, false)), ..base };
        assert_eq!(brk.damage(Some(paused)), Damage::Local { status: true, clocks: false });
        let badge = BarView { notes_badge: true, ..base };
        assert_eq!(badge.damage(Some(base)), Damage::Local { status: true, clocks: false });
    }

    #[test]
    fn a_replaced_taskbar_show_gets_a_refresh_even_as_an_unlisted_tool_window() {
        let show = 0x8002;
        let relevant = win_event_relevant(show, false, true, true, true, false);
        assert!(!relevant);
        assert!(needs_refresh(show, relevant, false, false, || true));
        assert!(!needs_refresh(show, relevant, false, false, || false));
        assert!(!needs_refresh(show, relevant, true, false, || unreachable!()));
        assert!(!needs_refresh(show, relevant, false, true, || unreachable!()));
        assert!(!needs_refresh(0x8003, false, false, false, || unreachable!()));
        assert!(needs_refresh(show, true, false, false, || unreachable!()));
    }

    #[test]
    fn repeated_taskbar_shows_fall_back_to_the_sweep_until_the_next_window() {
        for now in [10_000, 10_030, 10_200] {
            assert!(allow_taskbar_refresh(now));
        }
        assert!(!allow_taskbar_refresh(10_999));
        assert!(allow_taskbar_refresh(11_000));
    }

    #[test]
    fn win_event_filter_drops_irrelevant_hidden_and_tool_events() {
        // Destroy (0x8001), Hide (0x8003), Cloaked (0x8017): only relevant for windows already on the bar
        for ev in [0x8001, 0x8003, 0x8017] {
            assert!(win_event_relevant(ev, true, false, false, false, false));
            assert!(!win_event_relevant(ev, false, true, true, false, false));
        }
        // Create (0x8000), Show (0x8002), Uncloaked (0x8018): ignore hidden, child, or tool-only unknown windows
        for ev in [0x8000, 0x8002, 0x8018] {
            assert!(win_event_relevant(ev, true, false, false, false, false));
            assert!(win_event_relevant(ev, false, true, true, false, false));
            assert!(!win_event_relevant(ev, false, false, true, false, false));
            assert!(!win_event_relevant(ev, false, true, false, false, false));
            assert!(!win_event_relevant(ev, false, true, true, true, false));
        }
        // Name change (0x800C): known windows only matter when uncombined; unknown only if visible top-level non-tool
        assert!(!win_event_relevant(0x800C, true, true, true, false, false));
        assert!(win_event_relevant(0x800C, true, true, true, false, true));
        assert!(win_event_relevant(0x800C, false, true, true, false, false));
        assert!(!win_event_relevant(0x800C, false, true, false, false, false));
        assert!(!win_event_relevant(0x800C, false, true, true, true, false));
    }

    #[test]
    fn own_process_foreground_keeps_listed_studio_and_clears_unlisted_chrome() {
        let w = 42usize as HWND;
        assert_eq!(foreground_target(w, false, false), w);
        assert_eq!(foreground_target(w, false, true), w);
        assert_eq!(foreground_target(w, true, false), null_mut());
        assert_eq!(foreground_target(w, true, true), w);
    }

    #[test]
    fn chord_inputs_batch_downs_and_reverse_ups_with_extended_flags() {
        let seq = build_chord_inputs(&[VK_LWIN, VK_TAB]);
        let items: Vec<(u16, u32)> = seq.iter().map(|i| unsafe { (i.Anonymous.ki.wVk, i.Anonymous.ki.dwFlags) }).collect();
        assert_eq!(items, [
            (VK_LWIN, KEYEVENTF_EXTENDEDKEY),
            (VK_TAB, 0),
            (VK_TAB, KEYEVENTF_KEYUP),
            (VK_LWIN, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY),
        ]);
        assert!(build_chord_inputs(&[]).is_empty());
    }
}
