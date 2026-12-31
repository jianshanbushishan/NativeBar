//! topbar: hiding the stock Windows taskbar and bringing it back.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    // the state last asked of each Explorer taskbar window (ABM_SETSTATE): a taskbar that did not take it is not asked
    // again on every tick (#1778)
    static ASKED: RefCell<HashMap<isize, usize>> = RefCell::new(HashMap::new());
}

pub(super) unsafe fn set_state(hwnd: HWND, state: usize) {
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = hwnd;
    ab.lParam = state as isize;
    tray::appbar::send_explorer_appbar(ABM_SETSTATE, &mut ab);
}

/// The mode bits of a taskbar state: always on top and auto-hide. Explorer may answer with other bits set as well.
pub(crate) fn mode_bits(state: usize) -> usize {
    state & (ABS_ALWAYSONTOP as usize | ABS_AUTOHIDE as usize)
}

/// The state to send a taskbar to give it `want`: `None` when it reports that mode already, or when the very same state
/// was asked of it before and did not take. Every ABM_SETSTATE makes Explorer lay all its taskbars out again and show the
/// secondary ones (which it holds in "always visible" mode) back over our bars; asking once a second was the blink of
/// #1778 on a Windows 10 desktop with the Windows taskbar on all displays.
pub(crate) fn state_to_set(current: usize, want: usize, asked: Option<usize>) -> Option<usize> {
    (mode_bits(current) != mode_bits(want) && asked != Some(want)).then_some(want)
}

/// The mode bits Explorer reports for a taskbar (`ABM_GETSTATE`), 0 when it does not answer.
unsafe fn taskbar_state(hwnd: HWND) -> usize {
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = hwnd;
    tray::appbar::send_explorer_appbar(ABM_GETSTATE, &mut ab)
}

/// Puts taskbar `hwnd` into the mode `want` (auto-hide while the bar replaces it, the user's own when given back),
/// asking Explorer once for a state it does not take.
unsafe fn ask_state(hwnd: HWND, want: usize) {
    let cur = taskbar_state(hwnd);
    let asked = ASKED.with_borrow(|m| m.get(&(hwnd as isize)).copied());
    if let Some(s) = state_to_set(cur, want, asked) {
        ASKED.with_borrow_mut(|m| { m.insert(hwnd as isize, s); });
        set_state(hwnd, s);
    } else if mode_bits(cur) == mode_bits(want) {
        ASKED.with_borrow_mut(|m| { m.remove(&(hwnd as isize)); }); // it took it: a later change may be asked again
    }
}

/// Hides Explorer's taskbars the bar replaces, and puts each of them in auto-hide first: the primary alone was, so on
/// Windows 10 with the Windows taskbar on all displays the secondary ones stayed "always visible" and Explorer showed
/// them back over our bars, fighting over the work area (#1778).
pub(super) unsafe fn hide_taskbar() {
    if CLOSING.load(Relaxed) { return; }
    let targets = ours_to_hide();
    // With NativeBarHost there may be no Explorer at startup. Capture its actual
    // mode before the first later ABM_SETSTATE, including TaskbarCreated.
    if OLD_STATE.get().is_none() && !targets.is_empty() {
        OLD_STATE.set(remember_taskbar_state());
        if OLD_STATE.get().is_none() { return; }
    }
    for t in targets {
        ask_state(t, ABS_AUTOHIDE as usize);
        if IsWindowVisible(t) != 0 {
            // Never let a stalled Explorer hang our own message loop.
            if startup::standalone() { ShowWindowAsync(t, SW_HIDE); }
            else { ShowWindow(t, SW_HIDE); }
        }
    }
}

/// Gives one taskbar window the user's mode back and shows it: on the way out, and on a monitor that no longer gets our
/// bar (that monitor's Explorer taskbar was in auto-hide while we covered it).
pub(super) unsafe fn give_back(hwnd: HWND, state: Option<usize>) {
    if let Some(s) = state { ask_state(hwnd, s); }
    if startup::standalone() { ShowWindowAsync(hwnd, SW_SHOWNA); }
    else { ShowWindow(hwnd, SW_SHOWNA); }
}

/// Explorer's taskbars the bar replaces: the other monitors' ones while it has bars there (a display without a taskbar
/// counts as one), and on a display without a taskbar always.
pub(super) unsafe fn ours_to_hide() -> Vec<HWND> {
    let all = second::enabled();
    tray().into_iter().enumerate().filter(|&(i, t)| !t.is_null() && (i == 0 || all || second::on_bar_monitor(t))).map(|(_, t)| t).collect()
}

pub(super) fn taskbar_state_file() -> PathBuf {
    appdata_file("nativebar-taskbar-state.txt")
}

/// The taskbar mode (always on top / auto-hide bits) the user had before the bar hid it. It lives in a file so that
/// `--restore` (NativeBarHost's watchdog after a crash) puts back the user's own mode, not the Windows default.
pub(super) fn saved_taskbar_state() -> Option<usize> {
    std::fs::read_to_string(taskbar_state_file()).ok()?.trim().parse().ok()
}

pub(super) fn forget_taskbar_state() {
    let _ = std::fs::remove_file(taskbar_state_file());
}

/// At start: the mode to give back later. A file left by a crashed run wins (explorer's current mode is then our own
/// auto-hide); otherwise the current mode is the user's and is written down. No taskbar yet: defer capture.
pub(super) unsafe fn remember_taskbar_state() -> Option<usize> {
    if let Some(s) = saved_taskbar_state() {
        return Some(s);
    }
    let tb = tray()[0];
    if tb.is_null() {
        return None;
    }
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = tb;
    let s = tray::appbar::send_explorer_appbar(ABM_GETSTATE, &mut ab);
    let _ = std::fs::write(taskbar_state_file(), s.to_string());
    Some(s)
}

pub(super) unsafe fn show_taskbar(state: Option<usize>) {
    let tb = tray()[0];
    if tb.is_null() {
        if nativebar_common::shell_mode::active() { return; } // NativeBarHost verifies the hand-off before closing its desktop.
        // No explorer taskbar (rs-shell): start explorer to bring back the native taskbar (#302).
        let _ = nativebar_common::proc::start_shell_explorer();
        return;
    }
    for t in tray().into_iter().filter(|t| !t.is_null()) {
        give_back(t, state);
    }
}

/// `--restore`: what a killed bar left behind. Its strips go first, as when the bar closes: Explorer reserves the room of
/// its own taskbars when they leave auto-hide, and the whole screen set after that let maximized windows cover them
/// (#2244). A bar that closed by itself left no file and has given the room back already.
pub(super) unsafe fn restore_taskbar() {
    let saved = saved_taskbar_state();
    if saved.is_some() || tray()[0].is_null() {
        let [l, t, r, b] = barmon::rect();
        set_work_area(RECT { left: l, top: t, right: r, bottom: b });
        second::restore_work_areas();
    }
    // A late Explorer that NativeBar never hid owns its own auto-hide mode.
    show_taskbar(recovery_mode(saved, nativebar_common::shell_mode::active()));
    forget_taskbar_state();
}

fn recovery_mode(saved: Option<usize>, standalone: bool) -> Option<usize> {
    saved.or((!standalone).then_some(ABS_ALWAYSONTOP as usize))
}

// explorer re-shows its taskbar on hover / restart; hide it again
pub(super) unsafe fn hide_taskbar_if_shown() {
    if CLOSING.load(Relaxed) {
        return;
    }
    if ours_to_hide().into_iter().any(|t| IsWindowVisible(t) != 0) {
        hide_taskbar();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AUTOHIDE: usize = ABS_AUTOHIDE as usize;
    const ALWAYS: usize = ABS_ALWAYSONTOP as usize;

    #[test]
    fn standalone_handoff_never_invents_a_mode_for_a_late_explorer() {
        assert_eq!(recovery_mode(None, true), None);
        assert_eq!(recovery_mode(None, false), Some(ALWAYS));
        for mode in [0, AUTOHIDE, ALWAYS, ALWAYS | AUTOHIDE] {
            assert_eq!(recovery_mode(Some(mode), true), Some(mode));
            assert_eq!(recovery_mode(Some(mode), false), Some(mode));
        }
    }

    #[test]
    fn only_the_mode_bits_of_a_taskbar_state_count() {
        assert_eq!(mode_bits(0), 0);
        assert_eq!(mode_bits(AUTOHIDE), AUTOHIDE);
        assert_eq!(mode_bits(ALWAYS), ALWAYS);
        assert_eq!(mode_bits(ALWAYS | AUTOHIDE), ALWAYS | AUTOHIDE);
        assert_eq!(mode_bits(AUTOHIDE | 0x100), AUTOHIDE); // other bits Explorer may keep are not the mode
    }

    #[test]
    fn a_taskbar_already_in_auto_hide_is_not_asked_again() {
        assert_eq!(state_to_set(AUTOHIDE, AUTOHIDE, None), None);
        assert_eq!(state_to_set(AUTOHIDE | 0x100, AUTOHIDE, None), None);
        // the Windows default (always on top, no auto-hide) is not auto-hide: ask, once
        assert_eq!(state_to_set(ALWAYS, AUTOHIDE, None), Some(AUTOHIDE));
        assert_eq!(state_to_set(ALWAYS | AUTOHIDE, AUTOHIDE, None), Some(AUTOHIDE));
        assert_eq!(state_to_set(0, AUTOHIDE, None), Some(AUTOHIDE)); // no answer at all
    }

    #[test]
    fn a_taskbar_that_did_not_take_the_state_is_not_asked_every_tick() {
        // a secondary taskbar that still reports "always on top" after ABM_SETSTATE: asking again each second made
        // Explorer lay all its taskbars out again and show them over the bars (#1778)
        assert_eq!(state_to_set(ALWAYS, AUTOHIDE, Some(AUTOHIDE)), None);
        assert_eq!(state_to_set(0, AUTOHIDE, Some(AUTOHIDE)), None);
        // but giving the user's own mode back is another state: that one is sent
        assert_eq!(state_to_set(AUTOHIDE, ALWAYS, Some(AUTOHIDE)), Some(ALWAYS));
        assert_eq!(state_to_set(ALWAYS, ALWAYS, Some(AUTOHIDE)), None);
    }
}
