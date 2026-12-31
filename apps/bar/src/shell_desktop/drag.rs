//! OLE transfers only the immutable file list. The destination performs a copy
//! on the file STA. Internal drops update the grid without moving files.
use super::{Desktop, Op, files};
use std::{cell::{Cell, RefCell}, path::PathBuf, ptr::{self, null_mut}, rc::{Rc, Weak}};
use windows::{
    Win32::{
        Foundation::{HGLOBAL, HWND, POINTL},
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL},
            Ole::{CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
                OleInitialize, OleUninitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop},
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::Shell::{SHCreateDataObject, SHDoDragDrop},
    },
    core::{Ref, implement},
};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND as Window, POINT},
    Graphics::Gdi::ScreenToClient,
    System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
};

pub(super) struct Registration;
impl Registration {
    pub unsafe fn new(hwnd: Window, state: &Rc<RefCell<Desktop>>) -> Option<Self> {
        OleInitialize(None).ok()?;
        let window = HWND(hwnd);
        let target: IDropTarget = Target { window, state: Rc::downgrade(state), files: Cell::new(false) }.into();
        if RegisterDragDrop(window, &target).is_err() {
            drop(target);
            OleUninitialize();
            return None;
        }
        Some(Self)
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        unsafe { OleUninitialize(); }
    }
}

pub(super) unsafe fn revoke(hwnd: Window) {
    let _ = RevokeDragDrop(HWND(hwnd));
}

fn format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

unsafe fn object(paths: &[PathBuf]) -> Option<IDataObject> {
    let bytes = files::hdrop(paths)?;
    let data: IDataObject = SHCreateDataObject(None, None, None).ok()?;
    let raw = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
    if raw.is_null() { return None; }
    let out = GlobalLock(raw);
    if out.is_null() { GlobalFree(raw); return None; }
    ptr::copy_nonoverlapping(bytes.as_ptr(), out.cast(), bytes.len());
    GlobalUnlock(raw);
    let medium = STGMEDIUM { tymed: format().tymed, u: STGMEDIUM_0 { hGlobal: HGLOBAL(raw) }, ..Default::default() };
    if data.SetData(&format(), &medium, true).is_err() { GlobalFree(raw); return None; }
    Some(data)
}

unsafe fn paths(data: &IDataObject) -> Option<Vec<PathBuf>> {
    let mut medium = data.GetData(&format()).ok()?;
    let mut paths = None;
    if medium.tymed == format().tymed {
        let raw = medium.u.hGlobal.0;
        let n = GlobalSize(raw);
        if (22..=8 * 1024 * 1024).contains(&n) {
            let data = GlobalLock(raw);
            if !data.is_null() {
                paths = files::parse_hdrop(std::slice::from_raw_parts(data.cast(), n));
                GlobalUnlock(raw);
            }
        }
    }
    ReleaseStgMedium(&mut medium);
    paths
}

pub(super) unsafe fn begin(hwnd: Window, paths: &[PathBuf]) {
    if let Some(data) = object(paths) {
        let _ = SHDoDragDrop(Some(HWND(hwnd)), &data, None, DROPEFFECT_COPY);
    }
}

#[implement(IDropTarget)]
struct Target { window: HWND, state: Weak<RefCell<Desktop>>, files: Cell<bool> }

impl Target {
    unsafe fn update(&self, pt: Option<&POINTL>, drop: Option<Vec<PathBuf>>) -> bool {
        let hwnd = self.window.0;
        let Some(state) = self.state.upgrade() else { return false };
        let Ok(mut d) = state.try_borrow_mut() else { return false };
        let at = pt.and_then(|p| {
            let mut point = POINT { x: p.x, y: p.y };
            ScreenToClient(hwnd, &mut point);
            d.hit(point)
        });
        d.set_drop(hwnd, at);
        if pt.is_none() || d.closing || !self.files.get() { return false; }
        if let Some(from) = d.drag {
            if d.layout.prefs.auto { return false; }
            let Some(to) = at else { return false };
            return drop.is_none_or(|paths| paths == d.paths() && d.reposition(hwnd, from, to));
        }
        if files::busy() { return false; }
        let target = at.and_then(|i| d.entry(i));
        if target.is_some_and(|e| !e.folder || e.system) { return false; }
        let Some(paths) = drop else { return true };
        let dir = target.map_or_else(PathBuf::new, |e| e.file());
        files::submit(hwnd, Op::Drop(dir), paths)
    }

    unsafe fn offer(&self, pt: &POINTL, e: *mut DROPEFFECT) {
        if let Some(e) = e.as_mut() {
            *e = if e.0 & DROPEFFECT_COPY.0 != 0 && self.update(Some(pt), None) { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, o: Ref<'_, IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.files.set(o.ok().is_ok_and(|o| unsafe { o.QueryGetData(&format()).is_ok() }));
        unsafe { self.offer(pt, e); }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe { self.offer(pt, e); }
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        self.files.set(false);
        unsafe { self.update(None, None); }
        Ok(())
    }
    fn Drop(&self, o: Ref<'_, IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe {
            if let Some(e) = e.as_mut() {
                let ok = e.0 & DROPEFFECT_COPY.0 != 0 && o.ok().ok().and_then(|o| paths(o))
                    .is_some_and(|paths| self.update(Some(pt), Some(paths)));
                *e = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
        }
        self.DragLeave()
    }
}

#[test]
fn shell_drag_roundtrips_multiple_paths_without_file_io() {
    let batch = [PathBuf::from(r"C:\a b\报告.txt"), PathBuf::from(r"D:\Public\readme.lnk")];
    unsafe {
        OleInitialize(None).unwrap();
        let output = object(&batch).and_then(|o| paths(&o));
        OleUninitialize();
        assert_eq!(output.as_deref(), Some(batch.as_slice()));
    }
}
