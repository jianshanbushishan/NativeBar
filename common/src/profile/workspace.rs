//! Setup presets and promotion of an isolated trial. Only known preference files are
//! transferred. A missing file and an explicitly empty one have different meanings.
use super::{WorkspacePreset, bar_options::OPTS};
use crate::{ipc, launch, shortcuts, style};
use std::{fs, io, path::{Path, PathBuf}};

mod transaction;
pub use transaction::{Applied, ConfigPatch};

const USER_FILES: &[&str] = &[
    r"NativeBar\tray-rules.txt", r"NativeBar\shortcuts.txt", r"NativeBar\start-menu.txt",
    "nativebar-hide-tray-icons.txt", "nativebar-tray.txt", "nativebar-overflow-order.txt",
    "nativebar-bar-monitor.txt", "nativebar-primary-only.txt", "nativebar-tray-monitors.txt",
    "nativebar-lock.txt", r"NativeBar\folder-style.txt", "nativebar-start.txt", "nativebar-pin-order.txt", "nativebar-app-colors.txt",
    "nativebar-todos.txt", "nativebar-pomo.txt", "nativebar-countdowns.txt", "nativebar-note.txt", "nativebar-weather.txt",
    r"NativeBar\sticky-notes.txt",
    "nativebar-clock.txt", r"NativeBar\tiles.txt",
];

fn user_files() -> impl Iterator<Item = &'static str> {
    OPTS.iter().map(|(_, file)| *file).chain(USER_FILES.iter().copied())
}

pub fn trial_option_path(name: &str) -> Option<PathBuf> {
    let root = ipc::sandbox_config_root()?;
    // Do not redirect the taskbar recovery journal or Windows' own pinned folder.
    user_files().any(|f| f == name).then(|| root.join("user").join(name))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area { Shared, User }

#[derive(Clone, Debug)]
struct Setting {
    area: Area,
    name: &'static str,
    value: Option<Vec<u8>>,
}

const KEYS: &str = r"NativeBar\shortcuts.txt";

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn write(path: &Path, value: Option<&[u8]>) -> io::Result<()> {
    if let Some(bytes) = value {
        return style::write_atomic_bytes(path, bytes);
    }
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

fn roaming() -> io::Result<PathBuf> {
    launch::user_profile().map(|dir| dir.join(r"AppData\Roaming"))
        .ok_or_else(|| io::Error::other("No interactive user profile"))
}

fn as_user<T>(f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    launch::as_user(f).ok_or_else(|| io::Error::other("Cannot access desktop user's settings"))?
}

fn shared_dir() -> io::Result<PathBuf> {
    style::data_dir().ok_or_else(|| io::Error::other("ProgramData"))
}

fn catalog() -> impl Iterator<Item = (Area, &'static str)> {
    style::SHARED_FILES.iter().map(|&f| (Area::Shared, f)).chain(user_files().map(|f| (Area::User, f)))
}

fn staged(root: &Path, area: Area, name: &str) -> PathBuf {
    root.join(match area { Area::Shared => "shared", Area::User => "user" }).join(name)
}

/// Called only by Setup, before launching the unelevated trial.
pub fn prepare_trial(preset: WorkspacePreset) -> io::Result<()> {
    let root = ipc::sandbox_profile_dir();
    let shared = shared_dir()?;
    let user = roaming()?;
    let _guard = shortcuts::lock_save().map_err(io::Error::other)?;
    as_user(|| seed(&root, &shared, &user, preset))
}

fn seed(root: &Path, shared: &Path, user: &Path, preset: WorkspacePreset) -> io::Result<()> {
    let base = root.join("initial");
    fs::create_dir_all(root.join(r"user\NativeBar"))?;
    write(&root.join("ready"), None)?;
    for (area, name) in catalog() {
        let dir = match area { Area::Shared => shared, Area::User => user };
        let input = read(&dir.join(name))?;
        write(&staged(&base, area, name), input.as_deref())?;
        write(&staged(root, area, name), input.as_deref())?;
    }
    for s in ConfigPatch::preset(preset).values {
        write(&staged(root, s.area, s.name), s.value.as_deref())?;
    }
    write(&root.join("ready"), Some(preset.id().as_bytes()))
}

fn trial_changes(root: &Path) -> io::Result<Vec<Setting>> {
    if read(&root.join("ready"))?.as_deref().and_then(|v| std::str::from_utf8(v).ok()).and_then(WorkspacePreset::parse).is_none() {
        return Err(io::Error::other("Trial profile is incomplete"));
    }
    let base = root.join("initial");
    let mut changes = Vec::new();
    for (area, name) in catalog() {
        let value = read(&staged(root, area, name))?;
        if value != read(&staged(&base, area, name))? {
            changes.push(Setting { area, name, value });
        }
    }
    Ok(changes)
}

/// Setup and elevated taskbar writers use the interactive user's rights for
/// profile files. Studio retains its trial root and shortcut path override.
#[derive(Clone)]
struct SettingsStore {
    shared: PathBuf,
    user: PathBuf,
    impersonate: bool,
    keys: Option<PathBuf>,
}

struct Change {
    before: Setting,
    after: Setting,
}

impl SettingsStore {
    fn current() -> io::Result<Self> {
        let user = ipc::sandbox_config_root().map(|r| r.join("user"))
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .ok_or_else(|| io::Error::other("APPDATA"))?;
        Ok(Self { shared: shared_dir()?, user, impersonate: crate::proc::elevated(), keys: shortcuts::file() })
    }

    fn user_path(&self, name: &str) -> PathBuf {
        if name == KEYS && let Some(path) = &self.keys { return path.clone(); }
        self.user.join(name)
    }

    fn access<T>(&self, area: Area, name: &str, f: impl FnOnce(&Path) -> io::Result<T>) -> io::Result<T> {
        match area {
            Area::Shared => f(&self.shared.join(name)),
            Area::User => {
                let path = self.user_path(name);
                if self.impersonate { as_user(|| f(&path)) } else { f(&path) }
            }
        }
    }

    fn get(&self, area: Area, name: &'static str) -> io::Result<Setting> {
        let value = self.access(area, name, read)
            .map_err(|e| io::Error::new(e.kind(), format!("{name}: {e}")))?;
        Ok(Setting { area, name, value })
    }

    fn put(&self, s: &Setting) -> io::Result<()> {
        if s.area == Area::Shared && let Some(bytes) = &s.value {
            return style::write_bytes_in(Some(&self.shared), s.name, bytes);
        }
        self.access(s.area, s.name, |p| write(p, s.value.as_deref()))
    }

}

/// Preflight has already captured every old value. Include the failed write in
/// rollback because the shared ACL fallback can fail after truncating a file.
fn transact<T>(
    changes: &[Change],
    mut put: impl FnMut(&Setting) -> io::Result<()>,
    finish: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let mut touched = 0;
    let result = (|| {
        for change in changes {
            touched += 1;
            put(&change.after).map_err(|e| format!("{}: {e}", change.after.name))?;
        }
        finish()
    })();
    result.map_err(|mut message| {
        for change in changes[..touched].iter().rev() {
            if let Err(e) = put(&change.before) {
                message.push_str(&crate::tf!("\nRollback {}: {e}", "\n回滚 {}：{e}", change.before.name));
            }
        }
        message
    })
}

mod install;
pub use install::InstallProfile;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_rights_do_not_change_trial_or_shortcut_destinations() {
        for impersonate in [false, true] {
            let store = SettingsStore {
                shared: "shared".into(), user: "trial/user".into(), impersonate,
                keys: Some("custom/keys.txt".into()),
            };
            assert_eq!(store.user_path(KEYS), Path::new("custom/keys.txt"));
            assert_eq!(store.user_path("nativebar-hide-bar-pomo.txt"), store.user.join("nativebar-hide-bar-pomo.txt"));
        }
    }

    #[test]
    fn promotion_preserves_trial_edits_and_undo_restores_missing_and_empty_values() {
        let dir = std::env::temp_dir().join(format!("wr-profile-{}-{:?}", std::process::id(), std::thread::current().id()));
        let store = SettingsStore { shared: dir.join("shared"), user: dir.join("user"), impersonate: false, keys: None };
        let root = dir.join("trial");
        let tray = r"NativeBar\tray-rules.txt";
        let keys = r"NativeBar\shortcuts.txt";
        let ind = "nativebar-indicator-style.txt";
        let todo = "nativebar-todos.txt";
        let pomo = "nativebar-pomo.txt";
        let tiles = r"NativeBar\tiles.txt";
        write(&store.user.join(todo), Some(b"original")).unwrap();
        write(&store.user.join(tray), Some("keep".as_bytes())).unwrap();
        write(&store.user.join(keys), Some("".as_bytes())).unwrap();
        assert!(trial_changes(&root).is_err());
        seed(&root, &store.shared, &store.user, WorkspacePreset::DevTopbar).unwrap();
        assert_eq!(read(&root.join("user").join(todo)).unwrap(), Some(b"original".to_vec()));
        write(&root.join("user").join(todo), Some(b"trial")).unwrap();
        write(&root.join("user").join(tiles), Some(b"2 1")).unwrap();
        write(&root.join("user").join(pomo), Some(b"2")).unwrap();
        write(&root.join("shared/corners.txt"), Some(b"")).unwrap();
        assert_eq!(read(&root.join("user").join(ind)).unwrap().as_deref(), Some("2".as_bytes()));
        write(&root.join("user").join(ind), Some("1".as_bytes())).unwrap();
        write(&root.join("user").join(keys), Some("custom".as_bytes())).unwrap();
        write(&root.join("shared/bar-opacity.txt"), Some("71".as_bytes())).unwrap();
        let changes = || trial_changes(&root).unwrap();
        let mut promotion = InstallProfile::prepare_in(shortcuts::lock_save().unwrap(), store.clone(), changes()).unwrap();
        let record = promotion.record().unwrap();
        promotion.apply().unwrap();
        drop(promotion); // Simulate the installer exiting before verification.
        let recovery = InstallProfile::recover_in(store.clone(), &record).unwrap();
        write(&store.user.join(todo), Some(b"later")).unwrap();
        assert!(recovery.undo().is_err());
        assert_eq!(read(&store.user.join(todo)).unwrap().unwrap(), b"later");
        write(&store.user.join(todo), Some(b"trial")).unwrap();
        recovery.undo().unwrap();
        recovery.undo().unwrap();
        drop(recovery);
        assert_eq!(read(&store.user.join(keys)).unwrap().as_deref(), Some("".as_bytes()));
        assert!(!store.user.join(ind).exists());
        assert_eq!(read(&store.user.join(todo)).unwrap(), Some(b"original".to_vec()));
        assert!(!store.user.join(pomo).exists());
        assert!(!store.shared.join("corners.txt").exists());
        assert!(!store.shared.join("style.txt").exists());
        InstallProfile::prepare_in(shortcuts::lock_save().unwrap(), store.clone(), changes()).unwrap().apply().unwrap();
        assert_eq!(read(&store.shared.join("corners.txt")).unwrap(), Some(vec![]));
        for (name, expected) in [(ind, "1"), (tray, "keep"), (keys, "custom"), (todo, "trial"), (pomo, "2"), (tiles, "2 1")] {
            assert_eq!(read(&store.user.join(name)).unwrap().as_deref(), Some(expected.as_bytes()));
        }
        assert_eq!(read(&store.shared.join("bar-opacity.txt")).unwrap().as_deref(), Some("71".as_bytes()));
        fs::remove_dir_all(dir).unwrap();
    }
}
