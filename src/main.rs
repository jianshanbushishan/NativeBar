// NativeBar installer (NativeBar-Admin.exe): NativeBar 1.0 Hub (`nativebar-ui`) and CLI for topbar + 15-min zero-registry sandbox trial.
// The embedded exes are listed in payload.txt (build.rs); a cargo target\release build reads payload\ two levels up. Needs admin (see app.manifest).
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
#[macro_use]
extern crate nativebar_common;
use nativebar_common as i18n;
const PER_USER: bool = false;
#[path = "ui/state.rs"]
mod state;
use state::ready;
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

/// A text in English and Simplified Chinese for static tables: `.get()` picks the current one.
#[derive(Clone, Copy)]
struct Tr(&'static str, &'static str);
impl Tr {
    fn get(&self) -> &'static str {
        t!(self.0, self.1)
    }
}

struct Plugin {
    name: &'static str,
    desc: Tr,
    warn: Tr,
    installed: fn() -> bool,
    actions: Option<(fn(InstallPlan, InstalledPair) -> Result<(), String>, fn() -> Result<(), String>)>,
    bulk: bool,
}

const PLUGINS: &[Plugin] = &[
    Plugin {
        name: "nativebar",
        desc: Tr("A Windows 11-style bottom bar instead of the taskbar: windows, clock, menus. The stock taskbar is hidden. Desktop hotkeys (Win+Ctrl+1/2/3, Win+`) are installed with it.", "取代任务栏的 Windows 11 风格底部栏：窗口、时钟、菜单。系统任务栏被隐藏。同时装上桌面快捷键（Win+Ctrl+1/2/3、Win+`）。"),
        warn: Tr("The Windows taskbar will be HIDDEN and replaced by a bar at the bottom of the screen. Uninstalling the plugin brings it back.", "Windows 任务栏将被隐藏，由屏幕底部的一条栏取而代之。卸载这个插件就会恢复。"),
        installed: || bar_dir().join("NativeBar.exe").is_file(),
        actions: Some((bar_install, bar_uninstall)),
        bulk: true,
    },
];

static INSTALLED: [AtomicBool; PLUGINS.len()] = [const { AtomicBool::new(false) }; PLUGINS.len()];
static STALE: [AtomicBool; PLUGINS.len()] = [const { AtomicBool::new(false) }; PLUGINS.len()];
fn refresh() {
    let mut check = update::StaleCheck::new();
    for ((p, f), stale) in PLUGINS.iter().zip(&INSTALLED).zip(&STALE) {
        let on = (p.installed)();
        f.store(on, Relaxed);
        stale.store(on && p.actions.is_some() && check.is_stale(p.name), Relaxed);
    }
    state::reset_selection();
}
static SELECTED: [AtomicBool; PLUGINS.len()] = [const { AtomicBool::new(false) }; PLUGINS.len()];

fn main() {
    nativebar_common::launch::trust_env();
    let args: Vec<String> = nativebar_common::launch::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(cli(&args));
    }
    nativebar_common::dpi::per_monitor_aware_v2();
    unsafe {
        run_hub_window();
    }
}
