//! Standby path for a live update. Keep the three session markers open
//! across the switch. Only one Host ever watches the surfaces at a time.
use super::*;
use nativebar_common::{identity, ipc, shell_report};
use windows_sys::Win32::{
    Foundation::ERROR_FILE_NOT_FOUND,
    System::{RemoteDesktop::ProcessIdToSessionId, Threading::*},
};

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0 && id != 0).then_some(id)
}

fn hold(name: &str) -> Option<Handle> {
    let handle = Handle(unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(name).as_ptr()) });
    (!handle.0.is_null()).then_some(handle)
}

fn permit(name: &str, predecessor: HANDLE, logoff: HANDLE) -> bool {
    let name = wide(name);
    let permit = Handle(unsafe { CreateEventW(null(), 0, 0, name.as_ptr()) });
    if permit.0.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS { return false; }
    let handles = [logoff, predecessor, permit.0];
    unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, 8000) == WAIT_OBJECT_0 + 2 }
}

// Older versions only listen for NativeBar's private end-of-supervision
// event. It makes them leave the two surfaces alone. Never send Windows
// session messages, reset this event, or signal a replacement's new event.
fn retire(retire_name: &str, logoff_name: &str, previous: HANDLE, logoff: Handle) -> Option<Handle> {
    let name = wide(retire_name);
    let request = Handle(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) });
    let legacy = request.0.is_null();
    if legacy && unsafe { GetLastError() } != ERROR_FILE_NOT_FOUND { return None; }
    if ending(logoff.0) || unsafe { WaitForSingleObject(previous, 0) } != WAIT_TIMEOUT { return None; }
    let signal = if legacy { logoff.0 } else { request.0 };
    if unsafe { SetEvent(signal) } == 0 { return None; }
    drop(request);
    if unsafe { WaitForSingleObject(previous, 6000) } != WAIT_OBJECT_0 { return None; }
    if !legacy { return Some(logoff); }
    drop(logoff);
    let name = wide(logoff_name);
    for _ in 0..50 {
        if ending(null_mut()) { return None; }
        let fresh = Handle(unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) });
        if fresh.0.is_null() { return None; }
        if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS { return Some(fresh); }
        drop(fresh);
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

pub(crate) fn takeover(old: u32, bar: u32, desktop: u32) -> bool {
    run(old, bar, desktop).is_some()
}

fn run(old: u32, bar: u32, desktop: u32) -> Option<()> {
    let me = std::process::id();
    let dir = shell_mode::user_dir()?;
    if old == me || bar == desktop || !shell_mode::updating_host(&dir) || !shell_mode::supervising(bar) {
        return None;
    }
    let previous = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, old) });
    if previous.0.is_null() || session(old)? != session(me)? || identity::process_sid(old)? != identity::process_sid(me)?
        || !dir.join("NativeBarHost.exe").as_os_str().eq_ignore_ascii_case(proc::exe_path(old)?) { return None; }
    let bar = Surface::attach(&dir, BAR, Some(bar))?;
    let desktop = Surface::attach(&dir, DESKTOP, Some(desktop))?;
    let _single = hold(r"Local\NativeBar-host")?;
    let _heartbeat = hold(ipc::HOST_HEARTBEAT_MUTEX)?;
    let _active = hold(shell_mode::ACTIVE)?;
    let _report = shell_report::retain_for_update();
    let logoff = Handle(unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE | EVENT_MODIFY_STATE, 0,
        wide(shell_mode::LOGOFF).as_ptr()) });
    if logoff.0.is_null() || ending(logoff.0) { return None; }
    let name = shell_mode::takeover_event(me, old, bar.pid, desktop.pid);
    if !permit(&name, previous.0, logoff.0) || !shell_mode::updating_host(&dir)
        || !shell_mode::supervising(bar.pid) || !bar.ready() || !desktop.ready()
        || shell_report::read().is_some_and(|r| r.state == shell_report::State::Running) { return None; }
    let prior = runtime::prior_runtime();
    let logoff = retire(&shell_mode::retire_event(old), shell_mode::LOGOFF, previous.0, logoff)?;
    drop(previous);
    if ending(logoff.0) { return None; }
    log("Shell: taking over both surfaces after hot update");
    let session = Session::after_update(prior);
    supervise(&dir, logoff.0, Some(bar), Some(desktop), session);
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cooperative_exit_leaves_the_next_supervisor_with_a_clean_shutdown_event() {
        for legacy in [true, false] {
            let name = format!(r"Local\NativeBar.Test.Retire.{}.{legacy}", std::process::id());
            let stop = format!("{name}.Shutdown");
            let shutdown = Handle(unsafe { CreateEventW(null(), 1, 0, wide(&stop).as_ptr()) });
            let old = if legacy {
                unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, wide(&stop).as_ptr()) }
            } else {
                unsafe { CreateEventW(null(), 0, 0, wide(&name).as_ptr()) }
            };
            assert!(!old.is_null());
            let old = unsafe { OwnedHandle::from_raw_handle(old) };
            let thread = std::thread::spawn(move || unsafe { WaitForSingleObject(old.as_raw_handle(), 3000) });
            let next = retire(&name, &stop, thread.as_raw_handle(), shutdown).unwrap();
            assert_eq!(thread.join().unwrap(), WAIT_OBJECT_0);
            assert_eq!(unsafe { WaitForSingleObject(next.0, 0) }, WAIT_TIMEOUT);
            let signal = Handle(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide(&stop).as_ptr()) });
            unsafe { SetEvent(signal.0); }
            assert_eq!(unsafe { WaitForSingleObject(next.0, 0) }, WAIT_OBJECT_0);
        }
    }
    #[test]
    fn standby_requires_the_targeted_permit_and_prioritizes_shutdown() {
        let name = format!(r"Local\NativeBar.Test.Takeover.{}", std::process::id());
        let stop = Handle(unsafe { CreateEventW(null(), 1, 1, null()) });
        let previous = Handle(unsafe { CreateEventW(null(), 1, 0, null()) });
        assert!(!permit(&name, previous.0, stop.0));
        unsafe { ResetEvent(stop.0); SetEvent(previous.0); }
        assert!(!permit(&name, previous.0, stop.0));
        unsafe { ResetEvent(previous.0); }
        let stale = Handle(unsafe { CreateEventW(null(), 0, 1, wide(&name).as_ptr()) });
        assert!(!permit(&name, previous.0, stop.0));
        drop(stale);
        let other = name.clone();
        let sender = std::thread::spawn(move || {
            for _ in 0..200 {
                let event = Handle(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide(&other).as_ptr()) });
                if !event.0.is_null() { unsafe { SetEvent(event.0); } return; }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("standby never opened permit");
        });
        assert!(permit(&name, previous.0, stop.0));
        sender.join().unwrap();
    }
}
