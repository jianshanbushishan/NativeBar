//! Shortcut dispatch for the low-level keyboard hook (desktops, shell, and bar actions).

use super::*;
use super::desktops::switch_desktop;
use super::hook::held_mods;
use super::hook_match::{ShellHook, SystemKey, ctrl_esc_start, first_press, match_shell_hook, matches_bar_toggle, owns_shell_hook, system_key, win_digit};
use super::synth::{queue_mask, suppress_start};

// Studio owns its UI state on the bar thread. Publish only the recording
// window to the hook and hand off the chord as it was physically pressed.
pub(crate) const RECORDED_SHORTCUT: u32 = WM_APP + 189;
static RECORDER: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn set_recorder(owner: HWND) {
    RECORDER.store(owner as usize, Relaxed);
}

pub(super) fn recorded_chord(table: &sc::Table, mods: u32, vk: u32, standalone: bool) -> Option<sc::Shortcut> {
    if sc::is_modifier_vk(vk) { return None; }
    let assigned = sc::ALL.iter().any(|&a| a.global() && table[a as usize].matches(mods, vk));
    // Reuse the normal fallback guards for Win+Q and Win+0.
    (assigned || system_key(table, mods, vk, standalone, false).is_some()).then_some(sc::Shortcut::new(mods, vk))
}

pub(super) unsafe fn handle_shortcuts(k: &KBDLLHOOKSTRUCT, down0: bool) -> bool {
    let held = |vk: u16| GetAsyncKeyState(vk as i32) < 0;
    // Win counts as held also when it was swallowed (SendInput blocked): Windows then never saw it go down
    let held_win = || held(VK_LWIN) || held(VK_RWIN) || WIN_DOWN.load(Relaxed) != 0;
    // Win+L while Win was swallowed: Windows never sees the chord, so lock here
    if k.vkCode == b'L' as u32 && down0 && SWALLOWED_WIN.load(Relaxed) != 0 && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
        if !SWALLOWED_L.swap(true, Relaxed) {
            WIN_ALONE.store(false, Relaxed);
            CHORD_NEEDS_E8.store(false, Relaxed);
            WIN_DOWN.store(0, Relaxed);
            crate::shared::spawn(|| {
                let _ = Command::new(nativebar_common::launch::system_program("rundll32.exe")).args(["user32.dll,LockWorkStation"]).creation_flags(NO_WINDOW).spawn();
            });
        }
        return true;
    }
    // the shortcuts are the configurable ones (rust-shortcuts); snapshot the lock-free cached table once per event
    let cur = held_mods(k);
    let table = sc::cached_table();
    let is = |a: Action| table[a as usize].matches(cur, k.vkCode);
    // a key between Win/Alt down and up: no Start menu or window menu bar on release
    let eat_win = || {
        if cur & sc::MOD_WIN != 0 {
            suppress_start();
        } else {
            WIN_ALONE.store(false, Relaxed);
            if cur & sc::MOD_ALT != 0 {
                queue_mask(0);
            }
        }
    };
    let recorder = RECORDER.load(Relaxed) as HWND;
    if down0 && !recorder.is_null() && GetForegroundWindow() == recorder
        && let Some(chord) = recorded_chord(&table, cur, k.vkCode, startup::standalone())
    {
        eat_win();
        SWALLOWED_KEYS.with_borrow_mut(|keys| keys.push(k.vkCode));
        PostMessageW(recorder, RECORDED_SHORTCUT, chord.pack() as usize, 0);
        return true;
    }
    // HDR on or off (default Win+Alt+B, as in Windows, where only the Game Bar listens for it)
    if is(Action::BarHdr) {
        if first_press(&WIN_HELD, k.vkCode, down0) {
            eat_win();
            crate::quick::hdr_key();
        }
        return true;
    }
    // Taskbar Sticky Notes flyout (default Win+Alt+N)
    if is(Action::BarNotes) {
        if first_press(&WIN_HELD, k.vkCode, down0) {
            eat_win();
            PostMessageW(BAR.load(Relaxed) as HWND, BAR_NOTES, 0, 0);
        }
        return true;
    }
    // Win+1..9: the n-th app button of the bar (Windows 11 taskbar behaviour)
    if let Some(n) = win_digit(cur, k.vkCode, false) {
        if first_press(&WIN_HELD, k.vkCode, down0) {
            suppress_start(); // a key between Win down and up: no Start menu on release
            PostMessageW(BAR.load(Relaxed) as HWND, WIN_NUM, n, 0);
        }
        return true;
    }
    // Virtual desktop hotkeys (default Win+Ctrl+1..3 -> desktop 1..3, Win+` -> previous desktop)
    if startup::standalone() && let Some(id) = workspaces::shortcut(&table, cur, k.vkCode) {
        if first_press(&WIN_HELD, k.vkCode, down0) {
            eat_win();
            SWALLOWED_KEYS.with_borrow_mut(|keys| if !keys.contains(&k.vkCode) { keys.push(k.vkCode); });
            PostMessageW(BAR.load(Relaxed) as HWND, workspaces::COMMAND, id, 0);
        }
        return true;
    }
    // Keep the identity from key-down. The foreground may have changed by
    // the time the bar receives the command or opens the layout picker.
    if let Some(id) = snap::shortcut(&table, cur, k.vkCode, startup::standalone()) {
        if first_press(&WIN_HELD, k.vkCode, down0) {
            eat_win();
            SWALLOWED_KEYS.with_borrow_mut(|keys| keys.push(k.vkCode));
            let w = GetForegroundWindow();
            let command = ((pid_of(w) as usize) << 32) | id;
            PostMessageW(BAR.load(Relaxed) as HWND, snap::WINDOW_COMMAND, command, w as LPARAM);
        }
        return true;
    }
    let desktop_id = [Action::Desktop1, Action::Desktop2, Action::Desktop3]
        .into_iter()
        .enumerate()
        .find_map(|(i, a)| is(a).then_some(i))
        .or_else(|| is(Action::DesktopPrev).then_some(usize::MAX));
    if !startup::standalone() && let Some(id) = desktop_id {
        if !sc::is_modifier_vk(k.vkCode) {
            if down0 && WIN_HELD.swap(k.vkCode, Relaxed) != k.vkCode {
                eat_win();
                let need_win = cur & sc::MOD_WIN == 0;
                crate::shared::spawn(move || switch_desktop(if id == usize::MAX { PREV_DESKTOP.load(Relaxed) } else { id }, need_win));
            }
            return true;
        }
    }
    // Win+Space / Win+Shift+Space: without explorer nobody switches the keyboard layout (Alt+Shift still works, the
    // system handles that one itself). Our own Start in front: the system switcher's request never reaches the elevated
    // bar (UIPI drops it), so it is done here too (#105). Next to explorer its switcher is only the fallback (timer 7):
    // it can stop reacting to the key until explorer restarts. One input method: nothing to switch, the key goes on.
    if k.vkCode == VK_SPACE as u32 && held_win() && !held(VK_CONTROL) && !held(VK_MENU)
        && lang::takes_win_space(lang::CAN_SWITCH.load(Relaxed), system_switcher(), own_foreground(), lang::OWN_SWITCH.load(Relaxed))
    {
        if down0 {
            suppress_start(); // a key between Win down and up: no Start menu on release
            PostMessageW(BAR.load(Relaxed) as HWND, NEXT_LANG, held(VK_SHIFT) as usize, 0);
        }
        return true;
    }
    // Open files / Show desktop / Open settings / Open terminal
    // (default Win+E / Win+D / Win+I / Win+T)
    if let Some(act) = match_shell_hook(&table, cur, k.vkCode) {
        if !sc::is_modifier_vk(k.vkCode) {
            let files_default = table[Action::ShellOpenFiles as usize] == Action::ShellOpenFiles.default();
            if owns_shell_hook(act, files_default, startup::standalone()) {
                if down0 && WIN_HELD.swap(k.vkCode, Relaxed) != k.vkCode {
                    eat_win();
                    match act {
                        ShellHook::Files => { crate::shared::spawn(|| unsafe { open_files_shortcut(); }); }
                        // Show desktop: the shortcut alone may be primary-only (setting read on each press)
                        ShellHook::Desktop => { crate::shared::spawn(nativebar_common::desktop::toggle_shortcut); }
                        ShellHook::Settings => { crate::shared::spawn(|| unsafe { open(&wide("ms-settings:")); }); }
                        ShellHook::Terminal => { crate::shared::spawn(|| unsafe { open_terminal(); }); }
                    }
                }
                return true;
            }
        }
    }
    // Win+R: Run box
    if is(Action::BarRun) {
        if first_press(&WIN_HELD, k.vkCode, down0) {
            eat_win();
            run_box();
        }
        return true;
    }
    // Without Explorer, open the same window picker as the Task View button.
    if !system_task_view() && k.vkCode == VK_TAB as u32 && held_win() && !held(VK_CONTROL) && !held(VK_MENU) {
        if down0 && WIN_HELD.swap(k.vkCode, Relaxed) != k.vkCode {
            eat_win();
            PostMessageW(BAR.load(Relaxed) as HWND, WIN_TAB, 0, 0);
        }
        return true;
    }
    // Win+X: our power-user menu (the one Start's right click opens); Explorer's needs its own taskbar, which is hidden
    if is(Action::BarPowerMenu) {
        if first_press(&WIN_HELD, k.vkCode, down0) {
            eat_win();
            PostMessageW(BAR.load(Relaxed) as HWND, WIN_X, 0, 0);
        }
        return true;
    }
    // Show or hide the taskbar (unbound by default, configurable in Shortcuts, #2950)
    if matches_bar_toggle(&table, cur, k.vkCode) {
        if first_press(&WIN_HELD, k.vkCode, down0) { eat_win(); PostMessageW(BAR.load(Relaxed) as HWND, BAR_TOGGLE, 0, 0); }
        return true;
    }
    // Send UI commands to the bar and keep all URI handling off the hook thread.
    let shell_sees_win = EXPLORER_UP.load(Relaxed) && SWALLOWED_WIN.load(Relaxed) == 0;
    if let Some(key) = system_key(&table, cur, k.vkCode, startup::standalone(), shell_sees_win) {
        if first_press(&WIN_HELD, k.vkCode, down0) {
            eat_win();
            SWALLOWED_KEYS.with_borrow_mut(|keys| if !keys.contains(&k.vkCode) { keys.push(k.vkCode); });
            let bar = BAR.load(Relaxed) as HWND;
            match key {
                SystemKey::Panel(command) => { PostMessageW(bar, WIN_PANEL, command, 0); }
                SystemKey::Search => { PostMessageW(bar, WIN_START, 1, 0); }
                SystemKey::Settings(uri) => { crate::shared::spawn(move || unsafe { open(&wide(uri)); }); }
                SystemKey::TenthButton => { PostMessageW(bar, WIN_NUM, 9, 0); }
            }
        }
        return true;
    }
    // Ctrl+Esc is Windows' other key for Start: it opened the stock one, and the bar crashed (#2711)
    if ctrl_esc_start(&table, cur, k.vkCode) {
        if first_press(&WIN_HELD, k.vkCode, down0) {
            queue_mask(0); // our own input: Start may take the focus, as after Win
            PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, 0, 0);
        }
        return true;
    }
    false
}
