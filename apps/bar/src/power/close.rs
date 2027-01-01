use super::*;
const EXPLORER_WAIT_TICKS: usize = 100;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum CloseOutcome {
    Closed,
    RolledBack,
}

pub(super) trait CloseEnv {
    fn explorer_ready(&mut self) -> bool;
    fn release_host(&mut self);
    fn start_explorer(&mut self) -> bool;
    fn sleep_tick(&mut self);
    fn restore_host(&mut self);
    fn close_window(&mut self);
}

pub(super) fn close_bar_with(env: &mut impl CloseEnv, wait_ticks: usize) -> CloseOutcome {
    if env.explorer_ready() {
        env.close_window();
        return CloseOutcome::Closed;
    }
    env.release_host();
    let mut ready = false;
    if env.start_explorer() {
        let mut hits = 0usize;
        for i in 0..wait_ticks {
            if env.explorer_ready() {
                hits += 1;
                if hits >= 2 || i + 1 == wait_ticks {
                    ready = true;
                    break;
                }
            } else {
                hits = 0;
            }
            if i + 1 < wait_ticks {
                env.sleep_tick();
            }
        }
    }
    if ready {
        env.close_window();
        CloseOutcome::Closed
    } else {
        env.restore_host();
        CloseOutcome::RolledBack
    }
}

fn wait_exit(pids: &[u32], max: std::time::Duration) {
    use windows_sys::Win32::System::Threading::{PROCESS_SYNCHRONIZE, WaitForSingleObject};
    let start = std::time::Instant::now();
    for &pid in pids {
        let left = max.saturating_sub(start.elapsed());
        if left.is_zero() {
            break;
        }
        unsafe {
            let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !h.is_null() {
                WaitForSingleObject(h, left.as_millis() as u32);
                CloseHandle(h);
            }
        }
    }
}

struct RealCloseEnv {
    bar: HWND,
}

impl CloseEnv for RealCloseEnv {
    fn explorer_ready(&mut self) -> bool {
        nativebar_common::settings::explorer_ready()
    }
    fn release_host(&mut self) {
        unsafe { SendMessageW(self.bar, CLOSE_HOST, 0, 0); }
    }
    fn start_explorer(&mut self) -> bool {
        use nativebar_common::{proc, settings};
        let stale = proc::shell_explorers();
        stale.iter().copied().for_each(proc::kill);
        wait_exit(&stale, std::time::Duration::from_secs(3));
        settings::mark_autostart_done();
        proc::start_shell_explorer().is_ok()
    }
    fn sleep_tick(&mut self) {
        thread::sleep(std::time::Duration::from_millis(100));
    }
    fn restore_host(&mut self) {
        CLOSING.store(false, std::sync::atomic::Ordering::Release);
        unsafe { SendMessageW(self.bar, CLOSE_HOST, 1, 0); }
    }
    fn close_window(&mut self) {
        if !post_close(self.bar) { self.restore_host(); }
    }
}

fn post_close(bar: HWND) -> bool {
    !bar.is_null() && unsafe { PostMessageW(bar, WM_CLOSE, 0, 0) != 0 }
}

// A saturated message queue must not leave the taskbar stuck in shutdown
// mode. Only the receiver of WM_CLOSE can start the normal drain timeout.
fn start_close(closing: &AtomicBool, start: impl FnOnce() -> bool) {
    if !start() { closing.store(false, std::sync::atomic::Ordering::Release); }
}

fn confirmed(bar: isize) {
    start_close(&CLOSING, || {
        if crate::fly::PREVIEW.load(Relaxed) || bar == 0 { return false; }
        crate::shared::spawn(move || {
            let mut env = RealCloseEnv { bar: bar as HWND };
            let _ = close_bar_with(&mut env, EXPLORER_WAIT_TICKS);
        })
    });
}

#[test]
fn failed_close_request_permits_a_retry_without_a_late_shutdown() {
    let closing = AtomicBool::new(true);
    start_close(&closing, || false);
    assert!(!closing.swap(true, Relaxed));
    start_close(&closing, || true);
    assert!(closing.load(Relaxed));
}

/// Closes the bar immediately without showing a confirmation prompt (for callers that already
/// completed an inline two-step confirmation, such as NativeBar Studio's safety footer).
pub(crate) fn close_bar_confirmed() {
    if CLOSING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    confirmed(BAR.load(Relaxed));
}

/// "Close the bar" (#302): releases our tray host while Explorer recovers,
/// verifies Explorer is actually ready, and rolls back to NativeBar if starting Explorer fails or times out.
pub(crate) fn close_bar() {
    if CLOSING.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let bar = BAR.load(Relaxed);
    // Only an explicit Yes may hand the shell back. No is the default even
    // when the user confirms a menu selection with a repeated Enter key.
    let prompt = t!("Close NativeBar and restore the Windows taskbar?", "关闭 NativeBar 并恢复 Windows 任务栏吗？");
    let answer = unsafe {
        MessageBoxW(bar as HWND, wide(prompt).as_ptr(), wide("NativeBar").as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND)
    };
    if answer != IDYES {
        CLOSING.store(false, std::sync::atomic::Ordering::Release);
        return;
    }
    confirmed(bar);
}
