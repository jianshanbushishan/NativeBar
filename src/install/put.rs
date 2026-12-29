//! Replace both installed executables together, retaining the originals until startup is confirmed.
//! Also a test target. Tests exercise real file operations with a simulated desktop and logon state.
use std::{fs, path::{Path, PathBuf}, thread, time::Duration};
use winrust_common::tf;

/// The unpacked exe is still there. An antivirus may delete it between unpacking and copying; the copy would then fail
/// with "cannot find the file" next to the destination's name, as if the installed program were missing.
pub(crate) fn staged(src: &Path) -> Result<(), String> {
    if src.is_file() {
        return Ok(());
    }
    Err(tf!("{}: распакованного файла нет, возможно, его удалил антивирус", "{}: the unpacked file is gone, an antivirus may have removed it", ar: "{}: اختفى الملف المفكوك ضغطه، وربما أزاله برنامج مكافحة الفيروسات", ja: "{}: 展開したファイルがありません。ウイルス対策ソフトが削除した可能性があります", pt: "{}: o arquivo descompactado sumiu; talvez um antivírus o tenha removido", zh: "{}：解压的文件不见了，可能已被杀毒软件删除", es: "{}: el archivo desempaquetado ya no está; puede que un antivirus lo haya eliminado", de: "{}: Die entpackte Datei fehlt; möglicherweise hat ein Antivirenprogramm sie entfernt", fr: "{} : le fichier décompressé a disparu ; un antivirus l’a peut-être supprimé", tr: "{}: çıkarılan dosya yok; bir antivirüs programı onu silmiş olabilir", tw: "{}：解壓縮的檔案不見了，可能已被防毒軟體刪除", uk: "{}: розпакованого файлу немає, можливо, його видалив антивірус", pl: "{}: rozpakowany plik zniknął, mógł go usunąć antywirus", src.display()))
}

/// Staging and destination are both in Program Files. Never truncate a live executable.
pub(crate) fn put(src: &Path, dst: &Path) -> Result<(), String> {
    staged(src)?;
    let mut r = fs::rename(src, dst);
    for _ in 0..30 {
        if !matches!(&r, Err(e) if e.raw_os_error() == Some(32) || e.raw_os_error() == Some(5)) {
            break;
        }
        if !cfg!(test) { thread::sleep(Duration::from_millis(200)); }
        r = fs::rename(src, dst);
    }
    // the source can also go while the copy is retried
    r.map_err(|e| staged(src).err().unwrap_or_else(|| format!("{}: {e}", dst.display())))
}

pub(crate) trait Desktop {
    fn stop(&mut self) -> Result<(), String>;
    fn register(&mut self) -> Result<(), String>;
    fn start_and_verify(&mut self) -> Result<(), String>;
    fn restore_desktop(&mut self) -> Result<(), String>;
    fn undo_registration(&mut self) -> Result<(), String>;
    fn resume(&mut self) -> Result<(), String>;
    fn cleanup_warning(&self, error: String);
}

struct Replacement {
    source: PathBuf,
    live: PathBuf,
    backup: Option<PathBuf>,
    installed: bool,
}

impl Replacement {
    fn prepare(stage: &Path, dir: &Path, name: &str) -> Result<Self, String> {
        use std::os::windows::fs::MetadataExt;
        let source = stage.join(name);
        staged(&source)?;
        let live = dir.join(name);
        for path in [&source, &live] {
            match fs::symlink_metadata(path) {
                Ok(m) if m.is_file() && m.file_attributes() & 0x400 == 0 => (),
                Err(e) if path == &live && e.kind() == std::io::ErrorKind::NotFound => (),
                Err(e) => return Err(format!("{}: {e}", path.display())),
                _ => return Err(format!("{}: {}", path.display(), std::io::ErrorKind::InvalidInput)),
            }
        }
        Ok(Self { source, live, backup: None, installed: false })
    }

    fn replace(&mut self) -> Result<(), String> {
        if self.live.try_exists().map_err(|e| e.to_string())? {
            // Never overwrite an earlier recovery copy. A failed rollback leaves it outside the
            // temporary payload directory so cleaning the stage cannot remove the last good copy.
            let mut suffix = 0u64;
            let backup = loop {
                let ext = if suffix == 0 { "exe.old".into() } else { format!("exe.old{suffix}") };
                let path = self.live.with_extension(ext);
                match fs::symlink_metadata(&path) {
                    Ok(_) => suffix += 1,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break path,
                    Err(e) => return Err(format!("{}: {e}", path.display())),
                }
            };
            put(&self.live, &backup)?;
            self.backup = Some(backup);
        }
        put(&self.source, &self.live)?;
        self.installed = true;
        Ok(())
    }

    fn undo(&self) -> Result<(), String> {
        if let Some(old) = &self.backup {
            put(old, &self.live).map_err(|e| format!("{e} ({})", old.display()))?;
        } else if self.installed && self.live.try_exists().map_err(|e| e.to_string())? {
            put(&self.live, &self.source)?;
        }
        Ok(())
    }
}

/// The caller serializes writes and captures the original logon entries before reaching here.
/// Failures during undo must not prevent independent recovery steps from being attempted.
pub(crate) fn install_pair(stage: &Path, dir: &Path, desktop: &mut impl Desktop) -> Result<(), String> {
    let mut files = [
        Replacement::prepare(stage, dir, "topbar.exe")?,
        Replacement::prepare(stage, dir, "reshell.exe")?,
    ];
    let mut launched = false;
    let result = (|| {
        desktop.stop()?;
        for file in &mut files { file.replace()?; }
        desktop.register()?;
        launched = true;
        desktop.start_and_verify()
    })();

    if let Err(error) = result {
        let mut failures = vec![];
        let mut record = |result: Result<(), String>| {
            if let Err(e) = result { failures.push(e); }
        };
        if launched {
            record(desktop.stop());
            record(desktop.restore_desktop());
        }
        record(desktop.undo_registration());
        let mut restored = true;
        for file in files.iter().rev() {
            let undo = file.undo();
            restored &= undo.is_ok();
            record(undo);
        }
        if restored { record(desktop.resume()); }
        if failures.is_empty() { return Err(error); }
        return Err(tf!("{error}. Ошибка отката: {}", "{error}. Rollback failed: {}", zh: "{error}。回滚失败：{}", failures.join(" | ")));
    }
    for backup in files.iter().filter_map(|file| file.backup.as_ref()) {
        if let Err(e) = fs::remove_file(backup) {
            desktop.cleanup_warning(format!("{}: {e}", backup.display()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("winrust-put-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn moves_the_unpacked_exe() {
        let d = dir("copy");
        let (src, dst) = (d.join("tmp.exe"), d.join("installed.exe"));
        fs::write(&src, b"new").unwrap();
        fs::write(&dst, b"old").unwrap();
        put(&src, &dst).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(&dst).unwrap(), b"new");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_source_is_named_not_the_installed_copy() {
        let d = dir("gone");
        let (src, dst) = (d.join("plugin-launcher-tmp-1").join("rust-explorer.exe"), d.join("rust-explorer.exe"));
        fs::write(&dst, b"old").unwrap();
        let e = put(&src, &dst).unwrap_err();
        assert!(e.starts_with(&src.display().to_string()), "{e}");
        assert!(!e.contains(&dst.display().to_string()), "{e}");
        assert!(e.contains("антивирус"), "tests run in Russian: {e}");
        assert_eq!(fs::read(&dst).unwrap(), b"old", "the installed copy is left alone");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn staged_accepts_only_a_file() {
        let d = dir("staged");
        assert!(staged(&d).is_err(), "a folder is not an exe");
        fs::write(d.join("a.exe"), b"x").unwrap();
        assert!(staged(&d.join("a.exe")).is_ok());
        let _ = fs::remove_dir_all(&d);
    }

    #[derive(Default)]
    struct Fake {
        fault: &'static str,
        events: Vec<&'static str>,
        registration: u8,
        desktop_available: bool,
    }

    impl Desktop for Fake {
        fn stop(&mut self) -> Result<(), String> {
            self.events.extend(["stop guard", "stop bar"]);
            self.desktop_available = true;
            Ok(())
        }
        fn register(&mut self) -> Result<(), String> {
            self.events.push("register");
            self.registration = 1;
            if self.fault == "register" { return Err("register".into()); }
            self.registration = 2;
            Ok(())
        }
        fn start_and_verify(&mut self) -> Result<(), String> {
            self.events.push("verify");
            self.desktop_available = false;
            if self.fault == "launch" { return Err("launch".into()); }
            Ok(())
        }
        fn restore_desktop(&mut self) -> Result<(), String> {
            self.events.push("restore");
            self.desktop_available = true;
            Ok(())
        }
        fn undo_registration(&mut self) -> Result<(), String> {
            self.events.push("undo registration");
            self.registration = 0;
            Ok(())
        }
        fn resume(&mut self) -> Result<(), String> {
            self.events.push("resume");
            assert!(self.desktop_available);
            Ok(())
        }
        fn cleanup_warning(&self, e: String) { panic!("{e}"); }
    }

    fn pair(test: &str, existing: bool) -> (PathBuf, PathBuf) {
        let live = dir(test);
        let stage = live.join("payload");
        fs::create_dir(&stage).unwrap();
        for name in ["topbar.exe", "reshell.exe"] {
            if existing { fs::write(live.join(name), format!("old-{name}")).unwrap(); }
            fs::write(stage.join(name), format!("new-{name}")).unwrap();
        }
        fs::write(live.join("topbar.exe.old"), "unrelated backup").unwrap();
        (live, stage)
    }

    fn verify_pair(live: &Path, version: Option<&str>) {
        for name in ["topbar.exe", "reshell.exe"] {
            if let Some(v) = version {
                assert_eq!(fs::read_to_string(live.join(name)).unwrap(), format!("{v}-{name}"));
            } else {
                assert!(!live.join(name).exists());
            }
        }
        assert!(!live.join("topbar.exe.old1").exists());
        assert!(!live.join("reshell.exe.old").exists());
        assert_eq!(fs::read_to_string(live.join("topbar.exe.old")).unwrap(), "unrelated backup");
    }

    #[test]
    fn a_missing_second_binary_never_stops_the_running_pair() {
        let (live, stage) = pair("preflight", true);
        fs::remove_file(stage.join("reshell.exe")).unwrap();
        let mut desktop = Fake::default();
        assert!(install_pair(&stage, &live, &mut desktop).is_err());
        assert!(desktop.events.is_empty());
        verify_pair(&live, Some("old"));
        fs::remove_dir_all(live).unwrap();
    }

    #[test]
    fn a_locked_second_file_rolls_back_the_first_and_resumes() {
        use std::os::windows::fs::OpenOptionsExt;
        let (live, stage) = pair("busy", true);
        let busy = fs::OpenOptions::new().read(true).share_mode(1).open(live.join("reshell.exe")).unwrap();
        let mut desktop = Fake::default();
        assert!(install_pair(&stage, &live, &mut desktop).is_err());
        drop(busy);
        verify_pair(&live, Some("old"));
        assert_eq!(desktop.events, ["stop guard", "stop bar", "undo registration", "resume"]);
        fs::remove_dir_all(live).unwrap();
    }

    #[test]
    fn failed_registration_or_first_launch_restores_original_state() {
        for existing in [true, false] {
            for fault in ["register", "launch"] {
                let (live, stage) = pair(fault, existing);
                let mut desktop = Fake { fault, ..Fake::default() };
                assert_eq!(install_pair(&stage, &live, &mut desktop).unwrap_err(), fault);
                assert_eq!(desktop.registration, 0);
                assert_eq!(desktop.events.last(), Some(&"resume"));
                assert_eq!(desktop.events.contains(&"restore"), fault == "launch");
                verify_pair(&live, existing.then_some("old"));
                fs::remove_dir_all(live).unwrap();
            }
        }
    }

    #[test]
    fn success_commits_both_files_after_verified_launch() {
        let (live, stage) = pair("commit", true);
        let mut desktop = Fake::default();
        install_pair(&stage, &live, &mut desktop).unwrap();
        assert_eq!(desktop.events, ["stop guard", "stop bar", "register", "verify"]);
        assert_eq!(desktop.registration, 2);
        verify_pair(&live, Some("new"));
        fs::remove_dir_all(live).unwrap();
    }
}
