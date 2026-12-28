// WinRust installer (plugin-launcher.exe): WinRust 1.0 Hub (`winrust-ui`) and CLI for topbar + 15-min zero-registry sandbox trial.
// The embedded exes are listed in payload.txt (build.rs); a cargo target\release build reads payload\ two levels up. Needs admin (see app.manifest).
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
#[macro_use]
extern crate winrust_common;
use winrust_common as i18n;
mod cli;
mod install;
mod selection;
mod task;
mod trial;
mod trial_live;
mod ui;
mod update;
use {cli::*, install::*, selection::*, ui::*};
use std::{
    cell::Cell,
    env, fs,
    io::Write,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::{Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE}, LibraryLoader::GetModuleHandleW},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const WM_DONE: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02A3;

/// A text in all languages (ru, en, ja, pt, zh) for static tables: `.get()` picks the current one.
#[derive(Clone, Copy)]
struct Tr(&'static str, &'static str, &'static str, &'static str, &'static str);
impl Tr {
    fn get(&self) -> &'static str {
        i18n::tables::extra(self.1, t!(self.0, self.1, ja: self.2, pt: self.3, zh: self.4))
    }
}

struct Plugin {
    name: &'static str,
    desc: Tr,
    warn: Tr,
    installed: fn() -> bool,
    actions: Option<(fn() -> Result<(), String>, fn() -> Result<(), String>)>,
    bulk: bool,
    #[allow(dead_code)]
    title: Tr,
}

const PLUGINS: &[Plugin] = &[
    Plugin {
        name: "topbar",
        title: Tr("Панель задач", "Taskbar", "タスクバー", "Barra de tarefas", "任务栏"),
        desc: Tr("Нижняя панель в стиле Windows 11 вместо панели задач: окна, часы, меню. Стандартная панель скрывается. Вместе с ней ставятся хоткеи рабочих столов (Win+Ctrl+1/2/3, Win+`).", "A Windows 11-style bottom bar instead of the taskbar: windows, clock, menus. The stock taskbar is hidden. Desktop hotkeys (Win+Ctrl+1/2/3, Win+`) are installed with it.", "タスクバーの代わりに Windows 11 風の下部バー: ウィンドウ、時計、メニュー。標準のタスクバーは非表示になります。デスクトップのホットキー (Win+Ctrl+1/2/3、Win+`) も一緒にインストールされます。", "Uma barra inferior no estilo do Windows 11 no lugar da barra de tarefas: janelas, relógio, menus. A barra de tarefas padrão fica oculta. Os atalhos da área de trabalho (Win+Ctrl+1/2/3, Win+`) são instalados junto.", "取代任务栏的 Windows 11 风格底部栏：窗口、时钟、菜单。系统任务栏被隐藏。同时装上桌面快捷键（Win+Ctrl+1/2/3、Win+`）。"),
        warn: Tr("Панель задач Windows будет СКРЫТА и заменена панелью внизу экрана. Удаление плагина возвращает её.", "The Windows taskbar will be HIDDEN and replaced by a bar at the bottom of the screen. Uninstalling the plugin brings it back.", "Windows のタスクバーは非表示になり、画面下部のバーに置き換わります。プラグインをアンインストールすると元に戻ります。", "A barra de tarefas do Windows será OCULTADA e substituída por uma barra na parte inferior da tela. Desinstalar o plugin a traz de volta.", "Windows 任务栏将被隐藏，由屏幕底部的一条栏取而代之。卸载这个插件就会恢复。"),
        installed: || bar_dir().join("topbar.exe").is_file(),
        actions: Some((bar_install, bar_uninstall)),
        bulk: true,
    },
];

static BUSY: AtomicBool = AtomicBool::new(false);
static INSTALLED: [AtomicBool; PLUGINS.len()] = [const { AtomicBool::new(false) }; PLUGINS.len()];
static STALE: [AtomicBool; PLUGINS.len()] = [const { AtomicBool::new(false) }; PLUGINS.len()];
fn refresh() {
    let mut check = update::StaleCheck::new();
    for ((p, f), stale) in PLUGINS.iter().zip(&INSTALLED).zip(&STALE) {
        let on = (p.installed)();
        f.store(on, Relaxed);
        stale.store(on && p.actions.is_some() && check.is_stale(p.name), Relaxed);
    }
}
static SELECTED: [AtomicBool; PLUGINS.len()] = [const { AtomicBool::new(false) }; PLUGINS.len()];
static MSG: Mutex<(String, bool)> = Mutex::new((String::new(), true));

fn main() {
    winrust_common::launch::trust_env();
    let args: Vec<String> = winrust_common::launch::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(cli(&args));
    }
    winrust_common::dpi::per_monitor_aware_v2();
    refresh();
    reset_selection();
    unsafe {
        run_hub_window();
    }
}
