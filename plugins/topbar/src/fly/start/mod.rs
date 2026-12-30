//! topbar flyouts: Start: the app list, groups, search scoring and pins.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

#[derive(Clone)]
pub(super) struct AppEntry {
    pub(super) name: String,
    pub(super) lower: String,
    pub(super) path: Vec<u16>,
    pub(super) path_str: String,
    shortcut_version: Option<(u64, u64)>, // last write and size from the background directory scan
    pub(super) is_store: bool,
}

impl AppEntry {
    pub(super) fn new(name: String, path: Vec<u16>) -> Self {
        let lower = name.to_lowercase();
        let path_str = wstr(&path);
        let is_store = path_str.starts_with("shell:");
        Self { name, lower, path, path_str, shortcut_version: None, is_store }
    }
}

pub(in crate::fly) fn start_w() -> i32 { start_bento::BENTO_W }

pub(in crate::fly) fn start_h() -> i32 { start_bento::bento_size().1 }

pub(in crate::fly) fn has_exe_suffix(path: &str) -> bool {
    path.as_bytes().last_chunk::<4>().is_some_and(|tail| tail.eq_ignore_ascii_case(b".exe"))
}

// Publish one immutable catalog. A frame can hold its rows without locking out the loader.
pub(super) static APPS: std::sync::LazyLock<Mutex<std::sync::Arc<Vec<AppEntry>>>> =
    std::sync::LazyLock::new(|| Mutex::new(std::sync::Arc::default()));
pub(super) static APPS_GEN: AtomicU64 = AtomicU64::new(0);
pub(super) static LAST_APPS_LOAD: AtomicU64 = AtomicU64::new(0);
pub(super) static APPS_LOADING: AtomicBool = AtomicBool::new(false);
pub(super) static START_HW: AtomicIsize = AtomicIsize::new(0); // current open Start HWND for background worker notifications

/// AppsFolder display names by lower-case app ID, used by pins and uninstall prompts.
pub(crate) static APP_NAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

mod catalog;
mod loader;
mod pins_io;
#[cfg(test)]
mod start_tests;

pub use catalog::apps_folder;
pub use loader::load_apps;
pub use pins_io::{start_pin, start_pinned, start_toggle};
pub(in crate::fly) use pins_io::{on_files, pinned_load, save_pins};
#[cfg(test)]
pub(in crate::fly) use catalog::{Shown, apps_folder_target, shown_like_windows};
