use super::*;
use super::layouts::{LANG_TRY, input_layout, update_own_switch};
use super::menu::follow_in_picker;
use std::sync::mpsc;
use windows_sys::Win32::{System::{SystemServices::LANG_CHINESE, Threading::GetCurrentThreadId}, UI::Input::Ime::{IME_CMODE_NATIVE, ImmGetDefaultIMEWnd}};
pub(super) unsafe fn focused_window(tid: u32, fallback: HWND) -> HWND {
    let mut gi: GUITHREADINFO = zeroed();
    gi.cbSize = size_of::<GUITHREADINFO>() as u32;
    if GetGUIThreadInfo(tid, &mut gi) != 0 && !gi.hwndFocus.is_null() { gi.hwndFocus } else { fallback }
}

pub(crate) unsafe fn lang_target() -> HWND {
    let app = app_window();
    let mut pid = 0;
    let thread = GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
    // The native Run dialog has its own thread; menus on the bar thread keep the app's input state.
    let tid = if pid != std::process::id() || thread != GetCurrentThreadId() || fly::has_text_input() { 0 } else { GetWindowThreadProcessId(app, null_mut()) };
    focused_window(tid, app)
}

/// Consecutive queries without a label for the same window and layout before the indicator
/// expires: one miss keeps the old value, a persistently unreadable IME must not show it forever.
pub(super) const LANG_MISS_LIMIT: u32 = 4;

pub(super) fn update_language_label(result: &(isize, isize, Option<String>)) -> bool {
    let source = (result.0, result.1);
    match &result.2 {
        Some(label) => {
            LANG_MISSES.set(0);
            LANG_SOURCE.set(Some(source));
            if LANG_LABEL.with_borrow(|shown| shown == label) {
                return false;
            }
            LANG_LABEL.set(label.clone());
            true
        }
        None if LANG_SOURCE.get() == Some(source) && LANG_MISSES.get() + 1 < LANG_MISS_LIMIT => {
            LANG_MISSES.set(LANG_MISSES.get() + 1);
            false
        }
        None => {
            // a different source, or the same one missed too often: back to neutral
            LANG_MISSES.set(0);
            LANG_SOURCE.set(None);
            if LANG_LABEL.with_borrow(|shown| shown == "—") {
                return false;
            }
            LANG_LABEL.set("—".into());
            true
        }
    }
}

/// What timer 7 does after a layout switch was requested: `Done` when the layout changed, `Cancel` when
/// the user moved to another window meanwhile (a retry would reach the wrong editor, #1337), else `Retry`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum LangRetry {
    Done,
    Cancel,
    Retry,
}

pub(crate) fn lang_retry(before: usize, now: usize, asked: isize, current: isize) -> LangRetry {
    if now != before {
        LangRetry::Done
    } else if asked != current {
        LangRetry::Cancel
    } else {
        LangRetry::Retry
    }
}

/// Asks the app in front to switch to layout `next` (the bar's own thread cannot change another app's language).
pub(crate) unsafe fn set_lang(bar: HWND, next: HKL) {
    let w = app_window();
    let (tid, cur) = input_layout(w);
    let target = focused_window(tid, w);
    PostMessageW(target, WM_INPUTLANGCHANGEREQUEST, 0, next as isize);
    LANG_TRY.set((tid, cur as usize, next as usize, target as isize));
    SetTimer(bar, 7, 250, None);
}

pub(super) const IMC_GETCONVERSIONMODE: WPARAM = 1;
pub(super) const IMC_GETOPENSTATUS: WPARAM = 5;

pub(super) fn chinese_mode(query: impl Fn(WPARAM) -> Option<usize>) -> Option<&'static str> {
    if query(IMC_GETOPENSTATUS)? == 0 {
        return Some("英");
    }
    let conversion = query(IMC_GETCONVERSIONMODE)?;
    Some(if conversion & IME_CMODE_NATIVE as usize != 0 { "中" } else { "英" })
}

pub(crate) fn is_chinese(layout: HKL) -> bool {
    layout as usize & 0x3ff == LANG_CHINESE as usize // PRIMARYLANGID
}

// A focus transition or a real Shift release needs several fast probes: the
// keyboard hook runs before the new IME state is visible. Stable Chinese layouts
// use the same fallback cadence as other layouts. No key is recorded.
static WATCH_IME: AtomicBool = AtomicBool::new(false);
static WAKE_ON_INPUT: AtomicBool = AtomicBool::new(false);
const TRANSITION_MS: u64 = 1_200;
const IDLE_MS: u32 = 3_000;

fn claim_wake(armed: &AtomicBool) -> bool {
    armed.load(Relaxed) && armed.swap(false, Relaxed)
}

#[test]
fn only_the_first_keystroke_after_parking_posts_a_wakeup() {
    let armed = AtomicBool::new(false);
    assert!(!claim_wake(&armed));
    for _ in 0..2 {
        armed.store(true, Relaxed);
        assert_eq!((0..128).filter(|_| claim_wake(&armed)).count(), 1);
    }
}

// The keyboard hook runs on a different thread. A plain key only resumes
// polling. Shift and foreground changes still request fast transition probes.
// The status sweep also resumes polling if the post or hook fails.
pub(crate) unsafe fn wake_on_input() {
    if claim_wake(&WAKE_ON_INPUT) {
        let bar = BAR.load(Relaxed) as HWND;
        if !bar.is_null() { PostMessageW(bar, WM_TIMER, LANG_TIMER, 0); }
    }
}

pub(crate) unsafe fn shift_released() {
    if WATCH_IME.load(Relaxed) {
        let bar = BAR.load(Relaxed) as HWND;
        if !bar.is_null() { PostMessageW(bar, LANG_READY, 1, 0); }
    }
}

fn cadence(chinese: bool, drag: bool, elapsed: u64) -> u32 {
    poll_ms(chinese && elapsed < TRANSITION_MS, drag)
}

fn observe_target(source: (isize, isize), now: u64) {
    // LANG_SOURCE describes the last successful label. Missing a label must
    // not make a stable editor look like another foreground transition.
    if OBSERVED.replace(Some(source)) != Some(source) { LAST_TRANSITION.set(now); }
}

#[test]
fn unreadable_ime_does_not_renew_the_transition_window() {
    let source = (170, 0x804);
    OBSERVED.set(None);
    for now in (0..=2_000).step_by(80) {
        observe_target(source, now);
        update_language_label(&(source.0, source.1, None));
        let ms = cadence(true, false, now - LAST_TRANSITION.get());
        assert_eq!(ms, if now < TRANSITION_MS { LANG_FAST_MS } else { LANG_IDLE_MS });
    }
    observe_target((171, source.1), 2_100);
    assert_eq!(LAST_TRANSITION.get(), 2_100);
    observe_target((171, 0x404), 2_200);
    assert_eq!(LAST_TRANSITION.get(), 2_200);
}

#[test]
fn stable_chinese_layout_rests_but_dragging_keeps_fast_feedback() {
    assert_eq!(cadence(true, false, 0), LANG_FAST_MS);
    assert_eq!(cadence(true, false, TRANSITION_MS), LANG_IDLE_MS);
    assert_eq!(cadence(true, true, u64::MAX), LANG_FAST_MS);
    assert_eq!(cadence(false, false, 0), LANG_IDLE_MS);
}

/// LANG_TIMER's period. Shift switches a Chinese IME between 中 and 英 without changing the layout or the focus, and an
/// active drag hover on an elevated bar follows the held mouse: only those need the 80 ms tick; idle rests at 500 ms.
pub(crate) const LANG_FAST_MS: u32 = 80;
pub(crate) const LANG_IDLE_MS: u32 = 500;
pub(crate) fn poll_ms(chinese: bool, drag_active: bool) -> u32 {
    if chinese || drag_active { LANG_FAST_MS } else { LANG_IDLE_MS }
}

/// Let the existing status sweep cover a stationary desktop. The timer is
/// also used for non-OLE drag detection and the Explorer-less brightness OSD.
pub(crate) unsafe fn poll_parked(bar: HWND) {
    if LANG_POLL.get() == 0 {
        popups::poll_brightness_osd();
        poll_language(bar);
    }
}

pub(crate) unsafe fn poll_language(bar: HWND) {
    // A key hook can post before GetLastInputInfo reflects the key.
    let resumed = LANG_POLL.get() == 0 && !WAKE_ON_INPUT.load(Relaxed);
    let idle = if resumed { None } else { input_idle_ms() };
    let chinese = request_label(idle);
    sync_poll_rate(bar, chinese, idle);
}

unsafe fn input_idle_ms() -> Option<u32> {
    let mut input = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    (GetLastInputInfo(&mut input) != 0).then(|| {
        let ticks = windows_sys::Win32::System::SystemInformation::GetTickCount64() as u32;
        ticks.wrapping_sub(input.dwTime)
    })
}

fn can_park(elapsed: u64, idle: Option<u32>, misses: u32, needs_drag_poll: bool, brightness_idle: bool, flyout: bool) -> bool {
    !needs_drag_poll && brightness_idle && !flyout && elapsed >= TRANSITION_MS && misses == 0
        && idle.is_some_and(|ms| ms >= IDLE_MS)
}

#[test]
fn stationary_desktop_shares_status_wakeups_only_when_other_consumers_are_idle() {
    let idle = Some(IDLE_MS);
    assert!(can_park(TRANSITION_MS, idle, 0, false, true, false));
    assert!(!can_park(TRANSITION_MS - 1, idle, 0, false, true, false));
    assert!(!can_park(TRANSITION_MS, Some(IDLE_MS - 1), 0, false, true, false));
    assert!(!can_park(TRANSITION_MS, None, 0, false, true, false));
    assert!(!can_park(TRANSITION_MS, idle, 1, false, true, false));
    assert!(!can_park(TRANSITION_MS, idle, 0, true, true, false));
    assert!(!can_park(TRANSITION_MS, idle, 0, false, false, false));
    assert!(!can_park(TRANSITION_MS, idle, 0, false, true, true));
}

unsafe fn sync_poll_rate(bar: HWND, chinese: bool, idle: Option<u32>) {
    WATCH_IME.store(chinese, Relaxed);
    let elapsed = now_ms().saturating_sub(LAST_TRANSITION.get());
    let park = can_park(elapsed, idle, LANG_MISSES.get(), drop_target::needs_poll(), !popups::brightness_needs_timer(), fly::any_open());
    let ms = if park { 0 } else { cadence(chinese, drop_target::drag_active(), elapsed) };
    if LANG_POLL.get() != ms {
        if park {
            KillTimer(bar, LANG_TIMER);
        } else if SetTimer(bar, LANG_TIMER, ms, None) == 0 {
            return;
        }
        LANG_POLL.set(ms);
        WAKE_ON_INPUT.store(park, Relaxed);
    }
}

unsafe fn lang_name(target: HWND, layout: HKL) -> Option<String> {
    if is_chinese(layout) {
        let ime = ImmGetDefaultIMEWnd(target);
        if !ime.is_null() && let Some(label) = chinese_mode(|command| {
            let mut reply = 0;
            (SendMessageTimeoutW(ime, WM_IME_CONTROL, command, 0, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, 50, &mut reply) != 0).then_some(reply)
        }) {
            return Some(label.into());
        }
        return None;
    }
    Some(layout_names(layout).1)
}

static LANG_WORK: Mutex<Option<mpsc::Sender<isize>>> = Mutex::new(None);
static LANG_RESULT: Mutex<Option<(isize, isize, Option<String>)>> = Mutex::new(None);
static LANG_BUSY: AtomicBool = AtomicBool::new(false);

pub(crate) unsafe fn init(bar: HWND) {
    let (tx, rx) = mpsc::channel();
    LANG_WORK.lock().unwrap_or_else(|e| e.into_inner()).replace(tx);
    let bar = bar as isize;
    thread::spawn(move || {
        while let Ok(target) = rx.recv() {
            let target = target as HWND;
            let layout = input_layout(target).1;
            let label = lang_name(target, layout);
            LANG_RESULT.lock().unwrap_or_else(|e| e.into_inner()).replace((target as isize, layout as isize, label));
            if PostMessageW(bar as HWND, LANG_READY, 0, 0) == 0 {
                LANG_BUSY.store(false, Relaxed);
            }
        }
    });
}

pub(crate) unsafe fn stop() {
    WAKE_ON_INPUT.store(false, Relaxed);
    LANG_WORK.lock().unwrap_or_else(|e| e.into_inner()).take();
}

pub(crate) unsafe fn refresh_lang() {
    LAST_TRANSITION.set(now_ms());
    let chinese = request_label(None);
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() { sync_poll_rate(bar, chinese, None); }
}

// A stable, idle IME still needs a periodic fallback for programmatic
// changes. Focus, Shift, failed queries and actual input bypass this gate.
fn can_defer_ime(stable_ms: u64, since_query: u64, idle_ms: Option<u32>, misses: u32) -> bool {
    stable_ms >= TRANSITION_MS && since_query < u64::from(IDLE_MS) && misses == 0
        && idle_ms.is_some_and(|idle| idle >= IDLE_MS)
}

#[test]
fn idle_ime_keeps_a_fallback_and_resumes_immediately() {
    assert!(can_defer_ime(5000, 500, Some(4000), 0));
    assert!(!can_defer_ime(5000, 3000, Some(8000), 0));
    assert!(!can_defer_ime(0, 500, Some(4000), 0));
    assert!(!can_defer_ime(5000, 500, Some(10), 0));
    assert!(!can_defer_ime(5000, 500, Some(4000), 1));
    assert!(!can_defer_ime(5000, 500, None, 0));
}

/// The timer can choose its cadence from this same foreground/layout sample.
unsafe fn request_label(idle: Option<u32>) -> bool {
    follow_in_picker(); // before the skip below: Win+Space in the open menu leaves the app's own layout as it was
    let target = lang_target();
    let layout = input_layout(target).1;
    // Non-IME layouts cannot change their indicator without target or HKL changing; skip idle worker wakeups.
    let chinese = is_chinese(layout);
    let now = now_ms();
    let source = (target as isize, layout as isize);
    observe_target(source, now);
    if LANG_SOURCE.get() == Some(source) {
        if !chinese { return false; }
        // A parked timer gets just one chance per sweep. Don't skip it on
        // sub-millisecond phase jitter between two consecutive 3 s pulses.
        let since_query = now.saturating_sub(LAST_QUERY.get());
        if (LANG_POLL.get() != 0 || since_query < u64::from(IDLE_MS - LANG_IDLE_MS))
            && can_defer_ime(now.saturating_sub(LAST_TRANSITION.get()), since_query, idle, LANG_MISSES.get()) {
            return true;
        }
    }
    if LANG_BUSY.swap(true, Relaxed) {
        return chinese;
    }
    if LANG_WORK.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|tx| tx.send(target as isize).is_err()) {
        LANG_BUSY.store(false, Relaxed);
    } else {
        LAST_QUERY.set(now);
    }
    chinese
}

pub(crate) unsafe fn lang_ready(bar: HWND) {
    LANG_BUSY.store(false, Relaxed);
    let Some(result) = LANG_RESULT.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        refresh_lang();
        return;
    };
    let target = lang_target();
    let layout = input_layout(target).1;
    let source = (result.0, result.1);
    if source != (target as isize, layout as isize) {
        refresh_lang();
        return;
    }
    update_own_switch(source);
    let changed = profile::update(layout);
    if changed { LANG_SOURCE.set(None); }
    let label_changed = update_language_label(&result);
    sync_poll_rate(bar, is_chinese(layout), input_idle_ms());
    if label_changed || changed {
        InvalidateRect(bar, null(), 0);
    }
}

thread_local! {
    pub(crate) static LANG_LABEL: RefCell<String> = const { RefCell::new(String::new()) };
    pub(super) static LANG_SOURCE: Cell<Option<(isize, isize)>> = const { Cell::new(None) };
    static OBSERVED: Cell<Option<(isize, isize)>> = const { Cell::new(None) };
    static LAST_QUERY: Cell<u64> = const { Cell::new(0) };
    static LAST_TRANSITION: Cell<u64> = const { Cell::new(0) };
    static LANG_POLL: Cell<u32> = const { Cell::new(LANG_IDLE_MS) }; // the period LANG_TIMER runs at
    static LANG_MISSES: Cell<u32> = const { Cell::new(0) }; // consecutive label-less queries for LANG_SOURCE
}
