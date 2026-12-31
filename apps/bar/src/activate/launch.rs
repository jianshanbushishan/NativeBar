use super::*;

pub(crate) unsafe fn close_window(w: HWND) {
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GetLastError};
    if PostMessageW(w, WM_CLOSE, 0, 0) == 0 && GetLastError() == ERROR_ACCESS_DENIED {
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        if pid == 0 { return; }
        // ShellExecuteW waits for the UAC prompt.
        crate::shared::spawn(move || {
            ShellExecuteW(null_mut(), wide("runas").as_ptr(), wide("taskkill.exe").as_ptr(), wide(&format!("/PID {pid}")).as_ptr(), null(), SW_HIDE);
        });
    }
}

/// Only Shift + left button, never Ctrl+Shift or a second mouse button.
pub(super) fn instance_click(msg: u32, keys: u32, other_modifier: bool) -> bool {
    use windows_sys::Win32::System::SystemServices::{MK_LBUTTON, MK_SHIFT};
    msg == WM_LBUTTONDOWN && keys == (MK_LBUTTON | MK_SHIFT) && !other_modifier
}

/// Read the modifiers at mouse-down. On the main bar the action still waits for a matching release without a drag.
pub(crate) unsafe fn shift_click(msg: u32, wp: WPARAM) -> bool {
    instance_click(msg, wp as u32, [VK_MENU, VK_LWIN, VK_RWIN].iter().any(|&vk| GetKeyState(vk as i32) < 0))
}

/// Only a real executable can be relaunched directly. A shortcut of the shell or a packaged app has its own handler.
pub(super) fn direct_app(path: &str) -> bool {
    let path = path.to_lowercase().replace('/', "\\");
    let file = path.rsplit('\\').next().unwrap_or_default();
    file.ends_with(".exe") && !matches!(file, "applicationframehost.exe" | "explorer.exe") && !path.contains(r"\windowsapps\")
}

/// Read the link itself once, never its icon as an executable. Any explicit
/// shell semantics (or an unreadable field) rule out the direct launch path.
struct LaunchLink {
    target: String,
    args: String,
    aumid: String,
    shell: bool,
}

unsafe fn target_of(sl: &IShellLinkW) -> Option<String> {
    let mut b = [0u16; 520];
    sl.GetPath(&mut b, null_mut(), 0).ok()?;
    String::from_utf16(&b[..b.iter().position(|&c| c == 0)?]).ok()
}

/// A queued drop may outlive the version of the shortcut cached by the UI.
/// Read its target and arguments from the same link instance.
pub(crate) unsafe fn direct_link_path(lnk: &[u16]) -> Option<(String, String)> {
    if startup::standalone() {
        return LaunchLink::read(lnk)?.drop_target();
    }
    let sl = load_shell_link(lnk, None)?;
    Some((target_of(&sl)?, link_args(&sl)))
}

unsafe fn browser_namespace(sl: &IShellLinkW) -> Option<&'static str> {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{SHGetNameFromIDList, SIGDN_DESKTOPABSOLUTEPARSING}};
    let pidl = sl.GetIDList().ok()?;
    if pidl.is_null() { return None; }
    let name = SHGetNameFromIDList(pidl, SIGDN_DESKTOPABSOLUTEPARSING);
    CoTaskMemFree(Some(pidl.cast()));
    let name = name.ok()?;
    let target = name.to_string().ok().and_then(|s| crate::file_browser::namespace(&s));
    CoTaskMemFree(Some(name.0.cast()));
    target
}

impl LaunchLink {
    unsafe fn read(path: &[u16]) -> Option<Self> {
        let sl = load_shell_link(path, None)?;
        let mut target = target_of(&sl)?;
        let mut dir = [0u16; 520];
        let shell = sl.GetWorkingDirectory(&mut dir).is_err() || dir[0] != 0
            || !sl.GetShowCmd().is_ok_and(|cmd| cmd.0 == SW_SHOWNORMAL)
            || sl.cast::<windows::Win32::UI::Shell::IShellLinkDataList>().ok()
                .and_then(|dl| dl.GetFlags().ok())
                .is_none_or(|flags| flags & 0x0000_2000 != 0); // SLDF_RUNAS_USER
        let aumid = if target.is_empty() || msix_family(&target).is_some() { link_aumid(&sl) } else { String::new() };
        let args = link_args(&sl);
        if crate::startup::standalone() && !shell && target.is_empty() && aumid.is_empty() && args.is_empty()
            && let Some(folder) = browser_namespace(&sl)
        { target = folder.into(); }
        Some(Self { target, args, aumid, shell })
    }

    fn direct(&self) -> bool { !self.shell && direct_app(&self.target) }

    fn drop_target(self) -> Option<(String, String)> {
        if self.target.is_empty() { return Some((self.browser_target()?.into(), String::new())); }
        Some((self.target, self.args))
    }

    fn browser_target(&self) -> Option<&str> {
        if self.shell || !self.args.is_empty() { return None; }
        if self.target.is_empty() {
            return self.aumid.eq_ignore_ascii_case("Microsoft.Windows.Explorer").then_some(i18n::THIS_PC);
        }
        Some(&self.target)
    }

    unsafe fn app_id(&self) -> Option<String> {
        if self.target.is_empty() { return packaged(&self.aumid).then(|| self.aumid.clone()); }
        let (family, _) = msix_family(&self.target)?;
        let names = if self.aumid.trim().to_lowercase().starts_with(&format!("{family}!")) { vec![] } else { exe_names(&self.target) };
        shortcut_target_id(&self.target, &self.aumid, &names, &fly::apps_folder())
    }
}

pub(crate) const LAUNCH_READY: u32 = WM_APP + 181;
static PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct Ticket;

impl Drop for Ticket {
    fn drop(&mut self) { PENDING.fetch_sub(1, std::sync::atomic::Ordering::Release); }
}

pub(crate) fn launches_done() -> bool { PENDING.load(std::sync::atomic::Ordering::Acquire) == 0 }

enum Request {
    Open(Vec<u16>),
    Instance(DragButton, u32),
    Idle { lnk: Vec<u16>, revision: u64, target: String, skip: Vec<usize>, owner: isize },
}

struct Checked {
    revision: u64,
    target: String,
    hidden: Option<(usize, u32, bool)>,
    _ticket: Ticket,
}

static READY: Mutex<Vec<Checked>> = Mutex::new(Vec::new());
static LAUNCH: crate::shared::StaWorker<(Request, Ticket), ()> = crate::shared::StaWorker::new(
    std::time::Duration::from_secs(2), || (), |_, (request, ticket), _| unsafe {
        match request {
            Request::Open(path) => open_now(&path),
            Request::Instance(button, pid) => instance_now(button, pid),
            Request::Idle { lnk, revision, target, skip, owner } => {
                let target = if msix_family(&target).is_some() {
                    i18n::launch::as_user(|| fix_msix_pin(&lnk, &target)).flatten().unwrap_or(target)
                } else { target };
                // SKIP is UI-thread local. The scan gets a copy and the UI
                // rechecks the winning HWND and live tray ownership on return.
                SKIP.set(skip.into_iter().map(|v| v as HWND).collect());
                let hidden = hidden_window_of(&target).map(|(h, tray)| (h as usize, pid_of(h), tray));
                SKIP.take();
                let mut ready = READY.lock().unwrap();
                ready.push(Checked { revision, target, hidden, _ticket: ticket });
                if PostMessageW(owner as HWND, LAUNCH_READY, 0, 0) == 0 { ready.pop(); }
            }
        }
    });

unsafe fn dispatch(request: Request) {
    AllowSetForegroundWindow(u32::MAX);
    PENDING.fetch_add(1, std::sync::atomic::Ordering::Release);
    LAUNCH.submit((request, Ticket));
}

pub(crate) unsafe fn launch_pin(pin: &Pin) {
    dispatch(Request::Idle {
        lnk: pin.lnk.clone(), revision: pin.revision, target: pin.target.clone(),
        skip: SKIP.with_borrow(|v| v.iter().map(|&w| w as usize).collect()),
        owner: BAR.load(Relaxed),
    });
}

pub(crate) unsafe fn finish_launch(hwnd: HWND) {
    if hwnd as isize != BAR.load(Relaxed) { return; }
    let replies = std::mem::take(&mut *READY.lock().unwrap());
    for checked in replies {
        let Some(lnk) = PINS.with_borrow_mut(|pins| {
            let pin = pins.iter_mut().find(|p| p.revision == checked.revision)?;
            pin.target.clone_from(&checked.target);
            Some(pin.lnk.clone())
        }) else { continue };
        let hidden = checked.hidden.filter(|&(w, pid, _)| {
            pid != 0 && pid_of(w as HWND) == pid && !SKIP.with_borrow(|s| s.contains(&(w as HWND)))
        });
        let tray = app_has_tray_icon(&checked.target, 0);
        if let Some((w, _, main)) = hidden
            && hidden_pin_action(true, tray, main) == PinAction::ShowHidden
        {
            let w = w as HWND;
            ShowWindowAsync(w, if IsIconic(w) != 0 { SW_RESTORE } else { SW_SHOW });
            bring(w);
        } else {
            open(&lnk);
        }
    }
}

pub(crate) unsafe fn launch_instance(button: DragButton) {
    thumbs::hide_preview();
    let pid = match &button { DragButton::Window(w) => pid_of(*w as HWND), DragButton::Pin(_) => 0 };
    dispatch(Request::Instance(button, pid));
}

unsafe fn instance_now(button: DragButton, pid: u32) {
    match button {
        DragButton::Pin(lnk) => {
            let path = wstr_of(&lnk);
            if let Some(link) = LaunchLink::read(&lnk) {
                if link.browser_target().and_then(|t| crate::file_browser::open(t, true)).is_some() { return; }
                if link.direct() && i18n::launch::new_instance(&link.target, &link.args, "") { return; }
                if link.app_id().is_some_and(|id| activate_app(&id)) { return; }
            }
            i18n::launch::new_instance("", "", &path);
        }
        DragButton::Window(w) => {
            let w = w as HWND;
            if pid == 0 || pid_of(w) != pid { return; }
            let exe = exe_of(w);
            if crate::file_browser::cached().is_some_and(|b| b.matches(&exe))
                && crate::file_browser::open(&exe, true).is_some() { return; }
            if std::path::Path::new(&exe).file_name().is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe")) {
                if crate::file_browser::open(&exe, true).is_some() { return; }
                i18n::launch::program("explorer.exe");
            } else if direct_app(&exe) && !is_host(&exe) {
                i18n::launch::new_instance(&exe, "", "");
            } else {
                let id = win_aumid(w);
                if id.contains('!') { activate_app(&id); }
            }
        }
    }
}

/// The app id to activate for a shortcut whose target is `target`, the AppUserModelID `known` the shortcut carries
/// ("" if none) and the exe's own names `names`: the app `pick_app_id` picks for the package `target` lies in,
/// the rule the icons use (#2072). None for a target outside a package folder, or a package whose apps name neither.
pub(super) fn shortcut_target_id(target: &str, known: &str, names: &[String], entries: &[(String, String)]) -> Option<String> {
    let (family, _) = msix_family(target)?;
    pick_app_id(&family, known, names, entries)
}

/// Starts a Store app by its app id. false = it did not start (the caller falls back to explorer).
/// The activation manager starts the app with the CALLER's token. The bar runs elevated (the logon task), so a Store app
/// opened from it (Terminal, Notepad) came up as administrator, and an elevated app cannot receive files dragged in
/// from normal windows (UIPI). Elevated, the bar therefore has `topbar --activate <id>` do it with the desktop user's token.
/// Never with the bar's admin token: when the helper cannot start, false lets the caller's own fallback run.
pub(crate) unsafe fn activate_app(aumid: &str) -> bool {
    if nativebar_common::proc::elevated() {
        let Ok(exe) = std::env::current_exe() else { return false };
        AllowSetForegroundWindow(u32::MAX); // ASFW_ANY: the helper's app has to come to the front
        return nativebar_common::launch::executable_args(&exe, &["--activate", aumid]);
    }
    nativebar_common::apps::activate(aumid)
}

/// `topbar --activate <app id>`: the app id after the flag, None without one.
pub(crate) fn activate_request(args: &[String]) -> Option<&str> {
    let i = args.iter().position(|a| a == "--activate")?;
    args.get(i + 1).map(String::as_str).filter(|id| !id.trim().is_empty())
}

/// Starts a Store app with this process's own token.
pub(crate) unsafe fn activate_here(aumid: &str) -> bool {
    use windows::Win32::UI::Shell::{ACTIVATEOPTIONS, ApplicationActivationManager, IApplicationActivationManager};
    CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_ALL)
        .and_then(|m| m.ActivateApplication(PCWSTR(wide(aumid).as_ptr()), PCWSTR::null(), ACTIVATEOPTIONS(0)))
        .is_ok()
}

/// A Store app's id is `family!app`.
pub(crate) fn packaged(aumid: &str) -> bool {
    aumid.contains('!')
}

/// Transfer foreground rights at the click, but never open a shortcut or
/// create a process on the UI thread. Queue acceptance is not a launch result.
pub(crate) unsafe fn open(path: &[u16]) {
    dispatch(Request::Open(path.to_vec()));
}

unsafe fn open_now(path: &[u16]) {
    let p = wstr_of(path);
    let lower = p.to_lowercase();
    if lower.starts_with("ms-settings:") {
        // NativeBarHost's standard-user STA can invoke Settings directly. Keep the
        // regular Explorer handoff for other bars and failed activations.
        if startup::standalone() {
            let uri = wide(&p);
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, lpFile: uri.as_ptr(),
                fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI, nShow: SW_SHOWNORMAL, ..zeroed()
            };
            if ShellExecuteExW(&mut info) != 0 { return; }
        }
        return nativebar_common::settings::open(&p);
    }
    let link = lower.ends_with(".lnk").then(|| LaunchLink::read(path)).flatten();
    let id = if lower.starts_with(r"shell:appsfolder\") {
        Some(p[r"shell:appsfolder\".len()..].to_string())
    } else { link.as_ref().and_then(|l| l.app_id()) };
    if !launch_target(&p, link.as_ref(), id.as_deref()) { return; }
    if [".lnk", ".appref-ms", ".url"].iter().any(|ext| lower.ends_with(ext)) {
        bump(&p);
    } else if let Some(id) = id {
        let name = fly::APP_NAMES.lock().unwrap().as_ref().and_then(|m| m.get(&id.to_lowercase())).cloned();
        if let Some(name) = name { bump_name(&name); }
    }
}

/// The desktop's own STA keeps the original UTF-16 path for ShellExecuteExW
/// whenever this is a file or an unsupported shortcut.
pub(crate) unsafe fn browse_desktop(path: &[u16]) -> bool {
    let Ok(p) = String::from_utf16(path.strip_suffix(&[0]).unwrap_or(path)) else { return false };
    let link = p.to_ascii_lowercase().ends_with(".lnk").then(|| LaunchLink::read(path)).flatten();
    browse(&p, link.as_ref()).is_some()
}

fn browse(path: &str, link: Option<&LaunchLink>) -> Option<bool> {
    let target = match link {
        Some(link) => link.browser_target(),
        None => Some(path),
    };
    crate::file_browser::open(target?, false)
}

unsafe fn launch_target(path: &str, link: Option<&LaunchLink>, id: Option<&str>) -> bool {
    if let Some(started) = browse(path, link) { return started; }
    if let Some(link) = link && link.direct()
        && i18n::launch::executable_cmdline(std::path::Path::new(&link.target), &link.args)
    {
        return true;
    }
    if let Some(id) = id && packaged(id) && activate_app(id) { return true; }
    if i18n::launch::is_program(path) { return i18n::launch::program(path); }
    // Preserve shell verbs, show state and working directory. Never fall back to
    // the elevated bar's process token if the desktop-user handoff fails.
    let explorer = nativebar_common::launch::system_program("explorer.exe");
    i18n::launch::executable_args(std::path::Path::new(&explorer), &[path])
        || (!i18n::proc::elevated() && ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(path).as_ptr(), null(), null(), SW_SHOWNORMAL) as usize > 32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_files_use_the_resolved_links_arguments_or_a_plain_explorer_namespace() {
        let link = |target: &str, args: &str| LaunchLink { target: target.into(), args: args.into(),
            aumid: "Microsoft.Windows.Explorer".into(), shell: false };
        let exe = r"C:\Tools\App.exe";
        assert_eq!(link(exe, "--Profile=Work").drop_target(), Some((exe.into(), "--Profile=Work".into())));
        assert_eq!(link("", "").drop_target(), Some((i18n::THIS_PC.into(), String::new())));
        assert_eq!(link("", "/factory,special").drop_target(), None);
    }

    #[test]
    fn browser_links_keep_special_arguments_and_shell_flags() {
        let mut link = LaunchLink { target: String::new(), args: String::new(), aumid: "Microsoft.Windows.Explorer".into(), shell: false };
        assert_eq!(link.browser_target(), Some(i18n::THIS_PC));
        link.aumid.clear();
        assert_eq!(link.browser_target(), None);
        link.target = r"C:\Work".into();
        assert_eq!(link.browser_target(), Some(r"C:\Work"));
        link.shell = true;
        assert_eq!(link.browser_target(), None);
        link.shell = false;
        link.target = r"C:\Windows\explorer.exe".into();
        link.args = "/factory,example".into();
        assert_eq!(link.browser_target(), None);
    }

    #[test]
    fn shortcut_shell_flags_and_non_program_targets_keep_the_shell_path() {
        let mut link = LaunchLink { target: r"C:\Apps\Editor.exe".into(), args: "--profile A".into(), aumid: String::new(), shell: false };
        assert!(link.direct());
        link.shell = true;
        assert!(!link.direct());
        link.shell = false;
        for target in ["", "explorer.exe", r"C:\WindowsApps\Family\App.exe", "document.txt"] {
            link.target = target.into();
            assert!(!link.direct());
        }
    }
}
