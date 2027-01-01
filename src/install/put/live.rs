//! File-only update for a running user shell. Keep both canonical names
//! continuously resolvable, especially the Host named by Winlogon. The
//! supervisor refreshes its children before the commit point.
use std::{fs, io, path::Path, os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle}};
use windows_sys::Win32::Storage::FileSystem::*;
use nativebar_common::{t, tf};
use super::{Intent, Journal, NAMES, backup, identity, snapshot};

// A distinct desktop record: rollback must never stop the shell, restore
// Explorer, or touch startup entries. Older Setup rejects this SID format.
fn marker(sid: &str) -> Vec<u8> { format!("shell-update-v1\0{sid}").into_bytes() }

pub(crate) fn matches(record: &Journal, sid: &str) -> bool {
    record.intent == Intent::Update && record.desktop == marker(sid)
        && !record.original.contains(&None) && !record.payload.contains(&None)
}

fn changed() -> String {
    t!("Shell update files changed. Reopen Setup to recover.", "独立 Shell 更新文件已变动，请重新打开安装器进行恢复。").into()
}

// FileRenameInfoEx with POSIX semantics preserves already mapped images.
// Never fall back to deleting the logon executable on unsupported volumes.
fn replace(src: &Path, dst: &Path) -> Result<(), String> {
    const REPLACE_EXISTING: u32 = 1;
    const POSIX_SEMANTICS: u32 = 2;
    let file = fs::OpenOptions::new().access_mode(DELETE).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(src).map_err(|e| e.to_string())?;
    let name: Vec<u16> = dst.as_os_str().encode_wide().collect();
    let bytes = std::mem::size_of_val(name.as_slice());
    let size = size_of::<FILE_RENAME_INFO>() + bytes;
    let mut buf = vec![0usize; size.div_ceil(size_of::<usize>())];
    unsafe {
        let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        (*info).Anonymous.Flags = REPLACE_EXISTING | POSIX_SEMANTICS;
        (*info).FileNameLength = bytes as u32;
        std::ptr::copy_nonoverlapping(name.as_ptr(), (&raw mut (*info).FileName).cast::<u16>(), name.len());
        if SetFileInformationByHandle(file.as_raw_handle(), FileRenameInfoEx, info.cast(), size as u32) == 0 {
            return Err(format!("{}: {}", dst.display(), io::Error::last_os_error()));
        }
    }
    Ok(())
}

// Only sweep our own retired images. Preserve unrecognized .old files and
// any unrelated replacement that took the place of an earlier backup.
fn retired(name: &str, id: super::journal::Identity) -> String {
    format!("{name}.old{}", id.file_index())
}

pub(crate) fn sweep(dir: &Path) {
    let Ok(files) = fs::read_dir(dir) else { return };
    for entry in files.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Some((exe, suffix)) = name.split_once(".old") else { continue };
        if NAMES.contains(&exe) && suffix.parse::<u64>().is_ok()
            && let Ok(Some(id)) = identity(&entry.path()) && name == retired(exe, id) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn retire(dir: &Path, i: usize) -> Result<(), String> {
    let path = backup(dir, i);
    if fs::remove_file(&path).is_ok() { return Ok(()); }
    // MoveFileW refuses to overwrite an existing backup.
    let old = dir.join(retired(NAMES[i], identity(&path)?.ok_or_else(changed)?));
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    if unsafe { MoveFileW(wide(&path).as_ptr(), wide(&old).as_ptr()) } != 0 { return Ok(()); }
    Err(io::Error::last_os_error().to_string())
}

pub(crate) fn finish(dir: &Path, record: &Journal, sid: &str) -> Result<(), String> {
    if !matches(record, sid) { return Err(changed()); }
    let current = snapshot(dir)?;
    let saved = [identity(&backup(dir, 0))?, identity(&backup(dir, 1))?];
    for i in 0..2 {
        let valid = if record.committed { current[i] == record.payload[i] }
            else { current[i] == record.original[i] || (current[i] == record.payload[i] && saved[i].is_some()) };
        if !valid || (saved[i].is_some() && saved[i] != record.original[i]) { return Err(changed()); }
    }
    for i in (0..2).rev() {
        if saved[i].is_none() { continue; }
        if identity(&backup(dir, i))? != saved[i] || identity(&dir.join(NAMES[i]))? != current[i] {
            return Err(changed());
        }
        if !record.committed && current[i] != record.original[i] {
            // A just-launched image may still be mapped. Windows cannot
            // replace its last link, even with POSIX rename semantics.
            // Pin the new generation exactly as we pinned the old one.
            let live = dir.join(NAMES[i]);
            let displaced = dir.join(retired(NAMES[i], current[i].ok_or_else(changed)?));
            if identity(&displaced)?.is_none() {
                fs::hard_link(&live, &displaced).map_err(|e| e.to_string())?;
            }
            if identity(&displaced)? != current[i] { return Err(changed()); }
            replace(&backup(dir, i), &live)?;
            if identity(&displaced)? == current[i] { let _ = fs::remove_file(displaced); }
        } else {
            retire(dir, i)?;
        }
    }
    if snapshot(dir)? != (if record.committed { record.payload } else { record.original }) { return Err(changed()); }
    record.clear(dir)
}

pub(crate) fn install(dir: &Path, stage: &Path, sid: &str, verify: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    let mut record = Journal { intent: Intent::Update, original: snapshot(dir)?, payload: snapshot(stage)?,
        desktop: marker(sid), committed: false };
    if !matches(&record, sid) || identity(&backup(dir, 0))?.is_some() || identity(&backup(dir, 1))?.is_some() {
        return Err(changed());
    }
    record.publish(dir)?;
    let result = (|| {
        // Hard links preserve the journal's exact file IDs across rollback.
        // Acquire both before publishing either new image.
        for (i, name) in NAMES.iter().enumerate() {
            fs::hard_link(dir.join(name), backup(dir, i)).map_err(|e| e.to_string())?;
            if identity(&backup(dir, i))? != record.original[i] { return Err(changed()); }
        }
        for (i, name) in NAMES.iter().enumerate() {
            if identity(&dir.join(name))? != record.original[i] || identity(&stage.join(name))? != record.payload[i] {
                return Err(changed());
            }
            replace(&stage.join(name), &dir.join(name))?;
        }
        if snapshot(dir)? != record.payload { return Err(changed()); }
        verify()?;
        if snapshot(dir)? != record.payload { return Err(changed()); }
        record.commit(dir)
    })();
    if let Err(e) = finish(dir, &record, sid) {
        return Err(tf!("Reopen Setup to finish shell update recovery. {}", "请重新打开安装器完成独立 Shell 更新恢复。{}", e));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::windows::process::CommandExt, process::{Child, Command}};
    use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};

    struct Suspended(Child);
    impl Drop for Suspended {
        fn drop(&mut self) { let _ = self.0.kill(); let _ = self.0.wait(); }
    }

    #[test]
    fn interrupted_swap_recovers_at_each_boundary_without_replacing_foreign_files() {
        for step in 0..=6 {
            let (dir, stage) = super::super::tests::pair(&format!("live-step-{step}"), true);
            let mut record = Journal { intent: Intent::Update, original: snapshot(&dir).unwrap(),
                payload: snapshot(&stage).unwrap(), desktop: marker("owner"), committed: false };
            record.publish(&dir).unwrap();
            for (i, name) in NAMES.iter().enumerate() {
                if step > i { fs::hard_link(dir.join(name), backup(&dir, i)).unwrap(); }
            }
            for (i, name) in NAMES.iter().enumerate() {
                if step > 2 + i { replace(&stage.join(name), &dir.join(name)).unwrap(); }
            }
            if step >= 5 { record.commit(&dir).unwrap(); }
            if step == 6 { retire(&dir, 1).unwrap(); }
            let loaded = Journal::load(&dir).unwrap().unwrap();
            let before = snapshot(&dir).unwrap();
            assert!(finish(&dir, &loaded, "other").is_err());
            assert_eq!(snapshot(&dir).unwrap(), before);
            if step == 4 {
                let host = dir.join(NAMES[1]);
                let displaced = dir.join("displaced");
                fs::rename(&host, &displaced).unwrap();
                fs::write(&host, "foreign").unwrap();
                assert!(finish(&dir, &loaded, "owner").is_err());
                assert_eq!(fs::read(&host).unwrap(), b"foreign");
                assert_eq!(snapshot(&dir).unwrap()[0], before[0]);
                fs::rename(displaced, host).unwrap();
            }
            finish(&dir, &loaded, "owner").unwrap();
            assert_eq!(snapshot(&dir).unwrap(), if step >= 5 { record.payload } else { record.original });
            assert!(Journal::load(&dir).unwrap().is_none());
            for i in 0..2 { assert!(!backup(&dir, i).exists()); }
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn refresh_and_rollback_keep_the_original_mapped_program_alive() {
        for fail in [true, false] {
            let (dir, stage) = super::super::tests::pair(if fail { "live-undo" } else { "live-swap" }, true);
            let exe = dir.join(NAMES[1]);
            fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
            fs::copy(std::env::current_exe().unwrap(), stage.join(NAMES[1])).unwrap();
            let mut child = Suspended(Command::new(&exe).creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn().unwrap());
            let mut standby = None;
            let before = snapshot(&dir).unwrap();
            let after = snapshot(&stage).unwrap();
            let result = install(&dir, &stage, "test", || {
                assert_eq!(snapshot(&dir).unwrap(), after);
                assert!(Journal::load(&dir).unwrap().is_some_and(|r| !r.committed));
                // Both generations can still be mapped if the new Host
                // fails to acknowledge the final supervision check.
                standby = Some(Suspended(Command::new(&exe).creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW).spawn().unwrap()));
                if fail { Err("veto".into()) } else { Ok(()) }
            });
            assert_eq!(result, if fail { Err("veto".into()) } else { Ok(()) });
            assert_eq!(snapshot(&dir).unwrap(), if fail { before } else { after });
            assert!(child.0.try_wait().unwrap().is_none());
            assert!(standby.as_mut().unwrap().0.try_wait().unwrap().is_none());
            let pid = child.0.id();
            assert_eq!(nativebar_common::proc::exe_path(pid).as_deref(), exe.to_str());
            assert!(nativebar_common::proc::pids(NAMES[1]).contains(&pid));
            assert!(Journal::load(&dir).unwrap().is_none());
            drop(child);
            drop(standby);
            sweep(&dir);
            assert!(!dir.join(retired(NAMES[1], before[1].unwrap())).exists());
            assert!(!dir.join(retired(NAMES[1], after[1].unwrap())).exists());
            assert_eq!(fs::read(dir.join("NativeBar.exe.old")).unwrap(), b"unrelated backup");
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
