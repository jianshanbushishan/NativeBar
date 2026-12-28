//! Native Win32 color picker and file open/save dialogs used by WinRust Studio and app menus.

use super::*;

/// Opens the Windows color dialog initialized to `now`; returns `None` if cancelled.
pub(crate) unsafe fn ask_color(owner: HWND, now: u32) -> Option<u32> {
    use windows_sys::Win32::UI::Controls::Dialogs::{CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
    static CUST: std::sync::Mutex<[u32; 16]> = std::sync::Mutex::new([0xFFFFFF; 16]);
    let mut cust = *CUST.lock().unwrap();
    let mut cc: CHOOSECOLORW = zeroed();
    cc.lStructSize = size_of::<CHOOSECOLORW>() as u32;
    cc.hwndOwner = owner;
    cc.rgbResult = now;
    cc.lpCustColors = cust.as_mut_ptr();
    cc.Flags = CC_RGBINIT | CC_FULLOPEN;
    let ok = ChooseColorW(&mut cc) != 0;
    *CUST.lock().unwrap() = cust;
    ok.then_some(cc.rgbResult)
}

/// Opens a native Win32 Open/Save file dialog; returns `None` if cancelled.
pub(crate) unsafe fn pick_file(
    owner: HWND,
    save: bool,
    filter_text: &str,
    extension: &str,
    default: &str,
) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
        OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
    };
    let mut buf = [0u16; 260];
    let name = wide(if save { default } else { "" });
    let copy_len = name.len().min(buf.len() - 1);
    buf[..copy_len].copy_from_slice(&name[..copy_len]);
    let filter = wide(filter_text);
    let defext = wide(extension);
    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = buf.as_mut_ptr();
    ofn.nMaxFile = buf.len() as u32;
    if save {
        ofn.lpstrDefExt = defext.as_ptr();
        ofn.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR;
    } else {
        ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    }
    let ok = if save { GetSaveFileNameW(&mut ofn) } else { GetOpenFileNameW(&mut ofn) };
    (ok != 0).then(|| {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(0);
        String::from_utf16_lossy(&buf[..end])
    })
}
