//! One writer across launchers, trial sessions and the elevated logon-task helper.
//! Waiting inside the message loop can deadlock startup verification. Fail fast instead.
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
    System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
};

pub struct Operation(HANDLE);

impl Operation {
    pub const STAGE: &str = "WinRust-topbar.staging";
    pub const PREPARING: &str = "WinRust-topbar.preparing";

    pub fn acquire() -> Result<Self, String> {
        Self::lock(r"Global\WinRust.Topbar.Operation.v1")
    }

    fn lock(name: &str) -> Result<Self, String> {
        let name: Vec<_> = name.encode_utf16().chain([0]).collect();
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if h.is_null() { return Err(std::io::Error::last_os_error().to_string()); }
            if matches!(WaitForSingleObject(h, 0), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                return Ok(Self(h));
            }
            CloseHandle(h);
        }
        Err(crate::t!("WinRust занят", "Another WinRust operation is in progress", zh: "另一个 WinRust 操作正在进行").into())
    }
}

impl Drop for Operation {
    fn drop(&mut self) {
        unsafe { ReleaseMutex(self.0); CloseHandle(self.0); }
    }
}

pub const PENDING: &str = "WinRust-topbar.recovery";
pub const DONE: &str = "WinRust-topbar.committed";

pub fn recovery_pending() -> bool {
    let root = std::path::PathBuf::from(crate::launch::program_files_dir());
    [PENDING, DONE, Operation::PREPARING, Operation::STAGE].iter().any(|name| root.join(name).try_exists().unwrap_or(true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_launcher_cannot_enter_until_the_guard_drops() {
        let name = format!(r"Local\WinRust-test-{}", std::process::id());
        let guard = Operation::lock(&name).unwrap();
        let busy = || std::thread::scope(|s| s.spawn(|| Operation::lock(&name).is_err()).join().unwrap());
        assert!(busy());
        drop(guard);
        assert!(!busy());
    }
}
