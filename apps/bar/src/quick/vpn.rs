use super::*;

// -2 unread, -1 no Windows VPN profile, 0 disconnected, 1 connected, 2 connecting
static VPN: AtomicI8 = AtomicI8::new(-2);
pub(super) static VPN_BUSY: AtomicBool = AtomicBool::new(false);

/// The VPN connections set up in Windows: the [sections] of the user's and the machine's phone books.
fn ras_entries() -> Vec<String> {
    let books = [std::env::var_os("APPDATA").map(std::path::PathBuf::from), Some(std::path::PathBuf::from(nativebar_common::launch::program_data_dir()))];
    let mut out: Vec<String> = vec![];
    for b in books.into_iter().flatten() {
        let p = b.join(r"Microsoft\Network\Connections\Pbk\rasphone.pbk");
        for l in std::fs::read_to_string(p).unwrap_or_default().lines() {
            if let Some(n) = l.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']')).filter(|n| !n.is_empty()) {
                if !out.iter().any(|o| o == n) {
                    out.push(n.to_string());
                }
            }
        }
    }
    out
}

/// The names of Windows' VPN connections that are up. Asked of rasapi32, not read from `rasdial`'s text: that comes in
/// the console's code page, so a name with an accent never matched the phone book's (UTF-8). The DLL is loaded on first
/// use and only when Windows has a configured connection.
pub(super) fn ras_up() -> Vec<String> {
    use windows_sys::Win32::NetworkManagement::Rras::RASCONNW;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    type EnumConnections = unsafe extern "system" fn(*mut RASCONNW, *mut u32, *mut u32) -> u32;
    static ENUM: std::sync::OnceLock<Option<EnumConnections>> = std::sync::OnceLock::new();
    let found = ENUM.get_or_init(|| {
        let dll: Vec<u16> = "rasapi32.dll".encode_utf16().chain([0]).collect();
        // SAFETY: a system DLL by name, from System32 only; the pointer is RasEnumConnectionsW's, whose signature this is.
        unsafe {
            let m = LoadLibraryExW(dll.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if m.is_null() {
                return None;
            }
            GetProcAddress(m, c"RasEnumConnectionsW".as_ptr().cast()).map(|p| std::mem::transmute::<unsafe extern "system" fn() -> isize, EnumConnections>(p))
        }
    });
    let Some(enum_connections) = *found else { return vec![] };
    let size = std::mem::size_of::<RASCONNW>() as u32;
    let mut v = vec![RASCONNW::default(); 2];
    loop {
        v[0].dwSize = size; // the API reads the size from the first entry only
        let (mut bytes, mut n) = (size * v.len() as u32, 0u32);
        // SAFETY: `bytes` is the size of `v` in bytes; the call writes at most that many and `n` entries.
        let r = unsafe { enum_connections(v.as_mut_ptr(), &mut bytes, &mut n) };
        const ERROR_BUFFER_TOO_SMALL: u32 = 603;
        if r == ERROR_BUFFER_TOO_SMALL && (bytes / size) as usize > v.len() {
            v.resize((bytes / size) as usize, RASCONNW::default());
            continue;
        }
        if r != 0 {
            return vec![];
        }
        return v[..(n as usize).min(v.len())].iter().map(|c| String::from_utf16_lossy(&c.szEntryName[..c.szEntryName.iter().position(|&ch| ch == 0).unwrap_or(c.szEntryName.len())])).collect();
    }
}

fn active_entry<'a>(entries: &[String], connected: &'a [String]) -> Option<&'a str> {
    connected.iter().find(|name| entries.contains(name)).map(String::as_str)
}

pub(super) fn read_vpn() {
    let entries = ras_entries();
    let state = if entries.is_empty() { -1 } else { active_entry(&entries, &ras_up()).is_some() as i8 };
    VPN.store(state, Relaxed);
}

/// The VPN is on (or connecting); None when there is none to switch.
pub fn vpn() -> Option<bool> {
    match VPN.load(Relaxed) {
        0 => Some(false),
        1 | 2 => Some(true),
        _ => None,
    }
}

/// A VPN the tile can switch is there (read by `refresh`; hidden until then).
pub fn has_vpn() -> bool {
    VPN.load(Relaxed) >= 0
}

pub fn vpn_connecting() -> bool {
    VPN.load(Relaxed) == 2
}

/// Toggle the active Windows connection, or dial the first saved profile. False opens Settings.
pub fn toggle_vpn() -> bool {
    use std::os::windows::process::CommandExt;
    let entries = ras_entries();
    if entries.is_empty() {
        return false;
    }
    crate::shared::spawn_one(&VPN_BUSY, move || {
        let mut cmd = std::process::Command::new(nativebar_common::launch::system_program("rasdial.exe"));
        if let Some(name) = active_entry(&entries, &ras_up()) {
            VPN.store(0, Relaxed);
            cmd.args([name, "/disconnect"]);
        } else {
            VPN.store(2, Relaxed);
            cmd.arg(&entries[0]); // use the credentials Windows saved for this profile
        }
        let _ = cmd.creation_flags(0x0800_0000).output();
        read_vpn();
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_connected_windows_profiles_count_as_active() {
        let entries = ["Home".to_string(), "Büro".to_string()];
        let connected = ["Other".to_string(), "Büro".to_string()];
        assert_eq!(active_entry(&entries, &connected), Some("Büro"));
        assert_eq!(active_entry(&entries, &connected[..1]), None);
        assert_eq!(active_entry(&entries, &[]), None);
        assert_eq!(active_entry(&[], &connected), None);
    }
}
