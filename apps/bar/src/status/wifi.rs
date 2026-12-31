use super::*;

static HAS_WLAN: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1); // -1 unread, 0 no Wi-Fi interface, 1 at least one
static WLAN_RADIO: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1); // -1 unread/none, 0 all off, 1 at least one on

static WLAN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0); // WLAN client handle, opened once (opening it talks to wlansvc every time)
static READ: std::sync::Mutex<Option<(i32, bool, bool)>> = std::sync::Mutex::new(None); // the last answer: WIFI, INET, WIRED

pub(crate) fn wlan_present() -> Option<bool> {
    match HAS_WLAN.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub(crate) fn wlan_radio_on() -> Option<bool> {
    match WLAN_RADIO.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub(crate) fn set_wlan_radio(on: Option<bool>) {
    WLAN_RADIO.store(match on { Some(true) => 1, Some(false) => 0, None => -1 }, Relaxed);
}

/// True when at least one PHY on the interface has both its software and hardware radios on.
pub(crate) fn phy_radio_on(st: &WLAN_RADIO_STATE) -> bool {
    let phys = &st.PhyRadioState[..(st.dwNumberOfPhys as usize).min(st.PhyRadioState.len())];
    phys.iter().any(|x| x.dot11SoftwareRadioState == dot11_radio_state_on && x.dot11HardwareRadioState == dot11_radio_state_on)
}

pub(crate) unsafe fn wlan_iface_radio_on(h: HANDLE, g: &windows_sys::core::GUID) -> Option<bool> {
    let (mut size, mut data) = (0u32, null_mut());
    if WlanQueryInterface(h, g, wlan_intf_opcode_radio_state, null(), &mut size, &mut data, null_mut()) != 0 || data.is_null() {
        return None;
    }
    let on = (size as usize >= size_of::<WLAN_RADIO_STATE>()).then(|| phy_radio_on(&*(data as *const WLAN_RADIO_STATE)));
    WlanFreeMemory(data);
    on
}

// WLAN and IP Helper need no apartment. Borrow a pool thread for each burst instead of
// parking a dedicated thread between 6 s polls. Only one callback may use WLAN at a time.
use std::sync::atomic::{AtomicU8, Ordering::AcqRel};
const IDLE: u8 = 0;
const READING: u8 = 1;
const QUEUED: u8 = 2;
static POLL: AtomicU8 = AtomicU8::new(IDLE);

fn drain_polls(state: &AtomicU8, mut read: impl FnMut()) {
    loop {
        state.swap(READING, AcqRel);
        read();
        // A notification during a read requests one more pass, even if several arrived.
        if state.compare_exchange(READING, IDLE, AcqRel, Relaxed).is_ok() { return; }
    }
}

fn wake_wifi_worker() {
    use windows_sys::Win32::System::Threading::{PTP_CALLBACK_INSTANCE, TrySubmitThreadpoolCallback};
    unsafe extern "system" fn poll(_: PTP_CALLBACK_INSTANCE, _: *mut std::ffi::c_void) {
        drain_polls(&POLL, || {
            let net = unsafe { ask_network() };
            *READ.lock().unwrap_or_else(|e| e.into_inner()) = Some(net);
        });
    }
    if POLL.swap(QUEUED, AcqRel) == IDLE && unsafe { TrySubmitThreadpoolCallback(Some(poll), null_mut(), null()) } == 0 {
        POLL.store(IDLE, std::sync::atomic::Ordering::Release); // retry next tick
    }
}

/// Asks Windows about the network again, on a pool thread: the WLAN service takes 6 to 26 ms, a dropped frame
/// on the bar's own thread. `show_wifi` takes the answer. Only the first reading is waited for.
pub(crate) fn read_wifi() {
    let first = READ.lock().unwrap_or_else(|e| e.into_inner()).is_none();
    if first {
        let net = unsafe { ask_network() };
        *READ.lock().unwrap_or_else(|e| e.into_inner()) = Some(net);
    } else {
        wake_wifi_worker();
    }
    show_wifi();
}

/// Gives the last answer to the icon and the panels.
pub(crate) fn show_wifi() {
    if let Some((wifi, inet, wired)) = *READ.lock().unwrap() {
        WIFI.set(wifi);
        INET.set(inet);
        WIRED.set(wired);
    }
}

unsafe fn ask_network() -> (i32, bool, bool) {
    let mut h: HANDLE = WLAN.load(Relaxed) as HANDLE;
    let mut q = -1;
    if h.is_null() {
        let mut ver = 0u32;
        if !nativebar_common::wlan_api() || WlanOpenHandle(2, null(), &mut ver, &mut h) != 0 {
            h = null_mut();
            HAS_WLAN.store(0, Relaxed);
            set_wlan_radio(None);
        }
        WLAN.store(h as usize, Relaxed);
    }
    if !h.is_null() {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = null_mut();
        if WlanEnumInterfaces(h, null(), &mut list) != 0 {
            WlanCloseHandle(h, null()); // stale handle (service restarted): reopen next time
            WLAN.store(0, Relaxed);
        } else {
            let l = &*list;
            HAS_WLAN.store(if l.dwNumberOfItems > 0 { 1 } else { 0 }, Relaxed);
            let mut radio: Option<bool> = None;
            for i in 0..l.dwNumberOfItems as usize {
                let ifc = &*l.InterfaceInfo.as_ptr().add(i);
                if let Some(on) = wlan_iface_radio_on(h, &ifc.InterfaceGuid) {
                    radio = Some(radio.unwrap_or(false) || on);
                }
                let (mut size, mut data) = (0u32, null_mut());
                if ifc.isState != wlan_interface_state_connected {
                    continue;
                }
                if WlanQueryInterface(h, &ifc.InterfaceGuid, wlan_intf_opcode_current_connection, null(), &mut size, &mut data, null_mut()) == 0 {
                    q = (*(data as *const WLAN_CONNECTION_ATTRIBUTES)).wlanAssociationAttributes.wlanSignalQuality as i32;
                    WlanFreeMemory(data);
                } else {
                    // the details need the location permission (Windows 11 24H2): still Wi-Fi, never "cable" (#174)
                    q = q.max(100);
                }
            }
            set_wlan_radio(radio);
            WlanFreeMemory(list as *const _);
        }
    }
    // Windows' own verdict (the same one its tray icon shows): a connection without internet is not "online"
    use windows_sys::Win32::{Foundation::FARPROC, Networking::WinSock::{NL_NETWORK_CONNECTIVITY_HINT, NetworkConnectivityLevelHintConstrainedInternetAccess, NetworkConnectivityLevelHintInternetAccess}};
    type Hint = unsafe extern "system" fn(*mut NL_NETWORK_CONNECTIVITY_HINT) -> u32;
    // looked up at run time: before Windows 10 2004 a static import stops the whole bar from loading (#318)
    static HINT: std::sync::OnceLock<FARPROC> = std::sync::OnceLock::new();
    let get = *HINT.get_or_init(|| GetProcAddress(LoadLibraryExW(wide("iphlpapi.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32), c"GetNetworkConnectivityHint".as_ptr().cast()));
    let mut hint: NL_NETWORK_CONNECTIVITY_HINT = zeroed();
    // a failed call (old Windows) counts as online: never show "no internet" on a guess
    let hint_online = get.is_none_or(|f| std::mem::transmute::<_, Hint>(f)(&mut hint) != 0) || {
        let lvl = hint.ConnectivityLevel;
        lvl == NetworkConnectivityLevelHintInternetAccess || lvl == NetworkConnectivityLevelHintConstrainedInternetAccess
    };
    (q, hint_online, wired_in_use())
}

/// What the network icon shows: the connection in use (see `link`).
pub(crate) fn net() -> Link {
    link(WIFI.get(), INET.get(), WIRED.get())
}

/// True when a physical non-Wi-Fi adapter carries the default route; a VPN must not override the Wi-Fi reading.
/// A cable in use still outranks connected Wi-Fi (#555).
fn wired_in_use() -> bool {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetBestInterface, GetIfEntry2, IF_TYPE_IEEE80211, MIB_IF_ROW2};
    let mut idx = 0u32;
    // no route at all: keep the Wi-Fi reading rather than claim a cable
    if unsafe { GetBestInterface(0, &mut idx) } != 0 { return false; }
    let mut row = MIB_IF_ROW2 { InterfaceIndex: idx, ..Default::default() };
    unsafe { GetIfEntry2(&mut row) == 0 && wired_route(row.Type == IF_TYPE_IEEE80211, row.InterfaceAndOperStatusFlags._bitfield & 1 != 0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_polls_coalesce_without_losing_a_change_during_read() {
        let state = AtomicU8::new(QUEUED);
        let mut reads = 0;
        drain_polls(&state, || {
            reads += 1;
            if reads == 1 {
                assert_eq!(state.swap(QUEUED, AcqRel), READING);
                assert_eq!(state.swap(QUEUED, AcqRel), QUEUED);
            }
        });
        assert_eq!(reads, 2);
        assert_eq!(state.swap(QUEUED, AcqRel), IDLE);
    }

    fn state(n: u32, phys: &[(DOT11_RADIO_STATE, DOT11_RADIO_STATE)]) -> WLAN_RADIO_STATE {
        let mut st: WLAN_RADIO_STATE = unsafe { zeroed() };
        st.dwNumberOfPhys = n;
        for (i, &(soft, hard)) in phys.iter().enumerate() {
            st.PhyRadioState[i] = WLAN_PHY_RADIO_STATE {
                dwPhyIndex: i as u32,
                dot11SoftwareRadioState: soft,
                dot11HardwareRadioState: hard,
            };
        }
        st
    }

    #[test]
    fn phy_radio_on_requires_both_software_and_hardware_on_and_clamps_count() {
        assert!(!phy_radio_on(&state(0, &[])));
        assert!(phy_radio_on(&state(1, &[(dot11_radio_state_on, dot11_radio_state_on)])));
        assert!(!phy_radio_on(&state(1, &[(dot11_radio_state_off, dot11_radio_state_on)])));
        assert!(!phy_radio_on(&state(1, &[(dot11_radio_state_on, dot11_radio_state_off)])));
        assert!(!phy_radio_on(&state(1, &[(dot11_radio_state_off, dot11_radio_state_off)])));
        assert!(phy_radio_on(&state(2, &[(dot11_radio_state_off, dot11_radio_state_on), (dot11_radio_state_on, dot11_radio_state_on)])));
        assert!(phy_radio_on(&state(99, &[(dot11_radio_state_on, dot11_radio_state_on)])));
        assert!(!phy_radio_on(&state(u32::MAX, &[])));
    }
}

