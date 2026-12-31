// topbar: replaces the Windows taskbar with a lightweight panel on the chosen screen edge:
// Start, pinned apps and open windows in the center; tray apps, language, wifi,
// volume, battery and date/time on the right. `--restore` brings the normal taskbar back (used by uninstall).
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
#[cfg(feature = "dhat")]
#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, zeroed},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    ptr::{null, null_mut},
    thread,
    sync::Mutex,
    collections::HashMap,
    sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed},
};
#[macro_use]
extern crate winrust_common;
use winrust_common as i18n;
use winrust_common::style::{Style, card, icon_ink, on_accent, pal, rgb, style, ui_face};
mod app_icon; // the app-icon size rule, pure so it can be tested on any host
mod autodark_rt; // 3-mode AutoDark runtime scheduler & sandbox trial lease
mod icon_contrast;
mod icon_service;
mod system_theme;
mod fly;
mod slider; // the sliders' arithmetic, kept pure so it can be tested without Windows
mod quick;
mod surface;
mod tray;
mod tray_icon; // the NIF_ICON rule, testable without Windows
mod link; // the network icon's state: which connection is in use (pure, tested on the host)
mod status;
mod wmi;
mod run;
mod lang;
mod settings;
mod lite_admin;
mod modes;
mod file_browser;
mod shell_desktop;
mod residency;
mod shared; // the look files other programs may write
mod second; // a bar on every other monitor
mod drop_target; // files dropped on the bar as an OLE drop target: a file opens with the app under the button
mod workarea; // the strip a monitor's bar reserves: pure geometry, testable on the host
mod workspaces;
mod barmon; // which monitor hosts the main bar (topbar-bar-monitor.txt)
mod pinmatch; // which pin a window belongs to: pure, testable on the host
mod start_pins; // Start menu Pinned Start Apps and Pinned Groups: pure, testable on the host
mod start_prefs; // live Start layout/grouping preferences
mod dropopen; // what a drop on an app's button does: pure, testable on the host
mod notif; // notifications above the calendar
mod lunar; // offline Chinese lunar calendar (1901-2100), solar terms, and festivals
mod cn_holidays; // published mainland China days off and make-up workdays
mod todo; // persistent To-Do items with scheduled HH:MM reminders
mod pomodoro; // simplified 25m/5m Pomodoro timer engine
mod poetry; // curated offline classical Chinese poetry deck for Start Menu
mod weather; // Start Menu weather card with city presets, local cache & async Open-Meteo
mod https; // bounded WinHTTP reads for weather and calendar workers
mod countdown; // upcoming festival/solar-term & custom countdowns for Calendar flyout
mod notes; // resident taskbar sticky notes & floating desktop notes
mod user_avatar; // Start Menu footer circular user portrait & display name
mod lowbat; // the low battery notice without Explorer: once a level, the rule is pure
mod quiet; // "Do not disturb"
mod thumbs;
mod fit;
mod preview_material;
mod grouping; // which windows share one taskbar button
mod geometry;
mod options;
mod popups;
mod taskbar;
mod placement;
mod desk_icons;
mod apps;
mod pins;
mod buttons;
mod power;
mod anim;
mod edge;
mod fullscreen;
mod activate;
mod attention;
mod paint;
mod progress; // an app's progress on its button
mod events;
mod clock;
mod clock_width;
mod appmenu;
mod launch;
mod snap;
mod jump; // the apps' own jump lists in the right-click menu
mod bar_state;
mod layout_state;
mod bar_click;
mod bar_proc;
mod bar_timer;
mod bar_input;
mod bar_wheel;
mod startup;
#[cfg(test)]
mod main_tests;
#[cfg(test)]
mod resident_tests;
use geometry::*;
pub(crate) use options::*;
use popups::*;
use taskbar::*;
use placement::*;
use apps::*;
use pins::*;
pub(crate) use buttons::*;
pub(crate) use power::*;
use anim::*;
use edge::*;
pub(crate) use fullscreen::*;
pub(crate) use activate::*;
pub(crate) use paint::*;
use events::*;
pub(crate) use clock::*;
use appmenu::*;
pub(crate) use launch::*;
pub(crate) use snap::*;
pub(crate) use bar_state::*;
use layout_state::*;
use bar_click::*;
use bar_proc::*;
pub(crate) use startup::{apply_main_scale, main_bar_scale};
pub(crate) unsafe fn notes_bar_repaint() {
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() { InvalidateRect(bar, null(), 0); }
}
use {tray::*, link::*, status::*, run::*, lang::*, settings::*};
use grouping::{group_key, is_host};
use windows::{
    Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender},
        System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile, STGM},
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{Interface, PCWSTR},
};
use windows_sys::Win32::{
    Foundation::*,
    Globalization::{GetDateFormatW, GetLocaleInfoEx, GetLocaleInfoW, GetTimeFormatW, LocaleNameToLCID},
    Graphics::{
        Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute},
        Gdi::*,
        GdiPlus::{
            FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC, GdipCreatePath, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath, GdipFillPath, GdipSetPixelOffsetMode,
            GdipSetSmoothingMode, GdiplusStartup, GdiplusStartupInput, GpBrush, GpGraphics, GpPath, GpSolidFill, PixelOffsetModeHalf, SmoothingModeAntiAlias,
            GdipCreatePen1, GdipDeletePen, GdipDrawArc, GdipDrawLine, GdipFillEllipse, GdipSetPenEndCap, GdipSetPenStartCap, GpPen, LineCapRound, UnitPixel,
        },
    },
    NetworkManagement::WiFi::*,
    System::{
        LibraryLoader::{GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::{GetLocalTime, GetSystemTime, GetTickCount64},
        Threading::{OpenProcess, QueryFullProcessImageNameW, TerminateProcess},
        Time::{FileTimeToSystemTime, SystemTimeToFileTime},
    },
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

/// Right click on Start: the Win+X menu.
/// Win+X: (label in ru/en/ja/pt/zh, target); "!" targets are actions of ours, the rest goes through `open`.
const WINX_TOOLS: [(&str, &str, &str, &str, &str, &str); 17] = [
    ("Центр мобильности", "Mobility Center", "モビリティ センター", "Central de Mobilidade", "移动中心", "mblctr.exe"),
    ("Приложения и возможности", "Apps and Features", "アプリと機能", "Aplicativos e Recursos", "应用和功能", "ms-settings:appsfeatures"),
    ("Электропитание", "Power Options", "電源オプション", "Opções de Energia", "电源选项", "powercfg.cpl"),
    ("Просмотр событий", "Event Viewer", "イベント ビューアー", "Visualizador de Eventos", "事件查看器", "eventvwr.msc"),
    ("Система", "System", "システム", "Sistema", "系统", "ms-settings:about"),
    ("Диспетчер устройств", "Device Manager", "デバイス マネージャー", "Gerenciador de Dispositivos", "设备管理器", "devmgmt.msc"),
    ("Сетевые подключения", "Network Connections", "ネットワーク接続", "Conexões de Rede", "网络连接", "ms-settings:network"),
    ("Управление дисками", "Disk Management", "ディスクの管理", "Gerenciamento de Disco", "磁盘管理", "diskmgmt.msc"),
    ("Управление компьютером", "Computer Management", "コンピューターの管理", "Gerenciamento do Computador", "计算机管理", "compmgmt.msc"),
    ("Терминал", "Terminal", "ターミナル", "Terminal", "终端", "!term"),
    ("Терминал (администратор)", "Terminal (Admin)", "ターミナル (管理者)", "Terminal (Administrador)", "终端 (管理员)", "!term_admin"),
    ("Диспетчер задач", "Task Manager", "タスク マネージャー", "Gerenciador de Tarefas", "任务管理器", "taskmgr.exe"),
    ("Параметры", "Settings", "設定", "Configurações", "设置", "ms-settings:"),
    ("Проводник", "File Explorer", "エクスプローラー", "Explorador de Arquivos", "文件资源管理器", "shell:MyComputerFolder"),
    ("Выполнить", "Run", "ファイル名を指定して実行", "Executar", "运行", "!run"),
    ("Рабочий стол", "Desktop", "デスクトップ", "Área de Trabalho", "桌面", "!desktop"),
    ("Представление задач", "Task View", "タスク ビュー", "Visão de Tarefas", "任务视图", "!taskview"),
];
const WINX_POWER: [(&str, &str, &str, &str, &str, &str); 6] = [
    ("Блокировка", "Lock", "ロック", "Bloquear", "锁定", "!lock"),
    ("Выход", "Sign out", "サインアウト", "Sair", "注销", "!signout"),
    ("Сон", "Sleep", "スリープ", "Suspender", "睡眠", "!sleep"),
    ("Гибернация", "Hibernate", "休止状態", "Hibernar", "休眠", "!hibernate"),
    ("Перезагрузка", "Restart", "再起動", "Reiniciar", "重启", "!restart"),
    ("Завершение работы", "Shut down", "シャットダウン", "Desligar", "关机", "!shutdown"),
];
/// The letters of each Win+X item in order, Windows' own (#321): Win+X, U, U shuts down; U, R restarts.
const WINX_KEYS: [&str; 23] = ["b", "f", "o", "v", "y", "m", "w", "k", "g", "i", "a", "t", "n", "e", "r", "d", "", "", "ui", "us", "uh", "ur", "uu"];

fn main() {
    winrust_common::launch::trust_env();
    let args: Vec<_> = winrust_common::launch::args().skip(1).collect();
    if let Some(code) = lite_admin::handle_request(&args) {
        std::process::exit(code);
    }
    winrust_common::crash::log_panics("topbar");
    if let Some(mode @ ("--shell-desktop" | "--shell-bar")) = args.first().map(String::as_str) {
        if args.len() != 1 || !i18n::shell_mode::active() || i18n::proc::elevated() {
            std::process::exit(1);
        }
        startup::enter_standalone();
        if mode == "--shell-desktop" {
            std::process::exit(if shell_desktop::run() { 0 } else { 1 });
        }
    }
    if args.is_empty() && winrust_common::launch::leave_job() {
        return; // the bar of an account without admin rights, from its logon task
    }
    startup::run();
}
