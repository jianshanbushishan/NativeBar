//! Windows Kernel Transaction Manager. Load it only for a registry change.
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FreeLibrary, GetLastError, HANDLE, HMODULE, INVALID_HANDLE_VALUE},
    Security::SECURITY_ATTRIBUTES,
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};

type Create = unsafe extern "system" fn(
    *mut SECURITY_ATTRIBUTES, *mut windows_sys::core::GUID, u32, u32, u32, u32, *const u16,
) -> HANDLE;
type Commit = unsafe extern "system" fn(HANDLE) -> i32;

struct Library(HMODULE);
impl Drop for Library {
    fn drop(&mut self) { unsafe { FreeLibrary(self.0); } }
}

struct Transaction(HANDLE);
impl Drop for Transaction {
    fn drop(&mut self) {
        // KTM rolls back when the last handle closes without CommitTransaction,
        // including when the helper is interrupted.
        unsafe { CloseHandle(self.0); }
    }
}

/// The callback borrows the transaction handle. Every participating key must be
/// opened with RegOpenKeyTransactedW or RegCreateKeyTransactedW and closed before
/// returning. Ordinary registry calls on independently opened keys do not join it.
pub fn run(f: impl FnOnce(HANDLE) -> Result<(), u32>) -> Result<(), u32> {
    let library = unsafe {
        let module = LoadLibraryExW(windows_sys::w!("ktmw32.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() { return Err(GetLastError()); }
        Library(module)
    };
    // These signatures match ktmw32.h. Keep the DLL loaded through commit and
    // handle cleanup, including all early returns from the callback.
    let (tx, commit) = unsafe {
        let create: Create = std::mem::transmute(GetProcAddress(library.0, c"CreateTransaction".as_ptr().cast()).ok_or_else(|| GetLastError())?);
        let commit: Commit = std::mem::transmute(GetProcAddress(library.0, c"CommitTransaction".as_ptr().cast()).ok_or_else(|| GetLastError())?);
        let handle = create(null_mut(), null_mut(), 0, 0, 0, 15_000, null());
        if handle == INVALID_HANDLE_VALUE { return Err(GetLastError()); }
        (Transaction(handle), commit)
    };
    f(tx.0)?;
    if unsafe { commit(tx.0) } == 0 { return Err(unsafe { GetLastError() }); }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn empty_native_transaction_commits_and_propagates_abort_without_registry_writes() {
        assert_eq!(super::run(|_| Ok(())), Ok(()));
        assert_eq!(super::run(|_| Err(123)), Err(123));
    }
}
