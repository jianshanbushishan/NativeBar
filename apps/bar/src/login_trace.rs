//! One-shot, local-only sign-in trace. No window text, paths, command lines or user content.
use std::{
    fs::File, io::{self, Write}, path::PathBuf,
    sync::{OnceLock, mpsc::{SyncSender, sync_channel}},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
        RemoteDesktop::ProcessIdToSessionId, Threading::*,
    },
};

const NAMES: &[&str] = &[
    "NativeBar.exe", "NativeBarHost.exe", "explorer.exe", "ShellAppRuntime.exe",
    "StartMenuExperienceHost.exe", "SearchHost.exe", "Widgets.exe",
];
const LIMIT: Duration = Duration::from_secs(300);
static EVENTS: OnceLock<SyncSender<(u128, &'static str)>> = OnceLock::new();

fn millis() -> u128 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() }

pub(crate) fn event(label: &'static str) {
    if let Some(tx) = EVENTS.get() { let _ = tx.try_send((millis(), label)); }
}

pub(crate) fn start() {
    if nativebar_common::ipc::sandbox_config_root().is_some() { return; }
    crate::shared::spawn(|| {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else { return };
        let dir = PathBuf::from(local).join("NativeBar");
        if !dir.is_absolute() || !dir.join("trace-next-login.flag").is_file()
            || !nativebar_common::launch::standard_user() { return; }
        nativebar_common::launch::as_user(|| { let _ = collect(&dir); });
    });
}

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
}

fn collect(dir: &std::path::Path) -> io::Result<()> {
    let Some(id) = session(std::process::id()) else { return Ok(()) };
    let base = dir.join(format!("login-{}-{}", millis(), std::process::id()));
    let flag = dir.join("trace-next-login.flag");
    if !std::fs::symlink_metadata(&flag)?.is_file() || flag.metadata()?.len() != 0 { return Ok(()); }
    let mut log = io::BufWriter::new(File::create_new(base.with_extension("csv"))?);
    writeln!(log, "unix_ms,event,name,pid,parent_pid,created_unix_ms,private_ws_bytes,total_ws_bytes,threads")?;
    std::fs::rename(flag, base.with_extension("used"))?;
    use nativebar_common::lite::{State, runtime_state};
    let policy = match runtime_state() {
        Ok(State::On) => "runtime-configured",
        Ok(State::Off) => "runtime-no-backup",
        Ok(State::Recovery) => "runtime-diverged",
        Ok(State::Upgrade | State::Unverified(_)) | Err(_) => "runtime-unknown",
    };
    writeln!(log, "{},{policy},NativeBar.exe,{},,,,,", millis(), std::process::id())?;
    let (tx, rx) = sync_channel(128);
    if EVENTS.set(tx).is_err() { return Ok(()); }
    let start = Instant::now();
    let mut next = start;
    while start.elapsed() < LIMIT {
        if Instant::now() >= next {
            snapshot(&mut log, id)?;
            log.flush()?;
            next = Instant::now() + Duration::from_secs(if start.elapsed().as_secs() < 60 { 1 } else { 5 });
        }
        let wait = next.min(start + LIMIT).saturating_duration_since(Instant::now());
        if let Ok((time, label)) = rx.recv_timeout(wait) {
            writeln!(log, "{time},{label},NativeBar.exe,{},,,,,", std::process::id())?;
            log.flush()?;
        }
    }
    writeln!(log, "{},done,NativeBar.exe,{},,,,,", millis(), std::process::id())?;
    log.flush()
}

fn snapshot(log: &mut impl Write, session_id: u32) -> io::Result<()> {
    let time = millis();
    let mut rows = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE { return writeln!(log, "{time},unavailable,,,,,,,"); }
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let len = e.szExeFile.iter().position(|x| *x == 0).unwrap_or(e.szExeFile.len());
            let exe = &e.szExeFile[..len];
            if let Some(name) = NAMES.iter().find(|n| matches_name(n, exe))
                && session(e.th32ProcessID) == Some(session_id)
            {
                rows.push((name, e.th32ProcessID, e.th32ParentProcessID, e.cntThreads));
            }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    for (name, pid, parent, threads) in rows {
        let (created, private, total) = counters(pid);
        writeln!(log, "{time},sample,{name},{pid},{parent},{created},{private},{total},{threads}")?;
    }
    Ok(())
}

fn matches_name(name: &str, exe: &[u16]) -> bool {
    name.len() == exe.len() && name.bytes().zip(exe).all(|(a, &b)| b < 128 && a.eq_ignore_ascii_case(&(b as u8)))
}

// Zero denotes a counter unavailable to the standard user.
fn counters(pid: u32) -> (u64, usize, usize) {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { return (0, 0, 0); }
        let [mut created, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
        GetProcessTimes(h, &mut created, &mut exit, &mut kernel, &mut user);
        let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        let mut mem = PROCESS_MEMORY_COUNTERS_EX2 { cb: size, ..Default::default() };
        K32GetProcessMemoryInfo(h, (&raw mut mem).cast(), size);
        CloseHandle(h);
        ((ticks / 10_000).saturating_sub(11_644_473_600_000), mem.PrivateWorkingSetSize, mem.WorkingSetSize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_shell_names_are_logged() {
        for (n, matches) in [("SEARCHHOST.EXE", true), ("SearchHost.exe.bak", false), ("SearchHost", false), ("ŞearchHost.exe", false)] {
            assert_eq!(matches_name("SearchHost.exe", &n.encode_utf16().collect::<Vec<_>>()), matches);
        }
    }

    #[test]
    fn own_process_reports_valid_time_and_working_set() {
        let (time, private, total) = counters(std::process::id());
        assert!(time != 0 && u128::from(time) <= millis());
        assert!(total > 0 && private <= total);
    }
}
