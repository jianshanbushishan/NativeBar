//! Offline installer helpers: current version, local payload staleness check, and swap-file cleanup.
use crate::*;
use std::collections::HashMap;
use std::sync::OnceLock;

mod swap;
pub(crate) use swap::target_files;

pub(crate) fn current() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

/// The payload exes each updatable (non-cleanup) plugin installs, with the paths they live at.
/// Used to tell whether an installed component differs from the copy this installer carries (the Update page).
fn plugin_files(plugin: &str) -> Vec<(&'static str, PathBuf)> {
    match plugin {
        "nativebar" => vec![
            ("NativeBar.exe", bar_dir().join("NativeBar.exe")),
            ("NativeBarHost.exe", bar_dir().join("NativeBarHost.exe")),
        ],
        _ => vec![],
    }
}

fn embedded_hashes() -> &'static HashMap<&'static str, String> {
    static CACHE: OnceLock<HashMap<&'static str, String>> = OnceLock::new();
    CACHE.get_or_init(|| PAYLOAD.iter().map(|(n, bytes)| (*n, i18n::install::sha256_hex(bytes))).collect())
}

/// Per-refresh staleness checker: compares installed exes against this installer's local payload (no network).
pub(crate) struct StaleCheck {
    disk_dir: Option<PathBuf>,
    expected_cache: HashMap<String, Option<String>>,
    installed_cache: HashMap<PathBuf, Option<String>>,
}

impl StaleCheck {
    pub(crate) fn new() -> Self {
        Self {
            disk_dir: disk_payload(),
            expected_cache: HashMap::new(),
            installed_cache: HashMap::new(),
        }
    }

    pub(crate) fn is_stale(&mut self, plugin: &str) -> bool {
        let files = plugin_files(plugin);
        if files.is_empty() {
            return false;
        }
        let disk_dir = &self.disk_dir;
        let expected_cache = &mut self.expected_cache;
        let installed_cache = &mut self.installed_cache;
        files.into_iter().any(|(name, path)| {
            let expected = expected_cache
                .entry(name.to_string())
                .or_insert_with(|| {
                    if let Some(bytes) = disk_dir.as_ref().and_then(|d| fs::read(d.join(name)).ok()) {
                        return Some(i18n::install::sha256_hex(&bytes));
                    }
                    embedded_hashes().get(name).cloned()
                })
                .clone();
            let installed = installed_cache
                .entry(path.clone())
                .or_insert_with(|| fs::read(&path).ok().map(|b| i18n::install::sha256_hex(&b)))
                .clone();
            match (expected, installed) {
                (Some(exp), Some(cur)) => !exp.eq_ignore_ascii_case(&cur),
                (Some(_), None) => true,
                (None, _) => false,
            }
        })
    }
}
