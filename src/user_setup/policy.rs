//! Per-user setup invariants shared with the isolated tests.
use std::{fs, io::{self, Write}, path::Path};
use nativebar_common::t;

pub(crate) const MARKER: &str = ".nativebar-user";
pub(crate) const OWNER: &[u8] = b"NativeBar-user-v1";
pub(crate) const COMPONENTS: [&str; 2] = ["NativeBar", "NativeBarHost"];

fn uses_installed_exe(dir: &Path, command: &str) -> bool {
    let command = command.trim_start().trim_start_matches('"');
    COMPONENTS.iter().any(|name| {
        let exe = dir.join(format!("{name}.exe"));
        let Some(path) = exe.to_str() else { return false };
        command.split_at_checked(path.len()).is_some_and(|(prefix, rest)|
            prefix.eq_ignore_ascii_case(path) && (rest.is_empty() || rest.starts_with('"') || rest.starts_with(char::is_whitespace)))
    })
}

// Previous releases could restore the sign-in choice while still running
// the desktop. Check both owners even if just one process remains alive.
pub(crate) fn check_previous_version(dir: &Path, command: &str, backup: Option<&str>,
    in_use: impl Fn(&str) -> Result<bool, String>) -> Result<(), String> {
    if uses_installed_exe(dir, command) || matches!(backup, Some("v1:absent" | "v1:absent:once")) {
        return Err(t!("Restore Explorer with the previous version, then sign out and back in.",
            "请先在旧版中还原资源管理器，注销并重新登录。").into());
    }
    for owner in [r"Local\NativeBar.Shell.Session.v1", r"Local\NativeBar.Shell.Surfaces.v1"] {
        if in_use(owner)? {
            return Err(t!("The previous desktop is still running. Sign out and back in before continuing.",
                "旧版桌面仍在运行，请注销并重新登录后再继续。").into());
        }
    }
    Ok(())
}

pub(crate) fn invalid() -> String {
    t!("Check the current user installation and recovery record.", "请检查当前用户的安装目录和恢复记录。").into()
}

pub(crate) fn create_file(path: &Path, data: &[u8]) -> Result<(), String> {
    let mut file = fs::File::create_new(path).map_err(|e| e.to_string())?;
    if let Err(error) = file.write_all(data).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(error.to_string());
    }
    Ok(())
}

/// The caller has excluded junctions in the destination and its ancestors.
pub(crate) fn managed_directory(dir: &Path) -> Result<bool, String> {
    let marker = dir.join(MARKER);
    match fs::symlink_metadata(&marker) {
        Ok(m) if m.is_file() && m.len() == OWNER.len() as u64 && fs::read(&marker).is_ok_and(|bytes| bytes == OWNER) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => match fs::read_dir(dir) {
            Ok(mut entries) => if entries.next().is_none() { Ok(false) } else { Err(invalid()) },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.to_string()),
        },
        _ => Err(invalid()),
    }
}

/// A lone watchdog identifies a damaged installation only in our own directory.
pub(crate) fn managed_watchdog(dir: &Path) -> bool {
    matches!(managed_directory(dir), Ok(true)) && dir.join("NativeBarHost.exe").is_file()
}

pub(crate) fn startup_command(dir: &Path, component: &str) -> Result<String, String> {
    let exe = dir.join(format!("{component}.exe"));
    let path = exe.to_str().ok_or_else(invalid)?;
    let command = format!("\"{path}\"");
    if !COMPONENTS.contains(&component) || command.encode_utf16().count() >= 260 {
        return Err(invalid());
    }
    Ok(command)
}

pub(crate) fn startup_owned(value: Option<(String, String)>, expected: &str) -> Result<bool, String> {
    match value {
        None => Ok(false),
        Some((kind, data)) if kind == "REG_SZ" && data.eq_ignore_ascii_case(expected) => Ok(true),
        _ => Err(t!("An existing startup command belongs to another installation.", "检测到其他安装版本的启动命令，已停止操作以避免覆盖。").into()),
    }
}

// None for an individual task means absent, Some(false) means disabled by the user.
pub(crate) type Tasks = [Option<bool>; 2];

pub(crate) trait Startup {
    fn tasks(&self) -> Result<Tasks, String>;
    fn create(&self, index: usize, enabled: bool) -> Result<(), String>;
    fn remove(&self, index: usize) -> Result<(), String>;
    fn run_entries(&self, wanted: [bool; 2]) -> Result<(), String>;

    fn restore_tasks(&self, wanted: Tasks) -> Result<(), String> {
        let current = self.tasks()?;
        for (i, task) in wanted.into_iter().enumerate() {
            if current[i] == task { continue; }
            match (current[i], task) {
                (None, Some(enabled)) => self.create(i, enabled)?,
                (_, None) => self.remove(i)?,
                _ => return Err(invalid()), // never overwrite an external edit
            }
        }
        if self.tasks()? != wanted { return Err(invalid()); }
        Ok(())
    }

    // Cut over only once both tasks have been verified. If the second create
    // fails, remove the first before committing any Run fallback.
    fn register(&self, before: Option<Tasks>) -> Result<bool, String> {
        if let Some(previous) = before {
            if self.tasks()? != previous { return Err(invalid()); }
            let wanted = previous.map(|t| t.or(Some(true)));
            match self.restore_tasks(wanted) {
                Ok(()) => {
                    self.run_entries([false; 2])?;
                    return Ok(true);
                }
                Err(e) if previous.contains(&Some(false)) => return Err(e),
                Err(_) => self.restore_tasks([None; 2])?,
            }
        }
        self.run_entries([true; 2])?;
        Ok(false)
    }
}

/// Never serialize paths or commands. Recover only catalogued settings and
/// flags for the current user's own pair of executables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Before {
    pub running: [bool; 2],
    pub startup: [bool; 2],
    pub tasks: Option<Tasks>,
}

impl Before {
    pub fn encode(self, sid: &str, settings: &[u8]) -> Vec<u8> {
        let mut data = sid.as_bytes().to_vec();
        data.push(0);
        data.extend(self.running.map(u8::from));
        // Old journals only touched Run (0/1). Keep the settings offset unchanged.
        for (i, run) in self.startup.into_iter().enumerate() {
            let tag = self.tasks.map_or(0, |t| match t[i] { None => 2, Some(true) => 4, Some(false) => 6 });
            data.push(tag | u8::from(run));
        }
        data.extend(settings);
        data
    }

    pub fn decode<'a>(input: &'a [u8], sid: &str) -> Result<(Self, &'a [u8]), String> {
        // Its file links cannot be rolled back with the normal rename journal.
        if input.strip_prefix(b"shell-update-v1\0") == Some(sid.as_bytes()) {
            return Err(t!("Finish the interrupted update with the original installer first.",
                "请先用当时的安装器恢复中断的更新。").into());
        }
        let data = input.strip_prefix(sid.as_bytes()).and_then(|s| s.strip_prefix(&[0])).ok_or_else(invalid)?;
        let (flags, settings) = data.split_at_checked(4).ok_or_else(invalid)?;
        if flags[..2].iter().any(|&flag| flag > 1) { return Err(invalid()); }
        let task = |flag: u8| match flag >> 1 { 1 => Ok(None), 2 => Ok(Some(true)), 3 => Ok(Some(false)), _ => Err(invalid()) };
        let tasks = if flags[2] <= 1 && flags[3] <= 1 { None } else { Some([task(flags[2])?, task(flags[3])?]) };
        Ok((Self { running: [flags[0] != 0, flags[1] != 0], startup: [flags[2] & 1 != 0, flags[3] & 1 != 0], tasks }, settings))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn old_desktop_must_exit_even_after_the_sign_in_choice_was_restored() {
        let dir = Path::new(r"C:\Apps");
        for owner in [r"Local\NativeBar.Shell.Session.v1", r"Local\NativeBar.Shell.Surfaces.v1"] {
            assert!(check_previous_version(dir, "", None, |name| Ok(name == owner)).is_err());
        }
        assert!(check_previous_version(dir, "", None, |_| Err("denied".into())).is_err());
        for backup in ["v1:absent", "v1:absent:once"] {
            assert!(check_previous_version(dir, "explorer.exe", Some(backup), |_| Ok(false)).is_err());
        }
        for command in ["", "explorer.exe", r"C:\Other\NativeBarHost.exe"] {
            assert_eq!(check_previous_version(dir, command, None, |_| Ok(false)), Ok(()));
        }
    }

    #[test]
    fn incompatible_update_requires_the_original_installer_for_its_owner() {
        let old = b"shell-update-v1\0S-1-5-21";
        assert!(Before::decode(old, "S-1-5-21").unwrap_err().contains("original installer"));
        assert_eq!(Before::decode(old, "S-1-5-2").unwrap_err(), invalid());
    }

    #[test]
    fn protect_only_the_installed_sign_in_executable() {
        let dir = Path::new(r"C:\Users\张 三\Programs\NativeBar");
        for name in COMPONENTS {
            let command = startup_command(dir, name).unwrap();
            assert!(uses_installed_exe(dir, &format!("  {} --option", command.to_uppercase())));
            assert!(uses_installed_exe(dir, command.trim_matches('"')));
            assert!(!uses_installed_exe(dir, &format!("other.exe {command}")));
            assert!(!uses_installed_exe(dir, &command.replace(".exe", ".exe.old")));
        }
        assert!(uses_installed_exe(Path::new(r"C:\Apps"), r"C:\Apps\NativeBar.exe"));
        assert!(!uses_installed_exe(dir, "explorer.exe"));
    }

    #[derive(Default)]
    struct Fake {
        tasks: Cell<Tasks>,
        run: Cell<[bool; 2]>,
        denied: Option<usize>,
        fail_remove: bool,
    }

    impl Startup for Fake {
        fn tasks(&self) -> Result<Tasks, String> { Ok(self.tasks.get()) }
        fn create(&self, index: usize, enabled: bool) -> Result<(), String> {
            if self.denied == Some(index) { return Err("denied".into()); }
            let mut state = self.tasks.get();
            assert!(state[index].is_none());
            state[index] = Some(enabled);
            self.tasks.set(state);
            Ok(())
        }
        fn remove(&self, index: usize) -> Result<(), String> {
            if self.fail_remove { return Err("locked".into()); }
            let mut state = self.tasks.get();
            state[index] = None;
            self.tasks.set(state);
            Ok(())
        }
        fn run_entries(&self, wanted: [bool; 2]) -> Result<(), String> {
            if wanted == [true; 2] { assert_eq!(self.tasks.get(), [None; 2]); }
            self.run.set(wanted);
            Ok(())
        }
    }

    #[test]
    fn migration_cuts_over_both_or_restores_the_previous_run_entries() {
        for denied in [None, Some(0), Some(1)] {
            let f = Fake { denied, ..Default::default() };
            f.run.set([true; 2]);
            let ok = f.register(Some([None; 2])).unwrap();
            assert_eq!(ok, denied.is_none());
            assert_eq!(f.tasks.get(), [ok.then_some(true); 2]);
            assert_eq!(f.run.get(), [!ok; 2]);
            f.restore_tasks([None; 2]).unwrap();
            f.run_entries([true; 2]).unwrap();
        }
        let offline = Fake::default();
        assert!(!offline.register(None).unwrap());
        assert_eq!(offline.run.get(), [true; 2]);
    }

    #[test]
    fn fallback_cannot_override_disabled_tasks_or_leave_a_partial_pair() {
        let f = Fake { denied: Some(1), fail_remove: true, ..Default::default() };
        assert!(f.register(Some([None; 2])).is_err());
        assert_eq!(f.run.get(), [false; 2]);
        let disabled = [Some(false), None];
        f.tasks.set(disabled);
        assert!(f.register(Some(disabled)).is_err());
        assert_eq!(f.tasks.get(), disabled);
        assert_eq!(f.run.get(), [false; 2]);
        let f = Fake::default();
        f.tasks.set(disabled);
        assert!(f.register(Some(disabled)).unwrap());
        assert_eq!(f.tasks.get(), [Some(false), Some(true)]);
        f.restore_tasks(disabled).unwrap();
        assert_eq!(f.tasks.get(), disabled);
        assert!(f.register(Some([None; 2])).is_err());
    }

    #[test]
    fn watchdog_alone_requires_an_intact_owner_marker_for_repair() {
        let root = std::env::temp_dir().join(format!("nativebar-user-repair-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        create_file(&root.join("NativeBarHost.exe"), b"guard").unwrap();
        assert!(!managed_watchdog(&root));
        create_file(&root.join(MARKER), b"unknown").unwrap();
        assert!(!managed_watchdog(&root));
        fs::write(root.join(MARKER), OWNER).unwrap();
        assert!(managed_watchdog(&root));
        fs::remove_file(root.join("NativeBarHost.exe")).unwrap();
        assert!(!managed_watchdog(&root));
        fs::remove_file(root.join(MARKER)).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn standalone_bundle_stages_both_binaries_without_overwriting_unknown_files() {
        mod bundle { include!(concat!(env!("OUT_DIR"), "/payload.rs")); }
        let root = std::env::temp_dir().join(format!("nativebar-user-bundle-{}", std::process::id()));
        assert!(!managed_directory(&root).unwrap());
        fs::create_dir(&root).unwrap();
        assert!(!managed_directory(&root).unwrap());
        create_file(&root.join("personal.txt"), b"keep").unwrap();
        assert!(managed_directory(&root).is_err());
        create_file(&root.join(MARKER), b"unknown").unwrap();
        assert!(managed_directory(&root).is_err());
        assert!(create_file(&root.join(MARKER), OWNER).is_err());
        fs::remove_file(root.join(MARKER)).unwrap();
        create_file(&root.join(MARKER), OWNER).unwrap();
        assert!(managed_directory(&root).unwrap());
        assert_eq!(bundle::PAYLOAD.len(), 2);
        for component in COMPONENTS {
            let name = format!("{component}.exe");
            let data = bundle::PAYLOAD.iter().find(|(file, _)| *file == name).unwrap().1;
            let path = root.join(name);
            assert!(data.starts_with(b"MZ"));
            create_file(&path, data).unwrap();
            assert!(create_file(&path, b"wrong").is_err());
            assert!(fs::read(&path).unwrap() == data);
            fs::remove_file(path).unwrap();
        }
        assert_eq!(fs::read(root.join("personal.txt")).unwrap(), b"keep");
        fs::remove_file(root.join("personal.txt")).unwrap();
        fs::remove_file(root.join(MARKER)).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn zip_installs_use_the_same_marker_and_quoted_run_commands() {
        assert_eq!((MARKER, OWNER), (".nativebar-user", b"NativeBar-user-v1".as_slice()));
        let root = Path::new(r"C:\Users\张 三\AppData\Local\Programs\NativeBar");
        for component in COMPONENTS {
            let expected = startup_command(root, component).unwrap();
            assert_eq!(expected, format!("\"{}\\{component}.exe\"", root.display()));
            assert!(startup_owned(Some(("REG_SZ".into(), expected.to_uppercase())), &expected).unwrap());
            assert!(!startup_owned(None, &expected).unwrap());
            assert!(startup_owned(Some(("REG_EXPAND_SZ".into(), expected.clone())), &expected).is_err());
            assert!(startup_owned(Some(("REG_SZ".into(), format!("{expected} --other"))), &expected).is_err());
        }
        assert!(startup_command(root, "other").is_err());
        assert!(startup_command(Path::new(&"a".repeat(260)), "NativeBar").is_err());
    }

    #[test]
    fn every_startup_and_running_combination_roundtrips_only_for_its_owner() {
        for bits in 0..160 {
            let options = [None, Some(true), Some(false)];
            let tasks = (bits < 144).then(|| [options[bits / 16 % 3], options[bits / 48]]);
            let state = Before { running: [bits & 1 != 0, bits & 2 != 0], startup: [bits & 4 != 0, bits & 8 != 0], tasks };
            let bytes = state.encode("S-1-5-21", b"settings");
            assert_eq!(Before::decode(&bytes, "S-1-5-21").unwrap(), (state, b"settings".as_slice()));
            assert!(Before::decode(&bytes, "S-1-5-2").is_err());
            assert!(Before::decode(&bytes, "S-1-5-22").is_err());
        }
        assert!(Before::decode(b"user\0\x01\x01", "user").is_err());
        assert!(Before::decode(b"user\0\x01\x02\x00\x00", "user").is_err());
        assert!(Before::decode(b"user\0\x01\x00\x02\x00", "user").is_err());
        assert!(Before::decode(b"user\0\x01\x00\x08\x02", "user").is_err());
        let (legacy, data) = Before::decode(b"user\0\x01\x00\x01\x01settings", "user").unwrap();
        assert_eq!((legacy.startup, legacy.tasks, data), ([true; 2], None, b"settings".as_slice()));
    }
}
