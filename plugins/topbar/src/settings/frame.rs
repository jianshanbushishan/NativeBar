//! One back buffer per Studio window. A valid frame owns the pixels that
//! correspond to the current focus tree, action map and slider rectangles.
use super::*;
use winrust_ui::D2dCanvas;

/// Only geometry-affecting inputs belong here. Hover, press, animation and
/// changes inside a card can redraw without moving the viewport or its hits.
#[derive(Clone, Copy, PartialEq)]
struct LayoutKey {
    bounds: RectI,
    scale: f32,
    font_scale: f32,
    locked: bool,
    collapsed: bool,
    banner: bool,
    subtabs: bool,
}

#[derive(Clone, Copy)]
pub(super) struct StudioLayout {
    key: LayoutKey,
    pub sidebar: RectI,
    pub footer: RectI,
    pub policy: Option<RectI>,
    pub stage: RectI,
    pub banner: Option<RectI>,
    pub subtabs: Option<RectI>,
    pub viewport: RectI,
    pub scrollbar: RectI,
}

impl StudioState {
    pub(super) fn layout(&mut self, bounds: RectI, m: winrust_ui::Metrics, subtabs: bool) -> StudioLayout {
        let key = LayoutKey {
            bounds, scale: m.scale, font_scale: m.font_scale, locked: self.locked,
            collapsed: self.preview_collapsed, banner: self.status_msg.is_some(), subtabs,
        };
        if let Some(layout) = self.layout && layout.key == key { return layout; }
        let (body, footer) = bounds.split_top((bounds.h() - m.px(44)).max(0), 0);
        let (sidebar, main) = body.split_left(m.px(220).min(body.w() / 3), 0);
        let mut area = main.inset(m.px(16), m.px(12));
        let mut take = |height| {
            let (r, rest) = area.split_top(m.px(height), m.px(8));
            area = rest;
            r
        };
        let policy = key.locked.then(|| take(32));
        let stage = take(if key.collapsed { 38 } else { 88 });
        let banner = key.banner.then(|| take(34));
        let subtabs = key.subtabs.then(|| take(36));
        let (viewport, scrollbar) = area.split_right(m.px(6), m.px(6));
        let layout = StudioLayout { key, sidebar, footer, policy, stage, banner, subtabs, viewport, scrollbar };
        self.layout = Some(layout);
        layout
    }
}

pub(super) struct WindowFrame {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bounds: RectI,
    dpi: f32,
    pub dirty: bool,
}

impl WindowFrame {
    unsafe fn new(display: HDC, bounds: RectI, dpi: f32) -> Option<Self> {
        let dc = CreateCompatibleDC(display);
        if dc.is_null() { return None; }
        // A top-down DIB avoids a device bitmap read-back on every software D2D pass.
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = bounds.w();
        info.bmiHeader.biHeight = -bounds.h();
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(display, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let previous = SelectObject(dc, bitmap);
        if previous.is_null() || previous as isize == -1 {
            DeleteObject(bitmap);
            DeleteDC(dc);
            return None;
        }
        Some(Self { dc, bitmap, previous, bounds, dpi, dirty: true })
    }
}

impl Drop for WindowFrame {
    fn drop(&mut self) {
        D2dCanvas::release_cached_target();
        unsafe {
            let selected = SelectObject(self.dc, self.previous);
            let deleted_bitmap = DeleteObject(self.bitmap);
            let deleted_dc = DeleteDC(self.dc);
            debug_assert_eq!(selected, self.bitmap);
            debug_assert_ne!(deleted_bitmap, 0);
            debug_assert_ne!(deleted_dc, 0);
        }
    }
}

impl StudioState {
    pub fn mark_dirty(&mut self) {
        if let Some(frame) = self.frame.as_mut() { frame.dirty = true; }
    }

    /// Redraw only for a scene change. Exposing the window needs just a blit.
    pub unsafe fn present(&mut self, display: HDC, bounds: RectI) {
        if self.frame.as_ref().is_some_and(|f| f.bounds != bounds || f.dpi != self.dpi_scale) {
            self.frame = None;
        }
        if self.frame.is_none() {
            self.frame = WindowFrame::new(display, bounds, self.dpi_scale);
        }
        let Some(frame) = &self.frame else {
            self.draw_to(display, bounds);
            return;
        };
        let dc = frame.dc;
        if frame.dirty {
            self.draw_to(dc, bounds);
            self.frame.as_mut().unwrap().dirty = false;
        }
        if BitBlt(display, 0, 0, bounds.w(), bounds.h(), dc, 0, 0, SRCCOPY) == 0 {
            self.frame = None;
            self.draw_to(display, bounds);
        }
    }

    unsafe fn draw_to(&mut self, dc: HDC, bounds: RectI) {
        let tok = self.view().tokens;
        let mut cv = D2dCanvas::new(dc, bounds);
        let mut focus = std::mem::take(&mut self.focus);
        // Resolving an anchor or clamping after a resize can change the viewport.
        // Render the final offset before exposing either the pixels or the hit map.
        for _ in 0..2 {
            let before = self.scroll.offset;
            focus.begin_frame();
            let mut ctx = UiCtx {
                cv: &mut cv, tok: &tok, focus: &mut focus,
                hover_id: self.hover_id, pressed_id: self.pressed_id,
            };
            render_studio(self, &mut ctx);
            if self.scroll.offset == before { break; }
        }
        self.focus = focus;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(s: &mut StudioState, w: i32, h: i32) -> Vec<u8> {
        let tokens = s.view().tokens;
        winrust_ui::render_offscreen(&tokens, w, h, None, None, |ctx| unsafe {
            s.present(ctx.cv.dc(), ctx.cv.bounds());
        }).bgra
    }

    #[test]
    fn exposure_keeps_the_frame_and_hits_until_a_scene_change() {
        let mut s = StudioState::default();
        let first = pixels(&mut s, 960, 680);
        let initial = s.frame.as_ref().unwrap();
        let handles = (initial.dc, initial.bitmap);
        let hits = s.focus.nodes().to_vec();
        let button = hits.iter().find(|n| n.id == 25).unwrap();
        assert_eq!(s.focus.hit_test(button.rect.left + 1, button.rect.top + 1).unwrap().id, 25);
        assert!(matches!(s.actions.get(&25), Some(StudioAction::TogglePreviewCollapse)));
        assert!(first == pixels(&mut s, 960, 680));
        assert_eq!(hits, s.focus.nodes());

        let old_top = s.layout.unwrap().scrollbar.top;
        s.preview_collapsed = true;
        s.mark_dirty();
        let changed = pixels(&mut s, 960, 680);
        assert!(first != changed);
        assert!(s.layout.unwrap().scrollbar.top < old_top);
        let f = s.frame.as_ref().unwrap();
        assert_eq!(handles, (f.dc, f.bitmap));
        assert_ne!(hits, s.focus.nodes());
        s.mark_dirty();
        assert!(changed == pixels(&mut s, 960, 680));
        // Drop verifies the actual SelectObject / DeleteObject / DeleteDC results.
        // GetObjectType on a released handle is unreliable with GDI batching.
        drop(s);
    }

    #[test]
    fn size_dpi_font_and_content_invalidate_their_own_geometry() {
        let mut s = StudioState { active_pillar: 6, ..StudioState::default() };
        s.scroll.offset = 20_000;
        pixels(&mut s, 880, 600);
        assert_eq!(s.scroll.offset, s.scroll.max_offset());
        let hits = s.focus.nodes().to_vec();
        s.mark_dirty();
        pixels(&mut s, 880, 600);
        assert_eq!(s.focus.nodes(), hits, "clamp must update hit targets on the very first paint");
        let old = s.frame.as_ref().unwrap().bitmap;
        pixels(&mut s, 960, 680);
        assert_ne!(s.frame.as_ref().unwrap().bitmap, old);
        let resized = s.frame.as_ref().unwrap().bitmap;
        s.dpi_scale = 1.5;
        s.model.as_mut().unwrap().tokens = Tokens::for_style(Style::Win11Dark, false, 1.5, 100);
        pixels(&mut s, 960, 680);
        let scaled = s.frame.as_ref().unwrap().bitmap;
        assert_ne!(scaled, resized);
        let key = s.layout.unwrap().key;
        s.model.as_mut().unwrap().tokens = Tokens::for_style(Style::Win11Dark, false, 1.5, 125);
        s.mark_dirty();
        pixels(&mut s, 960, 680);
        assert!(s.layout.unwrap().key != key);
        assert_eq!(s.frame.as_ref().unwrap().bitmap, scaled);
        s.search_query = "auto".into();
        s.locked = true;
        s.set_status("test", true);
        s.mark_dirty();
        pixels(&mut s, 960, 680);
        let layout = s.layout.unwrap();
        assert!(layout.policy.is_some() && layout.banner.is_some() && layout.subtabs.is_none());
        assert!(matches!(s.actions.get(&100), Some(StudioAction::JumpAnchor(_))));
    }
}
