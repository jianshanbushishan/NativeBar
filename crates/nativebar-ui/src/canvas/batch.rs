//! Keep the original z-order of shapes, text and overlays in one software pass.
//! Cache layout, never pixels. Hover color and scrolled position stay dynamic.
use super::*;
use std::collections::VecDeque;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;
use windows_numerics::Vector2;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct LabelKey {
    face: &'static str,
    px: i32,
    weight: i32,
    flags: u32,
    width: i32,
    height: i32,
    text: String,
}

const MAX_LAYOUTS: usize = 256;

#[derive(Default)]
pub(super) struct LayoutCache {
    labels: HashMap<LabelKey, IDWriteTextLayout>,
    order: VecDeque<LabelKey>,
}

impl LayoutCache {
    fn get(&mut self, key: LabelKey) -> Option<IDWriteTextLayout> {
        if let Some(layout) = self.labels.get(&key) { return Some(layout.clone()); }
        let layout = dwrite::canvas_layout(&key.text, key.face, key.px, key.weight, key.flags, key.width, key.height)?;
        // Long import previews are transitory. Evict individual labels instead of
        // invalidating a page worth of text when a clock or a counter changes.
        if key.text.len() <= 512 {
            if self.order.len() >= MAX_LAYOUTS && let Some(old) = self.order.pop_front() {
                self.labels.remove(&old);
            }
            self.order.push_back(key.clone());
            self.labels.insert(key, layout.clone());
        }
        Some(layout)
    }
}

pub(super) fn rect(r: RectI) -> D2D_RECT_F {
    D2D_RECT_F { left: r.left as _, top: r.top as _, right: r.right as _, bottom: r.bottom as _ }
}

pub(super) fn clipped(eng: &VectorEngine, r: RectI, f: impl FnOnce()) {
    unsafe { eng.rt.PushAxisAlignedClip(&rect(r), D2D1_ANTIALIAS_MODE_ALIASED) };
    f();
    unsafe { eng.rt.PopAxisAlignedClip() };
}

impl D2dCanvas {
    /// Draw a complete opaque scene using canvas primitives only, without direct GDI calls.
    /// A false return requests repaint via the immediate path after device loss.
    pub fn paint_batch(&mut self, draw: impl FnOnce(&mut Self)) -> bool {
        if self.batch.is_some() || self.bounds.left != 0 || self.bounds.top != 0 || self.bounds.is_empty() {
            draw(self);
            return true;
        }
        let bounds = WRECT { left: 0, top: 0, right: self.bounds.right, bottom: self.bounds.bottom };
        let engine = VEC_ENGINE.with_borrow_mut(|kept| kept.0.take()).or_else(|| unsafe { VectorEngine::new() });
        let Some(eng) = engine else { draw(self); return true };
        unsafe {
            if eng.rt.BindDC(WHDC(self.dc as _), &bounds).is_err() {
                draw(self);
                return true;
            }
            eng.rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
            eng.rt.BeginDraw();
        }
        self.batch_error = false;
        self.batch = Some(eng);
        draw(self);
        self.finish_batch() && !self.batch_error
    }

    fn finish_batch(&mut self) -> bool {
        let Some(eng) = self.batch.take() else { return true };
        if unsafe { eng.rt.EndDraw(None, None) }.is_err() { return false; }
        VEC_ENGINE.with_borrow_mut(|kept| kept.0 = Some(eng));
        true
    }

    /// Release the surface and text layouts when the host window closes.
    pub fn release_cached_target() {
        // A host may itself be thread-local and outlive this thread's engine.
        let _ = VEC_ENGINE.try_with(|kept| {
            if let Ok(mut slot) = kept.try_borrow_mut() { slot.0 = None; }
        });
        // Measurements and immediate fallback labels use separate GDI fonts.
        let _ = FONTS.try_with(|slot| {
            if let Ok(mut fonts) = slot.try_borrow_mut() { *fonts = FontCache::new(); }
        });
    }

    pub(super) fn batch_label(
        &mut self, text: &str, face: &'static str, px: i32, weight: i32, flags: u32,
        r: RectI, clip: RectI, color: u32,
    ) -> bool {
        let Some(eng) = &mut self.batch else { return false };
        let key = LabelKey { face, px, weight, flags, width: r.w(), height: r.h(), text: text.into() };
        let Some(layout) = eng.layouts.get(key) else {
            // Finish the pass without mixing GDI into an open Direct2D transaction.
            // The host redraws the complete scene with the immediate fallback.
            self.batch_error = true;
            return true;
        };
        let pos = Vector2 { X: r.left as _, Y: r.top as _ };
        clipped(eng, clip, || unsafe {
            eng.brush.SetColor(&d2d_color(color, 1.0));
            eng.rt.DrawTextLayout(pos, &layout, &eng.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Tokens, render_offscreen};

    #[test]
    fn a_batch_respects_clips_occlusion_eviction_and_release() {
        let tok = Tokens::for_style(style::Style::Win11Dark, false, 1.0, 100);
        let frame = render_offscreen(&tok, 128, 64, None, None, |ctx| {
            assert!(ctx.cv.paint_batch(|cv| {
                assert!(cv.batch.is_some());
                let full = cv.bounds();
                cv.fill_rect(full, 0);
                cv.with_clip(RectI::from_xywh(32, 0, 64, 64), |cv| {
                    cv.fill_rect(full, 0xFFFFFF);
                    for i in 0..MAX_LAYOUTS + 5 {
                        cv.text(&format!("Label {i}"), full, 13, 400, 0, TextAlign::Center, false);
                    }
                    let cache = &cv.batch.as_ref().unwrap().layouts;
                    assert_eq!(cache.labels.len(), MAX_LAYOUTS);
                    assert_eq!(cache.order.len(), MAX_LAYOUTS);
                    cv.fill_rect(full, 0x112233);
                });
            }));
        });
        for (i, p) in frame.bgra.chunks_exact(4).enumerate() {
            let expected = if (32..96).contains(&(i % 128)) { [17, 34, 51] } else { [0; 3] };
            assert_eq!(&p[..3], &expected);
        }
        assert!(!FONTS.with_borrow_mut(|f| f.get("Segoe UI", 16, 400)).is_null());
        D2dCanvas::release_cached_target();
        assert!(FONTS.with_borrow(|f| f.map.is_empty()));
        assert!(VEC_ENGINE.with_borrow(|slot| slot.0.is_none()));
    }
}
