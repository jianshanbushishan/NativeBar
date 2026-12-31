//! Tooltip and volume/brightness OSD window procedure.

use super::*;
use super::vol_osd::paint_vol_osd;

pub(crate) unsafe extern "system" fn tip_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if TIP_OSD.get().is_some() {
        match msg {
            WM_NCHITTEST => return HTTRANSPARENT as LRESULT,
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
            WM_ERASEBKGND => return 1,
            _ => {}
        }
    }
    if msg == WM_ERASEBKGND {
        return 1; // the paint below covers every pixel
    }
    if msg != WM_PAINT {
        return DefWindowProcW(hwnd, msg, wp, lp);
    }
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(hwnd, &mut ps);
    let mut r: RECT = zeroed();
    GetClientRect(hwnd, &mut r);
    if let Some(kind) = TIP_OSD.get() {
        paint_vol_osd(hwnd, wdc, r, kind);
        EndPaint(hwnd, &ps);
        return 0;
    }
    let bmp = CreateCompatibleBitmap(wdc, r.right, r.bottom);
    let mdc = CreateCompatibleDC(wdc);
    let old = SelectObject(mdc, bmp);
    fill(mdc, r, pal().line, sc(8));
    fill(mdc, RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 }, pal().bg, sc(8));
    let f = tip_font();
    let of = SelectObject(mdc, f);
    SetBkMode(mdc, TRANSPARENT as i32);
    let tr = RECT { left: sc(8), top: sc(5), right: r.right - sc(8), bottom: r.bottom - sc(5) };
    TIP.with_borrow(|s| nativebar_common::dwrite::draw_text(mdc, s, tr, pal().text, DT_LEFT | DT_NOPREFIX | DT_WORDBREAK));
    SelectObject(mdc, of);
    DeleteObject(f);
    BitBlt(wdc, 0, 0, r.right, r.bottom, mdc, 0, 0, SRCCOPY);
    SelectObject(mdc, old);
    DeleteObject(bmp);
    DeleteDC(mdc);
    EndPaint(hwnd, &ps);
    0
}

