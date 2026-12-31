//! Shortcut file storage, 1-second cached reads, and cross-process broadcast.
use super::{
    ALL, Action, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut, Table, parse_table,
};
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_ABANDONED, WAIT_OBJECT_0},
    System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
    UI::{
        Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT},
        WindowsAndMessaging::{ChangeWindowMessageFilterEx, HWND_BROADCAST, MSGFLT_ALLOW, PostMessageW, RegisterWindowMessageW},
    },
};

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn file() -> Option<PathBuf> {
    if let Some(root) = crate::ipc::sandbox_config_root() { return Some(root.join(r"user\NativeBar\shortcuts.txt")); }
    if let Some(p) = std::env::var_os("NATIVEBAR_SHORTCUTS") {
        return Some(p.into());
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(crate::launch::program_data_dir()));
    Some(base.join("NativeBar").join("shortcuts.txt"))
}

static TABLE: [AtomicU32; ALL.len()] = [const { AtomicU32::new(u32::MAX) }; ALL.len()];
static READ_AT: AtomicU64 = AtomicU64::new(0);

fn store(t: &Table) {
    for (a, s) in TABLE.iter().zip(t) {
        a.store(s.pack(), Relaxed);
    }
    READ_AT.store(now_ms(), Relaxed);
}

/// Reads the file again now.
pub fn reload() {
    match file().map(std::fs::read_to_string) {
        Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => {} // unreadable: keep the table, not the defaults
        r => store(&parse_table(&r.and_then(Result::ok).unwrap_or_default())),
    }
}

/// No file access: for hook callbacks. The defaults until the first `reload`/`get`.
pub fn cached(a: Action) -> Shortcut {
    match TABLE[a as usize].load(Relaxed) {
        u32::MAX => a.default(),
        v => Shortcut::unpack(v),
    }
}

/// Snapshot of cached shortcuts without touching the filesystem (safe inside a low-level keyboard hook).
pub fn cached_table() -> Table {
    ALL.map(cached)
}

/// The current shortcut; the file is read again at most once a second, so a program that missed the broadcast follows too.
pub fn get(a: Action) -> Shortcut {
    if TABLE[0].load(Relaxed) == u32::MAX || now_ms().saturating_sub(READ_AT.load(Relaxed)) > 1000 {
        reload();
    }
    cached(a)
}

pub fn snapshot() -> Table {
    get(ALL[0]);
    ALL.map(cached)
}

/// The "shortcuts changed" broadcast message.
pub fn msg() -> u32 {
    static M: AtomicU32 = AtomicU32::new(0);
    match M.load(Relaxed) {
        0 => {
            let n: Vec<u16> = "NativeBarShortcutsChanged\0".encode_utf16().collect();
            let m = unsafe { RegisterWindowMessageW(n.as_ptr()) };
            M.store(m, Relaxed);
            m
        }
        m => m,
    }
}

/// Lets an elevated window receive the broadcast of an unelevated settings program (UIPI would drop it).
pub fn allow_broadcast(hwnd: *mut core::ffi::c_void) {
    if !hwnd.is_null() {
        unsafe { ChangeWindowMessageFilterEx(hwnd, msg(), MSGFLT_ALLOW, std::ptr::null_mut()) };
    }
}

/// Cross-process lock for the read-modify-write of `shortcuts.txt`: a named mutex, so two programs (or two threads of one)
/// cannot read the same file, edit different bindings, and have the second replace clobber the first. The handle is
/// released when the guard drops; a process that dies while holding it releases it too.
pub(crate) struct SaveLock(*mut core::ffi::c_void);

impl Drop for SaveLock {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

pub(crate) fn lock_save() -> Result<SaveLock, String> {
    let name: Vec<u16> = "Local\\NativeBar-ShortcutsSave\0".encode_utf16().collect();
    let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if h.is_null() {
        return Err("shortcuts save lock: CreateMutexW failed".into());
    }
    // WAIT_OBJECT_0 or WAIT_ABANDONED means this call owns the mutex (WAIT_ABANDONED happens when a previous owner
    // exited without releasing it, which is still safe to recover from for a read-modify-write).
    let rc = unsafe { WaitForSingleObject(h, 10_000) };
    if rc != WAIT_OBJECT_0 && rc != WAIT_ABANDONED {
        unsafe { CloseHandle(h) };
        return Err("shortcuts save lock: timed out".into());
    }
    Ok(SaveLock(h))
}

pub(crate) fn publish(t: &Table) {
    store(t);
    unsafe { PostMessageW(HWND_BROADCAST, msg(), 0, 0) };
}

/// Win / Ctrl / Alt / Shift held now, as seen by the thread's message queue (for a window's key messages).
pub fn current_mods() -> u32 {
    let down = |vk: u16| unsafe { GetKeyState(vk as i32) } < 0;
    (if down(VK_MENU) { MOD_ALT } else { 0 })
        | (if down(VK_CONTROL) { MOD_CONTROL } else { 0 })
        | (if down(VK_SHIFT) { MOD_SHIFT } else { 0 })
        | (if down(VK_LWIN) || down(VK_RWIN) { MOD_WIN } else { 0 })
}

