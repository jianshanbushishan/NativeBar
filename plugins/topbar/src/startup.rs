//! topbar: process startup, CLI modes (--restore, --preview), and main message loop.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;
pub(crate) mod privilege;

// Set after validating the session mutex, command and token. Hooks consult
// this process role, never the registry preference for the next sign-in.
static STANDALONE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
pub(super) fn enter_standalone() { let _ = STANDALONE.set(()); }
pub(crate) fn standalone() -> bool { STANDALONE.get().is_some() }

unsafe fn init_dpi_awareness() {
    let _ = winrust_common::dpi::per_monitor_aware_v2();
}

// The notes reader may finish immediately. Its completion message needs a live bar.
fn publish_bar(bar: &AtomicIsize, hwnd: HWND, preload: impl FnOnce()) {
    bar.store(hwnd as isize, Relaxed);
    preload();
}

#[test]
fn immediate_notes_load_can_notify_the_published_bar() {
    let bar = AtomicIsize::new(0);
    let mut notified = None;
    publish_bar(&bar, 42 as HWND, || {
        notified = Some(bar.load(Relaxed));
    });
    assert_eq!(notified, Some(42));
}

pub(crate) unsafe fn main_bar_scale() -> f32 {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut dx, mut dy) = (0u32, 0u32);
    let mon = barmon::hmon();
    if !mon.is_null() && GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) == 0 && dx > 0 {
        return dx as f32 / 96.0;
    }
    let dc = GetDC(null_mut());
    let s = GetDeviceCaps(dc, LOGPIXELSX as i32) as f32 / 96.0;
    ReleaseDC(null_mut(), dc);
    if s > 0.0 { s } else { 1.0 }
}

pub(crate) unsafe fn apply_main_scale(s: f32) -> bool {
    if !s.is_finite() || s <= 0.0 {
        return false;
    }
    let changed = (SCALE.get() - s).abs() >= 0.001;
    SCALE.set(s);
    SCALE_BITS.store(s.to_bits(), Relaxed);
    if changed {
        reload_icons();
    }
    changed
}

pub(super) fn run() {
    unsafe {
        // `topbar --activate <app id>`: the short-lived helper of an elevated bar (see activate_app); no bar, no hooks
        let argv: Vec<String> = winrust_common::launch::args().collect();
        if let Some(code) = privilege::handle_request(&argv) {
            std::process::exit(code);
        }
        if let Some(id) = activate_request(&argv) {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            std::process::exit(if activate_here(id) { 0 } else { 1 });
        }
        if winrust_common::launch::args().any(|a| a == "--restore") {
            init_dpi_awareness();
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            system_theme::restore();
            barmon::apply();
            restore_taskbar();
            announce();
            return;
        }
        // `topbar --end-app <window handle> [dry]`: end process helper
        if let Some(h) = winrust_common::launch::args().skip_while(|a| a != "--end-app").nth(1).and_then(|h| h.parse::<isize>().ok()) {
            end_app(&[h as HWND], winrust_common::launch::args().any(|a| a == "dry"));
            return;
        }
        // `topbar --preview quick|wifi|bt|volume|start|notes|menu|bar-menu|lang|settings`
        if let Some(p) = winrust_common::launch::args().skip_while(|a| a != "--preview").nth(1) {
            init_dpi_awareness();
            barmon::apply();
            let s = main_bar_scale();
            SCALE.set(s);
            SCALE_BITS.store(s.to_bits(), Relaxed);
            let catalog = (p == "start").then(|| thread::Builder::new().spawn(fly::load_apps));
            let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, zeroed());
            inp.GdiplusVersion = 1;
            GdiplusStartup(&mut tok, &inp, null_mut());
            fly::init(GetModuleHandleW(null()));
            fly::PREVIEW.store(true, Relaxed);
            let pid = |h: HWND| {
                let mut p = 0;
                GetWindowThreadProcessId(h, &mut p);
                p
            };
            let (bar, class) = (FindWindowW(wide("topbar").as_ptr(), null()), wide("Shell_TrayWnd"));
            let mut h = null_mut();
            EXPLORER_UP.store(
                loop {
                    h = FindWindowExW(null_mut(), h, class.as_ptr(), null());
                    if h.is_null() || bar.is_null() || pid(h) != pid(bar) {
                        break !h.is_null();
                    }
                },
                Relaxed,
            );
            if p == "settings" {
                settings::bar_settings();
            } else if p == "bar-menu" {
                fly::context_menu(barmon::width() / 2);
            } else if p == "menu" {
                let row = |t: &str| fly::MItem::new(t).closable();
                let items = vec![
                    row("README.md - Notepad"), row("notes.txt - Notepad"), row("todo.txt - Notepad"),
                    fly::MItem::new(t!("Новое окно", "New window", ar: "نافذة جديدة", ja: "新しいウィンドウ", pt: "Nova janela", zh: "新建窗口", es: "Nueva ventana", de: "Neues Fenster", fr: "Nouvelle fenêtre", tr: "Yeni pencere", tw: "開啟新視窗", uk: "Нове вікно", pl: "Nowe okno")).sep(),
                    fly::MItem::new(t!("Завершить процесс", "End process", ar: "إنهاء العملية", ja: "プロセスを終了", pt: "Finalizar processo", zh: "结束进程", es: "Finalizar proceso", de: "Prozess beenden", fr: "Terminer le processus", tr: "İşlemi sonlandır", tw: "結束處理程序", uk: "Завершити процес", cs: "Ukončit proces", ko: "프로세스 종료", pl: "Zakończ proces")).danger().sep(),
                    fly::MItem::new(t!("Закрыть все окна", "Close all windows", ar: "إغلاق كل النوافذ", ja: "すべてのウィンドウを閉じる", pt: "Fechar todas as janelas", zh: "关闭所有窗口", es: "Cerrar todas las ventanas", de: "Alle Fenster schließen", fr: "Fermer toutes les fenêtres", tr: "Tüm pencereleri kapat", tw: "關閉所有視窗", uk: "Закрити всі вікна", cs: "Zavřít všechna okna", ko: "모든 창 닫기", pl: "Zamknij wszystkie okna")).hint("Alt+F4"),
                ];
                let sub = tf!("Запущено · {}", "Running · {}", ar: "قيد التشغيل · {}", ja: "実行中 · {}", pt: "Em execução · {}", zh: "运行中 · {}", es: "En ejecución · {}", de: "Aktiv · {}", fr: "En cours · {}", tr: "Çalışıyor · {}", tw: "執行中 · {}", uk: "Запущено · {}", pl: "Uruchomione · {}", windows_ru(3));
                fly::menu(barmon::width() / 2, Some((null_mut(), "\u{E8A5}", "Notepad".into(), sub)), items, |_| {});
                fly::menu_closer(|_| {});
            } else if p == "lang" {
                lang::preview_picker();
            } else if p == "notes" {
                notes::init_preview();
                fly::toggle(fly::Kind::Notes);
            } else if p == "start" {
                fly::preview_start(catalog.and_then(|r| r.ok()));
            } else {
                fly::toggle(match p.as_str() { "wifi" => fly::Kind::Wifi, "bt" => fly::Kind::Bt, "cal" => fly::Kind::Cal, _ => fly::Kind::Quick });
            }
            let mut msg: MSG = zeroed();
            while winrust_common::msg::next(&mut msg) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            return;
        }
        if winrust_common::shell_mode::defer_logon_start(&argv[1..]) { return; }
        init_dpi_awareness();
        let m = windows_sys::Win32::System::Threading::CreateMutexW(null(), 0, wide("Local\\topbar-single").as_ptr());
        if m.is_null() || GetLastError() == ERROR_ALREADY_EXISTS || !FindWindowW(wide("topbar").as_ptr(), null()).is_null() {
            return; // already running
        }
        if let Some(mins) = autodark_rt::parse_sandbox_minutes(&argv) {
            // Fail before reserving the screen or hiding Explorer if isolation or timeout is unavailable.
            if winrust_common::ipc::sandbox_config_root().is_none()
                || winrust_common::ipc::write_sandbox_lease(mins * 60).is_err() { return; }
        }
        if !standalone() { winrust_common::settings::wait_for_explorer(std::time::Duration::from_secs(45)); }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut mm: MINIMIZEDMETRICS = zeroed();
        mm.cbSize = size_of::<MINIMIZEDMETRICS>() as u32;
        if SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, mm.cbSize, &mut mm as *mut _ as *mut _, 0) != 0 {
            mm.iArrange |= ARW_HIDE;
            SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, mm.cbSize, &mut mm as *mut _ as *mut _, 0);
        }
        let (mut gtok, mut gin): (usize, GdiplusStartupInput) = (0, zeroed());
        gin.GdiplusVersion = 1;
        GdiplusStartup(&mut gtok, &gin, null_mut());
        SH_MSG.set(RegisterWindowMessageW(wide("SHELLHOOK").as_ptr()));
        barmon::apply();
        let s = main_bar_scale();
        SCALE.set(s);
        SCALE_BITS.store(s.to_bits(), Relaxed);
        // Start opens immediately with its pins and scans the catalog on first use (fly::open).
        SHOWN.set(std::fs::read_to_string(appdata_file("topbar-tray.txt")).ok().map(|s| s.lines().map(str::to_string).collect()).or_else(windows_promoted));
        mark_colors(|_| ()); // read app accents before the first frame
        fly::init(GetModuleHandleW(null()));
        let hi = GetModuleHandleW(null());
        notes::init_desktop(hi);
        let class = wide("topbar");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
        let [bx, by, br, _] = barmon::rect();
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class.as_ptr(), class.as_ptr(), WS_POPUP, bx, by, br - bx, bar_h(), null_mut(), null_mut(), hi, null());
        icon_service::attach(hwnd);
        create_host();
        ChangeWindowMessageFilterEx(hwnd, SH_MSG.get(), MSGFLT_ALLOW, null_mut());
        for m in [CALLBACK, i18n::style::msg()] { ChangeWindowMessageFilterEx(hwnd, m, MSGFLT_ALLOW, null_mut()); }
        register_bar_msgs(hwnd);
        drop_target::install(hwnd);
        ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, null_mut());
        let fc = wide("topbar_trayfly");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(fly_proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: fc.as_ptr(), ..zeroed() });
        TRAYFLY.set(CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, fc.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null()));
        let tipc = wide("topbar_tip");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(tip_proc), hInstance: hi, lpszClassName: tipc.as_ptr(), ..zeroed() });
        TIPWND.set(CreateWindowExW(popups::TIP_EX_STYLE, tipc.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null()));
        let pvc = wide("topbar_preview");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(thumbs::pv_proc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: pvc.as_ptr(), ..zeroed() });
        thumbs::PVWND.set(CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, pvc.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null()));
        OLD_STATE.set(remember_taskbar_state());
        appbar_new(hwnd);
        if find_other("Shell_TrayWnd").is_null() {
            if let Some(f) = GetProcAddress(GetModuleHandleW(wide("user32.dll").as_ptr()), b"SetTaskmanWindow\0".as_ptr()) {
                std::mem::transmute::<_, unsafe extern "system" fn(HWND) -> i32>(f)(hwnd);
            }
        }
        RegisterShellHookWindow(hwnd);
        hide_taskbar();
        lang::init(hwnd); refresh_lang();
        listen_unlock(hwnd);
        place(hwnd);
        refresh();
        update_remote_fg(GetForegroundWindow());
        // Keep the right-click Wi-Fi fallback when WLAN reports no adapter. The other
        // WinRT services (tethering, media) and VPN are only needed by their panels.
        if wlan_present() == Some(false) { quick::refresh_radios(); }
        system_theme::sync(); announce();
        residency::after_burst();
        SetTimer(hwnd, LANG_TIMER, lang::LANG_IDLE_MS, None);
        lang::poll_language(hwnd);
        publish_bar(&BAR, hwnd, notes::preload);
        bar_timer::start(hwnd);
        i18n::shortcuts::allow_broadcast(hwnd as _);
        shared::let_users_write();
        if !standalone() { popups::start_desktop_watch(); }
        bar_anim(hwnd);
        UpdateWindow(hwnd);
        pins::discover_startup(hwnd);
        fs_update(hwnd);
        windows_sys::Win32::UI::Accessibility::SetWinEventHook(0x000A, 0x000B, null_mut(), Some(snap_proc), 0, 0, 0);
        windows_sys::Win32::UI::Accessibility::SetWinEventHook(0x0003, 0x0003, null_mut(), Some(win_event), 0, 0, 0);
        for (a, b) in [(0x0016, 0x0017), (0x8000, 0x8003), (0x800C, 0x800C), (0x8017, 0x8018)] {
            windows_sys::Win32::UI::Accessibility::SetWinEventHook(a, b, null_mut(), Some(win_event), 0, 0, 2);
        }
        i18n::shortcuts::reload();
        thread::spawn(|| {
            windows_sys::Win32::System::Threading::SetThreadPriority(windows_sys::Win32::System::Threading::GetCurrentThread(), 15);
            let mut hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook), GetModuleHandleW(null()), 0);
            SetTimer(null_mut(), 0, 30_000, None);
            let mut m: MSG = zeroed();
            while winrust_common::msg::next(&mut m) {
                if m.message == WM_TIMER {
                    if !REMOTE_FG.load(Relaxed) {
                        let new = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook), GetModuleHandleW(null()), 0);
                        if !new.is_null() {
                            if !hook.is_null() {
                                UnhookWindowsHookEx(hook);
                            }
                            hook = new;
                        }
                    }
                }
            }
        });
        let mut m: MSG = zeroed();
        while winrust_common::msg::next(&mut m) {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
