//! Setup presets and promotion of an isolated trial. Only known preference files are
//! transferred. A missing file and an explicitly empty one have different meanings.
use super::{ProfileSnapshot, WorkspacePreset, bar_options::{OPTS, opt_name}};
use crate::{ipc, launch, style};
use std::{fs, io, path::{Path, PathBuf}};

const USER_FILES: &[&str] = &[
    r"WinRust\tray-rules.txt", r"WinRust\shortcuts.txt", r"WinRust\start-menu.txt",
    "topbar-hide-tray-icons.txt", "topbar-tray.txt", "topbar-overflow-order.txt",
    "topbar-bar-monitor.txt", "topbar-primary-only.txt", "topbar-tray-monitors.txt",
    "topbar-lock.txt", "topbar-start.txt", "topbar-pin-order.txt", "topbar-app-colors.txt",
    "topbar-block-f1.txt", "topbar-drag-previews.txt",
    "topbar-barmenu.txt", "bar-clock.txt", r"WinRust\custom-presets.txt", r"WinRust\tray-privacy.txt",
];

fn user_files() -> impl Iterator<Item = &'static str> {
    OPTS.iter().map(|(_, file)| *file).chain(USER_FILES.iter().copied())
}

pub fn trial_option_path(name: &str) -> Option<PathBuf> {
    let root = ipc::sandbox_config_root()?;
    // Do not redirect the taskbar recovery journal or Windows' own pinned folder.
    user_files().any(|f| f == name).then(|| root.join("user").join(name))
}

#[derive(Clone, Copy)]
enum Area { Shared, User }

struct Setting {
    area: Area,
    name: &'static str,
    value: Option<String>,
}

fn preset_values(preset: WorkspacePreset) -> Vec<Setting> {
    let p = ProfileSnapshot::for_preset(preset);
    let mut values: Vec<_> = [
        ("style.txt", p.style.name().into()),
        ("side.txt", p.side.name().into()),
        ("windows-looks.txt", String::new()),
        ("autodark.txt", p.autodark.encode()),
        ("bar-size.txt", p.bar_size.to_string()),
        ("icon-size.txt", p.icon_size.to_string()),
        ("bar-opacity.txt", p.opacity.to_string()),
        ("autohide.txt", (p.autohide as u8).to_string()),
        ("floating.txt", (p.floating as u8).to_string()),
        ("align-left.txt", (p.align_left as u8).to_string()),
        ("start-left.txt", (p.start_left as u8).to_string()),
        ("tray-all.txt", (p.tray_all as u8).to_string()),
        ("alttab-monitor.txt", (p.alttab_per_monitor as u8).to_string()),
    ].into_iter().map(|(name, value)| Setting { area: Area::Shared, name, value: Some(value) }).collect();
    // Only preset-owned options reset when switching curated presets. Other settings,
    // including tray rules, shortcuts and personal pins, stay as the user left them.
    for (o, name) in OPTS {
        let key = opt_name(o);
        if key.is_empty() { continue; }
        let value = p.bar_opts.iter().find(|(k, _)| k == key).map(|(_, v)| v.to_string());
        values.push(Setting { area: Area::User, name, value });
    }
    values
}

fn read(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn write(path: &Path, value: Option<&str>) -> io::Result<()> {
    if let Some(s) = value {
        return style::write_atomic_bytes(path, s.as_bytes());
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
    as_user(|| seed(&root, &shared, &user, preset))
}

fn seed(root: &Path, shared: &Path, user: &Path, preset: WorkspacePreset) -> io::Result<()> {
    let base = root.join("initial");
    fs::create_dir_all(root.join(r"user\WinRust"))?;
    write(&root.join("ready"), None)?;
    for (area, name) in catalog() {
        let dir = match area { Area::Shared => shared, Area::User => user };
        let input = read(&dir.join(name))?;
        write(&staged(&base, area, name), input.as_deref())?;
        write(&staged(root, area, name), input.as_deref())?;
    }
    for s in preset_values(preset) {
        write(&staged(root, s.area, s.name), s.value.as_deref())?;
    }
    write(&root.join("ready"), Some(preset.id()))
}

fn trial_changes(root: &Path) -> io::Result<Vec<Setting>> {
    if read(&root.join("ready"))?.as_deref().and_then(WorkspacePreset::parse).is_none() {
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

struct Store {
    shared: PathBuf,
    user: PathBuf,
    live: bool,
}

impl Store {
    fn access<T>(&self, area: Area, f: impl FnOnce(&Path) -> io::Result<T>) -> io::Result<T> {
        match area {
            Area::Shared => f(&self.shared),
            Area::User if self.live => as_user(|| f(&self.user)),
            Area::User => f(&self.user),
        }
    }

    fn put(&self, s: &Setting) -> io::Result<()> {
        if self.live && matches!(s.area, Area::Shared) && let Some(value) = &s.value {
            return style::write_file(s.name, value);
        }
        self.access(s.area, |dir| write(&dir.join(s.name), s.value.as_deref()))
    }

    fn apply(&self, changes: Vec<Setting>, install: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
        let mut undo = Vec::new();
        let result = (|| {
            for s in changes {
                let old = self.access(s.area, |dir| read(&dir.join(s.name))).map_err(|e| format!("{}: {e}", s.name))?;
                if old == s.value { continue; }
                undo.push(Setting { area: s.area, name: s.name, value: old });
                self.put(&s).map_err(|e| format!("{}: {e}", s.name))?;
            }
            install()
        })();
        if let Err(mut message) = result {
            for old in undo.iter().rev() {
                if let Err(e) = self.put(old) { message.push_str(&format!("\n{}: {e}", old.name)); }
            }
            return Err(message);
        }
        result
    }
}

/// None promotes exactly the changes made in the trial, without reapplying its original preset.
pub fn install_with_profile(preset: Option<WorkspacePreset>, install: impl FnOnce() -> Result<String, String>) -> Result<String, String> {
    let prepare = || -> io::Result<_> {
        let store = Store { shared: shared_dir()?, user: roaming()?, live: true };
        let changes = match preset {
            Some(p) => preset_values(p),
            None => {
                let root = ipc::sandbox_profile_dir();
                as_user(|| trial_changes(&root))?
            }
        };
        Ok((store, changes))
    };
    let (store, changes) = prepare().map_err(|e| e.to_string())?;
    let result = store.apply(changes, install);
    style::broadcast();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promotion_preserves_trial_edits_and_undo_restores_missing_and_empty_values() {
        let dir = std::env::temp_dir().join(format!("wr-profile-{}-{:?}", std::process::id(), std::thread::current().id()));
        let store = Store { shared: dir.join("shared"), user: dir.join("user"), live: false };
        let root = dir.join("trial");
        let tray = r"WinRust\tray-rules.txt";
        let keys = r"WinRust\shortcuts.txt";
        let cpu = "topbar-widget-cpu.txt";
        write(&store.user.join(tray), Some("keep")).unwrap();
        write(&store.user.join(keys), Some("")).unwrap();
        assert!(trial_changes(&root).is_err());
        seed(&root, &store.shared, &store.user, WorkspacePreset::DevTopbar).unwrap();
        assert_eq!(read(&root.join("user").join(cpu)).unwrap().as_deref(), Some("2"));
        write(&root.join("user").join(cpu), Some("1")).unwrap();
        write(&root.join("user").join(keys), Some("custom")).unwrap();
        write(&root.join("shared/bar-opacity.txt"), Some("71")).unwrap();
        let changes = || trial_changes(&root).unwrap();
        assert!(store.apply(changes(), || Err("failed".into())).is_err());
        assert_eq!(read(&store.user.join(keys)).unwrap().as_deref(), Some(""));
        assert!(!store.user.join(cpu).exists());
        assert!(!store.shared.join("style.txt").exists());
        store.apply(changes(), || Ok(String::new())).unwrap();
        for (name, expected) in [(cpu, "1"), (tray, "keep"), (keys, "custom")] {
            assert_eq!(read(&store.user.join(name)).unwrap().as_deref(), Some(expected));
        }
        assert_eq!(read(&store.shared.join("bar-opacity.txt")).unwrap().as_deref(), Some("71"));
        fs::remove_dir_all(dir).unwrap();
    }
}
