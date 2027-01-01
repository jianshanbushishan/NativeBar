//! Process helpers on plain Win32, so nobody has to start PowerShell (30-60 MB and 0.3 s) just to list or end a process.
use std::{ffi::c_void, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::{
            Debug::ReadProcessMemory,
            ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
        },
        Threading::{OpenProcess, TerminateProcess},
    },
};

const _: () = assert!(size_of::<usize>() == 8, "the PEB offsets below are 64-bit"); // shortcut: x64 and ARM64 (same layout), add the x86 offsets if a 32-bit build appears

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(h: *mut c_void, class: u32, out: *mut c_void, len: u32, ret: *mut u32) -> i32;
}

/// Calls `f` with every running process (one snapshot).
fn each(mut f: impl FnMut(&PROCESSENTRY32W)) {
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if s == INVALID_HANDLE_VALUE {
            return;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(s, &mut e) != 0;
        while ok {
            f(&e);
            ok = Process32NextW(s, &mut e) != 0;
        }
        CloseHandle(s);
    }
}

/// `(pid, exe name)` of every running process.
pub fn list() -> Vec<(u32, String)> {
    let mut v = vec![];
    each(|e| {
        let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
        v.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
    });
    v
}

/// Exe file name of one process (`SearchHost.exe`), without a snapshot of all of them. None when it cannot be opened.
pub fn exe_name(pid: u32) -> Option<String> {
    exe_path(pid).map(|path| path.rsplit('\\').next().unwrap_or("").to_string())
}

/// Full path of the exe of one process. None when it cannot be opened.
pub fn exe_path(pid: u32) -> Option<String> {
    use windows_sys::Win32::System::Threading::{PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let (mut b, mut n) = ([0u16; 520], 520u32);
        let ok = QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n) != 0;
        CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&b[..n as usize]))
    }
}

/// Pids of the processes with this exe name (case-insensitive, e.g. `explorer.exe`).
pub fn pids(name: &str) -> Vec<u32> {
    list().into_iter().filter(|(_, n)| n.eq_ignore_ascii_case(name)).map(|p| p.0).collect()
}

/// Reads the command line from an already-opened process handle (`PROCESS_QUERY_INFORMATION | PROCESS_VM_READ`).
unsafe fn cmdline_handle(h: *mut c_void) -> Option<String> {
    unsafe {
        let read = |addr: usize, buf: *mut c_void, n: usize| ReadProcessMemory(h, addr as *const c_void, buf, n, null_mut()) != 0;
        let mut pbi = [0usize; 6]; // PROCESS_BASIC_INFORMATION: [1] = PebBaseAddress
        if NtQueryInformationProcess(h, 0, pbi.as_mut_ptr().cast(), 48, null_mut()) != 0 {
            return None;
        }
        let mut params = 0usize; // PEB.ProcessParameters
        if !read(pbi[1] + 0x20, (&mut params as *mut usize).cast(), 8) {
            return None;
        }
        let mut us = [0u8; 16]; // RTL_USER_PROCESS_PARAMETERS.CommandLine, a UNICODE_STRING: len u16, max u16, pad, buffer ptr
        if !read(params + 0x70, us.as_mut_ptr().cast(), 16) {
            return None;
        }
        let len = crate::utf16::whole_units(u16::from_le_bytes([us[0], us[1]]) as usize);
        let buf = usize::from_le_bytes(us[8..16].try_into().ok()?);
        let mut w = vec![0u16; len / 2];
        if !read(buf, w.as_mut_ptr().cast(), len) {
            return None;
        }
        Some(String::from_utf16_lossy(&w))
    }
}

/// The command line of a process of the same user, read from its PEB. None when it cannot be opened.
pub fn cmdline(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(0x0410, 0, pid); // QUERY_INFORMATION | VM_READ
        if h.is_null() {
            return None;
        }
        let r = cmdline_handle(h);
        CloseHandle(h);
        r
    }
}

pub fn kill(pid: u32) {
    unsafe {
        let h = OpenProcess(1, 0, pid); // PROCESS_TERMINATE
        if !h.is_null() {
            TerminateProcess(h, 1);
            CloseHandle(h);
        }
    }
}

/// The executable token of a command line (unquoted) and the rest, trimmed.
fn split_exe(c: &str) -> Option<(&str, &str)> {
    let c = c.trim();
    if let Some(stripped) = c.strip_prefix('"') {
        stripped.find('"').map(|i| (&stripped[..i], stripped[i + 1..].trim()))
    } else {
        Some(match c.find(char::is_whitespace) {
            Some(i) => (&c[..i], c[i..].trim()),
            None => (c, ""),
        })
    }
}

/// Whether the token names the explorer.exe executable (its last path element).
fn is_explorer(exe: &str) -> bool {
    exe.rsplit(['\\', '/']).next().unwrap_or(exe).eq_ignore_ascii_case("explorer.exe")
}

/// Whether `rest` contains only simple shell switches (no path, comma, or colon).
fn is_shell_args(rest: &str) -> bool {
    rest.split_whitespace().all(|tok| {
        tok.strip_prefix('/').is_some_and(|name| !name.is_empty() && !name.contains([',', '\\', '/', ':', '"']))
    })
}

/// An explorer.exe started with no path: the one that runs as the shell. Folder windows (started with a path) and the COM host
/// (`/factory ... -Embedding`) are other explorer.exe processes and must stay while their window is open.
fn is_shell_cmdline(c: &str) -> bool {
    split_exe(c).is_some_and(|(exe, rest)| is_explorer(exe) && is_shell_args(rest))
}

/// Recovery must leave other interactive sessions and folder windows alone.
pub fn shell_explorers() -> Vec<u32> {
    fn session(pid: u32) -> Option<u32> {
        let mut id = 0;
        (unsafe { windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
    }
    let Some(current) = session(std::process::id()) else { return Vec::new() };
    let explorer = crate::launch::system_program("explorer.exe");
    pids("explorer.exe").into_iter().filter(|&p| session(p) == Some(current)
        && exe_path(p).is_some_and(|path| path.eq_ignore_ascii_case(&explorer))
        && cmdline(p).is_some_and(|c| is_shell_cmdline(&c))).collect()
}

/// How many shell Explorers were ended.
pub fn kill_shell_explorers() -> usize {
    let v = shell_explorers();
    v.iter().for_each(|&p| kill(p));
    v.len()
}

/// Whether this process runs with an elevated (administrator) token.
pub fn elevated() -> bool {
    use windows_sys::Win32::{Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation}, System::Threading::{GetCurrentProcess, OpenProcessToken}};
    let (mut t, mut e, mut n) = (null_mut(), TOKEN_ELEVATION { TokenIsElevated: 0 }, 0u32);
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) == 0 {
            return false;
        }
        let ok = GetTokenInformation(t, TokenElevation, &mut e as *mut _ as _, size_of::<TOKEN_ELEVATION>() as u32, &mut n);
        CloseHandle(t);
        ok != 0 && e.TokenIsElevated != 0
    }
}

/// The working set includes shareable pages. Private commit can include
/// nonresident pages, so it is not a fallback for private resident memory.
#[derive(Clone, Copy, Debug, Default)]
pub struct WorkingSet {
    pub total_mib: f32,
    pub private_mib: Option<f32>,
}

impl WorkingSet {
    fn from_bytes(total: usize, private: usize) -> Self {
        let mib = |bytes| bytes as f32 / 1_048_576.0;
        Self { total_mib: mib(total), private_mib: (private > 0 && private <= total).then(|| mib(private)) }
    }
}

pub fn current_working_set() -> WorkingSet {
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
    let mut counters = PROCESS_MEMORY_COUNTERS_EX2::default();
    let process = unsafe { GetCurrentProcess() };
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
    counters.cb = size;
    if unsafe { K32GetProcessMemoryInfo(process, (&raw mut counters).cast(), size) } != 0 {
        return WorkingSet::from_bytes(counters.WorkingSetSize, counters.PrivateWorkingSetSize);
    }
    // Windows versions without EX2 can still report the total working set.
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut basic = PROCESS_MEMORY_COUNTERS { cb: size, ..Default::default() };
    if unsafe { K32GetProcessMemoryInfo(process, &raw mut basic, size) } != 0 {
        return WorkingSet::from_bytes(basic.WorkingSetSize, 0);
    }
    WorkingSet::default()
}

/// Starts Explorer as the shell with the user's normal token. From an elevated caller (the installer's uninstall, the bar)
/// that is the session's own token (`launch`): under the old `runas /trustlevel` one Explorer was a shell that never showed
/// a Store app, so after uninstalling NativeBar Start and Settings did not open until a restart.
pub fn start_shell_explorer() -> std::io::Result<()> {
    let explorer = crate::launch::system_program("explorer.exe");
    crate::launch::executable_args(std::path::Path::new(&explorer), &[]).then_some(()).ok_or_else(|| std::io::Error::other("explorer.exe was not started"))
}

#[cfg(test)]
mod tests {
    use super::is_shell_cmdline;

    #[test]
    fn only_a_bare_explorer_is_the_shell() {
        assert!(is_shell_cmdline(r"C:\Windows\explorer.exe"));
        assert!(is_shell_cmdline(r#""C:\Windows\explorer.exe""#));
        assert!(is_shell_cmdline(r#""C:\Windows\EXPLORER.EXE" /NoUACCheck "#));
        assert!(is_shell_cmdline(r"C:\Windows\explorer.exe /LOADSAVEDWINDOWS"));
        assert!(is_shell_cmdline(r"C:\Windows\explorer.exe /NoUACCheck /LOADSAVEDWINDOWS"));
        assert!(is_shell_cmdline(r"C:\Windows\explorer.exe /SomeNewSwitch"));
        assert!(!is_shell_cmdline(r"C:\Windows\explorer.exe C:\Users"));
        assert!(!is_shell_cmdline(r"C:\Windows\explorer.exe /factory,{5BD95610-9434-43C2-886C-57852CC8A120} -Embedding"));
        assert!(!is_shell_cmdline(r"C:\Windows\explorer.exe /e,C:\Users"));
        assert!(!is_shell_cmdline(r"C:\Windows\explorer.exe /root,C:\Users"));
        assert!(!is_shell_cmdline(r"C:\Windows\explorer.exe /select,C:\Users\a.txt"));
        assert!(!is_shell_cmdline(r#"C:\Windows\explorer.exe /select,"C:\Users\a b.txt""#));
        assert!(!is_shell_cmdline(r"C:\Windows\explorer.exe ms-settings:"));
    }

    #[test]
    fn private_resident_requires_a_valid_separate_counter() {
        use super::WorkingSet;
        let ws = WorkingSet::from_bytes(72 << 20, 25 << 19);
        assert_eq!((ws.total_mib, ws.private_mib), (72.0, Some(12.5)));
        for private in [0, 73 << 20] {
            assert_eq!(WorkingSet::from_bytes(72 << 20, private).private_mib, None);
        }
        assert!(super::current_working_set().total_mib > 0.0);
    }

    #[test]
    fn lists_own_process() {
        let me = std::process::id();
        assert!(super::list().iter().any(|(p, _)| *p == me));
        assert!(super::cmdline(me).is_some_and(|c| !c.is_empty()));
        let name = super::exe_name(me).unwrap();
        assert!(name.to_lowercase().ends_with(".exe") && !name.contains('\\'), "{name}");
        assert!(super::list().iter().any(|(p, n)| *p == me && n.eq_ignore_ascii_case(&name)));
    }
}
