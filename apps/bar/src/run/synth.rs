//! Synthetic key worker, stock-Start suppression, and remote-desktop foreground detection.

use super::*;
mod stale;
pub(super) use stale::{exec_recover_release, fg_blocks_synth, recover_stuck_modifiers, track_alt_key, track_win_key};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SynthKey {
    Mask { tag: usize },
    ChordMask { session: u64 },
    Release { vk: u16, extended: bool },
    RecoverRelease { vk: u16, extended: bool },
}

/// Runs one synthetic key command on `kb-synth`.
pub(super) fn run_synth_cmd(
    cmd: SynthKey, mut mask: impl FnMut(usize) -> bool, mut release: impl FnMut(u16, bool) -> bool,
) -> bool {
    match cmd {
        SynthKey::Mask { tag } => mask(tag),
        SynthKey::ChordMask { .. } => mask(0),
        SynthKey::Release { vk, extended } | SynthKey::RecoverRelease { vk, extended } => release(vk, extended),
    }
}

static SYNTH: std::sync::OnceLock<Option<std::sync::mpsc::SyncSender<SynthKey>>> = std::sync::OnceLock::new();

/// Spawns the dedicated worker thread that runs `SendInput` off the `WH_KEYBOARD_LL` thread.
/// Called during startup via `update_remote_fg` before `SetWindowsHookExW` so `kb_hook` never spawns an OS thread
/// or calls `SendInput` synchronously, which deadlocks upstream hooks blocked in `CallNextHookEx` until `LowLevelHooksTimeout` (#1069).
fn init_synth() {
    SYNTH.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::sync_channel::<SynthKey>(16);
        std::thread::Builder::new().name("kb-synth".into()).spawn(move || {
            unsafe {
                // Keep synth ahead of busy normal-priority apps so chord masks land before fast Win releases.
                windows_sys::Win32::System::Threading::SetThreadPriority(
                    windows_sys::Win32::System::Threading::GetCurrentThread(),
                    1, // THREAD_PRIORITY_ABOVE_NORMAL
                );
            }
            for cmd in rx {
                let record = |ok: bool, is_probe: bool, suppress_on_fail: bool| {
                    if !ok {
                        SENDINPUT_BLOCKED.store(true, Relaxed);
                        if suppress_on_fail { unsafe { note_suppress(false) }; }
                    } else if !is_probe {
                        SENDINPUT_BLOCKED.store(false, Relaxed);
                    }
                };
                let is_probe = matches!(cmd, SynthKey::Mask { tag: PROBE_TAG });
                let chord_session = match cmd { SynthKey::ChordMask { session } => session, _ => 0 };
                let is_recover = matches!(cmd, SynthKey::RecoverRelease { .. });
                let suppress_on_fail = matches!(cmd, SynthKey::Release { .. } | SynthKey::ChordMask { .. });
                unsafe {
                    run_synth_cmd(
                        cmd,
                        |t| {
                            let ok = tap_e8(t);
                            if ok && chord_session != 0 { WIN_MASKED_SESSION.store(chord_session, Relaxed); }
                            record(ok, is_probe, suppress_on_fail);
                            ok
                        },
                        |vk, ext| {
                            if is_recover { return exec_recover_release(vk, ext); }
                            let ok = masked_release(vk, ext);
                            record(ok, false, suppress_on_fail);
                            ok
                        },
                    );
                }
            }
        }).ok().map(|_| tx)
    });
}

pub(super) fn send_synth(tx: Option<&std::sync::mpsc::SyncSender<SynthKey>>, blocked: bool, cmd: SynthKey) -> bool {
    if blocked {
        return false;
    }
    tx.is_some_and(|tx| tx.try_send(cmd).is_ok())
}

pub(super) fn queue_mask(tag: usize) -> bool {
    send_synth(SYNTH.get().and_then(Option::as_ref), SENDINPUT_BLOCKED.load(Relaxed), SynthKey::Mask { tag })
}

pub(super) fn queue_chord_mask(session: u64) -> bool {
    send_synth(SYNTH.get().and_then(Option::as_ref), SENDINPUT_BLOCKED.load(Relaxed), SynthKey::ChordMask { session })
}

pub(super) fn queue_release(vk: u16, extended: bool) -> bool {
    send_synth(SYNTH.get().and_then(Option::as_ref), SENDINPUT_BLOCKED.load(Relaxed), SynthKey::Release { vk, extended })
}

pub(super) fn queue_recover_release(vk: u16, extended: bool) -> bool {
    send_synth(SYNTH.get().and_then(Option::as_ref), SENDINPUT_BLOCKED.load(Relaxed), SynthKey::RecoverRelease { vk, extended })
}

pub(super) fn should_probe_win(fullscreen: bool, blocked: bool, already_down: bool) -> bool {
    !already_down && (fullscreen || blocked)
}

pub(super) fn arm_suppress(now: u64, sent: bool, fullscreen: bool) -> u64 {
    if !sent || fullscreen { now.saturating_add(1200) } else { 0 }
}

pub(crate) unsafe fn suppressing_stock_start() -> bool {
    now_ms() <= SUPPRESS_STOCK_START_UNTIL.load(Relaxed)
}

pub(crate) unsafe fn is_stock_start(w: HWND) -> bool {
    !w.is_null() && exe_of(w).to_lowercase().ends_with("\\startmenuexperiencehost.exe")
}

pub(crate) unsafe fn allow_fg(w: HWND) {
    let mut pid = 0;
    GetWindowThreadProcessId(w, &mut pid);
    if pid != 0 {
        AllowSetForegroundWindow(pid);
    }
}

pub(super) unsafe fn note_suppress(sent: bool) {
    let until = arm_suppress(now_ms(), sent, FULLSCREEN.load(Relaxed));
    if until > 0 {
        SUPPRESS_STOCK_START_UNTIL.store(until, Relaxed);
    }
}

/// A key between Win down and up, so Windows does not open its Start on the release. `CHORD_NEEDS_E8` stays armed
/// until `kb-synth` confirms `0xE8` landed for this `Win` session, so a fast release cannot race ahead of it (#3152).
pub(super) unsafe fn suppress_start() {
    WIN_ALONE.store(false, Relaxed);
    CHORD_NEEDS_E8.store(true, Relaxed);
    let queued = queue_chord_mask(WIN_SESSION.load(Relaxed));
    note_suppress(queued);
}

/// Runs an injected Precision Touchpad gesture and suppresses Start on the accompanying Win release.
pub(super) unsafe fn dispatch_touchpad_gesture(g: super::hook_match::TouchpadGesture) {
    WIN_ALONE.store(false, Relaxed);
    note_suppress(queue_mask(0));
    match g {
        super::hook_match::TouchpadGesture::Search => {
            PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, startup::standalone() as usize, 0);
        }
        super::hook_match::TouchpadGesture::Workspace(id) => {
            PostMessageW(BAR.load(Relaxed) as HWND, workspaces::COMMAND, id, 0);
        }
        super::hook_match::TouchpadGesture::ShowDesktop => { crate::shared::spawn(nativebar_common::desktop::toggle_shortcut); }
        super::hook_match::TouchpadGesture::TaskView => { PostMessageW(BAR.load(Relaxed) as HWND, WIN_TAB, 0, 0); }
    }
}

/// Replaces an injected Win release after a swallowed touchpad chord with `[0xE8, Win-up]` so a batched
/// `SendInput` gesture cannot beat `queue_mask(0)` and pop open Windows' stock Start menu.
pub(super) unsafe fn mask_injected_win_release(vk: u32) -> bool {
    WIN_DOWN.store(win_down_after(WIN_DOWN.load(Relaxed), vk, false), Relaxed);
    if queue_release(vk as u16, true) {
        return true;
    }
    note_suppress(false);
    false
}

/// The Win keys Windows still holds down although their release already went by.
pub(super) fn stuck_win(seen: u8, system: u8) -> u8 {
    system & !seen
}

/// Tracks LWin (1) and RWin (2) from events the hook sees; Win+L clears them because the release goes to the Secure Desktop.
pub(super) fn win_down_after(seen: u8, vk: u32, down: bool) -> u8 {
    if vk == b'L' as u32 && down && seen != 0 {
        return 0;
    }
    let bit = match vk as u16 { VK_LWIN => 1, VK_RWIN => 2, _ => return seen };
    if down { seen | bit } else { seen & !bit }
}

/// True when the foreground window is a remote desktop or VM session that owns Win / Alt+Tab keys (#771).
pub(super) fn is_remote_desktop_window(class: &str, exe_file: &str) -> bool {
    if matches!(class, "#32770" | "#32768" | "tooltips_class32") {
        return false; // standard dialogs, menus, tooltips (e.g. mstsc's connection dialog)
    }
    if matches!(class, "TscShellContainerClass" | "TSSHELLWND" | "VMUIFrame" | "VMPlayerFrame") {
        return true;
    }
    let file = exe_file.to_ascii_lowercase();
    matches!(
        file.as_str(),
        "sunloginclient.exe"
            | "orayremote.exe"
            | "todesk.exe"
            | "anydesk.exe"
            | "rustdesk.exe"
            | "teamviewer.exe"
            | "parsecd.exe"
            | "moonlight.exe"
            | "vncviewer.exe"
            | "tvnviewer.exe"
            | "vmware-vmrc.exe"
            | "virtualboxvm.exe"
            | "vmconnect.exe"
            | "nxplayer.exe"
    ) || file.starts_with("qemu-system-")
}

/// A key while a remote desktop client is in front, once the client's own hook has seen it: (is Win still held alone, open
/// Start now). `taken` = the client kept the key for the remote PC. One it leaves (Parsec outside immersive mode, a windowed
/// mstsc) would open Windows' own Start here, so ours opens in its place.
pub(super) fn remote_win(taken: bool, win: bool, down: bool, repeat: bool, alone: bool) -> (bool, bool) {
    match (taken, win, down) {
        (true, ..) => (false, false),
        (_, true, true) => (alone || !repeat, false),
        (_, true, false) => (false, alone),
        _ => (alone && !down, false),
    }
}

/// Updates `REMOTE_FG` and `SENDINPUT_BLOCKED` on the UI thread so `kb_hook` never queries process or window state.
pub(crate) unsafe fn update_remote_fg(fg: HWND) {
    STUCK_DROP_STREAK.store(0, Relaxed);
    init_synth();
    if fg.is_null() || IsWindowVisible(fg) == 0 || IsIconic(fg) != 0 {
        REMOTE_FG.store(false, Relaxed);
        SENDINPUT_BLOCKED.store(false, Relaxed);
        recover_stuck_modifiers();
        return;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(fg, &mut pid);
    if pid == std::process::id() {
        REMOTE_FG.store(false, Relaxed);
        SENDINPUT_BLOCKED.store(false, Relaxed);
        recover_stuck_modifiers();
        return;
    }
    SENDINPUT_BLOCKED.store(fg_blocks_synth(pid), Relaxed);
    let mut cls = [0u16; 64];
    let n = GetClassNameW(fg, cls.as_mut_ptr(), 64).max(0) as usize;
    let class = String::from_utf16_lossy(&cls[..n]);
    let exe = exe_of(fg);
    let file = exe.rsplit('\\').next().unwrap_or("");
    REMOTE_FG.store(is_remote_desktop_window(&class, file), Relaxed);
    recover_stuck_modifiers();
}

#[cfg(test)]
mod tests {
    use super::*;
    use stale::win_reset_if_stale;

    /// #3098: when a Win release is lost (Win+L's Secure Desktop, the Game Bar, a fullscreen-switch
    /// focus fight) the hook keeps tracking Win as held while both physical keys are up. The old
    /// recovery cleared WIN_DOWN/WIN_ALONE/WIN_HELD but left SWALLOWED_WIN set, so every later
    /// non-modifier key was swallowed - the "keyboard dead inside the game" report. The reset must
    /// carry the swallow bits with the tracked state.
    #[test]
    fn a_lost_win_release_resets_the_swallow_bits_too() {
        let reset = win_reset_if_stale(1, 0).expect("a stale Win view must reset");
        assert_eq!(reset.swallowed_win, 0, "the swallow bits are part of the stale state");
        assert!(reset.clear_swallowed_keys, "a pending swallowed release must not eat the next real press");
        assert_eq!((reset.win_down, reset.win_held, reset.win_alone), (0, 0, false));
        assert!(win_reset_if_stale(0, 0).is_none(), "nothing tracked, nothing stale");
        assert!(win_reset_if_stale(1, 1).is_none(), "Win really held: not a lost release");
        assert!(win_reset_if_stale(1, 2).is_none());
    }
}
