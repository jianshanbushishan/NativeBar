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

#[path = "put/journal.rs"]
mod journal;
pub(crate) use journal::{Journal, snapshot};
pub(crate) use journal::Pair;
use journal::{NAMES, identity};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Intent { Install, Promote, Update, Remove }

impl Intent {
    pub(crate) fn accepts(self, installed: bool) -> bool {
        match self {
            Self::Install | Self::Promote => !installed,
            Self::Update => installed,
            Self::Remove => true, // also removes leftovers after the executable was deleted
        }
    }

    // A managed user installation can be repaired with either executable
    // missing. A queued update must still fail after a complete uninstall.
    pub(crate) fn accepts_pair(self, pair: Pair) -> bool {
        self.accepts(pair[0].is_some()) || (self == Self::Update && pair[1].is_some())
    }
}

pub(crate) trait Desktop {
    fn intent(&self, installed: bool) -> Intent {
        if installed { Intent::Update } else { Intent::Install }
    }
    fn journal_root(&self, dir: &Path) -> PathBuf { dir.to_owned() }
    fn record(&self) -> Result<Vec<u8>, String> { Ok(Vec::new()) }
    fn apply_settings(&mut self) -> Result<(), String> { Ok(()) }
    fn undo_settings(&mut self) -> Result<(), String> { Ok(()) }
    fn stop(&mut self) -> Result<(), String>;
    fn register(&mut self) -> Result<(), String>;
    fn start_and_verify(&mut self) -> Result<(), String>;
    fn restore_desktop(&mut self) -> Result<(), String>;
    fn undo_registration(&mut self) -> Result<(), String>;
    fn resume(&mut self) -> Result<(), String>;
    fn cleanup_warning(&self, error: String);
}

fn changed(path: &Path) -> String {
    tf!("Изменён файл {}", "Unexpected file state at {}", zh: "文件状态发生变化 {}", path.display())
}

fn backup(root: &Path, index: usize) -> PathBuf {
    root.join(["WinRust-topbar.previous", "WinRust-reshell.previous"][index])
}

impl Journal {
    pub(crate) fn check_original(&self, dir: &Path) -> Result<(), String> {
        if snapshot(dir)? != self.original { return Err(changed(dir)); }
        Ok(())
    }

    fn needs_restore(&self, dir: &Path, root: &Path, i: usize) -> Result<bool, String> {
        let live = dir.join(NAMES[i]);
        let current = identity(&live)?;
        let saved = identity(&backup(root, i))?;
        if current == self.original[i] && saved.is_none() { return Ok(false); }
        if saved != self.original[i] || (current.is_some() && current != self.payload[i]) {
            return Err(changed(&live));
        }
        Ok(true)
    }

    fn restore_file(&self, dir: &Path, root: &Path, i: usize) -> Result<(), String> {
        if !self.needs_restore(dir, root, i)? { return Ok(()); }
        let live = dir.join(NAMES[i]);
        if self.original[i].is_some() { put(&backup(root, i), &live) }
        else { fs::remove_file(&live).map_err(|e| e.to_string()) }
    }

    pub(crate) fn cleanup(&self, dir: &Path, root: &Path) -> Result<(), String> {
        if !self.committed || snapshot(dir)? != self.payload { return Err(changed(dir)); }
        let check = |i| -> Result<bool, String> {
            let path = backup(root, i);
            let Some(id) = identity(&path)? else { return Ok(false) };
            if Some(id) != self.original[i] { return Err(changed(&path)); }
            Ok(true)
        };
        // Validate the whole pair before pruning either file.
        check(1)?;
        for i in 0..2 {
            let path = backup(root, i);
            if check(i)? {
                fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            }
        }
        self.clear(root)
    }

    /// Removal runs forward after publication. A missing file is a completed step,
    /// but a replacement must survive even if it appeared while stopping the bar.
    pub(crate) fn finish_removal(
        &self, dir: &Path, root: &Path,
        unregister: impl FnOnce() -> Result<(), String>,
        remove: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if self.intent != Intent::Remove || self.committed { return Err(changed(root)); }
        let check = || {
            for (now, before) in snapshot(dir)?.into_iter().zip(self.original) {
                if now.is_some() && now != before { return Err(changed(dir)); }
            }
            Ok(())
        };
        check()?;
        unregister()?;
        check()?;
        remove()?;
        if snapshot(dir)? != [None; 2] { return Err(changed(dir)); }
        self.clear(root)
    }

    /// Also used after process loss. Every step is retryable including a
    /// second interruption halfway through moving the two old files back.
    pub(crate) fn rollback(&self, dir: &Path, desktop: &mut impl Desktop, launched: bool) -> Result<(), String> {
        let root = desktop.journal_root(dir);
        if self.committed || self.payload.contains(&None) { return Err(changed(&root)); }
        // Validate both paths before invoking even the desktop restoration helper.
        for i in 0..2 { self.needs_restore(dir, &root, i)?; }
        let mut errors = Vec::new();
        let mut record = |result: Result<(), String>| {
            if let Err(e) = result { errors.push(e); }
        };
        if launched {
            desktop.stop()?;
            if dir.join(NAMES[0]).is_file() {
                // Keep a working restore helper until the Windows taskbar is back.
                desktop.restore_desktop()?;
            }
        }
        record(desktop.undo_registration());
        let mut restored = true;
        for i in (0..2).rev() {
            let undo = self.restore_file(dir, &root, i);
            restored &= undo.is_ok();
            record(undo);
        }
        record(desktop.undo_settings());
        if restored { record(desktop.resume()); }
        if !errors.is_empty() { return Err(errors.join(" | ")); }
        self.clear(&root)
    }
}

/// Preflight → journal → replace → register → verify → commit. No mutation
/// before publication, no destruction of originals until the commit rename.
pub(crate) fn install_pair(stage: &Path, dir: &Path, desktop: &mut impl Desktop) -> Result<(), String> {
    let root = desktop.journal_root(dir);
    for (i, name) in NAMES.iter().enumerate() {
        staged(&stage.join(name))?;
        if identity(&backup(&root, i))?.is_some() { return Err(changed(&backup(&root, i))); }
    }
    let original: Pair = snapshot(dir)?;
    let intent = desktop.intent(original[0].is_some());
    if !intent.accepts_pair(original) { return Err(changed(dir)); }
    let mut journal = Journal {
        intent, original, payload: snapshot(stage)?, desktop: desktop.record()?, committed: false,
    };
    if journal.payload.contains(&None) { return Err(changed(stage)); }
    journal.publish(&root)?;
    let mut launched = false;
    let result = (|| {
        desktop.stop()?;
        desktop.apply_settings()?;
        journal.check_original(dir)?;
        for (i, name) in NAMES.iter().enumerate() {
            let live = dir.join(name);
            if journal.original[i].is_some() { put(&live, &backup(&root, i))?; }
            put(&stage.join(name), &live)?;
        }
        if snapshot(dir)? != journal.payload { return Err(changed(dir)); }
        desktop.register()?;
        launched = true;
        desktop.start_and_verify()?;
        if snapshot(dir)? != journal.payload { return Err(changed(dir)); }
        journal.commit(&root)
    })();

    if let Err(error) = result {
        journal.rollback(dir, desktop, launched).map_err(|e|
            tf!("{error}. Ошибка отката: {e}", "{error}. Rollback failed: {e}", zh: "{error}。回滚失败：{e}"))?;
        return Err(error);
    }
    if let Err(e) = journal.cleanup(dir, &root) { desktop.cleanup_warning(e); }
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
        update: bool,
        fault: &'static str,
        replace_on_verify: Option<PathBuf>,
        events: Vec<&'static str>,
        registration: u8,
        desktop_available: bool,
        settings: bool,
    }

    impl Desktop for Fake {
        fn intent(&self, installed: bool) -> Intent {
            if self.update || installed { Intent::Update } else { Intent::Install }
        }
        fn apply_settings(&mut self) -> Result<(), String> {
            self.settings = true;
            if self.fault == "settings" { return Err("settings".into()); }
            Ok(())
        }
        fn undo_settings(&mut self) -> Result<(), String> {
            self.settings = false;
            Ok(())
        }
        fn stop(&mut self) -> Result<(), String> {
            self.events.push("stop bar");
            self.desktop_available = true;
            if self.fault == "saving" { return Err("saving".into()); }
            self.events.push("stop guard");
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
            if let Some(path) = &self.replace_on_verify { fs::write(path, "different program").unwrap(); }
            if self.fault == "exit-before-commit" { std::process::exit(73); }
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
    fn unconfirmed_stop_keeps_the_running_version_and_clears_the_journal() {
        let (live, stage) = pair("stop-busy", true);
        let mut desktop = Fake { fault: "saving", ..Fake::default() };
        assert_eq!(install_pair(&stage, &live, &mut desktop).unwrap_err(), "saving");
        assert!(!desktop.settings && !desktop.events.contains(&"register") && !desktop.events.contains(&"stop guard"));
        assert_eq!(desktop.events.last(), Some(&"resume"));
        verify_pair(&live, Some("old"));
        assert!(Journal::load(&live).unwrap().is_none());
        fs::remove_dir_all(live).unwrap();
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
        assert_eq!(desktop.events, ["stop bar", "stop guard", "undo registration", "resume"]);
        fs::remove_dir_all(live).unwrap();
    }

    #[test]
    fn failed_registration_or_first_launch_restores_original_state() {
        for existing in [true, false] {
            for fault in ["settings", "register", "launch"] {
                let (live, stage) = pair(fault, existing);
                let mut desktop = Fake { fault, ..Fake::default() };
                assert_eq!(install_pair(&stage, &live, &mut desktop).unwrap_err(), fault);
                assert_eq!(desktop.registration, 0);
                assert!(!desktop.settings);
                assert!(Journal::load(&live).unwrap().is_none());
                assert_eq!(desktop.events.last(), Some(&"resume"));
                assert_eq!(desktop.events.contains(&"restore"), fault == "launch");
                verify_pair(&live, existing.then_some("old"));
                fs::remove_dir_all(live).unwrap();
            }
        }
    }

    fn interrupted(live: &Path, stage: &Path, moves: usize) -> Journal {
        let original = snapshot(live).unwrap();
        let intent = if original.iter().any(Option::is_some) { Intent::Update } else { Intent::Promote };
        let record = Journal { intent, original, payload: snapshot(stage).unwrap(), desktop: vec![1, 0, 2], committed: false };
        record.publish(live).unwrap();
        for (i, name) in NAMES.iter().enumerate() {
            if moves > 2*i && original[i].is_some() { put(&live.join(name), &backup(live, i)).unwrap(); }
            if moves > 2*i+1 { put(&stage.join(name), &live.join(name)).unwrap(); }
        }
        let loaded = Journal::load(live).unwrap().unwrap();
        assert_eq!(loaded.desktop, record.desktop);
        assert_eq!(loaded.intent, record.intent);
        loaded
    }

    #[test]
    fn process_exit_before_commit_keeps_both_originals_recoverable() {
        const CHILD: &str = "WR_TEST_INTERRUPTED_PAIR";
        if let Some(path) = std::env::var_os(CHILD) {
            let live = PathBuf::from(path);
            assert_eq!(live.parent().unwrap(), std::env::temp_dir());
            assert!(live.file_name().unwrap().to_string_lossy().starts_with("winrust-put-child-"));
            let mut desktop = Fake { fault: "exit-before-commit", ..Fake::default() };
            install_pair(&live.join("payload"), &live, &mut desktop).unwrap();
            panic!("test child must exit without unwinding");
        }

        let (live, _) = pair("child", true);
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tests::process_exit_before_commit_keeps_both_originals_recoverable"])
            .env(CHILD, &live).status().unwrap();
        assert_eq!(status.code(), Some(73));
        verify_pair(&live, Some("new"));
        let journal = Journal::load(&live).unwrap().unwrap();
        journal.rollback(&live, &mut Fake::default(), true).unwrap();
        verify_pair(&live, Some("old"));
        fs::remove_dir_all(live).unwrap();
    }

    #[test]
    fn restart_at_each_rename_and_during_undo() {
        for existing in [true, false] {
            for moves in 0..=4 {
                let (live, stage) = pair("interrupted", existing);
                let journal = interrupted(&live, &stage, moves);
                if moves == 4 { journal.restore_file(&live, &live, 1).unwrap(); }
                let mut desktop = Fake { settings: true, registration: 2, ..Fake::default() };
                Journal::load(&live).unwrap().unwrap().rollback(&live, &mut desktop, true).unwrap();
                assert!(!desktop.settings);
                assert_eq!(desktop.registration, 0);
                assert!(Journal::load(&live).unwrap().is_none());
                verify_pair(&live, existing.then_some("old"));
                fs::remove_dir_all(live).unwrap();
            }
        }
    }

    #[test]
    fn interrupted_cleanup_never_reverts_a_verified_pair() {
        let (live, stage) = pair("done", true);
        let mut journal = interrupted(&live, &stage, 4);
        journal.commit(&live).unwrap();
        fs::remove_file(backup(&live, 0)).unwrap();
        let loaded = Journal::load(&live).unwrap().unwrap();
        assert!(loaded.rollback(&live, &mut Fake::default(), true).is_err());
        loaded.cleanup(&live, &live).unwrap();
        assert!(Journal::load(&live).unwrap().is_none());
        verify_pair(&live, Some("new"));
        fs::remove_dir_all(live).unwrap();
    }

    #[test]
    fn interrupted_replacement_rejects_foreign_files_and_damaged_record_before_stop() {
        let (live, stage) = pair("unrelated", true);
        let record = interrupted(&live, &stage, 4);
        let mut desktop = Fake::default();
        fs::write(live.join(NAMES[1]), "external replacement").unwrap();
        assert!(record.rollback(&live, &mut desktop, true).is_err());
        assert!(desktop.events.is_empty());
        assert!(backup(&live, 0).exists());
        fs::write(live.join(winrust_common::install::PENDING), "WRJ1").unwrap();
        assert!(Journal::load(&live).is_err());
        fs::remove_dir_all(live).unwrap();
    }

    #[test]
    fn repair_of_either_missing_component_can_commit_or_revert_after_restart() {
        for name in NAMES {
            for moves in 0..=4 {
                let (live, stage) = pair("repair-interrupted", true);
                fs::remove_file(live.join(name)).unwrap();
                let original = snapshot(&live).unwrap();
                let record = interrupted(&live, &stage, moves);
                assert_eq!(record.intent, Intent::Update);
                record.rollback(&live, &mut Fake::default(), true).unwrap();
                assert_eq!(snapshot(&live).unwrap(), original);
                assert!(Journal::load(&live).unwrap().is_none());
                fs::remove_dir_all(live).unwrap();
            }
            let (live, stage) = pair("repair-commit", true);
            fs::remove_file(live.join(name)).unwrap();
            install_pair(&stage, &live, &mut Fake { update: true, ..Fake::default() }).unwrap();
            verify_pair(&live, Some("new"));
            fs::remove_dir_all(live).unwrap();
        }
    }

    #[test]
    fn queued_update_after_uninstall_cannot_become_an_install() {
        assert!(!Intent::Update.accepts_pair([None; 2]));
        assert!(!Intent::Update.accepts(false));
        assert!(Intent::Update.accepts(true));
        for plan in [Intent::Install, Intent::Promote] {
            assert!(!plan.accepts(true));
            assert!(plan.accepts(false));
        }
    }

    #[test]
    fn committed_cleanup_preserves_both_backups_when_the_second_changed() {
        let (live, stage) = pair("changed-backup", true);
        let mut journal = interrupted(&live, &stage, 4);
        journal.commit(&live).unwrap();
        fs::write(backup(&live, 1), "foreign").unwrap();
        assert!(journal.cleanup(&live, &live).is_err());
        assert!(backup(&live, 0).exists());
        assert_eq!(fs::read(backup(&live, 1)).unwrap(), b"foreign");
        assert!(Journal::load(&live).unwrap().unwrap().committed);
        fs::remove_dir_all(live).unwrap();
    }

    #[test]
    fn replacement_during_unregister_is_not_removed_or_marked_complete() {
        let (live, _) = pair("remove-replaced", true);
        let journal = Journal { intent: Intent::Remove, original: snapshot(&live).unwrap(),
            payload: [None; 2], desktop: vec![], committed: false };
        journal.publish(&live).unwrap();
        let replace = || fs::write(live.join(NAMES[0]), "unrelated").map_err(|e| e.to_string());
        assert!(journal.finish_removal(&live, &live, replace, || panic!("unrelated file")).is_err());
        assert!(Journal::load(&live).unwrap().is_some());
        fs::remove_dir_all(live).unwrap();
    }

    #[test]
    fn verification_cannot_commit_a_replaced_exe_and_discard_the_originals() {
        let (live, stage) = pair("changed-on-launch", true);
        let mut desktop = Fake { replace_on_verify: Some(live.join(NAMES[1])), ..Fake::default() };
        assert!(install_pair(&stage, &live, &mut desktop).is_err());
        assert_eq!(fs::read_to_string(live.join(NAMES[1])).unwrap(), "different program");
        let record = Journal::load(&live).unwrap().unwrap();
        assert!(!record.committed);
        for (i, name) in NAMES.iter().enumerate() {
            assert_eq!(fs::read_to_string(backup(&live, i)).unwrap(), format!("old-{name}"));
        }
        fs::remove_dir_all(live).unwrap();
    }

    #[test]
    fn success_commits_both_files_after_verified_launch() {
        let (live, stage) = pair("commit", true);
        let mut desktop = Fake::default();
        install_pair(&stage, &live, &mut desktop).unwrap();
        assert_eq!(desktop.events, ["stop bar", "stop guard", "register", "verify"]);
        assert_eq!(desktop.registration, 2);
        verify_pair(&live, Some("new"));
        fs::remove_dir_all(live).unwrap();
    }
}
