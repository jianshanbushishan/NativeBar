//! topbar: the look files in %ProgramData%\NativeBar. The bar runs elevated, so the ones it creates are read-only to the
//! user's other programs; Settings (rust-settings) changes the look too, so users may write them (write only: not delete).

mod sta_worker;
pub(crate) use sta_worker::StaWorker;

/// A worker nobody waits for. False when Windows refuses the thread (memory runs short): `thread::spawn` panics then,
/// and a panic ends the bar.
pub(crate) fn spawn(f: impl FnOnce() + Send + 'static) -> bool {
    std::thread::Builder::new().spawn(f).is_ok()
}

/// The same for work that must not overlap: nothing starts while `busy` is set, and it is cleared when `f` ends.
pub(crate) fn spawn_one(busy: &'static std::sync::atomic::AtomicBool, f: impl FnOnce() + Send + 'static) {
    if busy.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let started = spawn(move || {
        f();
        busy.store(false, std::sync::atomic::Ordering::Relaxed);
    });
    if !started {
        busy.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

#[test]
fn work_that_must_not_overlap_runs_again_after_it_ended() {
    use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc::channel};
    static BUSY: AtomicBool = AtomicBool::new(false);
    let (go, wait) = channel::<()>();
    spawn_one(&BUSY, move || _ = wait.recv());
    spawn_one(&BUSY, || panic!("overlapped"));
    go.send(()).unwrap();
    while BUSY.load(Relaxed) { std::thread::yield_now(); }
    let (done, ran) = channel();
    spawn_one(&BUSY, move || done.send(()).unwrap());
    ran.recv().unwrap();
}

pub(crate) fn let_users_write() {
    if nativebar_common::ipc::sandbox_config_root().is_some() { return; }
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt};
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, GetFileInformationByHandle};
    let Some(dir) = nativebar_common::style::data_dir() else { return };
    let icacls = nativebar_common::launch::system_program("icacls.exe");
    spawn(move || {
        for name in nativebar_common::style::SHARED_FILES {
            let f = dir.join(name);
            // a plain file with one name only: never through a symlink or a hard link. The handle stays open (no delete
            // sharing) while icacls runs, so the name cannot be swapped for a link in between.
            let Ok(held) = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&f) else { continue };
            let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
            let read = unsafe { GetFileInformationByHandle(held.as_raw_handle() as _, &mut info) } != 0;
            if read && info.nNumberOfLinks == 1 && info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 && held.metadata().is_ok_and(|m| m.is_file()) {
                let _ = std::process::Command::new(&icacls).arg(&f).args(["/grant", "*S-1-5-32-545:(W)"]).creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */).output();
            }
        }
    });
}

const CF_UNICODETEXT: u32 = 13;

/// Copies UTF-8 text onto the system clipboard as `CF_UNICODETEXT`.
pub(crate) unsafe fn set_clip_text(owner: windows_sys::Win32::Foundation::HWND, text: &str) -> bool {
    set_clip_text_when(owner, text, || true)
}

/// Recheck a deferred copy under the clipboard lock. Prepare the replacement
/// before emptying the clipboard so allocation failure preserves its contents.
pub(crate) unsafe fn set_clip_text_when(owner: windows_sys::Win32::Foundation::HWND, text: &str, current: impl FnOnce() -> bool) -> bool {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    if OpenClipboard(owner) == 0 { return false; }
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
    let mut ok = false;
    if !mem.is_null() {
        let p = GlobalLock(mem) as *mut u16;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            GlobalUnlock(mem);
            ok = current() && EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, mem).is_null();
        }
        if !ok { GlobalFree(mem); }
    }
    CloseClipboard();
    ok
}

/// Reads at most `max_chars` UTF-16 code units of text from the clipboard (None if absent or busy).
pub(crate) unsafe fn get_clip_text_capped(owner: windows_sys::Win32::Foundation::HWND, max_chars: usize) -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    if OpenClipboard(owner) == 0 { return None; }
    let mut out = None;
    let h = GetClipboardData(CF_UNICODETEXT);
    if !h.is_null() {
        let cap = (GlobalSize(h) / 2).min(max_chars.saturating_add(1));
        let p = GlobalLock(h) as *const u16;
        if !p.is_null() && cap > 0 {
            let s = std::slice::from_raw_parts(p, cap);
            let n = s.iter().position(|&c| c == 0).unwrap_or(s.len()).min(max_chars);
            out = Some(String::from_utf16_lossy(&s[..n]));
            GlobalUnlock(h);
        }
    }
    CloseClipboard();
    out
}
