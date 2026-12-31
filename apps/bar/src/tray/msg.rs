//! topbar: tray notification icon message handling (Shell_NotifyIcon).

use super::*;
use super::order::overflow_key;

const WXWORK: &str = "wxwork.exe";

/// The first registration after TaskbarCreated can itself be the off frame.
/// Bind the worker result to the owner and slot, never a mutable position in TAPPS.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) struct MissingIcon {
    hwnd: usize,
    pid: u32,
    uid: u32,
    guid: [u8; 16],
}

impl MissingIcon {
    fn of(x: &TIcon) -> Option<Self> {
        (x.icon.is_null() && !x.hidden && x.pid != 0 && x.key.eq_ignore_ascii_case(WXWORK))
            .then_some(Self { hwnd: x.hwnd as usize, pid: x.pid, uid: x.uid, guid: x.guid })
    }

    /// STA only. A tray callback window need not have a corresponding taskbar button.
    pub(crate) unsafe fn load(self, px: i32) -> HICON {
        let hwnd = self.hwnd as HWND;
        if window_pid(hwnd) != self.pid { return null_mut(); }
        let exe = exe_of(hwnd);
        if !exe.rsplit('\\').next().is_some_and(|name| name.eq_ignore_ascii_case(WXWORK)) { return null_mut(); }
        let mut icon = item_icon(&exe, px);
        if icon.is_null() {
            ExtractIconExW(wide(&exe).as_ptr(), 0, null_mut(), &mut icon, 1);
        }
        icon
    }

    /// The service still owns its handle. Never overwrite an app-supplied image
    /// that arrived while the worker was reading the executable.
    pub(crate) unsafe fn fill(self, icon: HICON) {
        if icon.is_null() || window_pid(self.hwnd as HWND) != self.pid { return; }
        let filled = TAPPS.with_borrow_mut(|icons| {
            let index = icons.iter().position(|x| Self::of(x) == Some(self))?;
            let x = &mut icons[index];
            if !update_icon(x, icon) { return None; }
            x.blink = tray_icon::Blink::Recovered;
            Some(index)
        });
        if let Some(index) = filled {
            proc::invalidate_frame(index);
            settings::tray_changed();
        }
    }
}

#[cfg(test)]
pub(super) fn hidden_line(content: &str, guid: &[u8; 16], exe: &str) -> bool {
    let hex: String = guid.iter().map(|b| format!("{b:02x}")).collect();
    content
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .any(|l| l.eq_ignore_ascii_case(exe) || (*guid != [0; 16] && l.eq_ignore_ascii_case(&hex)))
}

/// Explorer's volume, network and power icons ({7820AE73/74/75-23E3-4229-82C1-E41CB67D5B9C}): the bar draws those itself.
/// Its other icons (printer queue, Safely Remove Hardware, microphone in use) stay (#127).
fn own_icon(guid: &[u8; 16]) -> bool {
    matches!(guid[0], 0x73..=0x75) && guid[1..] == [0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C]
}

/// WM_COPYDATA (dwData 1) from Shell_NotifyIcon: u32 magic, u32 NIM_*, then the platform-neutral NOTIFYICONDATA
/// (32-bit handles): hWnd@12 uID@16 uFlags@20 callback@24 hIcon@28 dwState@288 mask@292 version@808 guid@944.
pub(super) const TRAY_DATA: usize = 964;

/// The process that owns a window, 0 when it is gone.
pub(crate) unsafe fn window_pid(h: HWND) -> u32 {
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    pid
}

/// A GUID icon belongs to the process that registered it, as in Explorer: another process may not re-bind it while the
/// owner is alive. Shell_NotifyIcon puts nid.hWnd in WM_COPYDATA wParam, which is 0 for GUID-only updates (H.NotifyIcon),
/// so ownership can only be checked when the message names a window. A GUID whose owner window is gone is free again.
unsafe fn owns_guid(x: &TIcon, h: HWND) -> bool {
    if h.is_null() {
        return true; // GUID-only update: no window to check
    }
    let pid = window_pid(h);
    pid != 0 && (x.pid == pid || (!x.hwnd.is_null() && window_pid(x.hwnd) == 0))
}

fn tip_text(d: &[u8]) -> String {
    let w: Vec<u16> = d[32..288].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&w)
}

/// What `Shell_NotifyIcon` asks to be said (NIF_INFO, a "balloon"): Windows shows it as a pop-up, and the bar is the one that
/// got the message. `name`: whose icon it is, for a balloon without a title. An empty text takes the balloon back.
fn balloon(d: &[u8], name: &str) -> Option<notif::Note> {
    let s = |r: std::ops::Range<usize>| String::from_utf16_lossy(&d[r].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect::<Vec<u16>>());
    let (text, title) = (s(296..808), s(812..940));
    let app = if title.is_empty() { name.trim_end_matches(".exe").to_string() } else { title };
    (!text.trim().is_empty()).then(|| notif::Note { id: 0, aumid: String::new(), app, text })
}

#[cfg(test)]
#[test]
fn tray_balloon_ignores_withdrawal_and_prefers_the_supplied_title() {
    let mut data = [0u8; TRAY_DATA];
    assert!(balloon(&data, "sync.exe").is_none());
    data[296..298].copy_from_slice(&(' ' as u16).to_le_bytes());
    assert!(balloon(&data, "sync.exe").is_none());
    data[296..298].copy_from_slice(&('好' as u16).to_le_bytes());
    assert_eq!(balloon(&data, "sync.exe").unwrap().app, "sync");
    data[812..814].copy_from_slice(&('信' as u16).to_le_bytes());
    let note = balloon(&data, "sync.exe").unwrap();
    assert_eq!((note.app.as_str(), note.text.as_str()), ("信", "好"));
}

/// Only replace the owned handle with a usable image. During a blink it stays available
/// for recovery and for Studio's static snapshot, even when visible_icon() is null.
unsafe fn update_icon(x: &mut TIcon, raw: HICON) -> bool {
    if raw.is_null() {
        return !x.icon.is_null() && x.blink.hide(now_ms());
    }
    let copy = CopyIcon(raw);
    if copy.is_null() {
        let was_off = x.blink.off();
        x.blink.show();
        return was_off;
    }
    // WXWork can use a transparent bitmap for the off frame. Keep the pixel
    // check out of other apps' high-frequency animation updates.
    if x.key.eq_ignore_ascii_case(WXWORK) && icon_contrast::tray_is_blank(copy) {
        DestroyIcon(copy);
        return !x.icon.is_null() && x.blink.hide(now_ms());
    }
    x.blink.show();
    icon_contrast::destroy_tray_icon(x.icon);
    x.icon = copy;
    true
}

/// Any process may send this (the bar lets WM_COPYDATA through UIPI), so a short payload is dropped here as well as by the
/// caller: with panic = "abort" one bad slice would end the bar (#423). Tells `(accepted, changed)`: what Shell_NotifyIcon
/// answers its caller, and whether what the bar draws changed (an icon added, removed or replaced, or its visibility), so
/// the caller repaints at once: apps flash their tray icon by toggling NIM_MODIFY, which a one-second tick cannot
/// show (#545). Accepted is false for a request the bar cannot carry out, above all NIM_MODIFY of an icon that was never
/// added: a tray library that first tries to modify and only then adds trusts Shell_NotifyIcon's answer and would
/// otherwise never add its icon.
#[cfg(test)]
pub(super) unsafe fn tray_msg(d: &[u8]) -> (bool, bool) {
    let (ok, changed, _) = tray_update(d);
    (ok, changed)
}

/// The third component names a frame-only change. Keep the original CopyIcon, blink,
/// GUID ownership and notification behavior for all update types.
pub(super) unsafe fn tray_update(d: &[u8]) -> (bool, bool, Option<usize>) {
    if d.len() < TRAY_DATA {
        return (false, false, None);
    }
    let u = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    let (op, flags, uid) = (u(4), u(20), u(16));
    let h = u(12) as i32 as isize as HWND;
    let guid: [u8; 16] = if flags & 0x20 != 0 { d[944..960].try_into().unwrap() } else { [0; 16] };
    if op == 0 && h.is_null() {
        return (false, false, None); // NIM_ADD without a callback window
    }
    let (mut changed, mut tip_changed, mut said) = (false, None, None);
    let mut frame = None;
    let mut supplied_icon = false;
    let mut missing_icon = None;
    let ok = TAPPS.with_borrow_mut(|t| {
        // A GUID icon is identified by its GUID alone: H.NotifyIcon (Wave Link) sends modify, set version and delete
        // with hWnd = 0 and uID = 0. Without a GUID, window and id identify the icon.
        let pos = if guid != [0; 16] {
            t.iter().position(|x| x.guid == guid)
        } else {
            t.iter().position(|x| x.hwnd == h && x.uid == uid && x.guid == guid)
        };
        if guid != [0; 16] && pos.is_some_and(|i| !owns_guid(&t[i], h)) {
            return false; // another process's GUID icon: refuse instead of pretending it worked
        }
        match (op, pos) {
            (2, Some(i)) => {
                icon_contrast::destroy_tray_icon(t.remove(i).icon);
                changed = true;
                true
            }
            (2, None) => true, // deleting an icon that is not there: nothing to do, nothing to report
            (4, Some(i)) => {
                t[i].ver = u(808);
                true
            }
            (0 | 1, _) => {
                let tip = (flags & 4 != 0).then(|| tip_text(d));
                let i = match pos {
                    Some(i) => i,
                    None if op == 1 => return false, // modify of an icon we never saw: fail so the app adds it
                    None => {
                        let exe = exe_of(h);
                        let n = exe.rsplit('\\').next().unwrap_or("");
                        if (n == "explorer.exe" && own_icon(&guid)) || n == "NativeBar.exe" {
                            return true; // the system's own icons are drawn by the bar itself; report success so they don't retry
                        }
                        // User tray visibility rules (`Bar`/`Overflow`/`Hidden`) are applied dynamically in `tray/order.rs`
                        // so NativeBar Studio toggles take effect instantly without restarting `topbar`.
                        // TaskbarCreated can change the window (#799). Apps can also re-add an
                        // existing icon with a new uid (e.g. Intel Graphics Software) or right
                        // after destroying the old tray window before the 1s cleanup tick. While the old
                        // window lives, the same uid on another one is a second icon (Qt, #3372).
                        let pid = window_pid(h);
                        let tip_str = tip.as_deref().unwrap_or("");
                        if let Some(j) = t.iter().position(|x| {
                            let owner_pid = window_pid(x.hwnd);
                            let dead = !x.hwnd.is_null() && owner_pid == 0;
                            let same_owner = pid != 0 && x.pid == pid && x.key == n && (owner_pid == pid || dead);
                            let intel = n == "intelgraphicssoftware.exe" && (x.hwnd == h || x.uid == uid);
                            let same_tip = !tip_str.is_empty() && x.tip == tip_str && (x.hwnd == h || dead);
                            same_owner && x.guid == guid && ((x.uid == uid && dead) || intel || same_tip)
                        }) {
                            j
                        } else {
                            let overflow_key = overflow_key(t, &exe, uid, guid, h);
                            t.push(TIcon { hwnd: h, uid, guid, pid, icon: null_mut(), blink: Default::default(), cb: 0, ver: 0, hidden: false, standard_tip: false, tip: String::new(), key: n.to_string(), overflow_key });
                            changed = true;
                            t.len() - 1
                        }
                    }
                };
                let x = &mut t[i];
                let same_owner = h.is_null() || (x.hwnd == h && x.uid == uid);
                let was_hidden = x.hidden;
                if !h.is_null() {
                    // the owner recreated its window: NIM_ADD or NIM_MODIFY carries the new handle
                    x.hwnd = h;
                    x.uid = uid;
                }
                if flags & 1 != 0 {
                    x.cb = u(24);
                }
                if flags & 2 != 0 {
                    let missing = x.icon.is_null();
                    changed |= update_icon(x, u(28) as i32 as isize as HICON);
                    supplied_icon = missing && !x.icon.is_null();
                }
                if op == 0 || flags & (4 | 0x80) != 0 {
                    if x.standard_tip != (flags & 0x80 != 0) { tip_changed = Some(i); }
                    x.standard_tip = flags & 0x80 != 0; // NIF_SHOWTIP survives icon-only updates
                }
                if let Some(tip) = tip {
                    if x.tip != tip {
                        x.tip = tip;
                        tip_changed = Some(i);
                    }
                }
                if flags & 0x10 != 0 {
                    // The overflow order key changes when a second instance
                    // registers. Use the tray slot itself for live balloons.
                    let source = if x.guid != [0; 16] {
                        notif::BalloonSource::Guid(x.guid)
                    } else {
                        notif::BalloonSource::Icon { pid: x.pid, hwnd: x.hwnd as usize, uid: x.uid }
                    };
                    said = Some((source, balloon(d, &x.key)));
                }
                if flags & 8 != 0 && u(292) & 1 != 0 {
                    let hidden = u(288) & 1 != 0; // NIS_HIDDEN
                    if x.hidden != hidden {
                        x.hidden = hidden;
                        changed = true;
                    }
                }
                // TaskbarCreated can prompt an owner to resend NIM_ADD for its
                // existing slot. An exact match has the same geometry as MODIFY.
                if op == 0 || was_hidden != x.hidden {
                    missing_icon = MissingIcon::of(x);
                }
                if pos.is_some() && same_owner && was_hidden == x.hidden && changed { frame = Some(i); }
                true
            }
            _ => true,
        }
    });
    if let Some(request) = missing_icon { icon_service::request_tray(request, sc(tray_px())); }
    if let Some((source, note)) = said {
        if crate::startup::standalone() {
            notif::push_balloon(source, note);
        } else if let Some(note) = note {
            shared::spawn(move || {
                if notif::welcome() {
                    notif::FRESH.lock().unwrap().push(note);
                    PostMessageW(BAR.load(Relaxed) as HWND, TOAST, 0, 0);
                }
            });
        }
    }
    // Some owners add the row first and supply its image in a later MODIFY.
    // Keep ordinary animation frames on the cheap bar-only repaint path.
    if frame.is_some() && (op == 0 || supplied_icon || tip_changed.is_some()) { settings::tray_changed(); }
    if changed || tip_changed.is_some() || op == 4 { hover::refresh(tip_changed); }
    (ok, changed, frame)
}
