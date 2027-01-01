//! Windows Settings and other packaged apps need the immersive shell services
//! normally provided by Explorer. Keep their host across surface restarts and
//! release its shell window before asking Explorer to take over.
use super::{Handle, launch, log, pid_of, proc, wide};
use crate::autostart::{self, Claims};
use nativebar_common::shell_mode::RuntimeSignal;
use std::{io, path::Path, ptr::{null, null_mut}, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND, LPARAM, WAIT_TIMEOUT},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    Storage::Packaging::Appx::GetApplicationUserModelId,
    System::{JobObjects::*, RemoteDesktop::ProcessIdToSessionId, Threading::*},
    UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetShellWindow, GetSystemMetrics, IsIconic, IsWindowVisible, SM_CLEANBOOT},
};

const EXE: &str = "ShellAppRuntime.exe";
const IDLE: Duration = Duration::from_secs(300);

#[derive(Default)]
pub(super) struct Session {
    runtime: Option<Runtime>,
    owner: autostart::RuntimeOwner,
    signals: Vec<(u32, RuntimeSignal)>,
    login_once: Option<bool>,
    reserved: bool,
    startup: Option<autostart::Pass>,
}

impl Session {
    pub(super) fn login(once: bool) -> Self { Self { login_once: Some(once), ..Self::default() } }

    pub(super) fn resume() -> Self { Self::default() }

    pub(super) fn after_update(prior: Option<Handle>) -> Self {
        let mut session = Self::resume();
        // A legacy private job may have ended with its owner. Only restore
        // service if it actually exited and a packaged window is still open.
        if let Some(process) = prior
            && unsafe { WaitForSingleObject(process.0, 1200) } == windows_sys::Win32::Foundation::WAIT_OBJECT_0
            && app_window_open() {
            session.ensure_runtime();
        }
        session
    }

    pub(super) fn listen(&mut self, surfaces: [u32; 2]) {
        self.signals.retain(|(pid, _)| surfaces.contains(pid));
        for pid in surfaces {
            if !self.signals.iter().any(|&(id, _)| id == pid)
                && let Some(signal) = RuntimeSignal::listen(pid) {
                self.signals.push((pid, signal));
            }
        }
    }

    pub(super) fn append_requests(&self, handles: &mut Vec<HANDLE>, first: usize) {
        handles.extend(self.signals.iter().skip(first).map(|(_, signal)| signal.request_handle()));
    }

    // During Host reattachment, a worker may still have the old event pair
    // open until its bounded wait returns. Retry only the missing listeners.
    pub(super) fn retry_listeners(&mut self, surfaces: [u32; 2], handles: &mut Vec<HANDLE>) {
        let first = self.signals.len();
        if first < surfaces.len() {
            self.listen(surfaces);
            self.append_requests(handles, first);
        }
    }

    pub(super) fn ready(&mut self) {
        if let Some(once) = self.login_once.take() {
            let claims = session_id(std::process::id()).filter(|_| unsafe {
                GetSystemMetrics(SM_CLEANBOOT) == 0 && GetShellWindow().is_null()
            }).map(Claims::reserve);
            self.reserved = claims.as_ref().is_some_and(Claims::covered);
            self.startup = Some(autostart::start(once, claims, self.owner.clone()));
        }
    }

    pub(super) fn respond(&mut self, index: usize) -> bool {
        if index >= self.signals.len() { return false; }
        self.ensure_runtime();
        self.signals[index].1.acknowledge();
        true
    }

    // Never start at sign-in, ordinary reattachment or the idle health tick.
    fn ensure_runtime(&mut self) {
        if let Some(runtime) = &mut self.runtime {
            if runtime.running() {
                runtime.last_use = Instant::now();
                return;
            }
            self.release_shell();
        }
        let Some(id) = session_id(std::process::id()) else { return };
        if unsafe { GetSystemMetrics(SM_CLEANBOOT) != 0 || !GetShellWindow().is_null() }
            || proc::pids(EXE).into_iter().any(|pid| session_id(pid) == Some(id)) { return; }
        let exe = launch::system_program(EXE);
        if !Path::new(&exe).is_file() {
            log("Shell: ShellAppRuntime unavailable on this system");
            return;
        }
        if !self.reserved && !autostart::already_reserved(id) {
            log("Shell: skipped ShellAppRuntime because startup passes are not reserved");
            return;
        }
        let mut owner = self.owner.lock().unwrap();
        match Runtime::start(&exe, CREATE_NO_WINDOW) {
            Ok(runtime) => {
                *owner = Some(runtime.pid);
                drop(owner);
                unsafe { WaitForInputIdle(runtime.process.0, 1500); }
                if runtime.running() {
                    self.runtime = Some(runtime);
                    log("Shell: started ShellAppRuntime on demand");
                } else {
                    *self.owner.lock().unwrap() = None;
                    log("Shell: ShellAppRuntime exited during activation");
                }
            }
            Err(e) => log(&format!("Shell: could not start ShellAppRuntime: {e}")),
        }
    }

    pub(super) fn check_idle(&mut self) {
        self.check_idle_at(Instant::now(), app_window_open);
    }

    fn check_idle_at(&mut self, now: Instant, active: impl FnOnce() -> bool) {
        let Some(runtime) = &mut self.runtime else { return };
        if !runtime.running() {
            self.release_shell();
        } else if idle_expired(&mut runtime.last_use, now, active()) {
            self.release_shell();
            log("Shell: released idle ShellAppRuntime");
        }
    }

    pub(super) fn cancel_startup(&mut self) { self.startup = None; }

    pub(super) fn release_shell(&mut self) {
        if let Some(Runtime { job, process, .. }) = self.runtime.take() {
            let mut owner = self.owner.lock().unwrap();
            drop(job);
            if unsafe { WaitForSingleObject(process.0, 2000) } == WAIT_TIMEOUT {
                log("Shell: ShellAppRuntime still closing before Explorer handoff");
            }
            *owner = None;
        }
    }
}

fn idle_expired(last: &mut Instant, now: Instant, active: bool) -> bool {
    if active { *last = now; }
    now.saturating_duration_since(*last) >= IDLE
}

// Include minimized windows, even on other workspaces. The system's own
// preloaded shell surfaces must not keep their runtime alive indefinitely.
fn app_window(id: &str) -> bool {
    let Some((family, _)) = id.split_once('!') else { return false };
    !["Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy", "Microsoft.Windows.Search_cw5n1h2txyewy",
        "Microsoft.Windows.ShellExperienceHost_cw5n1h2txyewy", "MicrosoftWindows.Client.CBS_cw5n1h2txyewy"]
        .iter().any(|name| family.eq_ignore_ascii_case(name))
}

fn live_window(cloaked: u32, minimized: bool) -> bool {
    cloaked == 0 || minimized
}

fn app_window_open() -> bool {
    unsafe extern "system" fn visit(hwnd: HWND, _: LPARAM) -> i32 {
        if unsafe { IsWindowVisible(hwnd) } == 0 { return 1; }
        // Suspended UWP frames can remain WS_VISIBLE long after being
        // dismissed. A minimized app still counts as open.
        let mut cloaked = 0u32;
        unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut cloaked).cast(), 4); }
        if !live_window(cloaked, unsafe { IsIconic(hwnd) } != 0) { return 1; }
        let mut class = [0; 64];
        let n = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
        let class = String::from_utf16_lossy(&class[..n as usize]);
        if class == "ApplicationFrameWindow" { return 0; }
        let process = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid_of(hwnd)) });
        if process.0.is_null() { return 1; }
        let mut id = [0u16; 256];
        let mut len = id.len() as u32;
        if unsafe { GetApplicationUserModelId(process.0, &mut len, id.as_mut_ptr()) } != 0 { return 1; }
        let id = String::from_utf16_lossy(&id[..len.saturating_sub(1) as usize]);
        i32::from(!app_window(&id))
    }
    // Early return and enumeration failure both defer cleanup.
    unsafe { EnumWindows(Some(visit), 0) == 0 }
}

fn session_id(pid: u32) -> Option<u32> {
    let mut id = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0 && id != 0).then_some(id)
}

pub(super) fn prior_runtime() -> Option<Handle> {
    let id = session_id(std::process::id())?;
    let pid = proc::pids(EXE).into_iter().find(|&pid| session_id(pid) == Some(id))?;
    let handle = Handle(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) });
    (!handle.0.is_null() && app_window_open()).then_some(handle)
}

struct Runtime {
    job: Handle,
    process: Handle,
    pid: u32,
    last_use: Instant,
}

// An unnamed, non-inherited job releases only our own runtime even on a
// supervisor crash. Apps launched by the runtime must outlive the handoff.
fn runtime_job() -> io::Result<Handle> {
    let job = Handle(unsafe { CreateJobObjectW(null(), null()) });
    if job.0.is_null() { return Err(io::Error::last_os_error()); }
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
    if unsafe { SetInformationJobObject(job.0, JobObjectExtendedLimitInformation,
        (&raw const limits).cast(), size_of_val(&limits) as u32) } == 0 { return Err(io::Error::last_os_error()); }
    Ok(job)
}

impl Runtime {
    fn running(&self) -> bool { unsafe { WaitForSingleObject(self.process.0, 0) == WAIT_TIMEOUT } }

    fn start(exe: &str, flags: u32) -> io::Result<Self> {
        let job = runtime_job()?;
        // Assign at creation so there is no interval in which an orphan
        // runtime can hold GetShellWindow and block recovery.
        unsafe {
            let mut size = 0;
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
            if size == 0 { return Err(io::Error::last_os_error()); }
            let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
            let mut si = STARTUPINFOEXW::default();
            si.StartupInfo.cb = size_of_val(&si) as u32;
            si.lpAttributeList = buf.as_mut_ptr().cast();
            if InitializeProcThreadAttributeList(si.lpAttributeList, 1, 0, &mut size) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut pi = PROCESS_INFORMATION::default();
            let ok = UpdateProcThreadAttribute(si.lpAttributeList, 0, PROC_THREAD_ATTRIBUTE_JOB_LIST as usize,
                (&raw const job.0).cast(), size_of::<HANDLE>(), null_mut(), null()) != 0
                && CreateProcessW(wide(exe).as_ptr(), null_mut(), null(), null(), 0,
                    EXTENDED_STARTUPINFO_PRESENT | flags, null(), wide(&launch::system32_dir()).as_ptr(),
                    &si.StartupInfo, &mut pi) != 0;
            let error = (!ok).then(io::Error::last_os_error);
            DeleteProcThreadAttributeList(si.lpAttributeList);
            if let Some(e) = error { return Err(e); }
            drop(Handle(pi.hThread));
            Ok(Self { job, process: Handle(pi.hProcess), pid: pi.dwProcessId, last_use: Instant::now() })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;

    #[test]
    fn login_once_resume_and_idle_ticks_do_not_boot_a_runtime() {
        for mut session in [Session::login(false), Session::login(true), Session::resume()] {
            assert!(session.runtime.is_none());
            assert!(!session.respond(usize::MAX));
            session.check_idle_at(Instant::now(), || panic!("no window scan while dormant"));
            assert!(session.runtime.is_none());
            assert!(session.owner.lock().unwrap().is_none());
        }
    }

    #[test]
    fn minimized_app_delays_cleanup_but_dismissed_frame_does_not() {
        let exe = std::env::current_exe().unwrap();
        let runtime = Runtime::start(exe.to_str().unwrap(), CREATE_NO_WINDOW | CREATE_SUSPENDED).unwrap();
        let start = runtime.last_use;
        let mut session = Session::resume();
        *session.owner.lock().unwrap() = Some(runtime.pid);
        session.runtime = Some(runtime);
        session.check_idle_at(start + IDLE, || live_window(1, true));
        assert!(session.runtime.as_ref().unwrap().running());
        session.check_idle_at(start + IDLE * 2, || live_window(1, false));
        assert!(session.runtime.is_none());
        assert!(session.owner.lock().unwrap().is_none());
    }

    #[test]
    fn active_apps_extend_the_grace_period_but_preloaded_shell_components_do_not() {
        let start = Instant::now();
        let mut last = start;
        assert!(!idle_expired(&mut last, start + IDLE - Duration::from_secs(1), false));
        assert!(!idle_expired(&mut last, start + IDLE, true));
        assert!(!idle_expired(&mut last, start + IDLE + Duration::from_secs(15), false));
        assert!(idle_expired(&mut last, start + IDLE * 2, false));
        assert!(app_window("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"));
        assert!(app_window("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(!app_window("MicrosoftWindows.Client.CBS_cw5n1h2txyewy!CortanaUI"));
        assert!(!app_window("Microsoft.Windows.StartMenuExperienceHost_cw5n1h2txyewy!App"));
        assert!(!app_window("Microsoft.Windows.Search_cw5n1h2txyewy!App"));
        assert!(!app_window(""));
    }

    // A suspended copy of the test harness never runs any code. Exercise
    // real job assignment and crash cleanup without starting the system shell.
    #[test]
    fn closing_the_private_job_releases_the_child_but_not_its_supervisor() {
        let exe = std::env::current_exe().unwrap();
        let Runtime { job, process, pid, .. } = Runtime::start(exe.to_str().unwrap(), CREATE_NO_WINDOW | CREATE_SUSPENDED).unwrap();
        unsafe {
            assert_eq!(session_id(pid), session_id(std::process::id()));
            let mut member = 0;
            assert_ne!(IsProcessInJob(process.0, job.0, &mut member), 0);
            assert_ne!(member, 0);
            assert_ne!(IsProcessInJob(GetCurrentProcess(), job.0, &mut member), 0);
            assert_eq!(member, 0);
            assert_eq!(WaitForSingleObject(process.0, 0), WAIT_TIMEOUT);
            drop(job);
            assert_eq!(WaitForSingleObject(process.0, 5000), WAIT_OBJECT_0);
        }
    }
}
