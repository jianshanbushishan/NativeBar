//! Offline per-user setup. Shares the native Hub, sandbox and transaction engine
//! with the machine installer, but has no machine installation or elevation entry point.
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]

#[macro_use]
extern crate winrust_common;
use winrust_common as i18n;
use std::{
    cell::Cell, fs, mem::zeroed, path::PathBuf, ptr::{null, null_mut},
    sync::{OnceLock, atomic::{AtomicBool, Ordering::Relaxed}}, thread,
};
use windows_sys::Win32::{
    Foundation::*, Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::{Com::CoTaskMemFree, LibraryLoader::GetModuleHandleW},
    Storage::Packaging::Appx::GetCurrentPackageFullName,
    UI::{Input::KeyboardAndMouse::*, Shell::{FOLDERID_LocalAppData, SHGetKnownFolderPath}, WindowsAndMessaging::*},
};

#[path = "user_setup/mod.rs"]
mod install;
// The machine CLI also uses these modules for the try subcommands.
#[allow(dead_code)]
mod trial;
#[allow(dead_code)]
mod trial_live;
mod ui;
mod update;
use {install::*, ui::*};

const WM_DONE: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const PER_USER: bool = true;
static INSTALLED: [AtomicBool; 1] = [AtomicBool::new(false)];
static STALE: [AtomicBool; 1] = [AtomicBool::new(false)];
static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
include!(concat!(env!("OUT_DIR"), "/payload.rs"));

// Always use the bundle, including when launched from a source checkout.
fn disk_payload() -> Option<PathBuf> { None }
fn bar_dir() -> PathBuf { DIRECTORY.get().expect("setup directory").clone() }
fn user_roaming_appdata() -> Option<PathBuf> {
    i18n::launch::user_profile().map(|p| p.join(r"AppData\Roaming"))
}

fn refresh() {
    let installed = install::has_installation(&bar_dir());
    INSTALLED[0].store(installed, Relaxed);
    STALE[0].store(installed && update::StaleCheck::new().is_stale("topbar"), Relaxed);
}

fn destination() -> Option<PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    unsafe {
        let mut ptr = null_mut();
        if SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, null_mut(), &mut ptr) != 0 || ptr.is_null() { return None; }
        let len = (0..).take_while(|&i| *ptr.add(i) != 0).count();
        let root = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(ptr, len)));
        CoTaskMemFree(ptr.cast());
        root.is_absolute().then(|| root.join(r"Programs\WinRust\topbar"))
    }
}

fn main() {
    i18n::launch::trust_env();
    // Only the machine installer can redirect HKCU after cross-account UAC.
    // No other threads have started yet.
    unsafe { std::env::remove_var(i18n::reg::SID_ENV); }
    i18n::dpi::per_monitor_aware_v2();
    // A packaged terminal may virtualize HKCU. Never report a successful
    // installation in that private hive or start the user's bar elevated.
    let ordinary = !i18n::proc::elevated()
        && unsafe { GetCurrentPackageFullName(&mut 0, null_mut()) } == APPMODEL_ERROR_NO_PACKAGE;
    if !ordinary || destination().is_none_or(|dir| DIRECTORY.set(dir).is_err()) {
        let message = t!("Запустите установщик обычным двойным щелчком из Проводника.",
            "Open Setup from File Explorer as a standard user.",
            zh: "请从文件资源管理器直接双击安装程序，以当前用户的普通权限运行。");
        unsafe { MessageBoxW(null_mut(), wide(message).as_ptr(), wide("WinRust Setup").as_ptr(), MB_OK | MB_ICONWARNING); }
        return;
    }
    unsafe { run_hub_window(); }
}
