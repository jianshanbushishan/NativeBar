//! topbar: the right click menu of a button and moving the bar between monitors.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

mod clock;
pub(super) use clock::{clock_menu, window_count, wstr_of};

struct PathCopy {
    owner: usize,
    link: String,
    window: usize,
    pid: u32,
    request: u64,
    sequence: u32,
}

impl PathCopy {
    fn current(&self, latest: u64, clipboard: u32) -> bool {
        self.request == latest && self.sequence == clipboard
    }
}

/// Resolving an IShellLink can involve disk or network I/O. Keep it and any
/// clipboard contention off the bar thread, even when the menu has closed.
unsafe fn copy_path(owner: HWND, link: String, window: Option<HWND>, pid: u32) {
    use std::{sync::atomic::AtomicU64, time::Duration};
    use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
    static LATEST: AtomicU64 = AtomicU64::new(0);
    static COPY: shared::StaWorker<PathCopy, ()> = shared::StaWorker::new(Duration::from_secs(2), || (), |_, job, _| unsafe {
        let owner = job.owner as HWND;
        let current = || job.current(LATEST.load(Relaxed), GetClipboardSequenceNumber()) && pid_of(owner) == std::process::id();
        if !current() { return; }
        let path = if !job.link.is_empty() {
            lnk_path(&wide(&job.link))
        } else {
            let w = job.window as HWND;
            if job.pid == 0 || pid_of(w) != job.pid { return; }
            exe_raw(w)
        };
        if path.is_empty() { return; }
        for attempt in 0..5 {
            if !current() || shared::set_clip_text_when(owner, &path, current) { break; }
            if attempt < 4 { std::thread::sleep(Duration::from_millis(20)); }
        }
    });
    COPY.submit(PathCopy {
        owner: owner as usize, link, window: window.unwrap_or_default() as usize, pid,
        request: LATEST.fetch_add(1, Relaxed).wrapping_add(1), sequence: GetClipboardSequenceNumber(),
    });
}

#[cfg(test)]
#[test]
fn a_slow_path_lookup_yields_to_newer_menu_requests_and_external_copies() {
    let copy = PathCopy { owner: 1, link: String::new(), window: 2, pid: 3, request: 4, sequence: 5 };
    assert!(copy.current(4, 5));
    assert!(!copy.current(5, 5));
    assert!(!copy.current(4, 6));
}

/// Right-click menu of an app button, like the Windows 11 jump list: the app on top, its windows (when there are several),
/// open / run as administrator / pin / Start, then close and end process in red.
pub(super) unsafe fn app_menu(hwnd: HWND, h: i32) {
    app_menu_on(hwnd, h, None);
}

/// The same menu for another monitor's bar: `on` is `(screen x, bar, bar at the top)`, and the menu opens there, over
/// that bar, instead of above the primary bar's button.
pub(super) unsafe fn app_menu_on(hwnd: HWND, h: i32, on: Option<(i32, HWND, bool)>) {
    #[derive(Clone, Copy)]
    enum A {
        Win(HWND),
        Open,
        Admin,
        DiffUser,
        CopyPath,
        Pin,
        Start,
        Monitor,
        Close,
        Kill,
        Jump(usize),
        Caption,
    }
    let Some(mut button) = BTNS.with_borrow(|b| b.get(h as usize).cloned()) else { return };
    if let Some((_, bar, _)) = on {
        second::retain_local_windows(bar, &mut button.wins);
        if button.wins.is_empty() && button.pin.is_none() { return; }
    }
    let header = icon_service::button(&button, icon_px());
    let Btn { wins, pin, .. } = button;
    let exe = wins.first().map(|&w| exe_of(w)).unwrap_or_default();
    let store = wins.first().filter(|_| is_app_frame(&exe)).and_then(|&w| store_window_id(w));
    // Snapshot the pin before calling the shell. A pin can move or disappear while the menu is open.
    let (lnk, pin_target, program, package, terminal) = pin.and_then(|p| PINS.with_borrow(|pins| {
        let x = pins.get(p)?;
        let package = x.aumid.contains('!').then(|| x.aumid.clone());
        Some((wstr_of(&x.lnk), x.target.clone(), nativebar_common::launch::is_program(&x.target), package, fly::Launcher::terminal_pin(x)))
    })).unwrap_or_default();
    let has_target = !pin_target.is_empty();
    let relaunch = wins.first().filter(|_| pin.is_none()).and_then(|&w| relaunch_of(w));
    let launch = if lnk.is_empty() { exe.clone() } else { lnk.clone() };
    let stem = std::path::Path::new(&launch).file_stem().unwrap_or_default().to_string_lossy().to_string();
    let own_name = wins.first().map(|&w| unsafe { win_relaunch_name(w) }).unwrap_or_default();
    let name: String = if !own_name.is_empty() {
        own_name
    } else {
        stem.chars().take(1).flat_map(char::to_uppercase).chain(stem.chars().skip(1)).collect()
    };
    let sub = match (wins.len(), pin.is_some()) {
        (0, _) => t!("Pinned · not running", "已固定 · 未运行").to_string(),
        (n, true) => tf!("Pinned · {}", "已固定 · {}", window_count(n)),
        (n, false) => tf!("Running · {}", "运行中 · {}", window_count(n)),
    };
    let mut held_icons = vec![header];
    let admin = if !lnk.is_empty() {
        terminal.or_else(|| fly::Launcher::for_pin(&launch, program, package.as_deref().unwrap_or_default()))
    } else { None };
    let diff_user = if !lnk.is_empty() {
        let target = pin_target.as_str();
        if package.is_none() && fly::Launcher::for_exe(target).is_some() {
            admin.as_ref().and_then(fly::Launcher::for_different_user)
        } else {
            None
        }
    } else {
        fly::Launcher::for_exe(&launch)
    };
    let mut items: Vec<(fly::MItem, A)> = Vec::with_capacity(8 + wins.len().min(6));
    if wins.len() > 1 {
        for &w in wins.iter().take(6) {
            let icon = icon_service::window(w, sc(16));
            items.push((fly::MItem { icon: icon.handle(), ..fly::MItem::new(win_title(w)).closable() }, A::Win(w)));
            held_icons.push(icon);
        }
    }
    // the app's own jump list, as on the Windows taskbar: its categories ("Recently closed"), then its tasks ("New
    // incognito window" in Brave or Chrome)
    let jexe = if exe.is_empty() { &pin_target } else { &exe };
    let mut jumps: Vec<_> = Vec::new();
    if !jexe.is_empty() {
        for g in jump::for_exe(jexe) {
            let caption = g.name.clone().unwrap_or_else(|| t!("Tasks", "任务").to_string());
            let head = fly::MItem::head(caption);
            items.push((if items.is_empty() { head } else { head.sep() }, A::Caption));
            for it in g.items.into_iter().take(if g.name.is_some() { 5 } else { 8 }) {
                items.push((fly::MItem { icon: it.icon.0 as HICON, ..fly::MItem::new(it.title) }, A::Jump(jumps.len())));
                jumps.push((it.target, it.args, it.icon)); // keep the icon alive while the menu draws it
            }
        }
    }
    if items.iter().any(|(it, a)| matches!(a, A::Jump(_)) && it.label.chars().count() > 28) {
        fly::widen_next_menu(48);
    }
    if !launch.is_empty() {
        let it = fly::MItem::new(if wins.is_empty() { t!("Open", "打开") } else { t!("New window", "新建窗口") });
        items.push((if items.is_empty() { it } else { it.sep() }, A::Open));
        if admin.is_some() {
            items.push((fly::MItem::new(fly::admin_label()), A::Admin));
        }
        if diff_user.is_some() {
            items.push((fly::MItem::new(fly::diff_user_label()), A::DiffUser));
        }
    }
    if has_target || (lnk.is_empty() && !launch.is_empty()) {
        items.push((fly::MItem::new(t!("Copy path", "复制路径")), A::CopyPath));
    }
    if crate::pins::can_edit_shortcuts() {
        if pin.is_some() {
            items.push((fly::MItem::new(t!("Unpin from the bar", "从任务栏取消固定")), A::Pin));
        } else if !exe.is_empty() && (store.is_some() || !is_app_frame(&exe)) {
            items.push((fly::MItem::new(t!("Pin to the bar", "固定到任务栏")), A::Pin));
        }
    }
    // A running packaged app can share its exe with other entries. Prefer the process's
    // exact ID for Start, without changing Copy path or a shortcut's launch arguments.
    let pin_menu = (!launch.is_empty()).then(|| {
        if lnk.is_empty() {
            let id = store.clone().or_else(|| {
                let (family, _) = msix_family(&exe)?;
                let id = nativebar_common::apps::proc_aumid(pid_of(*wins.first()?));
                pick_app_id(&family, &id, &[], &[])
            });
            if let Some(id) = id { return fly::PinMenu::new(&format!(r"shell:AppsFolder\{id}")); }
        }
        fly::PinMenu::new(&launch)
    });
    let pin_row = items.len();
    if let Some(check) = &pin_menu {
        items.push((check.row(), A::Start));
    }
    if !wins.is_empty() {
        if GetSystemMetrics(SM_CMONITORS) > 1 {
            items.push((fly::MItem::new(t!("Move to the next monitor", "移到下一个显示器")), A::Monitor));
        }
        let close = fly::MItem::new(if wins.len() > 1 { t!("Close all windows", "关闭所有窗口") } else { t!("Close window", "关闭窗口") }).hint("Alt+F4");
        items.push((fly::MItem::new(t!("End process", "结束进程")).danger().sep(), A::Kill));
        items.push((close, A::Close));
    }
    let acts: Vec<A> = items.iter().map(|x| x.1).collect();
    let rows: Vec<Option<HWND>> = acts.iter().map(|a| if let A::Win(w) = *a { Some(w) } else { None }).collect();
    let items = items.into_iter().map(|x| x.0).collect();
    let first_pid = wins.first().map_or(0, |&w| { let mut pid = 0; GetWindowThreadProcessId(w, &mut pid); pid });
    let preview_wins = wins.clone();
    thumbs::hide_preview();
    let cx = match on {
        Some((cx, ..)) => cx,
        None => tip_cx(&bar_layout(hwnd), h),
    };
    let choice = pin_menu.clone();
    fly::menu(cx, Some((held_icons[0].handle(), "", name, sub)), items, move |i| {
        let _keep_icons = &held_icons;
        match acts.get(i).copied() {
            Some(A::Win(w)) => {
                bring(w);
            }
            Some(A::Open) => {
                open(&wide(&launch));
            }
            Some(A::Admin) => if let Some(admin) = admin { admin.launch(); },
            Some(A::DiffUser) => if let Some(user) = diff_user { user.launch_as_user(); },
            Some(A::CopyPath) => copy_path(hwnd, lnk, wins.first().copied(), first_pid),
            Some(A::Pin) => {
                // by path, not by the index seen when the menu opened: PINS may have changed meanwhile
                match PINS.with_borrow(|p| p.iter().position(|x| !lnk.is_empty() && wstr_of(&x.lnk) == lnk)) {
                    Some(p) => unpin(p),
                    None if lnk.is_empty() && relaunch.is_some() => relaunch.iter().for_each(|r| pin_relaunch(r)),
                    None if lnk.is_empty() && store.is_some() => pin_store_app(store.as_deref().unwrap_or_default()),
                    None if lnk.is_empty() => pin_exe(&exe, &proc_args(first_pid, &exe)),
                    None => {}
                }
                refresh_buttons(); // the buttons hold indices into PINS: a stale one would index past the end on the next paint
            }
            Some(A::Start) => if let Some(check) = choice { check.pick(); },
            Some(A::Monitor) => wins.iter().for_each(|&w| next_monitor(w)),
            Some(A::Jump(j)) => {
                if let Some((target, args, _)) = jumps.get(j) {
                    AllowSetForegroundWindow(u32::MAX); // ASFW_ANY: the window it opens may come to the front
                    if args.trim().is_empty() {
                        open(&wide(target));
                    } else {
                        nativebar_common::launch::executable_cmdline(std::path::Path::new(target), args);
                    }
                }
            }
            Some(A::Caption) => {}
            Some(A::Close) => wins.iter().for_each(|&w| close_window(w)),
            Some(A::Kill) => end_app_later(&wins),
            None => {}
        }
        InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        second::invalidate(); // another monitor's bar shows the same pins and marks
    });
    if let Some(check) = pin_menu { check.watch_row(pin_row); }
    if let Some((cx, bar, top)) = on {
        fly::move_menu(cx, bar, top);
    }
    // the × on a window's row closes just that one: a window gone black hides its own close box (#401)
    fly::menu_closer(move |i| {
        if let Some(&Some(w)) = rows.get(i) {
            close_window(w);
        }
    });
    // the window preview header belongs to the primary bar: another monitor's bar has no previews
    if on.is_none() && !preview_wins.is_empty() {
        fly::menu_header(move || {
            // look up by window handle rather than the old index: BTNS may have shifted while the menu was open (#713)
            let btn = BTNS.with_borrow(|b| b.iter().enumerate().skip(1).find(|(_, x)| preview_wins.iter().any(|w| x.wins.contains(w))).map(|(i, _)| i as i32));
            if let Some(btn) = btn {
                let bar = BAR.load(Relaxed) as HWND;
                unsafe { thumbs::show_preview_pinned(btn, tip_cx(&bar_layout(bar), btn)) };
            }
        });
    }
}


mod drag_hook;
mod monitor;

pub(crate) use drag_hook::drag_watch;
use monitor::next_monitor;
#[cfg(test)]
pub(crate) use monitor::{same_spot, next_spot};
