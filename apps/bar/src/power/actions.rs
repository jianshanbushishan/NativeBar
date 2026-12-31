use super::*;

/// Hibernate's glyph, shared by Start's power row: the clock (Segoe Fluent's power ring is half drawn).
pub(crate) fn hibernate_glyph() -> &'static str {
    "\u{E823}"
}

/// Start's power buttons, left to right: lock, sign out, switch user (with other accounts on the PC), sleep, hibernate (where
/// the PC can), restart, shut down.
pub(crate) fn start_power(hibernate: bool, other_accounts: bool) -> Vec<u8> {
    [0, 5, 6, 1, 4, 2, 3].into_iter().filter(|&p| (p != 4 || hibernate) && (p != 6 || other_accounts)).collect()
}

/// Whether Start power button `id` is visible under `hidden_mask` (bit `1 << id` hides it).
pub(crate) fn start_power_shown(hidden_mask: u32, id: u8) -> bool {
    id >= 32 || (hidden_mask & (1u32 << id)) == 0
}

/// Filters Start's supported power button list by the `Opt::HideStartPower` bitmask (bit `1 << id` = hidden).
pub(crate) fn visible_start_power(base: &[u8], hidden_mask: u32) -> Vec<u8> {
    base.iter().copied().filter(|&id| start_power_shown(hidden_mask, id)).collect()
}

/// Flips the visibility bit for Start power button `id` in `hidden_mask`.
pub(crate) fn toggle_power_bit(hidden_mask: u32, id: u8) -> u32 {
    if id < 32 { hidden_mask ^ (1u32 << id) } else { hidden_mask }
}

/// Somebody else has signed in on this PC before, and Windows' policy does not hide switching between accounts.
pub(crate) fn has_other_accounts() -> bool {
    use nativebar_common::reg::{get_dword, subkeys};
    people(&subkeys(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList")) > 1
        && get_dword(r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System", "HideFastUserSwitching") != Some(1)
}

/// How many of the profiles belong to people (local, domain or Entra accounts), not to Windows' own services.
fn people(sids: &[String]) -> usize {
    sids.iter().filter(|s| (s.starts_with("S-1-5-21-") || s.starts_with("S-1-12-1-")) && !s.ends_with(".bak")).count()
}

/// Shows Windows' sign-in screen and leaves this session running, as Windows' own Switch user does (#2423).
pub(crate) fn switch_user() {
    use windows_sys::Win32::System::{RemoteDesktop::{WTS_CURRENT_SESSION, WTSDisconnectSession}, Shutdown::LockWorkStation};
    unsafe {
        if WTSDisconnectSession(null_mut(), WTS_CURRENT_SESSION, 0) == 0 {
            LockWorkStation(); // refused: the lock screen leads to the other accounts too
        }
    }
}

/// The question that comes before a power action; `p` is the Start flyout's power index: 0 lock, 1 sleep, 2 restart,
/// 3 shut down, 4 hibernate, 5 sign out, 6 switch user.
pub(crate) fn power_question(p: u8) -> &'static str {
    match p {
        0 => t!("Lock the computer?", "要锁定计算机吗？"),
        1 => t!("Put the computer to sleep?", "要让计算机睡眠吗？"),
        2 => t!("Restart the computer?", "要重启计算机吗？"),
        3 => t!("Shut down the computer?", "要关闭计算机吗？"),
        6 => t!("Switch to another user?", "要切换到其他用户吗？"),
        5 => t!("Sign out of Windows?", "要注销 Windows 吗？"),
        _ => t!("Hibernate the computer?", "要让计算机休眠吗？"),
    }
}

/// Action labels shared with the Start menu confirmation.
pub(crate) fn power_verb(p: u8) -> &'static str {
    match p {
        0 => t!("Lock", "锁屏"),
        1 => t!("Sleep", "睡眠"),
        2 => t!("Restart", "重启"),
        3 => t!("Shut down", "关机"),
        6 => t!("Switch", "切换"),
        5 => t!("Sign out", "注销"),
        _ => t!("Hibernate", "休眠"),
    }
}

pub(crate) fn power_cancel() -> &'static str {
    t!("Cancel", "取消")
}


pub(crate) fn should_ask_power(confirm_on: bool) -> bool {
    confirm_on
}

pub(crate) fn power_confirm() -> bool {
    true
}

/// NativeBar, Win+X and the secondary power menus share the same modal prompt.
pub(crate) unsafe fn ask_power(p: u8) -> bool {
    if !should_ask_power(power_confirm()) {
        return true;
    }
    dialog::confirm(fly::power_face(p).0, power_question(p).to_string(), power_verb(p), matches!(p, 2 | 3))
}

/// Right click on Restart (#270): Windows' own startup options hold Safe Mode (three kinds) and "disable driver signature
/// enforcement" for one boot, so nothing in the boot configuration has to be changed and put back.
pub(crate) unsafe fn restart_menu(x: i32) {
    let items = vec![
        fly::MItem::new(t!("Advanced startup", "高级启动")),
    ];
    let sub = t!("Safe Mode, driver signature off", "安全模式、禁用驱动签名");
    fly::menu(x, Some((null_mut(), "\u{E777}", t!("Restart to…", "重启到…").to_string(), sub.to_string())), items, |_| {
        if ask_power(2) {
            if let Err(err) = nativebar_common::power::shutdown_exe(&["/r", "/o", "/t", "0"]) {
                MessageBoxW(BAR.load(Relaxed) as HWND, wide(&err.to_string()).as_ptr(), wide("NativeBar").as_ptr(), MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND);
            }
        }
    });
}

/// Right-click on Start's Sleep button: Hibernate, when Windows has it switched on (#509; also in Win+X).
pub(crate) unsafe fn sleep_menu(x: i32) {
    if !nativebar_common::power::can_hibernate() {
        return;
    }
    let items = vec![fly::MItem::new(t!("Hibernate", "休眠"))];
    fly::menu(x, None, items, |_| {
        if ask_power(4) {
            let _ = nativebar_common::power::shutdown_exe(&["/h"]);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_accounts_of_people_count_as_other_users() {
        let sids = ["S-1-5-18", "S-1-5-19", "S-1-5-20", "S-1-5-21-1-2-3-1001", "S-1-5-21-1-2-3-1001.bak", "S-1-5-80-7"].map(String::from);
        assert_eq!(super::people(&sids), 1);
        let shared = ["S-1-5-21-1-2-3-1001", "S-1-5-21-1-2-3-1002", "S-1-12-1-4-5-6-7"].map(String::from);
        assert_eq!(super::people(&shared), 3);
    }

    #[test]
    fn visible_start_power_filters_by_bitmask() {
        let full = start_power(true, true);
        assert_eq!(full, [0, 5, 6, 1, 4, 2, 3]);
        assert_eq!(visible_start_power(&full, 0), full);
        // Hide each individual power/session button and verify only that one disappears.
        for &id in &full {
            let masked = visible_start_power(&full, 1u32 << id);
            assert!(!masked.contains(&id), "id {id} should be hidden");
            assert_eq!(masked.len(), full.len() - 1);
        }
        // Hide Lock (0), Sign out (5), and Sleep (1) on a standard machine (no hibernate/other accounts).
        let core = start_power(false, false);
        assert_eq!(core, [0, 5, 1, 2, 3]);
        let mask = (1u32 << 0) | (1u32 << 5) | (1u32 << 1);
        assert_eq!(visible_start_power(&core, mask), [2, 3]);
        // Hide every button cleanly -> empty vec.
        let all_hidden = full.iter().fold(0u32, |m, &id| m | (1u32 << id));
        assert!(visible_start_power(&full, all_hidden).is_empty());
        assert!(visible_start_power(&core, u32::MAX).is_empty());
    }

    #[test]
    fn toggle_power_bit_round_trips_independently() {
        let mut mask = 0u32;
        for id in [0u8, 1, 2, 3, 4, 5, 6] {
            assert!(start_power_shown(mask, id));
            mask = toggle_power_bit(mask, id);
            assert!(!start_power_shown(mask, id));
        }
        // Flipping Sleep (1) back on leaves all other bits hidden.
        mask = toggle_power_bit(mask, 1);
        assert!(start_power_shown(mask, 1));
        for id in [0u8, 2, 3, 4, 5, 6] {
            assert!(!start_power_shown(mask, id));
        }
        // Flipping every remaining hidden bit returns mask to 0.
        for id in [0u8, 2, 3, 4, 5, 6] {
            mask = toggle_power_bit(mask, id);
        }
        assert_eq!(mask, 0);
        // Out-of-range id is a safe no-op.
        assert_eq!(toggle_power_bit(0b101, 32), 0b101);
        assert!(start_power_shown(u32::MAX, 32));
    }

    #[test]
    fn should_ask_power_follows_confirmation_setting() {
        assert!(super::should_ask_power(true));
        assert!(!super::should_ask_power(false));
    }
}
