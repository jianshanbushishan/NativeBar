//! Software Direct2D + DirectWrite vector canvas over Win32 `HDC` bitmaps.
//!
//! Uses `D2D1_RENDER_TARGET_TYPE_SOFTWARE` so anti-aliased rounded cards, switches, pills, and focus
//! rings render directly into offscreen or double-buffered GDI bitmaps without allocating a 50 MB
//! 3D GPU context. Thread-local Direct2D COM objects use the `Kept` leak-on-thread-exit guard to
//! prevent display-driver loader-lock deadlocks.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::null_mut;

use windows::Win32::Foundation::RECT as WRECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC as WHDC;
use windows_sys::Win32::Graphics::Gdi::{
    CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteObject, FillRect, GetStockObject, HDC, HFONT,
    HGDIOBJ, IntersectClipRect, NULL_BRUSH, NULL_PEN, PS_SOLID, RestoreDC, RoundRect, SaveDC, SelectObject,
    SetBkMode, TRANSPARENT,
};

use nativebar_common::dwrite;
use nativebar_common::style;

use crate::layout::RectI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct FontKey {
    face: String,
    px: i32,
    weight: i32,
}

mod batch;
use batch::LayoutCache;

struct VectorEngine {
    layouts: LayoutCache,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
}

impl VectorEngine {
    unsafe fn new() -> Option<Self> {
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt = unsafe { factory.CreateDCRenderTarget(&props) }.ok()?;
        unsafe { rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        let brush = unsafe {
            rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)
        }
        .ok()?;
        Some(Self { rt, brush, layouts: LayoutCache::default() })
    }
}

/// Thread-local Direct2D state intentionally forgotten on thread exit to avoid loader-lock deadlocks.
struct KeptD2d(Option<VectorEngine>);

impl Drop for KeptD2d {
    fn drop(&mut self) {
        std::mem::forget(self.0.take());
    }
}

struct FontCache {
    map: HashMap<FontKey, isize>,
}

impl FontCache {
    fn new() -> Self {
        Self { map: HashMap::new() }
    }

    fn get(&mut self, face: &str, px: i32, weight: i32) -> HFONT {
        let px = px.max(8);
        let key = FontKey { face: face.to_string(), px, weight };
        if let Some(&raw) = self.map.get(&key) {
            return raw as HFONT;
        }
        if self.map.len() >= 64 {
            for (_, raw) in self.map.drain() {
                unsafe { DeleteObject(raw as HGDIOBJ) };
            }
        }
        let wide: Vec<u16> = face.encode_utf16().chain([0]).collect();
        let hf = unsafe {
            CreateFontW(
                -px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                u32::from(DEFAULT_CHARSET),
                0,
                u32::from(CLIP_DEFAULT_PRECIS),
                u32::from(CLEARTYPE_QUALITY),
                u32::from(DEFAULT_PITCH),
                wide.as_ptr(),
            )
        };
        if !hf.is_null() {
            self.map.insert(key, hf as isize);
        }
        hf
    }
}

impl Drop for FontCache {
    fn drop(&mut self) {
        for (_, raw) in self.map.drain() {
            unsafe { DeleteObject(raw as HGDIOBJ) };
        }
    }
}

thread_local! {
    static VEC_ENGINE: RefCell<KeptD2d> = const { RefCell::new(KeptD2d(None)) };
    static FONTS: RefCell<FontCache> = RefCell::new(FontCache::new());
}

fn d2d_color(c: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: (c & 0xFF) as f32 / 255.0,
        g: ((c >> 8) & 0xFF) as f32 / 255.0,
        b: ((c >> 16) & 0xFF) as f32 / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

/// Immediate-mode Direct2D/DirectWrite painter bound to a target `HDC` and explicit clip viewport.
pub struct D2dCanvas {
    dc: HDC,
    bounds: RectI,
    viewport: RectI,
    clip: RectI,
    batch: Option<VectorEngine>,
    batch_error: bool,
    faces: Option<(&'static str, &'static str)>,
}

impl D2dCanvas {
    /// Wraps a valid Win32 `HDC` covering `bounds`.
    ///
    /// # Safety
    /// `dc` must remain valid for the lifetime of `D2dCanvas`.
    pub unsafe fn new(dc: HDC, bounds: RectI) -> Self {
        unsafe { SetBkMode(dc, TRANSPARENT as i32) };
        Self { dc, bounds, viewport: bounds, clip: bounds, batch: None, batch_error: false, faces: None }
    }

    /// Bind a pre-resolved font pair for the entire frame, including fallback drawing.
    pub fn set_font_faces(&mut self, faces: (&'static str, &'static str)) {
        self.faces = Some(faces);
    }

    pub const fn dc(&self) -> HDC {
        self.dc
    }

    pub const fn bounds(&self) -> RectI {
        self.bounds
    }

    pub const fn clip(&self) -> RectI {
        self.clip
    }

    pub(crate) const fn viewport(&self) -> RectI {
        self.viewport
    }

    /// Restrict both drawing and hit testing to a nested layout viewport.
    pub fn with_clip(&mut self, sub: RectI, f: impl FnOnce(&mut Self)) {
        let prev = self.viewport;
        self.viewport = prev.intersect(sub);
        self.with_damage(sub, f);
        self.viewport = prev;
    }

    /// Limit GDI and Direct2D drawing to damaged pixels. Always visit the
    /// whole scene so keyboard navigation and hit testing survive partial paints.
    pub fn with_damage(&mut self, sub: RectI, f: impl FnOnce(&mut Self)) {
        let prev = self.clip;
        let next = prev.intersect(sub);
        self.clip = next;
        let saved = unsafe { SaveDC(self.dc) };
        unsafe { IntersectClipRect(self.dc, next.left, next.top, next.right, next.bottom) };
        f(self);
        if saved != 0 {
            unsafe { RestoreDC(self.dc, saved) };
        }
        self.clip = prev;
    }

    pub fn fill_rect(&mut self, r: RectI, color: u32) {
        let vis = r.intersect(self.clip);
        if vis.is_empty() {
            return;
        }
        if let Some(eng) = &self.batch {
            let rect = batch::rect(vis);
            unsafe {
                eng.brush.SetColor(&d2d_color(color, 1.0));
                eng.rt.FillRectangle(&rect, &eng.brush);
            }
            return;
        }
        let br = unsafe { CreateSolidBrush(color) };
        if !br.is_null() {
            let wr = vis.to_win32();
            unsafe {
                FillRect(self.dc, &wr, br);
                DeleteObject(br as HGDIOBJ);
            }
        }
    }

    fn with_d2d(
        &mut self,
        target: RectI,
        draw: impl FnOnce(&ID2D1DCRenderTarget, &ID2D1SolidColorBrush, f32, f32),
    ) -> bool {
        let pad = target.inset(-3, -3).intersect(self.clip);
        if pad.is_empty() {
            return true;
        }
        if let Some(eng) = &self.batch {
            batch::clipped(eng, pad, || draw(&eng.rt, &eng.brush, 0.0, 0.0));
            return true;
        }
        let dc = self.dc;
        let wrc = WRECT { left: pad.left, top: pad.top, right: pad.right, bottom: pad.bottom };
        VEC_ENGINE.with_borrow_mut(|kept| {
            if kept.0.is_none() {
                kept.0 = unsafe { VectorEngine::new() };
            }
            let Some(eng) = kept.0.as_ref() else { return false };
            if unsafe { eng.rt.BindDC(WHDC(dc as _), &wrc) }.is_err() {
                kept.0 = None;
                return false;
            }
            unsafe { eng.rt.BeginDraw() };
            draw(&eng.rt, &eng.brush, pad.left as f32, pad.top as f32);
            if unsafe { eng.rt.EndDraw(None, None) }.is_err() {
                kept.0 = None;
                return false;
            }
            true
        })
    }

    /// Draw a square, top-down premultiplied BGRA icon in the current pass and viewport.
    pub fn icon(&mut self, r: RectI, pixels: &[u32]) -> bool {
        use windows::Win32::Graphics::Direct2D::{
            Common::{D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED},
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
        };
        if r.is_empty() || !r.intersects(self.clip) { return true; }
        let side = pixels.len().isqrt();
        if side == 0 || side * side != pixels.len() || side > 1024 { return false; }
        let side = side as u32;
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let mut drawn = false;
        self.with_d2d(r, |rt, _, ox, oy| unsafe {
            let size = D2D_SIZE_U { width: side, height: side };
            let Ok(bitmap) = rt.CreateBitmap(size, Some(pixels.as_ptr().cast()), side * 4, &props) else { return };
            let dest = D2D_RECT_F {
                left: r.left as f32 - ox, top: r.top as f32 - oy,
                right: r.right as f32 - ox, bottom: r.bottom as f32 - oy,
            };
            rt.DrawBitmap(&bitmap, Some(&dest), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            drawn = true;
        }) && drawn
    }

    /// Anti-aliased rounded rectangle with optional fill and `(color, width)` stroke.
    pub fn round_box(
        &mut self,
        r: RectI,
        radius: f32,
        fill: Option<u32>,
        border: Option<(u32, f32)>,
    ) {
        if r.is_empty() || !r.intersects(self.clip) {
            return;
        }
        let rad = radius.min(r.w() as f32 * 0.5).min(r.h() as f32 * 0.5).max(0.0);
        let ok = self.with_d2d(r, |rt, br, ox, oy| {
            let inset = border.map(|(_, w)| w * 0.5).unwrap_or(0.0);
            let rect = D2D_RECT_F {
                left: r.left as f32 - ox + inset,
                top: r.top as f32 - oy + inset,
                right: r.right as f32 - ox - inset,
                bottom: r.bottom as f32 - oy - inset,
            };
            let rr = D2D1_ROUNDED_RECT { rect, radiusX: rad, radiusY: rad };
            unsafe {
                if let Some(fc) = fill {
                    br.SetColor(&d2d_color(fc, 1.0));
                    rt.FillRoundedRectangle(&rr, br);
                }
                if let Some((bc, bw)) = border {
                    if bw > 0.0 {
                        br.SetColor(&d2d_color(bc, 1.0));
                        rt.DrawRoundedRectangle(&rr, br, bw, None);
                    }
                }
            }
        });
        if !ok {
            self.gdi_round_fallback(r, rad as i32, fill, border);
        }
    }

    pub fn focus_ring(&mut self, r: RectI, radius: f32, color: u32, width: f32) {
        let outer = r.inset(-2, -2);
        self.round_box(outer, radius + 2.0, None, Some((color, width)));
    }

    pub fn circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        fill: Option<u32>,
        border: Option<(u32, f32)>,
    ) {
        let box_r = RectI::new(
            (cx - radius - 2.0).floor() as i32,
            (cy - radius - 2.0).floor() as i32,
            (cx + radius + 2.0).ceil() as i32,
            (cy + radius + 2.0).ceil() as i32,
        );
        if !box_r.intersects(self.clip) {
            return;
        }
        let ok = self.with_d2d(box_r, |rt, br, ox, oy| {
            let rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - radius - ox,
                    top: cy - radius - oy,
                    right: cx + radius - ox,
                    bottom: cy + radius - oy,
                },
                radiusX: radius,
                radiusY: radius,
            };
            unsafe {
                if let Some(fc) = fill {
                    br.SetColor(&d2d_color(fc, 1.0));
                    rt.FillRoundedRectangle(&rr, br);
                }
                if let Some((bc, bw)) = border {
                    br.SetColor(&d2d_color(bc, 1.0));
                    rt.DrawRoundedRectangle(&rr, br, bw, None);
                }
            }
        });
        if !ok {
            self.gdi_round_fallback(box_r.inset(2, 2), radius as i32, fill, border);
        }
    }

    pub fn hline(&mut self, x1: f32, x2: f32, y: f32, color: u32, width: f32) {
        let hw = (width * 0.5).max(0.5);
        let box_r = RectI::new(
            x1.min(x2).floor() as i32 - 2,
            (y - hw).floor() as i32 - 2,
            x1.max(x2).ceil() as i32 + 2,
            (y + hw).ceil() as i32 + 2,
        );
        let _ = self.with_d2d(box_r, |rt, br, ox, oy| unsafe {
            br.SetColor(&d2d_color(color, 1.0));
            let rect = D2D_RECT_F {
                left: x1.min(x2) - ox,
                top: y - hw - oy,
                right: x1.max(x2) - ox,
                bottom: y + hw - oy,
            };
            rt.FillRectangle(&rect, br);
        });
    }

    fn gdi_round_fallback(
        &mut self,
        r: RectI,
        rad: i32,
        fill: Option<u32>,
        border: Option<(u32, f32)>,
    ) {
        unsafe {
            let br = match fill {
                Some(fc) => CreateSolidBrush(fc) as HGDIOBJ,
                None => GetStockObject(NULL_BRUSH),
            };
            let (pen, own_pen) = match border {
                Some((bc, bw)) => (CreatePen(PS_SOLID, (bw.round() as i32).max(1), bc) as HGDIOBJ, true),
                None => (GetStockObject(NULL_PEN), false),
            };
            let old_b = SelectObject(self.dc, br);
            let old_p = SelectObject(self.dc, pen);
            RoundRect(self.dc, r.left, r.top, r.right, r.bottom, rad * 2, rad * 2);
            SelectObject(self.dc, old_b);
            SelectObject(self.dc, old_p);
            if fill.is_some() && !br.is_null() {
                DeleteObject(br);
            }
            if own_pen && !pen.is_null() {
                DeleteObject(pen);
            }
        }
    }

    /// Renders crisp DirectWrite typography strictly clipped to the active `D2dCanvas` viewport.
    pub fn text(
        &mut self,
        s: &str,
        r: RectI,
        px: i32,
        weight: i32,
        color: u32,
        align: TextAlign,
        wrap: bool,
    ) {
        let clip = self.clip.intersect(r);
        if s.is_empty() || clip.is_empty() {
            return;
        }
        let face = self.faces.map_or_else(style::ui_face, |f| f.0);
        let mut flags = DT_NOPREFIX
            | match align {
                TextAlign::Left => DT_LEFT,
                TextAlign::Center => DT_CENTER,
                TextAlign::Right => DT_RIGHT,
            };
        if wrap {
            flags |= DT_WORDBREAK;
        } else {
            flags |= DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
        }
        if self.batch_label(s, face, px, weight, flags, r, clip, color) { return; }
        let hf = FONTS.with_borrow_mut(|fc| fc.get(face, px, weight));
        unsafe {
            let prev = if !hf.is_null() { SelectObject(self.dc, hf as HGDIOBJ) } else { null_mut() };
            dwrite::draw_text_clipped(self.dc, s, r.to_win32(), clip.to_win32(), color, flags);
            if !prev.is_null() {
                SelectObject(self.dc, prev);
            }
        }
    }

    /// Renders a centered Segoe Fluent Icons / Segoe MDL2 Assets glyph.
    pub fn glyph(&mut self, ch: char, r: RectI, px: i32, color: u32) {
        let clip = self.clip.intersect(r);
        if clip.is_empty() {
            return;
        }
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        let face = self.faces.map_or_else(style::icon_face, |f| f.1);
        let flags = DT_NOPREFIX | DT_SINGLELINE | DT_CENTER | DT_VCENTER;
        if self.batch_label(s, face, px, 400, flags, r, clip, color) { return; }
        let hf = FONTS.with_borrow_mut(|fc| fc.get(face, px, 400));
        unsafe {
            let prev = if !hf.is_null() { SelectObject(self.dc, hf as HGDIOBJ) } else { null_mut() };
            dwrite::draw_text_clipped(self.dc, s, r.to_win32(), clip.to_win32(), color, flags);
            if !prev.is_null() {
                SelectObject(self.dc, prev);
            }
        }
    }

    /// Measures single-line or word-wrapped `(width, height)` via DirectWrite.
    pub fn measure(&self, s: &str, px: i32, weight: i32, max_w: i32, wrap: bool) -> (i32, i32) {
        if s.is_empty() {
            return (0, 0);
        }
        let face = self.faces.map_or_else(style::ui_face, |f| f.0);
        let hf = FONTS.with_borrow_mut(|fc| fc.get(face, px, weight));
        let flags = DT_NOPREFIX | if wrap { DT_WORDBREAK } else { DT_SINGLELINE };
        unsafe {
            let prev = if !hf.is_null() { SelectObject(self.dc, hf as HGDIOBJ) } else { null_mut() };
            let sz = dwrite::measure_text(self.dc, s, max_w, flags);
            if !prev.is_null() {
                SelectObject(self.dc, prev);
            }
            sz
        }
    }
}
