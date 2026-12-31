//! Bounded HTTPS reads on workers. Lazy-load WinHTTP from System32 on the first request.
use std::ffi::c_void;

pub(crate) fn get(host: &str, path: &str, port: u16, limit: usize, redirects: bool) -> Option<String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    type HInternet = *mut c_void;
    type FnOpen = unsafe extern "system" fn(*const u16, u32, *const u16, *const u16, u32) -> HInternet;
    type FnConnect = unsafe extern "system" fn(HInternet, *const u16, u16, u32) -> HInternet;
    type FnOpenReq = unsafe extern "system" fn(HInternet, *const u16, *const u16, *const u16, *const u16, *const *const u16, u32) -> HInternet;
    type FnSend = unsafe extern "system" fn(HInternet, *const u16, u32, *const c_void, u32, u32, usize) -> i32;
    type FnRecv = unsafe extern "system" fn(HInternet, *mut c_void) -> i32;
    type FnRead = unsafe extern "system" fn(HInternet, *mut u8, u32, *mut u32) -> i32;
    type FnTimeout = unsafe extern "system" fn(HInternet, i32, i32, i32, i32) -> i32;
    type FnClose = unsafe extern "system" fn(HInternet) -> i32;
    type FnOption = unsafe extern "system" fn(HInternet, u32, *const c_void, u32) -> i32;
    type FnHeaders = unsafe extern "system" fn(HInternet, u32, *const u16, *mut c_void, *mut u32, *mut u32) -> i32;

    // WinHTTP may still have internal callbacks in flight after WinHttpCloseHandle.
    static MODULE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let hmod = *MODULE.get_or_init(|| unsafe {
        LoadLibraryExW(windows_sys::core::w!("winhttp.dll"), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) as usize
    }) as *mut c_void;
    if hmod.is_null() { return None; }
    macro_rules! sym {
        ($name:literal, $ty:ty) => {{
            let p = unsafe { GetProcAddress(hmod, concat!($name, "\0").as_ptr()) };
            unsafe { std::mem::transmute::<_, $ty>(p?) }
        }};
    }
    let open = sym!("WinHttpOpen", FnOpen);
    let connect = sym!("WinHttpConnect", FnConnect);
    let open_req = sym!("WinHttpOpenRequest", FnOpenReq);
    let send = sym!("WinHttpSendRequest", FnSend);
    let recv = sym!("WinHttpReceiveResponse", FnRecv);
    let read = sym!("WinHttpReadData", FnRead);
    let set_to = sym!("WinHttpSetTimeouts", FnTimeout);
    let close = sym!("WinHttpCloseHandle", FnClose);
    let option = sym!("WinHttpSetOption", FnOption);
    let headers = sym!("WinHttpQueryHeaders", FnHeaders);

    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let (ua, whost, wverb, wpath) = (wide("NativeBar/1.0"), wide(host), wide("GET"), wide(path));
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    let mut out = Vec::new();
    unsafe {
        let sess = open(ua.as_ptr(), 0, std::ptr::null(), std::ptr::null(), 0);
        if !sess.is_null() {
            // The fallback forecast and local clock can each take 6–7s to
            // return headers. Keep the shorter budget for primary sources.
            let receive_ms = if host == "wttr.in" { 8500 } else { 3500 };
            let _ = set_to(sess, 3000, 3000, 3500, receive_ms);
            let conn = connect(sess, whost.as_ptr(), port, 0);
            if !conn.is_null() {
                let req = open_req(conn, wverb.as_ptr(), wpath.as_ptr(), std::ptr::null(), std::ptr::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
                if !req.is_null() {
                    const REDIRECT_POLICY: u32 = 88;
                    const STATUS_CODE_NUMBER: u32 = 19 | 0x2000_0000;
                    let never = 0u32;
                    let (mut status, mut size) = (0u32, 4u32);
                    let allowed = redirects || option(req, REDIRECT_POLICY, (&raw const never).cast(), 4) != 0;
                    if allowed && send(req, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) != 0
                        && recv(req, std::ptr::null_mut()) != 0
                        && headers(req, STATUS_CODE_NUMBER, std::ptr::null(), (&raw mut status).cast(), &mut size, std::ptr::null_mut()) != 0
                        && status == 200 {
                        let started = std::time::Instant::now();
                        let (mut buf, mut got) = ([0u8; 4096], 0u32);
                        loop {
                            if started.elapsed().as_secs() >= 15 || read(req, buf.as_mut_ptr(), buf.len() as u32, &mut got) == 0
                                || out.len() + got as usize > limit {
                                out.clear();
                                break;
                            }
                            if got == 0 { break; }
                            out.extend_from_slice(&buf[..got as usize]);
                        }
                    }
                    close(req);
                }
                close(conn);
            }
            close(sess);
        }
    }
    String::from_utf8(out).ok().filter(|s| !s.is_empty())
}
