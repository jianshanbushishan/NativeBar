//! Export a snapshot of all notes, independent of the flyout's search and color filters.

use super::StickyNote;
use crate::wide;
use std::{
    collections::HashMap, ffi::OsString, fs, io::{self, Write}, os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf}, sync::atomic::{AtomicBool, AtomicU64, Ordering::{AcqRel, Relaxed, Release}},
};
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        UI::Shell::{FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST,
            FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH},
    },
    core::{HRESULT, PCWSTR},
};
use windows_sys::Win32::{
    Foundation::ERROR_CANCELLED,
    Storage::FileSystem::MoveFileW,
    UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_ICONWARNING, MB_SETFOREGROUND, MessageBoxW},
};

// A folder picker or result dialog must never hold up shutdown. Claim the
// writing interval and window destruction exclusively, without a UI wait.
static WRITING_OR_CLOSED: AtomicBool = AtomicBool::new(false);

fn try_close(gate: &AtomicBool, close: impl FnOnce() -> bool) -> bool {
    if gate.swap(true, AcqRel) { return false; }
    if close() { return true; } // a late picker result must no longer start IO
    gate.store(false, Release);
    false
}

pub(crate) fn close_if_idle(close: impl FnOnce() -> bool) -> bool {
    try_close(&WRITING_OR_CLOSED, close)
}

fn snapshot(busy: &AtomicBool, list: impl FnOnce() -> Vec<StickyNote>) -> Result<Vec<StickyNote>, &'static str> {
    if busy.swap(true, Relaxed) { return Err(t!("Export in progress", "正在导出便笺")); }
    let notes = list();
    if notes.is_empty() {
        busy.store(false, Relaxed);
        return Err(t!("No notes to export", "没有可导出的便笺"));
    }
    Ok(notes)
}

pub(crate) fn export_all() -> Result<(), &'static str> {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let notes = snapshot(&BUSY, super::list)?;
    let started = crate::shared::spawn(move || {
        export_snapshot(&notes);
        BUSY.store(false, Relaxed);
    });
    if !started {
        BUSY.store(false, Relaxed);
        return Err(t!("Could not start export", "无法启动导出"));
    }
    Ok(())
}

// The picker takes focus and dismisses the flyout, so neither dialog may depend on its HWND.
fn pick_folder() -> windows::core::Result<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM
            | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR | FOS_DONTADDTORECENT)?;
        dialog.SetTitle(PCWSTR(wide(t!("Export all notes as Markdown", "将全部便笺导出为 Markdown 文件")).as_ptr()))?;
        dialog.SetOkButtonLabel(PCWSTR(wide(t!("Export", "导出")).as_ptr()))?;
        dialog.Show(None)?;
        let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = PathBuf::from(OsString::from_wide(name.as_wide()));
        CoTaskMemFree(Some(name.0.cast()));
        Ok(path)
    }
}

fn export_snapshot(notes: &[StickyNote]) {
    let folder = unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().and_then(|()| {
            let result = pick_folder();
            CoUninitialize();
            result
        })
    };
    let (message, icon) = match folder {
        Err(e) if e.code() == HRESULT::from_win32(ERROR_CANCELLED) => return,
        Err(_) => (t!("Could not open the folder picker.", "无法打开文件夹选择窗口。").to_owned(), MB_ICONWARNING),
        Ok(dir) => {
            let total = notes.len();
            if WRITING_OR_CLOSED.swap(true, AcqRel) { return; }
            let written = nativebar_common::launch::as_user(|| write_all(&dir, notes));
            WRITING_OR_CLOSED.store(false, Release);
            let path = dir.display();
            match written {
                None => (t!("Could not access the desktop user account.", "无法使用当前桌面用户的权限。").to_owned(), MB_ICONWARNING),
                Some(written) if written == total =>
                    (tf!("Exported {written} Markdown files to\n{path}", "已导出 {written} 个 Markdown 文件到\n{path}"), MB_ICONINFORMATION),
                Some(written) => (tf!("Exported {written} of {total} notes. Check folder permissions and free space.\n{path}",
                    "已导出 {written}/{total} 条便笺。请检查文件夹权限和剩余空间。\n{path}"), MB_ICONWARNING)
            }
        }
    };
    let title = wide(t!("Export notes", "导出便笺"));
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(&message).as_ptr(), title.as_ptr(), icon | MB_SETFOREGROUND); }
}

/// Windows reserves device names even with an extension or spaces before the dot.
fn reserved(stem: &str) -> bool {
    let name = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    matches!(name.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || name.strip_prefix("COM").or_else(|| name.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
}

fn file_stem(title: &str, id: u64) -> String {
    // The store limits titles to 80 scalars, leaving ample space for the suffix and extension.
    let clean = title.replace(|c: char| c.is_control() || r#"<>:"/\|?*"#.contains(c), "_");
    let stem = clean.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if stem.is_empty() {
        tf!("Note-{id}", "便笺-{id}")
    } else if reserved(stem) {
        format!("_{stem}")
    } else {
        stem.to_owned()
    }
}

fn publish(tmp: &Path, dir: &Path, stem: &str, next: &mut usize) -> io::Result<()> {
    let path_z = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let from = path_z(tmp);
    loop {
        let n = *next;
        *next += 1;
        let name = if n == 1 { format!("{stem}.md") } else { format!("{stem} ({n}).md") };
        let path = dir.join(name);
        // Same-directory MoveFileW publishes a complete file and never
        // replaces an existing destination, even if another writer won.
        let to = path_z(&path);
        if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } != 0 { return Ok(()); }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::AlreadyExists && !path.is_dir() { return Err(error); }
    }
}

fn write_one(dir: &Path, stem: &str, next: &mut usize, write: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let (tmp, mut file) = loop {
        let tmp = dir.join(format!(".nativebar-note-{}-{}.tmp", std::process::id(), SEQ.fetch_add(1, Relaxed)));
        match fs::File::create_new(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = write(&mut file);
    drop(file);
    let result = result.and_then(|()| publish(&tmp, dir, stem, next));
    if result.is_err() { let _ = fs::remove_file(tmp); }
    result
}

/// Return the number of complete files, continuing after individual failures.
fn write_all(dir: &Path, notes: &[StickyNote]) -> usize {
    // On Windows canonicalize supplies the extended-length prefix. Unlike
    // File::create_new, raw MoveFileW otherwise fails when a title pushes
    // the destination past MAX_PATH. Keep write-only folders usable too.
    let resolved = dir.canonicalize();
    let dir = resolved.as_deref().unwrap_or(dir);
    let mut written = 0;
    let mut suffixes = HashMap::new();
    for note in notes {
        let title = note.title.trim().replace(['\r', '\n'], " ");
        let stem = file_stem(&title, note.id);
        let next = suffixes.entry(stem.clone()).or_insert(1);
        if write_one(dir, &stem, next, |file| {
            if !title.is_empty() { write!(file, "# {title}\n\n")?; }
            file.write_all(note.content.as_bytes())
        }).is_ok() {
            written += 1;
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notes::sample_note;

    #[test]
    fn a_second_export_does_not_take_another_snapshot() {
        let busy = AtomicBool::new(false);
        assert!(snapshot(&busy, Vec::new).is_err());
        assert_eq!(snapshot(&busy, || vec![sample_note("keep")]).unwrap().len(), 1);
        assert!(snapshot(&busy, || panic!("busy export cloned notes")).is_err());
    }

    #[test]
    fn close_waits_for_writes_and_a_late_picker_cannot_start_a_write() {
        let gate = AtomicBool::new(true);
        assert!(!try_close(&gate, || panic!("destroyed bar mid-write")));
        gate.store(false, Release);
        assert!(!try_close(&gate, || false));
        assert!(try_close(&gate, || true));
        assert!(gate.swap(true, AcqRel));
    }

    #[test]
    fn failed_writes_never_publish_a_partial_note_and_racing_names_are_kept() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("nativebar-export-{}-{nanos}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut next = 1;
        let result = write_one(&dir, "memo", &mut next, |file| {
            file.write_all(b"only half")?;
            assert!(!dir.join("memo.md").exists());
            Err(io::Error::other("simulated write error"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        write_one(&dir, "memo", &mut next, |file| {
            file.write_all(b"complete")?;
            fs::write(dir.join("memo.md"), "other writer")
        }).unwrap();
        assert_eq!(fs::read_to_string(dir.join("memo.md")).unwrap(), "other writer");
        assert_eq!(fs::read_to_string(dir.join("memo (2).md")).unwrap(), "complete");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn stems_are_safe_windows_components() {
        for name in ["con", "AUX.txt", "NuL .doc", "COM9", "lpt²", "PRN", "CONOUT$"] {
            assert_eq!(file_stem(name, 7), format!("_{name}"));
        }
        assert_eq!(file_stem("COM10", 7), "COM10");
        assert_eq!(file_stem(" .. /a\\b:c*?\"<>|\0. ", 7), "_a_b_c_______");
        assert_eq!(file_stem(" .. ", 7), "Note-7");
        assert_eq!(file_stem(" 设计 📝 ", 7), "设计 📝");
    }

    #[test]
    fn publishing_a_long_unicode_title_can_cross_max_path() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("nativebar-long-{}-{nanos}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let parent = root.join("a".repeat(96));
        let dir = parent.join("b".repeat(96));
        fs::create_dir_all(&dir).unwrap();
        let mut note = sample_note("正文");
        note.title = "长".repeat(80);
        let file = dir.join(format!("{}.md", note.title));
        assert!(file.as_os_str().encode_wide().count() > 260);
        assert_eq!(write_all(&dir, std::slice::from_ref(&note)), 1);
        assert_eq!(fs::read_to_string(&file).unwrap(), format!("# {}\n\n{}", note.title, note.content));
        fs::remove_file(file).unwrap();
        for folder in [dir, parent, root] { fs::remove_dir(folder).unwrap(); }
    }

    #[test]
    fn export_preserves_existing_files_and_markdown_bytes() {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("nativebar-notes-{}-{nanos}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("清单.md"), "original").unwrap();
        let mut first = sample_note("- [ ] 买菜  \r\n- [x] **Tea**");
        first.title = "清单".into();
        let mut second = first.clone();
        second.content = "~~~rs\nlet x = 1;\n~~~\n".into();
        let mut untitled = sample_note("  正文\n\n");
        untitled.title.clear();
        let notes = [first, second, untitled];
        assert_eq!(write_all(&dir, &notes), 3);
        let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
        assert_eq!(read("清单.md"), "original");
        assert_eq!(read("清单 (2).md"), format!("# 清单\n\n{}", notes[0].content));
        assert_eq!(read("清单 (3).md"), format!("# 清单\n\n{}", notes[1].content));
        assert_eq!(read("Note-999.md"), notes[2].content);
        assert_eq!(write_all(&dir.join("清单.md"), &notes), 0);
        fs::remove_dir_all(dir).unwrap();
    }
}
