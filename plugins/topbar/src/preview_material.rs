//! Cached offscreen paint buffer for the hover preview popup. A normal DWM window, rather than a
//! layered window, keeps native thumbnails composited above its own paint.
use super::*;

struct Buffer {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}

impl Buffer {
    unsafe fn new(dc: HDC, w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 { return None; }
        let bmp = CreateCompatibleBitmap(dc, w, h);
        if bmp.is_null() { return None; }
        let memory = CreateCompatibleDC(dc);
        if memory.is_null() {
            DeleteObject(bmp);
            return None;
        }
        let old = SelectObject(memory, bmp);
        Some(Self { dc: memory, bmp, old })
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

struct CachedBuffers {
    color: Buffer,
    w: i32,
    h: i32,
}

thread_local! {
    static FRAME_CACHE: RefCell<HashMap<usize, CachedBuffers>> = RefCell::new(HashMap::new());
}

/// Drops cached offscreen buffers for `host` when the popup hides.
pub(super) fn release(host: HWND) {
    if !host.is_null() {
        FRAME_CACHE.with_borrow_mut(|cache| { cache.remove(&(host as usize)); });
    }
}

pub(super) struct Frame {
    host: usize,
    buffers: Option<CachedBuffers>,
    paint: RECT,
}

impl Frame {
    pub(super) unsafe fn new(host: HWND, dc: HDC, bounds: RECT, rc_paint: RECT) -> Option<Self> {
        let (w, h) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
        if w <= 0 || h <= 0 { return None; }
        let full = RECT { left: 0, top: 0, right: w, bottom: h };
        let paint = thumbs::clamp_paint_rect(rc_paint, full)?;
        let cached = if host.is_null() { None } else { FRAME_CACHE.with_borrow_mut(|c| c.remove(&(host as usize))) };
        let color = match cached {
            Some(c) if c.w == w && c.h == h => c.color,
            _ => Buffer::new(dc, w, h)?,
        };
        SelectClipRgn(color.dc, null_mut());
        IntersectClipRect(color.dc, paint.left, paint.top, paint.right, paint.bottom);
        PatBlt(color.dc, paint.left, paint.top, paint.right - paint.left, paint.bottom - paint.top, BLACKNESS);
        Some(Self {
            host: host as usize,
            buffers: Some(CachedBuffers { color, w, h }),
            paint,
        })
    }

    pub(super) fn dc(&self) -> HDC { self.buffers.as_ref().unwrap().color.dc }

    pub(super) fn paint(&self) -> RECT { self.paint }

    pub(super) unsafe fn present(&self, dc: HDC) {
        let buf = self.buffers.as_ref().unwrap();
        let p = self.paint;
        BitBlt(dc, p.left, p.top, p.right - p.left, p.bottom - p.top, buf.color.dc, p.left, p.top, SRCCOPY);
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        if let Some(buf) = self.buffers.take() {
            unsafe { SelectClipRgn(buf.color.dc, null_mut()); }
            if self.host != 0 {
                FRAME_CACHE.with_borrow_mut(|cache| { cache.insert(self.host, buf); });
            }
        }
    }
}
