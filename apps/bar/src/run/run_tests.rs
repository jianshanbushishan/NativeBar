use super::desktops::index_in;
use super::hook_match::{alt_down_after, alt_recovery_mask, stuck_alt, touchpad_search_tap};
use super::synth::{
    SynthKey, arm_suppress, is_remote_desktop_window, remote_win, run_synth_cmd,
    should_probe_win, stuck_win, win_down_after,
};
use std::sync::atomic::AtomicBool;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LMENU, VK_LWIN, VK_MENU, VK_RMENU, VK_RWIN};

#[test]
fn studio_can_record_an_existing_binding_and_resolve_the_conflict() {
    use super::{hook_shortcuts::recorded_chord, sc::{self, Action::*, MOD_ALT, MOD_CONTROL, MOD_WIN, Shortcut}};
    let mut table = sc::defaults();
    let key = ShellQuick.default();
    let pressed = recorded_chord(&table, key.mods, key.vk, true).unwrap();
    assert_eq!(sc::conflict_for(ShellSearch, Shortcut::unpack(pressed.pack()), &table, false), Some(ShellQuick));
    let custom = Shortcut::new(MOD_CONTROL | MOD_ALT, b'J' as u32);
    table[ShellQuick as usize] = custom;
    assert_eq!(recorded_chord(&table, custom.mods, custom.vk, false), Some(custom));
    assert_eq!(recorded_chord(&table, key.mods, key.vk, true), None);
    table[ShellQuick as usize] = sc::NONE;
    assert_eq!(recorded_chord(&table, custom.mods, custom.vk, true), None);
    assert_eq!(recorded_chord(&table, MOD_WIN, VK_LWIN as u32, true), None);
    for vk in [b'Q' as u32, b'0' as u32] {
        assert_eq!(recorded_chord(&table, MOD_WIN, vk, true), Some(Shortcut::new(MOD_WIN, vk)));
        assert_eq!(recorded_chord(&table, MOD_WIN, vk, false), None);
    }
    table[ShellSearch as usize] = sc::NONE;
    assert_eq!(recorded_chord(&table, MOD_WIN, b'Q' as u32, true), None);
}

#[test]
fn window_chords_are_standalone_only_and_obey_recording_and_existing_overrides() {
    use super::{hook_shortcuts::recorded_chord, sc::{self, Action::*, MOD_CONTROL, MOD_WIN, Shortcut}};
    use crate::snap::shortcut;
    let mut table = sc::defaults();
    for (a, label) in [
        (ShellSnapLeft, "Win+Left"), (ShellSnapRight, "Win+Right"),
        (ShellMaximize, "Win+Up"), (ShellRestore, "Win+Down"),
        (ShellMonitorLeft, "Win+Shift+Left"), (ShellMonitorRight, "Win+Shift+Right"),
        (ShellMinimizeAll, "Win+M"), (ShellMinimizeOthers, "Win+Home"), (ShellLayouts, "Win+Z"),
    ] {
        let key = a.default();
        assert_eq!(key.format(), label);
        assert_eq!(shortcut(&table, key.mods, key.vk, false), None);
        assert_eq!(shortcut(&table, key.mods, key.vk, true), Some(a as usize));
        assert_eq!(recorded_chord(&table, key.mods, key.vk, true), Some(key));
        table[ShellOpenFiles as usize] = key;
        assert_eq!(shortcut(&table, key.mods, key.vk, true), None);
        table[ShellOpenFiles as usize] = ShellOpenFiles.default();
        let custom = Shortcut::new(MOD_CONTROL, 0x74);
        table[a as usize] = custom;
        assert_eq!(shortcut(&table, key.mods, key.vk, true), None);
        assert_eq!(shortcut(&table, custom.mods, custom.vk, true), Some(a as usize));
        assert_eq!(shortcut(&table, custom.mods, custom.vk, false), None);
        table[a as usize] = sc::NONE;
        assert_eq!(shortcut(&table, custom.mods, custom.vk, true), None);
        assert_eq!(shortcut(&table, key.mods, key.vk, true), None);
        table[a as usize] = key;
    }
    for arrow in [0x25, 0x27] {
        assert_eq!(shortcut(&table, MOD_CONTROL | MOD_WIN, arrow, true), None);
    }
}

#[test]
fn touchpad_search_tap_is_win_ctrl_shift_only() {
    use super::sc::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
    assert!(touchpad_search_tap(MOD_WIN | MOD_CONTROL | MOD_SHIFT));
    assert!(!touchpad_search_tap(MOD_WIN | MOD_CONTROL | MOD_SHIFT | MOD_ALT));
    assert!(!touchpad_search_tap(MOD_CONTROL | MOD_SHIFT));
    assert!(!touchpad_search_tap(MOD_WIN | MOD_SHIFT));
    assert!(!touchpad_search_tap(MOD_WIN | MOD_CONTROL));
}

#[test]
fn match_touchpad_gesture_classifies_injected_chords_and_guards() {
    use super::{VK_F22, VK_LEFT, VK_RIGHT, VK_TAB};
    use super::hook_match::{TouchpadGesture, match_touchpad_gesture};
    use super::sc::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};

    // 3/4-finger tap: Win+Ctrl+Shift+F22 -> Search regardless of Explorer state
    let search_mods = MOD_WIN | MOD_CONTROL | MOD_SHIFT;
    assert_eq!(match_touchpad_gesture(VK_F22 as u32, search_mods, false, true, false), Some(TouchpadGesture::Search));
    assert_eq!(match_touchpad_gesture(VK_F22 as u32, search_mods, false, false, false), Some(TouchpadGesture::Search));
    assert_eq!(match_touchpad_gesture(VK_F22 as u32, MOD_WIN | MOD_SHIFT, false, false, false), None);
    assert_eq!(match_touchpad_gesture(VK_F22 as u32, search_mods | MOD_ALT, false, false, false), None);

    // 3/4-finger swipe down: Win+D -> ShowDesktop (both with and without Explorer; extra mods excluded)
    assert_eq!(match_touchpad_gesture(b'D' as u32, MOD_WIN, false, true, false), Some(TouchpadGesture::ShowDesktop));
    assert_eq!(match_touchpad_gesture(b'D' as u32, MOD_WIN, false, false, false), Some(TouchpadGesture::ShowDesktop));
    assert_eq!(match_touchpad_gesture(b'D' as u32, MOD_WIN | MOD_CONTROL, false, false, false), None);
    assert_eq!(match_touchpad_gesture(b'D' as u32, MOD_WIN | MOD_SHIFT, false, false, false), None);
    assert_eq!(match_touchpad_gesture(b'D' as u32, MOD_WIN | MOD_ALT, false, false, false), None);
    assert_eq!(match_touchpad_gesture(b'D' as u32, 0, false, false, false), None);

    // 3/4-finger swipe up: Win+Tab -> TaskView only when Explorer is absent
    assert_eq!(match_touchpad_gesture(VK_TAB as u32, MOD_WIN, false, false, false), Some(TouchpadGesture::TaskView));
    assert_eq!(match_touchpad_gesture(VK_TAB as u32, MOD_WIN, false, true, false), None);
    assert_eq!(match_touchpad_gesture(VK_TAB as u32, MOD_WIN | MOD_SHIFT, false, false, false), None);
    assert_eq!(match_touchpad_gesture(VK_TAB as u32, MOD_WIN | MOD_CONTROL, false, false, false), None);
    assert_eq!(match_touchpad_gesture(VK_TAB as u32, MOD_ALT, false, false, false), None);

    // 4-finger swipe left/right (virtual desktops) stays untouched
    assert_eq!(match_touchpad_gesture(VK_LEFT as u32, MOD_WIN | MOD_CONTROL, false, false, false), None);
    assert_eq!(match_touchpad_gesture(VK_RIGHT as u32, MOD_WIN | MOD_CONTROL, false, false, false), None);

    // Remote desktop / VM foreground and own SendInput probe never hijack gestures
    for (vk, mods) in [(VK_F22 as u32, search_mods), (b'D' as u32, MOD_WIN), (VK_TAB as u32, MOD_WIN)] {
        assert_eq!(match_touchpad_gesture(vk, mods, true, false, false), None);
        assert_eq!(match_touchpad_gesture(vk, mods, false, false, true), None);
    }
}

#[test]
fn injected_gesture_step_suppresses_repeats_and_handles_out_of_order_releases() {
    use super::VK_TAB;
    use super::hook_match::{InjectedAction, TouchpadGesture, match_touchpad_gesture, step_injected_gesture};
    use super::sc::MOD_WIN;
    use std::sync::atomic::AtomicU32;

    let swallowed = AtomicU32::new(0);
    let mask_win = AtomicBool::new(false);
    let step = |vk: u32, down: bool, mods: u32, explorer_up: bool| {
        let g = match_touchpad_gesture(vk, mods, false, explorer_up, false);
        step_injected_gesture(&swallowed, &mask_win, vk, down, g)
    };

    // Normal swipe down with auto-repeat: triggers once, swallows repeat and key-up, masks Win release
    assert_eq!(step(VK_LWIN as u32, true, 0, true), InjectedAction::Pass);
    assert_eq!(step(b'D' as u32, true, MOD_WIN, true), InjectedAction::Trigger(TouchpadGesture::ShowDesktop));
    assert_eq!(step(b'D' as u32, true, MOD_WIN, true), InjectedAction::Swallow);
    assert_eq!(step(b'D' as u32, false, MOD_WIN, true), InjectedAction::Swallow);
    assert_eq!(step(VK_LWIN as u32, false, 0, true), InjectedAction::MaskWinRelease);
    // Synthetic Win release from masked_release passes through without looping
    assert_eq!(step(VK_LWIN as u32, false, 0, true), InjectedAction::Pass);

    // Out-of-order release: Win up arrives before D up, yet D up is still swallowed
    assert_eq!(step(VK_LWIN as u32, true, 0, false), InjectedAction::Pass);
    assert_eq!(step(b'D' as u32, true, MOD_WIN, false), InjectedAction::Trigger(TouchpadGesture::ShowDesktop));
    assert_eq!(step(VK_LWIN as u32, false, 0, false), InjectedAction::MaskWinRelease);
    assert_eq!(step(b'D' as u32, false, 0, false), InjectedAction::Swallow);
    assert_eq!(step(b'D' as u32, false, 0, false), InjectedAction::Pass);

    // Lost key-up followed by a new swipe: Win down resets stale swallowed key so the next swipe fires
    assert_eq!(step(VK_LWIN as u32, true, 0, false), InjectedAction::Pass);
    assert_eq!(step(VK_TAB as u32, true, MOD_WIN, false), InjectedAction::Trigger(TouchpadGesture::TaskView));
    assert_eq!(step(VK_LWIN as u32, true, 0, false), InjectedAction::Pass);
    assert_eq!(step(VK_TAB as u32, true, MOD_WIN, false), InjectedAction::Trigger(TouchpadGesture::TaskView));
    assert_eq!(step(VK_TAB as u32, false, MOD_WIN, false), InjectedAction::Swallow);
    assert_eq!(step(VK_LWIN as u32, false, 0, false), InjectedAction::MaskWinRelease);
}

#[test]
fn send_synth_is_nonblocking_and_respects_blocked_and_unavailable_states() {
    use super::synth::{SynthKey, send_synth};
    let (tx, rx) = std::sync::mpsc::sync_channel(2);
    let lwin = SynthKey::Release { vk: VK_LWIN, extended: true };
    let rwin = SynthKey::Release { vk: VK_RWIN, extended: true };
    assert!(!send_synth(None, false, lwin), "uninitialized worker falls back to real release");
    assert!(!send_synth(Some(&tx), true, lwin), "UIPI-blocked foreground falls back to real release");
    assert!(send_synth(Some(&tx), false, SynthKey::Mask { tag: 0 }));
    assert!(send_synth(Some(&tx), false, lwin));
    assert!(!send_synth(Some(&tx), false, rwin), "full channel must not block");
    assert_eq!(rx.recv().unwrap(), SynthKey::Mask { tag: 0 });
    assert_eq!(rx.recv().unwrap(), lwin);
    drop(rx);
    assert!(!send_synth(Some(&tx), false, lwin), "disconnected worker falls back to real release");
}

#[test]
fn probe_skips_auto_repeat_and_normal_desktop() {
    assert!(!should_probe_win(false, false, false));
    assert!(!should_probe_win(true, true, true));
    assert!(should_probe_win(true, false, false));
    assert!(should_probe_win(false, true, false));
}

#[test]
fn a_win_key_the_remote_client_leaves_opens_our_start() {
    // feeds (taken by the client, Win, down, auto-repeat) events and says whether Start opened
    let run = |keys: &[(bool, bool, bool, bool)]| {
        keys.iter().fold((false, false), |(alone, opened), &(taken, win, down, repeat)| {
            let (alone, start) = remote_win(taken, win, down, repeat, alone);
            (alone, opened || start)
        }).1
    };
    let (down, held, up) = ((false, true, true, false), (false, true, true, true), (false, true, false, false));
    assert!(run(&[down, up]));
    assert!(run(&[down, held, held, up]));
    assert!(!run(&[(true, true, true, false), (true, true, false, false)]), "the client took Win");
    assert!(!run(&[(true, true, true, false), up]), "the client took only the press");
    assert!(!run(&[down, (false, false, true, false), (false, false, false, false), up]), "Win+key");
    assert!(!run(&[down, (false, false, true, false), held, up]), "a repeat after Win+key");
    assert!(!run(&[up]), "Win was pressed before the client came to the front");
}

#[test]
fn a_win_release_over_a_remote_client_clears_only_its_swallowed_press() {
    use super::*;
    // Both Win presses and K were swallowed locally. Focus moved to a VM before the Win releases.
    let k = KBDLLHOOKSTRUCT { vkCode: b'K' as u32, ..Default::default() };
    SWALLOWED_KEYS.with_borrow_mut(|keys| keys.push(k.vkCode));
    REMOTE_FG.store(true, Relaxed);
    SWALLOWED_WIN.store(3, Relaxed);
    let remaining = [VK_LWIN, VK_RWIN].map(|vk| {
        let k = KBDLLHOOKSTRUCT { vkCode: vk as u32, flags: LLKHF_UP, ..Default::default() };
        unsafe { kb_hook(0, WM_KEYUP as _, &k as *const _ as LPARAM) };
        SWALLOWED_WIN.load(Relaxed)
    });
    REMOTE_FG.store(false, Relaxed);
    SWALLOWED_WIN.store(0, Relaxed);
    assert_eq!(remaining, [2, 0]);

    // Win was released first. Don't pass a repeat to the app and then swallow its key-up.
    let pair = [WM_KEYDOWN, WM_KEYUP].map(|msg| unsafe { kb_hook(0, msg as _, &k as *const _ as LPARAM) });
    assert_eq!(pair, [1, 1]);
    assert!(SWALLOWED_KEYS.with_borrow(|keys| keys.is_empty()));
}

#[test]
fn stock_start_suppress_window_arms_when_blocked_or_fullscreen() {
    assert_eq!(arm_suppress(1000, true, false), 0);
    assert_eq!(arm_suppress(1000, false, false), 2200);
    assert_eq!(arm_suppress(1000, true, true), 2200);
}

#[test]
fn only_a_released_win_key_is_stuck() {
    assert_eq!(stuck_win(0, 1), 1);
    assert_eq!(stuck_win(1, 1), 0); // really held
    assert_eq!(stuck_win(2, 3), 1);
    assert_eq!(stuck_win(1, 0), 0); // Windows cannot say (an elevated app in front)
}

#[test]
fn win_down_clears_on_release_and_win_l() {
    let m = win_down_after(0, VK_LWIN as u32, true);
    assert_eq!(m, 1);
    assert_eq!(win_down_after(m, b'E' as u32, true), 1);
    assert_eq!(win_down_after(m, b'L' as u32, true), 0); // Win+L goes to Secure Desktop
    assert_eq!(win_down_after(0, b'L' as u32, true), 0);
    let both = win_down_after(m, VK_RWIN as u32, true);
    assert_eq!(win_down_after(both, VK_LWIN as u32, false), 2);
}

#[test]
fn alt_down_and_stuck_alt_cover_lalt_ralt_release_stuck_stale_and_guards() {
    let m = alt_down_after(0, VK_LMENU as u32, true);
    assert_eq!(m, 1);
    assert_eq!(alt_down_after(m, b'A' as u32, true), 1);
    let both = alt_down_after(m, VK_RMENU as u32, true);
    assert_eq!(both, 3);
    assert_eq!(alt_down_after(both, VK_LMENU as u32, false), 2);
    assert_eq!(alt_down_after(2, VK_RMENU as u32, false), 0);
    assert_eq!(alt_down_after(both, VK_MENU as u32, false), 0);
    assert_eq!(alt_down_after(0, VK_MENU as u32, true), 0);

    // Stuck-in-system vs held vs stale-in-hook
    assert_eq!(stuck_alt(0, 1), 1);
    assert_eq!(stuck_alt(0, 2), 2);
    assert_eq!(stuck_alt(0, 3), 3);
    assert_eq!(stuck_alt(1, 1), 0); // LAlt genuinely held
    assert_eq!(stuck_alt(2, 2), 0); // RAlt genuinely held
    assert_eq!(stuck_alt(2, 3), 1); // RAlt held, LAlt stuck
    assert_eq!(stuck_alt(1, 0), 0); // stale-in-hook (both up in system)
    assert_eq!(stuck_alt(3, 0), 0);

    // Recovery guards: AltGr (Ctrl+RAlt), remote desktop, and active switcher
    assert_eq!(alt_recovery_mask(0, 1, false, false, false), 1);
    assert_eq!(alt_recovery_mask(0, 2, false, false, false), 2);
    assert_eq!(alt_recovery_mask(0, 2, true, false, false), 0); // leave AltGr alone
    assert_eq!(alt_recovery_mask(0, 3, true, false, false), 1); // recover LAlt even while Ctrl is held
    assert_eq!(alt_recovery_mask(0, 1, false, true, false), 0); // leave remote desktop alone
    assert_eq!(alt_recovery_mask(0, 1, false, false, true), 0); // leave active Alt+Tab alone
    assert_eq!(alt_recovery_mask(1, 0, false, false, false), 0); // stale hook state does not queue a release
}

#[test]
fn finds_desktop_index() {
    let ids = [[1u8; 16], [2; 16], [3; 16]].concat();
    assert_eq!(index_in(&ids, &[2; 16]), Some((1, 3)));
    assert_eq!(index_in(&ids, &[9; 16]), None);
}

#[test]
fn detects_remote_desktop_and_vm_windows_without_catching_dialogs_or_local_apps() {
    // Microsoft RDP (mstsc / msrdc): live session matches, connection dialog does not
    assert!(is_remote_desktop_window("TscShellContainerClass", "mstsc.exe"));
    assert!(is_remote_desktop_window("TscShellContainerClass", "msrdc.exe"));
    assert!(!is_remote_desktop_window("#32770", "mstsc.exe"));

    // Sunlogin and other remote desktop / VM clients (case-insensitive exe names)
    for (cls, exe) in [
        ("SunloginRemoteWnd", "SunloginClient.exe"),
        ("OrayWnd", "OrayRemote.exe"),
        ("ToDeskWnd", "ToDesk.exe"),
        ("AnyDeskWnd", "AnyDesk.exe"),
        ("FLUTTER_RUNNER_WIN32_WINDOW", "rustdesk.exe"),
        ("TV_CClientWindowClass", "TeamViewer.exe"),
        ("ParsecWnd", "parsecd.exe"),
        ("SDL_app", "Moonlight.exe"),
        ("VMUIFrame", "vmware.exe"),
        ("VMPlayerFrame", "vmplayer.exe"),
        ("QWidget", "VirtualBoxVM.exe"),
        ("HwndWrapper[vmconnect.exe]", "vmconnect.exe"),
        ("SDL_app", "qemu-system-x86_64.exe"),
    ] {
        assert!(is_remote_desktop_window(cls, exe), "expected match for {cls} / {exe}");
    }

    // Standard dialogs on remote clients and ordinary local apps stay local
    assert!(!is_remote_desktop_window("#32770", "SunloginClient.exe"));
    assert!(!is_remote_desktop_window("#32768", "ToDesk.exe"));
    assert!(!is_remote_desktop_window("Chrome_WidgetWin_1", "chrome.exe"));
    assert!(!is_remote_desktop_window("CabinetWClass", "explorer.exe"));
    assert!(!is_remote_desktop_window("QWidget", "obs64.exe"));
}

#[test]
fn win_digits_are_ours_until_turned_off() {
    use super::hook_match::win_digit;
    use crate::i18n::shortcuts as sc;
    for (i, vk) in (b'1'..=b'9').enumerate() {
        assert_eq!(win_digit(sc::MOD_WIN, vk as u32, false), Some(i));
        assert_eq!(win_digit(sc::MOD_WIN, vk as u32, true), None);
        for more in [sc::MOD_CONTROL, sc::MOD_ALT, sc::MOD_SHIFT] {
            assert_eq!(win_digit(sc::MOD_WIN | more, vk as u32, false), None);
        }
        assert_eq!(win_digit(0, vk as u32, false), None);
    }
    assert_eq!(win_digit(sc::MOD_WIN, b'0' as u32, false), None);
}

#[test]
fn volume_keys_are_ours_until_turned_off() {
    use super::hook_match::volume_key;
    use super::{VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP};
    for (i, vk) in [VK_VOLUME_UP, VK_VOLUME_DOWN, VK_VOLUME_MUTE].into_iter().enumerate() {
        assert_eq!(volume_key(vk as u32, false), Some(i));
        assert_eq!(volume_key(vk as u32, true), None);
    }
    assert_eq!(volume_key(b'A' as u32, false), None);
}

#[test]
fn shell_hotkeys_follow_config_including_terminal() {
    use super::hook_match::{ShellHook, match_shell_hook};
    use crate::i18n::shortcuts::{defaults, Action, Shortcut, MOD_ALT, MOD_CONTROL, MOD_WIN, NONE};
    let t = defaults();
    assert_eq!(match_shell_hook(&t, MOD_WIN, b'E' as u32), Some(ShellHook::Files));
    assert_eq!(match_shell_hook(&t, MOD_WIN, b'D' as u32), Some(ShellHook::Desktop));
    assert_eq!(match_shell_hook(&t, MOD_WIN, b'I' as u32), Some(ShellHook::Settings));
    assert_eq!(match_shell_hook(&t, MOD_WIN, b'T' as u32), Some(ShellHook::Terminal));
    assert_eq!(match_shell_hook(&t, MOD_WIN | MOD_ALT, b'T' as u32), None);
    assert_eq!(match_shell_hook(&t, MOD_CONTROL | MOD_ALT, b'T' as u32), None);

    let mut custom = t;
    custom[Action::ShellOpenTerminal as usize] = Shortcut::new(MOD_CONTROL | MOD_ALT, b'K' as u32);
    assert_eq!(match_shell_hook(&custom, MOD_CONTROL | MOD_ALT, b'K' as u32), Some(ShellHook::Terminal));
    assert_eq!(match_shell_hook(&custom, MOD_WIN, b'T' as u32), None);

    let mut off = t;
    off[Action::ShellOpenTerminal as usize] = NONE;
    assert_eq!(match_shell_hook(&off, MOD_WIN, b'T' as u32), None);

    use super::hook_match::owns_shell_hook;
    assert!(!owns_shell_hook(ShellHook::Files, true, false));
    assert!(owns_shell_hook(ShellHook::Files, true, true));
    for standalone in [false, true] {
        assert!(owns_shell_hook(ShellHook::Files, false, standalone));
        assert!(owns_shell_hook(ShellHook::Desktop, true, standalone));
        assert!(owns_shell_hook(ShellHook::Terminal, true, standalone));
    }
    custom[Action::ShellOpenFiles as usize] = Shortcut::new(MOD_CONTROL | MOD_ALT, b'E' as u32);
    assert_eq!(match_shell_hook(&custom, MOD_WIN, b'E' as u32), None);
    assert_eq!(match_shell_hook(&custom, MOD_CONTROL | MOD_ALT, b'E' as u32), Some(ShellHook::Files));
    off[Action::ShellOpenFiles as usize] = NONE;
    assert_eq!(match_shell_hook(&off, MOD_WIN, b'E' as u32), None);
}

#[test]
fn show_desktop_shortcut_picks_primary_only_when_opted_in() {
    use super::hook_match::{ShellHook, match_shell_hook, owns_shell_hook};
    use crate::i18n::shortcuts::{defaults, Action, Shortcut, MOD_CONTROL, MOD_SHIFT, MOD_WIN, NONE};
    use nativebar_common::desktop::{shortcut_action, toggle, toggle_primary};
    let all: fn() = toggle;
    let primary: fn() = toggle_primary;
    // default Win+D and a user's remap both reach the Desktop hook, which the bar owns
    let t = defaults();
    let mut remap = t;
    remap[Action::ShellShowDesktop as usize] = Shortcut::new(MOD_CONTROL | MOD_SHIFT, b'M' as u32);
    for (table, cur, vk) in [(&t, MOD_WIN, b'D' as u32), (&remap, MOD_CONTROL | MOD_SHIFT, b'M' as u32)] {
        let hook = match_shell_hook(table, cur, vk);
        assert_eq!(hook, Some(ShellHook::Desktop));
        assert!(owns_shell_hook(hook.unwrap(), true, false));
    }
    assert_eq!(match_shell_hook(&remap, MOD_WIN, b'D' as u32), None); // remapped away: Win+D is not ours
    let mut off = t;
    off[Action::ShellShowDesktop as usize] = NONE;
    assert_eq!(match_shell_hook(&off, MOD_WIN, b'D' as u32), None);
    // the hook's worker dispatches through this selector: every monitor by default, the primary one when opted in
    assert!(std::ptr::fn_addr_eq(shortcut_action(false), all));
    assert!(std::ptr::fn_addr_eq(shortcut_action(true), primary));
    assert!(!std::ptr::fn_addr_eq(shortcut_action(false), primary));
    assert!(!std::ptr::fn_addr_eq(shortcut_action(true), all));
}

#[test]
fn bar_toggle_shortcut_is_unbound_by_default_and_matches_custom_binding() {
    use super::hook_match::matches_bar_toggle;
    use crate::i18n::shortcuts::{defaults, Action, Shortcut, MOD_ALT, MOD_CONTROL, NONE};
    let t = defaults();
    assert_eq!(t[Action::BarToggle as usize], NONE);
    assert!(!matches_bar_toggle(&t, 0, 0));
    assert!(!matches_bar_toggle(&t, MOD_CONTROL | MOD_ALT, b'B' as u32));
    let mut custom = t;
    custom[Action::BarToggle as usize] = Shortcut::new(MOD_CONTROL | MOD_ALT, b'B' as u32);
    assert!(matches_bar_toggle(&custom, MOD_CONTROL | MOD_ALT, b'B' as u32));
    assert!(!matches_bar_toggle(&custom, MOD_CONTROL, b'B' as u32));
    custom[Action::BarToggle as usize] = NONE;
    assert!(!matches_bar_toggle(&custom, MOD_CONTROL | MOD_ALT, b'B' as u32));
}

#[test]
fn panel_keys_leave_win_g_alone_and_yield_to_explorer_and_remaps() {
    use super::hook_match::{SystemKey::Panel, system_key};
    use crate::i18n::shortcuts::{self as sc, Action, Shortcut};
    let mut table = sc::ALL.map(|a| a.default());
    let panel_key = |table: &sc::Table, mods, vk, explorer| system_key(table, mods, vk, false, explorer).is_some();
    assert!(!panel_key(&table, sc::MOD_WIN, 0x47, false));
    assert!(!panel_key(&table, sc::MOD_WIN, 0x47, true));
    for key in [0x41, 0x4E, 0x50] {
        assert_eq!(system_key(&table, sc::MOD_WIN, key, true, true), Some(Panel(key as usize)));
        assert!(panel_key(&table, sc::MOD_WIN, key, false), "key {key:#x} should match without Explorer");
        assert!(!panel_key(&table, sc::MOD_WIN, key, true), "key {key:#x} should yield to Explorer");
        assert!(!panel_key(&table, sc::MOD_WIN | sc::MOD_SHIFT, key, false));
        assert!(!panel_key(&table, sc::MOD_WIN | sc::MOD_ALT, key, false));
        assert!(!panel_key(&table, sc::MOD_WIN | sc::MOD_CONTROL, key, false));
    }
    table[Action::BarHdr as usize] = Shortcut::new(sc::MOD_WIN, 0x41);
    assert!(!panel_key(&table, sc::MOD_WIN, 0x41, false));
    table[Action::BarToggle as usize] = Shortcut::new(sc::MOD_WIN, 0x4E);
    assert!(!panel_key(&table, sc::MOD_WIN, 0x4E, false));
}

#[test]
fn standalone_system_keys_follow_remaps_and_disable_without_stealing_regular_windows_defaults() {
    use super::hook_match::{SystemKey::*, system_key};
    use crate::i18n::shortcuts::{self as sc, Action::*, MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut};
    for (action, vk, effect) in [
        (ShellSearch, 0x53, Search), (ShellAbout, 0x13, Settings("ms-settings:about")),
        (ShellAccessibility, 0x55, Settings("ms-settings:easeofaccess-display")),
        (ShellQuick, 0x41, Panel(0x41)), (ShellNotifications, 0x4E, Panel(0x4E)), (ShellProject, 0x50, Panel(0x50)),
    ] {
        let mut t = sc::defaults();
        assert_eq!(system_key(&t, MOD_WIN, vk, false, true), None);
        for explorer in [false, true] {
            assert_eq!(system_key(&t, MOD_WIN, vk, true, explorer), Some(effect));
            assert_eq!(system_key(&t, MOD_WIN | MOD_SHIFT, vk, true, explorer), None);
        }
        t[action as usize] = Shortcut::new(MOD_CONTROL | MOD_SHIFT, 0x46);
        assert_eq!(system_key(&t, MOD_WIN, vk, true, false), None);
        assert_eq!(system_key(&t, MOD_CONTROL | MOD_SHIFT, 0x46, true, false), Some(effect));
        t[action as usize] = sc::NONE;
        assert_eq!(system_key(&t, MOD_WIN, vk, true, false), None);
        assert_eq!(system_key(&t, MOD_CONTROL | MOD_SHIFT, 0x46, true, false), None);
    }
}

#[test]
fn search_alias_and_tenth_button_yield_to_user_bindings() {
    use super::hook_match::{SystemKey, system_key};
    use crate::i18n::shortcuts::{self as sc, Action, MOD_WIN, Shortcut};
    let mut t = sc::defaults();
    for (vk, expected) in [(0x51, SystemKey::Search), (0x30, SystemKey::TenthButton)] {
        assert_eq!(system_key(&t, MOD_WIN, vk, false, false), None);
        assert_eq!(system_key(&t, MOD_WIN, vk, true, false), Some(expected));
        t[Action::BarToggle as usize] = Shortcut::new(MOD_WIN, vk);
        assert_eq!(system_key(&t, MOD_WIN, vk, true, false), None);
    }
    for key in [sc::NONE, Shortcut::new(MOD_WIN, 0x46)] {
        t[Action::ShellSearch as usize] = key;
        assert_eq!(system_key(&t, MOD_WIN, 0x51, true, false), None);
    }
    t[Action::ShellSearch as usize] = Action::ShellSearch.default();
    t[Action::BarToggle as usize] = Action::ShellSearch.default();
    assert_eq!(system_key(&t, MOD_WIN, 0x53, true, true), None);
}

#[test]
fn stuck_win_and_alt_recovery_never_freezes_when_blocked_or_swallows_modifiers() {
    use super::hook_match::{
        chord_needs_masked_release, drop_streak_blocks, should_swallow_on_recovery, should_swallow_win_down,
        uipi_blocks_send_input, win_recovery_mask,
    };

    // Win recovery mirrors Alt recovery: detects stuck bits, skips genuinely held, stale, and remote desktop.
    assert_eq!(win_recovery_mask(0, 1, false), 1);
    assert_eq!(win_recovery_mask(0, 2, false), 2);
    assert_eq!(win_recovery_mask(0, 3, false), 3);
    assert_eq!(win_recovery_mask(1, 1, false), 0);
    assert_eq!(win_recovery_mask(2, 3, false), 1);
    assert_eq!(win_recovery_mask(1, 0, false), 0);
    assert_eq!(win_recovery_mask(0, 1, true), 0);

    // #3152: never swallow a key when SendInput is blocked (queued == false) or when the key is a modifier.
    assert!(should_swallow_on_recovery(true, false));
    assert!(!should_swallow_on_recovery(false, false));
    assert!(!should_swallow_on_recovery(true, true));
    assert!(!should_swallow_on_recovery(false, true));

    // #3152: if SendInput is blocked AND Windows already holds Win stuck down, let hardware Win pass through to clear it.
    assert!(should_swallow_win_down(true, false));
    assert!(!should_swallow_win_down(true, true));
    assert!(!should_swallow_win_down(false, false));
    assert!(!should_swallow_win_down(false, true));

    // Fast Win+R / Win+Tab chord release before kb-synth finishes 0xE8 needs atomic masked release; once confirmed it passes through.
    assert!(chord_needs_masked_release(true, 1, 0));
    assert!(!chord_needs_masked_release(true, 1, 1));
    assert!(chord_needs_masked_release(true, 2, 1));
    assert!(!chord_needs_masked_release(false, 2, 1));
    assert!(!chord_needs_masked_release(true, 0, 0));

    // Silent-drop circuit breaker (anti-cheat/UIPI returning success from SendInput while dropping key-up).
    assert_eq!(drop_streak_blocks(false, 1), (0, false));
    assert_eq!(drop_streak_blocks(true, 0), (1, false));
    assert_eq!(drop_streak_blocks(true, 1), (2, true));
    assert_eq!(drop_streak_blocks(true, 2), (3, true));

    // UIPI SendInput rules: higher IL or same-IL UIAccess blocks non-UIAccess caller.
    const MED: u32 = 0x2000;
    const MED_PLUS: u32 = 0x2100;
    const HIGH: u32 = 0x3000;
    assert!(!uipi_blocks_send_input(MED, false, MED, false));
    assert!(!uipi_blocks_send_input(HIGH, false, MED, false));
    assert!(!uipi_blocks_send_input(HIGH, false, MED, true));
    assert!(uipi_blocks_send_input(MED, false, MED_PLUS, false));
    assert!(uipi_blocks_send_input(MED, false, HIGH, false));
    assert!(uipi_blocks_send_input(MED, false, MED, true));
    assert!(!uipi_blocks_send_input(MED, true, MED, true));
}

#[test]
fn synth_cmd_dispatches_chord_mask_and_recover_release() {
    let mut seen = Vec::new();
    assert!(run_synth_cmd(
        SynthKey::ChordMask { session: 7 },
        |tag| { seen.push(format!("mask:{tag}")); true },
        |_, _| unreachable!(),
    ));
    assert!(run_synth_cmd(
        SynthKey::RecoverRelease { vk: VK_LWIN, extended: true },
        |_| unreachable!(),
        |vk, ext| { seen.push(format!("recover:{vk}:{ext}")); true },
    ));
    assert_eq!(seen, ["mask:0".to_string(), format!("recover:{VK_LWIN}:true")]);
}
