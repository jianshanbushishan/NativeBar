//! File operations for the standard-user desktop. The UI passes a selection
//! snapshot, never grid indexes. Clipboard access and Shell calls run on an STA.
use std::{
    ffi::OsString, fs, io, os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Component, Path, PathBuf, Prefix}, ptr,
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering::{Acquire, AcqRel, Release}}}, time::Duration,
};
use windows::{
    Win32::{
        Foundation::{E_ABORT, HWND as Owner},
        System::{Com::{CLSCTX_INPROC_SERVER, CoCreateInstance}, Ole::{CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_MOVE}},
        UI::Shell::{
            FileOperation, FOLDERID_Desktop, FOF_NO_CONNECTED_ELEMENTS, FOF_NOERRORUI,
            FOF_RENAMEONCOLLISION, FOF_WANTNUKEWARNING, FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE,
            FOFX_PRESERVEFILEEXTENSIONS, FOFX_RECYCLEONDELETE, IFileOperation, IFileOperationProgressSink,
            IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{HRESULT, PCWSTR, Ref, Result as WinResult, implement},
};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HGLOBAL, HWND},
    Globalization::{CSTR_EQUAL, CompareStringOrdinal},
    Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW, MoveFileW},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
            IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
    },
    UI::WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO,
        MessageBoxW, WM_APP},
};
use crate::{file_browser::known_folder, shared::StaWorker, wide};

pub(super) enum Op { Copy, Cut, Paste, Drop(PathBuf), Recycle, Rename(String), NewFolder, NewText }

pub(super) const FINISHED: u32 = WM_APP + 12;
type Report = (String, Option<PathBuf>);
static RESULT: Mutex<Option<Report>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

pub(super) fn busy() -> bool { BUSY.load(Acquire) }

pub(super) fn take_result() -> Option<Report> {
    let report = RESULT.lock().unwrap().take()?;
    BUSY.store(false, Release);
    Some(report)
}

pub(super) fn submit(hwnd: HWND, op: Op, paths: Vec<PathBuf>) -> bool {
    static WORK: StaWorker<(usize, Op, Vec<PathBuf>, u32), ()> = StaWorker::new(
        Duration::from_secs(2), || (), |_, (owner, op, paths, sequence), _| {
            let hwnd = owner as HWND;
            let result = nativebar_common::launch::as_standard_user(|| execute(hwnd, op, paths, sequence))
                .unwrap_or_else(|| Err(t!("Desktop file operations require standard user rights.", "桌面文件操作仅限普通用户。").into()));
            *RESULT.lock().unwrap() = Some(result.unwrap_or_else(|message| (message, None)));
            if !super::notify_worker_result(hwnd, FINISHED) {
                RESULT.lock().unwrap().take();
                BUSY.store(false, Release);
            }
        });
    if BUSY.swap(true, AcqRel) { return false; }
    let sequence = if matches!(op, Op::Paste) { unsafe { GetClipboardSequenceNumber() } } else { 0 };
    if WORK.submit((hwnd as usize, op, paths, sequence)) { return true; }
    BUSY.store(false, Release);
    false
}

fn desktop() -> Result<PathBuf, String> {
    known_folder(&FOLDERID_Desktop).ok_or_else(|| t!("Cannot locate your Desktop folder.", "找不到个人桌面文件夹。").into())
}

fn execute(hwnd: HWND, op: Op, paths: Vec<PathBuf>, sequence: u32) -> Result<Report, String> {
    let ok = |s: &str| Ok((s.to_string(), None));
    let clipboard = || t!("Cannot access the file clipboard. Try again.", "无法访问文件剪贴板，请重试。").to_string();
    match op {
        Op::Copy | Op::Cut => {
            let cut = matches!(op, Op::Cut);
            unsafe { write_clipboard(hwnd, &paths, cut) }.ok_or_else(clipboard)?;
            ok(if cut { t!("Cut. Paste to move the selection.", "已剪切，粘贴后移动。") }
                else { t!("Copied to the clipboard.", "已复制到剪贴板。") })
        }
        Op::Paste => {
            let (paths, cut, sequence) = unsafe { read_clipboard(hwnd, sequence) }?;
            let destination = desktop()?;
            transfer(hwnd, &paths, &destination, cut)?;
            if cut { unsafe { clear_cut(hwnd, sequence); } }
            ok(t!("Pasted on your desktop.", "已粘贴到个人桌面。"))
        }
        Op::Drop(dir) => {
            let dir = if dir.as_os_str().is_empty() { desktop()? } else { dir };
            transfer(hwnd, &paths, &dir, false)?;
            ok(t!("Copied the selection.", "已复制所选项目。"))
        }
        Op::Recycle => {
            if !confirm_recycle(hwnd, &paths) { return ok(t!("Canceled.", "已取消。")); }
            recycle(hwnd, &paths)?;
            ok(t!("Moved to the Recycle Bin.", "已移入回收站。"))
        }
        Op::Rename(name) => {
            let [source] = paths.as_slice() else { return Err(t!("Select one item to rename.", "请选择一个要改名的项目。").into()) };
            let target = rename_target(source, name, source.is_file())
                .ok_or_else(|| t!("Invalid file name.", "文件名无效。").to_string())?;
            // MoveFileW fails on an existing destination. std::fs::rename can overwrite it.
            if source != &target && unsafe { MoveFileW(path_z(source).as_ptr(), path_z(&target).as_ptr()) } == 0 {
                return Err(tf!("Rename failed. {}", "改名失败。{}", io::Error::last_os_error()));
            }
            Ok((t!("Renamed.", "已改名。").into(), Some(target)))
        }
        Op::NewFolder | Op::NewText => {
            let folder = matches!(op, Op::NewFolder);
            let path = create_unique(&desktop()?, folder, |path| {
                if folder { fs::create_dir(path) } else { fs::File::create_new(path).map(drop) }
            }).map_err(|e| tf!("Could not create the item. {}", "新建失败。{}", e))?;
            Ok((t!("Created on your desktop.", "已在个人桌面新建。").into(), Some(path)))
        }
    }
}

fn create_unique(dir: &Path, folder: bool, mut create: impl FnMut(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
    let (stem, ext) = if folder { (t!("New folder", "新建文件夹"), "") }
        else { (t!("New text document", "新建文本文档"), ".txt") };
    for n in 1..=10_000 {
        let name = if n == 1 { format!("{stem}{ext}") } else { format!("{stem} ({n}){ext}") };
        let path = dir.join(name);
        match create(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn rename_target(source: &Path, mut name: String, file: bool) -> Option<PathBuf> {
    if !valid_source(source) || name.is_empty() || name.ends_with([' ', '.'])
        || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || name.chars().any(|c| c < ' ') {
        return None;
    }
    let device = name.split('.').next()?.trim_end().to_ascii_uppercase();
    if matches!(device.as_str(), "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$")
        || device.strip_prefix("COM").or_else(|| device.strip_prefix("LPT"))
            .is_some_and(|d| !d.is_empty() && "123456789¹²³".contains(d) && d.chars().count() == 1) {
        return None;
    }
    if file && source.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        && !name.to_ascii_lowercase().ends_with(".lnk") {
        name.push_str(".lnk");
    }
    (name.encode_utf16().count() <= 255).then(|| source.with_file_name(name))
}

fn path_z(path: &Path) -> Vec<u16> { path.as_os_str().encode_wide().chain([0]).collect() }

fn valid_source(path: &Path) -> bool {
    path.file_name().is_some() && valid_path(path)
}

fn valid_path(path: &Path) -> bool {
    // The Shell can silently strip trailing dots/spaces or interpret an ADS
    // name as the containing file. Never move or recycle a different item.
    path.is_absolute()
        && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(),
            Prefix::Disk(_) | Prefix::UNC(..) | Prefix::VerbatimDisk(_) | Prefix::VerbatimUNC(..)))
        && !matches!(path.as_os_str().as_encoded_bytes().last().copied(), Some(b'.' | b' '))
        && !path.as_os_str().as_encoded_bytes().contains(&0)
        && path.components().all(|c| match c {
            Component::Normal(name) => {
                let bytes = name.as_encoded_bytes();
                !matches!(bytes.last().copied(), Some(b'.' | b' '))
                    && !bytes.iter().any(|&b| matches!(b, b':' | b'*' | b'?' | b'"' | b'<' | b'>' | b'|'))
            }
            Component::ParentDir | Component::CurDir => false,
            _ => true,
        })
}

const HEADER: usize = 20; // DROPFILES, identical on 32-bit and 64-bit Windows
const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_FILES: usize = 4096;
const FORMAT: u32 = CF_HDROP.0 as u32;

pub(super) fn hdrop(paths: &[PathBuf]) -> Option<Vec<u8>> {
    if paths.is_empty() || paths.len() > MAX_FILES { return None; }
    let mut bytes = vec![0; HEADER];
    bytes[..4].copy_from_slice(&(HEADER as u32).to_le_bytes());
    bytes[16] = 1; // fWide
    for path in paths {
        if !valid_source(path) { return None; }
        let name = path_z(path);
        if name.len() > 32768 || bytes.len() + name.len() * 2 + 2 > MAX_BYTES { return None; }
        bytes.extend(name.into_iter().flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    Some(bytes)
}

pub(super) fn parse_hdrop(bytes: &[u8]) -> Option<Vec<PathBuf>> {
    if !(HEADER..=MAX_BYTES).contains(&bytes.len()) || bytes[16..20] == [0; 4] { return None; }
    let offset = u32::from_le_bytes(bytes[..4].try_into().ok()?) as usize;
    if offset < HEADER || !offset.is_multiple_of(2) { return None; }
    let mut paths = Vec::new();
    let mut name = Vec::new();
    for word in bytes.get(offset..)?.chunks_exact(2) {
        let c = u16::from_le_bytes([word[0], word[1]]);
        if c != 0 {
            if name.len() >= 32767 { return None; }
            name.push(c);
        } else if name.is_empty() {
            return (!paths.is_empty()).then_some(paths);
        } else {
            let path = PathBuf::from(OsString::from_wide(&name));
            if paths.len() >= MAX_FILES || !valid_source(&path) { return None; }
            paths.push(path);
            name.clear();
        }
    }
    None // truncated or missing the second terminator
}

struct Clipboard;

impl Clipboard {
    unsafe fn open(hwnd: HWND) -> Option<Self> {
        for _ in 0..5 {
            if OpenClipboard(hwnd) != 0 { return Some(Self); }
            std::thread::sleep(Duration::from_millis(15));
        }
        None
    }

    unsafe fn bytes(&self, format: u32, limit: usize) -> Option<Vec<u8>> {
        let block = GetClipboardData(format);
        if block.is_null() { return None; }
        let len = GlobalSize(block);
        if len == 0 || len > limit { return None; }
        let src = GlobalLock(block);
        if src.is_null() { return None; }
        let out = std::slice::from_raw_parts(src.cast::<u8>(), len).to_vec();
        GlobalUnlock(block);
        Some(out)
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) { unsafe { CloseClipboard(); } }
}

struct Block(HGLOBAL);

impl Block {
    unsafe fn new(bytes: &[u8]) -> Option<Self> {
        let block = Self(GlobalAlloc(GMEM_MOVEABLE, bytes.len()));
        if block.0.is_null() { return None; }
        let dst = GlobalLock(block.0);
        if dst.is_null() { return None; }
        ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast::<u8>(), bytes.len());
        GlobalUnlock(block.0);
        Some(block)
    }

    unsafe fn publish(mut self, format: u32) -> Option<()> {
        if SetClipboardData(format, self.0).is_null() { return None; }
        self.0 = ptr::null_mut(); // clipboard owns the block
        Some(())
    }
}

impl Drop for Block {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { GlobalFree(self.0); } } }
}

unsafe fn preferred_effect() -> Option<u32> {
    let format = RegisterClipboardFormatW(windows_sys::core::w!("Preferred DropEffect"));
    (format != 0).then_some(format)
}

unsafe fn write_clipboard(hwnd: HWND, paths: &[PathBuf], cut: bool) -> Option<()> {
    let format = preferred_effect()?;
    let effect = if cut { DROPEFFECT_MOVE } else { DROPEFFECT_COPY };
    let data = Block::new(&hdrop(paths)?)?;
    let preferred = Block::new(&effect.0.to_le_bytes())?;
    let _clip = Clipboard::open(hwnd)?;
    if EmptyClipboard() == 0 { return None; }
    data.publish(FORMAT)?;
    if preferred.publish(format).is_none() {
        EmptyClipboard();
        return None;
    }
    Some(())
}

unsafe fn read_clipboard(hwnd: HWND, expected: u32) -> Result<(Vec<PathBuf>, bool, u32), String> {
    let failed = || t!("Cannot read the file clipboard.", "无法读取文件剪贴板。").to_string();
    let format = preferred_effect().ok_or_else(failed)?;
    let clip = Clipboard::open(hwnd).ok_or_else(failed)?;
    if !same_clipboard(expected, GetClipboardSequenceNumber()) {
        return Err(t!("Clipboard changed. Paste again.", "剪贴板已变化，请重新粘贴。").into());
    }
    let files = clip.bytes(FORMAT, MAX_BYTES).and_then(|b| parse_hdrop(&b))
        .ok_or_else(|| t!("No supported files to paste.", "没有可粘贴的文件。").to_string())?;
    let cut = if IsClipboardFormatAvailable(format) != 0 {
        let data = clip.bytes(format, 256).ok_or_else(failed)?;
        let effect = u32::from_le_bytes(data.get(..4).ok_or_else(failed)?.try_into().unwrap());
        move_requested(effect)
    } else { false };
    Ok((files, cut, GetClipboardSequenceNumber()))
}

fn move_requested(effect: u32) -> bool { effect == DROPEFFECT_MOVE.0 }

fn same_clipboard(expected: u32, now: u32) -> bool { expected != 0 && expected == now }

unsafe fn clear_cut(hwnd: HWND, sequence: u32) {
    // A long transfer may finish after another app replaced the clipboard.
    if let Some(_clip) = Clipboard::open(hwnd) && same_clipboard(sequence, GetClipboardSequenceNumber()) {
        EmptyClipboard();
    }
}

unsafe fn item(path: &Path) -> WinResult<IShellItem> {
    SHCreateItemFromParsingName(PCWSTR(path_z(path).as_ptr()), None)
}

unsafe fn operation(hwnd: HWND, delete: bool) -> WinResult<IFileOperation> {
    let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
    op.SetOwnerWindow(Owner(hwnd))?;
    let flags = FOF_NO_CONNECTED_ELEMENTS | FOF_NOERRORUI | FOFX_EARLYFAILURE | FOFX_ADDUNDORECORD;
    op.SetOperationFlags(flags | if delete {
        FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING
    } else {
        FOF_RENAMEONCOLLISION | FOFX_PRESERVEFILEEXTENSIONS
    })?;
    Ok(op)
}

unsafe fn perform(op: &IFileOperation) -> WinResult<()> {
    op.PerformOperations()?;
    if op.GetAnyOperationsAborted()?.as_bool() { return Err(E_ABORT.into()); }
    Ok(())
}

fn within(dir: &Path, source: &Path) -> bool {
    // Compare whole components once, including non-ASCII case variants.
    // Keep the original UTF-16 for names that cannot round-trip via String.
    let mut dest = dir.components();
    source.components().all(|part| {
        let Some(other) = dest.next() else { return false; };
        let (a, b) = (part.as_os_str(), other.as_os_str());
        if a.eq_ignore_ascii_case(b) { return true; }
        if a.as_encoded_bytes().is_ascii() && b.as_encoded_bytes().is_ascii() { return false; }
        let a: Vec<_> = a.encode_wide().collect();
        let b: Vec<_> = b.encode_wide().collect();
        unsafe { CompareStringOrdinal(a.as_ptr(), a.len() as i32, b.as_ptr(), b.len() as i32, 1) == CSTR_EQUAL }
    })
}

// Resolve junctions on the file STA before queuing *any* moves. Preserve
// the original paths for IFileOperation, including the links themselves.
fn transfer_batch<'a>(paths: &'a [PathBuf], dir: &Path, cut: bool,
    mut resolve: impl FnMut(&Path) -> Option<PathBuf>, is_dir: impl Fn(&Path) -> bool) -> Option<Vec<&'a PathBuf>> {
    if paths.is_empty() || paths.len() > MAX_FILES || !valid_path(dir) || !is_dir(dir) { return None; }
    let dest = resolve(dir)?;
    let mut batch = Vec::with_capacity(paths.len());
    let mut parents = std::collections::HashMap::new();
    for path in paths {
        if !valid_source(path) || within(dir, path) || (is_dir(path) && within(&dest, &resolve(path)?)) { return None; }
        if cut {
            let parent = path.parent()?;
            let same = parents.entry(parent).or_insert_with(|| resolve(parent).map(|p| p == dest));
            if (*same)? { continue; }
        }
        batch.push(path);
    }
    Some(batch)
}

fn transfer(hwnd: HWND, paths: &[PathBuf], dir: &Path, cut: bool) -> Result<(), String> {
    let batch = transfer_batch(paths, dir, cut, |p| p.canonicalize().ok(), Path::is_dir)
        .ok_or_else(|| t!("Invalid source or destination folder.", "源项目或目标文件夹无效。").to_string())?;
    if batch.is_empty() { return Ok(()); }
    let run = || unsafe {
        let dest = item(dir)?;
        let op = operation(hwnd, false)?;
        for path in &batch {
            let src = item(path)?;
            if cut {
                op.MoveItem(&src, &dest, PCWSTR::null(), None)?;
            } else {
                op.CopyItem(&src, &dest, PCWSTR::null(), None)?;
            }
        }
        perform(&op)
    };
    run().map_err(|e| tf!("Transfer incomplete. {}", "传输未完成。{}", e))?;
    // A skipped source is not a completed cut. Preserve the clipboard if we
    // cannot verify the move, even when the batch itself returned success.
    if cut && batch.iter().any(|p| !fs::symlink_metadata(p).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)) {
        return Err(t!("Check the moved files. Clipboard retained.", "请检查移动结果，已保留剪贴板。").into());
    }
    Ok(())
}

fn confirm_recycle(hwnd: HWND, paths: &[PathBuf]) -> bool {
    let message = match paths {
        [] => return false,
        [path] => tf!("Move this item to the Recycle Bin?\n{}", "将此项目移入回收站？\n{}", path.display()),
        _ => tf!("Move {} selected items to the Recycle Bin?", "将所选的 {} 个项目移入回收站？", paths.len()),
    };
    unsafe {
        MessageBoxW(hwnd, wide(&message).as_ptr(), wide(t!("Recycle Bin", "回收站")).as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION | MB_SETFOREGROUND) == IDYES
    }
}

fn fixed_volume(path: &Path) -> bool {
    const DRIVE_FIXED: u32 = 3;
    let mut root = [0u16; 1024];
    unsafe {
        GetVolumePathNameW(path_z(path).as_ptr(), root.as_mut_ptr(), root.len() as u32) != 0
            && GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED
    }
}

fn recycle(hwnd: HWND, paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() || paths.iter().any(|p| !valid_source(p) || !fixed_volume(p)) {
        return Err(t!("Recycle Bin unavailable for this location.", "此位置无法使用回收站。").into());
    }
    let run = || unsafe {
        let op = operation(hwnd, true)?;
        let completed = Arc::new(AtomicUsize::new(0));
        let guard: IFileOperationProgressSink = RecycleOnly { completed: completed.clone() }.into();
        for path in paths { op.DeleteItem(&item(path)?, &guard)?; }
        perform(&op)?;
        if completed.load(Acquire) != paths.len() { return Err(E_ABORT.into()); }
        Ok(())
    };
    run().map_err(|e: windows::core::Error| tf!("Recycling was not completed. {}", "未能全部移入回收站。{}", e))
}

// Windows can propose a direct delete even with FOFX_RECYCLEONDELETE. Veto
// that operation in PreDeleteItem, including on retries. Never retry by unlinking.
fn require_recycle(flags: u32) -> WinResult<()> {
    if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 { Ok(()) } else { Err(E_ABORT.into()) }
}

#[implement(IFileOperationProgressSink)]
struct RecycleOnly {
    completed: Arc<AtomicUsize>,
}

impl IFileOperationProgressSink_Impl for RecycleOnly_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> WinResult<()> { require_recycle(flags) }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, hr: HRESULT, recycled: Ref<IShellItem>) -> WinResult<()> {
        hr.ok()?;
        // Only the item returned by the Recycle Bin confirms the destination.
        if recycled.is_null() { return Err(E_ABORT.into()); }
        self.completed.fetch_add(1, Release);
        Ok(())
    }
    fn StartOperations(&self) -> WinResult<()> { Ok(()) }
    fn FinishOperations(&self, hr: HRESULT) -> WinResult<()> { hr.ok() }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, _: Ref<IShellItem>) -> WinResult<()> { hr.ok() }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> { Ok(()) }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, _: Ref<IShellItem>) -> WinResult<()> { hr.ok() }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> { Ok(()) }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, hr: HRESULT, _: Ref<IShellItem>) -> WinResult<()> { hr.ok() }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> WinResult<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, hr: HRESULT, _: Ref<IShellItem>) -> WinResult<()> { hr.ok() }
    fn UpdateProgress(&self, _: u32, _: u32) -> WinResult<()> { Ok(()) }
    fn ResetTimer(&self) -> WinResult<()> { Ok(()) }
    fn PauseTimer(&self) -> WinResult<()> { Ok(()) }
    fn ResumeTimer(&self) -> WinResult<()> { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_dropfiles_round_trips_two_desktops_and_non_unicode_names() {
        let raw = OsString::from_wide(&[0x41, 0xd801, 0x42]);
        let paths = [PathBuf::from(r"C:\Users\Public\Desktop\文档.lnk"),
            PathBuf::from(r"D:\OneDrive\Desktop\文档.lnk"), Path::new(r"\\server\share").join(raw)];
        let data = hdrop(&paths).unwrap();
        assert_eq!(&data[..4], &[20, 0, 0, 0]);
        assert_eq!(&data[16..20], &[1, 0, 0, 0]);
        assert_eq!(&data[data.len() - 4..], &[0; 4]);
        assert_eq!(parse_hdrop(&data).unwrap(), paths);
    }

    #[test]
    fn malformed_or_partial_hdrop_cannot_trigger_partial_moves() {
        for path in [r"D:\", "relative", r"C:\a\..\b", r"\\.\PhysicalDrive0", "C:\\a\0b",
            r"C:\Desktop\foo.", r"C:\Desktop\foo ", r"C:\Desktop.\foo", r"C:\Desktop\doc:stream"] {
            assert!(hdrop(&[PathBuf::from(path)]).is_none());
        }
        let data = hdrop(&[PathBuf::from(r"D:\one"), PathBuf::from(r"D:\two")]).unwrap();
        for i in 0..data.len() { assert!(parse_hdrop(&data[..i]).is_none()); }
        for offset in [0u32, 19, 21, u32::MAX] {
            let mut bad = data.clone();
            bad[..4].copy_from_slice(&offset.to_le_bytes());
            assert!(parse_hdrop(&bad).is_none());
        }
        let mut narrow = data;
        narrow[16] = 0;
        assert!(parse_hdrop(&narrow).is_none());
    }

    #[test]
    fn descendant_check_handles_mixed_separators_and_unicode_case() {
        let source = Path::new(r"C:\Desktop\Äpfel");
        assert!(within(Path::new("c:/desktop/äpfel/child"), source));
        assert!(within(Path::new(r"C:\Desktop\ÄPFEL"), source));
        assert!(!within(Path::new(r"C:\Desktop\äpfel2"), source));
        assert!(!within(Path::new(r"C:\Desktop"), source));
    }

    #[test]
    fn transfer_checks_resolved_directories_before_moving_any_files() {
        let dir = Path::new(r"C:\Desktop");
        let source = PathBuf::from(r"C:\Desktop\Work");
        let alias = Path::new(r"D:\Alias");
        let paths = [PathBuf::from(r"D:\Alias\notes.txt"), source];
        let resolve = |p: &Path| Some(if p == alias { dir.into() } else { p.to_owned() });
        let folder = |p: &Path| p.extension().is_none();
        assert_eq!(transfer_batch(&paths, dir, true, resolve, folder), Some(vec![]));
        assert_eq!(transfer_batch(&paths, dir, false, resolve, folder).unwrap().len(), 2);
        for dest in [r"C:\desktop\work", r"C:\Desktop\WORK\Nested", r"D:\Alias\Work\Nested"] {
            let dest = Path::new(dest);
            let resolve = |p: &Path| Some(p.strip_prefix(alias).map_or_else(|_| p.to_owned(), |rest| dir.join(rest)));
            assert!(transfer_batch(&paths, dest, false, resolve, folder).is_none());
        }
        assert!(transfer_batch(&paths, Path::new(r"C:\Desktop\Work2"), false, resolve, folder).is_some());
        assert!(transfer_batch(&paths, dir, true, |_| None, folder).is_none());
    }

    #[test]
    fn rename_stays_in_its_original_directory_and_preserves_shortcuts() {
        let link = Path::new(r"C:\Users\Public\Desktop\工具.LNK");
        for bad in ["", ".", "..", "foo.", "foo ", r"..\x", "a/b", "x:y", "LPT1.txt", "con", "COM²", "file\0name"] {
            assert!(rename_target(link, bad.into(), true).is_none(), "{bad}");
        }
        assert_eq!(rename_target(link, "新工具".into(), true).unwrap(), link.with_file_name("新工具.lnk"));
        assert_eq!(rename_target(link, "新工具.LNK".into(), true).unwrap(), link.with_file_name("新工具.LNK"));
        assert_eq!(rename_target(link, "Files".into(), false).unwrap(), link.with_file_name("Files"));
        assert!(rename_target(link, "x".repeat(252), true).is_none());
    }

    #[test]
    fn only_name_collisions_retry_and_extension_stays_last() {
        let dir = Path::new(r"C:\Desktop");
        let mut attempts = 0;
        let result = create_unique(dir, false, |_| {
            attempts += 1;
            if attempts < 3 { Err(io::ErrorKind::AlreadyExists.into()) } else { Ok(()) }
        }).unwrap();
        assert_eq!(result, dir.join("New text document (3).txt"));
        let denied = create_unique(dir, true, |_| {
            attempts += 1;
            Err(io::ErrorKind::PermissionDenied.into())
        });
        assert_eq!(denied.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(attempts, 4);
    }

    #[test]
    fn only_explicit_cut_moves_files_and_only_the_same_clipboard_can_be_consumed() {
        assert!(move_requested(DROPEFFECT_MOVE.0));
        for effect in [0, DROPEFFECT_COPY.0, DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0, u32::MAX] {
            assert!(!move_requested(effect));
        }
        assert!(same_clipboard(72, 72));
        assert!(!same_clipboard(72, 73));
        assert!(!same_clipboard(0, 0));
    }

    #[test]
    fn never_accept_a_direct_delete_or_retry_without_recycling() {
        let recycle = TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32;
        assert!(require_recycle(recycle | 1).is_ok());
        assert!(require_recycle(0).is_err());
        assert!(require_recycle(!recycle).is_err());
    }
}
