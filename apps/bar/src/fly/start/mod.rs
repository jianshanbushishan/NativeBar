//! topbar flyouts: Start: the app list, groups, search scoring and pins.
//! (split out of fly.rs; shares its items through `super::*`).

use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct AppEntry {
    pub(super) name: String,
    pub(super) lower: String,
    // The catalog outlives the panel. Only the background Shell calls need UTF-16.
    pub(super) path_str: String,
    shortcut_version: Option<(u64, u64)>, // last write and size from the background directory scan
    shortcut_target: Option<String>, // reusable only while shortcut_version matches
}

impl AppEntry {
    pub(super) fn new(name: String, path_str: String) -> Self {
        let lower = name.to_lowercase();
        Self { name, lower, path_str, shortcut_version: None, shortcut_target: None }
    }
}

pub(in crate::fly) fn start_w() -> i32 { start_bento::panel_width() }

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
mod pin_index;
mod pin_menu;
#[cfg(test)]
pub(super) use pin_index::invalidate as reset_pin_fixture;
#[cfg(test)]
mod start_tests;

pub use catalog::apps_folder;
pub use loader::load_apps;
pub(in crate::fly) use loader::request_catalog;
pub(crate) use pins_io::start_pin_files;
pub(crate) use pin_menu::PinMenu;
pub(in crate::fly) use pin_menu::{PIN_READY, VERB_READY, catalog_ready, pin_ready};
pub(in crate::fly) use pin_index::prefetch_pins;
pub(crate) use pin_index::pin_writes_ready;
use pin_index::start_pinned;
pub(super) use pin_index::pin_drag_changed;
pub(in crate::fly) use pins_io::{on_files, pinned_load, save_pins};
#[cfg(test)]
pub(in crate::fly) use catalog::{Shown, apps_folder_target, shown_like_windows};
