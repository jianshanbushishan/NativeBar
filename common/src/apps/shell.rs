use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::UI::Shell::{
    AO_NONE, ApplicationActivationManager, BHID_EnumItems, FOLDERID_AppsFolder, IApplicationActivationManager, IEnumShellItems, IShellItem,
    KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::core::PCWSTR;

// Shell objects belong to the thread that made them; the apartment is left on every return.
struct Apartment(bool);
impl Apartment {
    fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() })
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// (display name, app id) of everything in the shell's Apps folder (what the Windows Start menu lists).
pub fn apps_folder() -> Vec<(String, String)> {
    let mut out = vec![];
    unsafe {
        let _com = Apartment::new();
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return out };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut items = [None];
            let mut got = 0u32;
            if en.Next(&mut items, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(it) = items[0].take() else { break };
            let name = |k: SIGDN| {
                it.GetDisplayName(k).ok().map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
            };
            if let (Some(n), Some(id)) = (name(SIGDN_NORMALDISPLAY), name(SIGDN_PARENTRELATIVEPARSING)) {
                out.push((n, id));
            }
        }
    }
    out
}

/// The app ID of a Store process, empty for a desktop program or an inaccessible process.
pub fn proc_aumid(pid: u32) -> String {
    use windows_sys::Win32::{Foundation::CloseHandle, Storage::Packaging::Appx::GetApplicationUserModelId,
        System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION}};
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() { return String::new(); }
        let ok = GetApplicationUserModelId(p, &mut len, buf.as_mut_ptr()) == 0;
        CloseHandle(p);
        if !ok { return String::new(); }
    }
    String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
}

/// Starts a Store app by its app id through the activation manager. This works without Explorer as the shell, where
/// `shell:AppsFolder\<id>` handed to ShellExecute fails with "class not registered". false = it did not start.
pub fn activate(aumid: &str) -> bool {
    let id: Vec<u16> = aumid.encode_utf16().chain([0]).collect();
    unsafe {
        let _com = Apartment::new();
        CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_ALL)
            .and_then(|m| m.ActivateApplication(PCWSTR(id.as_ptr()), PCWSTR::null(), AO_NONE))
            .is_ok()
    }
}

/// The program file the Apps folder id of a desktop app names: the id is that path, often below a known folder
/// ("{6D809377-6AF0-444B-8957-A3773F02200E}\VideoLAN\VLC\vlc.exe" is in Program Files). None for Store apps.
pub fn program_path(id: &str) -> Option<String> {
    use windows::Win32::System::Com::CLSIDFromString;
    use windows::Win32::UI::Shell::SHGetKnownFolderPath;
    if id.get(1..3) == Some(r":\") {
        return Some(id.to_string());
    }
    let (guid, rest) = id.strip_prefix('{')?.split_once(r"}\")?;
    let g: Vec<u16> = format!("{{{guid}}}").encode_utf16().chain([0]).collect();
    unsafe {
        let folder = CLSIDFromString(PCWSTR(g.as_ptr())).ok()?;
        let p = SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None).ok()?;
        let base = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        Some(format!(r"{}\{rest}", base?))
    }
}
