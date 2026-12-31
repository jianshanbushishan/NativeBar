use super::*;

/// Whether a window's AppUserModelID names an app of its own rather than the program that runs it: an installed web
/// app (a Chrome PWA runs in chrome.exe) or a profile of one app. Its button then shows that app's icon, not the exe's
/// (#684). Pure, tested.
pub(super) fn own_app_id(win_aumid: &str, proc_aumid: &str) -> bool {
    !win_aumid.is_empty() && !win_aumid.eq_ignore_ascii_case(proc_aumid)
}

/// Whether `exe` is Windows' UWP frame host (`ApplicationFrameHost.exe`).
pub(crate) fn is_app_frame(exe: &str) -> bool {
    exe.ends_with(r"\applicationframehost.exe")
}

/// Picks the Store app id for an ApplicationFrameHost window: the CoreWindow's process id first,
/// falling back to the frame window's own AppUserModelID when CoreWindow is detached or suspended (#518).
pub(super) fn store_aumid<'a>(core_aumid: &'a str, win_aumid: &'a str) -> Option<&'a str> {
    if !core_aumid.is_empty() {
        Some(core_aumid)
    } else if !win_aumid.is_empty() {
        Some(win_aumid)
    } else {
        None
    }
}

pub(crate) unsafe fn store_frame_aumid(frame: HWND, aumid: &str) -> Option<String> {
    let mut frame_pid = 0u32;
    GetWindowThreadProcessId(frame, &mut frame_pid);
    let core = FindWindowExW(frame, null_mut(), wide("Windows.UI.Core.CoreWindow").as_ptr(), null());
    let core_id = if core.is_null() {
        String::new()
    } else {
        let mut pid = 0u32;
        GetWindowThreadProcessId(core, &mut pid);
        if pid != 0 && pid != frame_pid { nativebar_common::apps::proc_aumid(pid) } else { String::new() }
    };
    store_aumid(&core_id, aumid).map(str::to_string)
}


/// Shared image identity. Processes of the same app can share a rendered image,
/// but profiles, installed web apps, Store entries and relaunch resources cannot.
#[derive(Default, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Artwork {
    exe: String,
    pub(crate) id: String,
    process_id: String,
    resource: String,
    core: String,
}

impl Artwork {
    pub(crate) fn has_image(&self) -> bool {
        !self.resource.is_empty() || is_app_frame(&self.exe) || (!self.exe.is_empty() && !is_host(&self.exe))
    }

    /// Worker only. Every non-null result is owned by the caller.
    pub(crate) unsafe fn render(&self, px: i32) -> HICON {
        if !self.resource.is_empty() {
            let icon = relaunch_icon(&self.resource, px);
            if !icon.is_null() { return icon; }
        }
        let package = |id: &str| {
            if id.is_empty() { null_mut() } else { item_icon(&format!(r"shell:AppsFolder\{id}"), px) }
        };
        if is_app_frame(&self.exe) {
            let icon = package(&self.id);
            return if icon.is_null() { package(&self.core) } else { icon };
        }
        if self.exe.is_empty() || is_host(&self.exe) { return null_mut(); }
        if own_app_id(&self.id, &self.process_id) {
            let icon = package(&self.id);
            if !icon.is_null() { return icon; }
        }
        if self.exe.contains(r"\windowsapps\") && ExtractIconExW(wide(&self.exe).as_ptr(), -1, null_mut(), null_mut(), 0) == 0 {
            let icon = package(&self.process_id);
            if !icon.is_null() { return icon; }
        }
        let icon = msix_exe_icon(&self.exe, &self.id, px);
        if icon.is_null() { item_icon(&self.exe, px) } else { icon }
    }
}

/// Only this STA samples a foreign window's properties and icon. Its HICON
/// belongs to another process. Copy it now, keep only the number as a change token.
pub(crate) unsafe fn inspect_window(w: HWND, pid: u32, need_fallback: bool) -> (Artwork, usize, HICON) {
    let exe = exe_of(w);
    let mut id = win_aumid(w);
    let mut core = String::new();
    if is_app_frame(&exe) {
        if let Some(app) = store_frame_aumid(w, "") {
            if id.is_empty() { id = app.to_lowercase(); }
            else if !id.eq_ignore_ascii_case(&app) { core = app; }
        }
    }
    let process_id = if !is_host(&exe) && (!id.is_empty() || exe.contains(r"\windowsapps\")) {
        nativebar_common::apps::proc_aumid(pid)
    } else { String::new() };
    let resource = win_relaunch_icon(w);
    let (stamp, fallback) = if need_fallback || exe.is_empty() || is_host(&exe) {
        window_copy(w, &exe)
    } else { (0, null_mut()) };
    (Artwork { exe, id, process_id, resource, core }, stamp, fallback)
}

unsafe fn window_copy(w: HWND, exe: &str) -> (usize, HICON) {
    for which in [1usize, 2, 0] {
        let mut raw = 0;
        if SendMessageTimeoutW(w, WM_GETICON, which, 0, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, 40, &mut raw) == 0 {
            break;
        }
        if raw != 0 {
            let copy = CopyIcon(raw as HICON);
            if !copy.is_null() { return (raw, copy); }
        }
    }
    for field in [GCLP_HICON, GCLP_HICONSM] {
        let raw = GetClassLongPtrW(w, field);
        if raw != 0 {
            let copy = CopyIcon(raw as HICON);
            if !copy.is_null() { return (raw, copy); }
        }
    }
    let mut info = SHFILEINFOW::default();
    if !exe.is_empty() {
        SHGetFileInfoW(wide(exe).as_ptr(), 0, &mut info, size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
    }
    (0, info.hIcon)
}
