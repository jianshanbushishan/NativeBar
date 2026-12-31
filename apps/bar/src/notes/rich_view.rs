//! Shared DirectWrite rich-text view and single-line input painter for both the taskbar
//! Notes flyout and floating desktop Sticky Notes. Overlay widgets live in `rich_overlays.rs`.
#![allow(unsafe_op_in_unsafe_fn)]

#[path = "rich_overlays.rs"]
mod overlays;
pub(crate) use overlays::{
    CtxAct, EditorCtxMenu, MdHelpCard, PopAct, SelectionPopover, compute_selection_popover,
    draw_help_icon, hit_selection_popover, paint_selection_popover,
};

use super::{
    NotePalette,
    doc::{BlockKind, RichDoc, block_char_to_utf16, block_utf16_to_char, build_style_runs, mark, mark_utf16_ranges},
    editor::{LineEditor, RichEditor},
};
use crate::paint::fill;
use std::{cell::RefCell, ptr::null_mut, rc::Rc};
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::{
        Gdi::*,
        GdiPlus::{
            FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC,
            GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
            GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDrawPath, GdipFillEllipse,
            GdipFillPath, GdipSetPixelOffsetMode, GdipSetSmoothingMode, GpBrush, GpGraphics,
            GpPath, GpPen, GpSolidFill, PixelOffsetModeHalf, SmoothingModeAntiAlias, UnitPixel,
        },
    },
};
use nativebar_common::{
    dwrite::{
        BgPill, build_rich_layout, draw_rich_layout, layout_caret_pos, layout_hit_point,
        layout_range_rects, layout_size, single_line_hit, single_line_x, single_line_xs,
    },
    style::{mix, rgb, ui_face},
};

pub(super) fn argb(c: u32, a: u8) -> u32 {
    ((a as u32) << 24) | ((c & 255) << 16) | (c & 0xFF00) | ((c >> 16) & 255)
}

pub(super) fn sc(v: i32, scale: f32) -> i32 {
    ((v as f32) * scale.max(0.5)).round() as i32
}

pub(super) fn pt_in(rc: RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

pub(super) unsafe fn draw_round_box(dc: HDC, rc: RECT, fill_c: Option<(u32, u8)>, stroke_c: Option<(u32, u8)>, stroke_w: f32, rad: f32) {
    let (w, h) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
    if w <= 1.0 || h <= 1.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        if let Some((fc, _)) = fill_c {
            fill(dc, rc, fc, (rad * 2.0) as i32);
        }
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) == 0 && !path.is_null() {
        let d = (rad * 2.0).min(w).min(h).max(1.0);
        let (x, y) = (rc.left as f32, rc.top as f32);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        if let Some((fc, fa)) = fill_c {
            let mut br: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb(fc, fa), &mut br) == 0 && !br.is_null() {
                GdipFillPath(g, br as *mut GpBrush, path);
                GdipDeleteBrush(br as *mut GpBrush);
            }
        }
        if let Some((sc_col, sa)) = stroke_c {
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb(sc_col, sa), stroke_w, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipDrawPath(g, pen, path);
                GdipDeletePen(pen);
            }
        }
        GdipDeletePath(path);
    }
    GdipDeleteGraphics(g);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BodyHit {
    Checkbox(usize),
    Char(usize),
}

pub(crate) struct BlockLayout {
    pub(crate) kind: BlockKind,
    pub(crate) ordinal: usize,
    pub(crate) top: i32,
    pub(crate) height: i32,
    pub(crate) text_x: i32,
    pub(crate) text_w: i32,
    pub(crate) line_h: i32,
    pub(crate) flat_start: usize,
    pub(crate) orig_char_len: usize,
    pub(crate) preedit_at: Option<(usize, usize)>, // (char_offset, preedit_char_len)
    pub(crate) display_text: String,
    pub(crate) display_marks: Vec<u8>,
    pub(crate) layout: Option<IDWriteTextLayout>,
}

impl BlockLayout {
    fn orig_to_disp_char(&self, orig_ch: usize) -> usize {
        let clamped = orig_ch.min(self.orig_char_len);
        match self.preedit_at {
            Some((at, plen)) if clamped >= at => clamped + plen,
            _ => clamped,
        }
    }

    fn disp_to_orig_char(&self, disp_ch: usize) -> usize {
        match self.preedit_at {
            Some((at, plen)) if disp_ch > at + plen => disp_ch - plen,
            Some((at, _)) if disp_ch > at => at,
            _ => disp_ch.min(self.orig_char_len),
        }
    }

    fn checkbox_rect(&self, origin: (i32, i32), scale: f32) -> RECT {
        let sz = sc(14, scale).max(12);
        let top = origin.1 + self.top + ((self.line_h - sz) / 2).max(1);
        RECT { left: origin.0 + sc(1, scale), top, right: origin.0 + sc(1, scale) + sz, bottom: top + sz }
    }
}

pub(crate) struct RichLayout {
    pub(crate) blocks: Vec<BlockLayout>,
    pub(crate) total_height: i32,
    pub(crate) scale: f32,
    pub(crate) font_px: i32,
}

#[derive(Clone, PartialEq, Eq)]
struct LayoutKey {
    note_id: u64,
    rev: u64,
    ime_cursor: usize,
    ime_preedit: String,
    width_px: i32,
    font_px: i32,
    scale_bits: u32,
}

#[derive(Default)]
pub(crate) struct RichLayoutCache {
    inner: RefCell<Option<(LayoutKey, Rc<RichLayout>)>>,
}

impl RichLayoutCache {
    pub(crate) fn get_or_build(
        &self,
        ed: &RichEditor,
        ime: Option<(usize, &str)>,
        width_px: i32,
        font_px: i32,
        scale: f32,
    ) -> Rc<RichLayout> {
        let (ime_cursor, ime_pre) = ime.filter(|(_, p)| !p.is_empty()).unwrap_or((0, ""));
        let scale_bits = scale.to_bits();
        if let Some((k, rl)) = self.inner.borrow().as_ref()
            && k.note_id == ed.note_id
            && k.rev == ed.rev
            && k.ime_cursor == ime_cursor
            && k.ime_preedit == ime_pre
            && k.width_px == width_px
            && k.font_px == font_px
            && k.scale_bits == scale_bits
        {
            return Rc::clone(rl);
        }
        let rl = Rc::new(RichLayout::build(&ed.doc, ime, width_px, font_px, scale));
        let key = LayoutKey {
            note_id: ed.note_id,
            rev: ed.rev,
            ime_cursor,
            ime_preedit: ime_pre.to_string(),
            width_px,
            font_px,
            scale_bits,
        };
        *self.inner.borrow_mut() = Some((key, Rc::clone(&rl)));
        rl
    }

    pub(crate) fn clear(&self) {
        *self.inner.borrow_mut() = None;
    }
}

impl RichLayout {
    pub(crate) fn build(
        doc: &RichDoc,
        ime: Option<(usize, &str)>,
        width_px: i32,
        font_px: i32,
        scale: f32,
    ) -> Self {
        let face = ui_face();
        let width_px = width_px.max(24);
        let mut y = 0i32;
        let mut flat = 0usize;
        let mut blocks = Vec::with_capacity(doc.blocks.len());
        let ime_pos = ime.filter(|(_, p)| !p.is_empty()).map(|(f, p)| (doc.flat_to_pos(f), p));
        let (body_top, body_bottom) = (sc(1, scale), sc(3, scale));

        for (bi, b) in doc.blocks.iter().enumerate() {
            let (indent, top_gap, bot_gap, px, base_weight) = match b.kind {
                BlockKind::Heading(1) => (0, sc(if bi == 0 { 0 } else { 8 }, scale), sc(5, scale), font_px + sc(7, scale).max(6), 700),
                BlockKind::Heading(2) => (0, sc(if bi == 0 { 0 } else { 6 }, scale), sc(4, scale), font_px + sc(3, scale).max(3), 700),
                BlockKind::Heading(_) => (0, sc(if bi == 0 { 0 } else { 4 }, scale), sc(3, scale), font_px + sc(1, scale).max(1), 600),
                BlockKind::Check { .. } => (sc(21, scale), sc(2, scale), sc(3, scale), font_px, 400),
                BlockKind::Bullet => (sc(16, scale), sc(1, scale), sc(3, scale), font_px, 400),
                BlockKind::Numbered => (sc(20, scale), sc(1, scale), sc(3, scale), font_px, 400),
                BlockKind::Quote => {
                    let prev_quote = bi > 0 && doc.blocks[bi - 1].kind == BlockKind::Quote;
                    let next_quote = doc.blocks.get(bi + 1).is_some_and(|next| next.kind == BlockKind::Quote);
                    let outer = sc(4, scale);
                    let top = if prev_quote { body_top } else { outer };
                    let bottom = if next_quote { body_bottom } else { outer };
                    (sc(12, scale), top, bottom, font_px, 400)
                }
                BlockKind::Paragraph => (0, body_top, body_bottom, font_px, 400),
            };
            y += top_gap;
            let text_w = (width_px - indent).max(16);
            let orig_len = b.char_len();
            let (disp_text, disp_marks, preedit_at) = match ime_pos {
                Some(((ibi, ici), pre)) if ibi == bi => {
                    let at = ici.min(orig_len);
                    let byte = b.byte_idx(at);
                    let mut dt = String::with_capacity(b.text.len() + pre.len());
                    dt.push_str(&b.text[..byte]);
                    dt.push_str(pre);
                    dt.push_str(&b.text[byte..]);
                    let plen = pre.chars().count();
                    let mut dm = b.marks.clone();
                    dm.splice(at..at, std::iter::repeat_n(0, plen));
                    (dt, dm, Some((at, plen)))
                }
                _ => (b.text.clone(), b.marks.clone(), None),
            };
            let force_bold = matches!(b.kind, BlockKind::Heading(1 | 2));
            let force_strike = matches!(b.kind, BlockKind::Check { done: true });
            let extra_u = preedit_at.map(|(at, plen)| (at, at + plen));
            let runs = build_style_runs(&disp_text, &disp_marks, force_bold, force_strike, extra_u);
            let layout = build_rich_layout(&disp_text, face, px, base_weight, text_w, &runs);
            let line_h = (px as f32 * 1.48).ceil() as i32;
            let h = layout
                .as_ref()
                .and_then(layout_size)
                .map_or(line_h, |(_, lh)| (lh.ceil() as i32).max(line_h));
            let ordinal = if b.kind == BlockKind::Numbered { doc.numbered_ordinal(bi) } else { 0 };
            blocks.push(BlockLayout {
                kind: b.kind,
                ordinal,
                top: y,
                height: h,
                text_x: indent,
                text_w,
                line_h,
                flat_start: flat,
                orig_char_len: orig_len,
                preedit_at,
                display_text: disp_text,
                display_marks: disp_marks,
                layout,
            });
            y += h + bot_gap;
            flat += orig_len + 1;
        }
        Self { blocks, total_height: y.max(font_px * 3 / 2), scale, font_px }
    }

    pub(crate) fn max_scroll(&self, view_h_px: i32) -> i32 {
        (((self.total_height - view_h_px).max(0) as f32) / self.scale.max(0.5)).ceil() as i32
    }

    pub(crate) fn hit_test(&self, rel_x: i32, rel_y: i32) -> BodyHit {
        if self.blocks.is_empty() {
            return BodyHit::Char(0);
        }
        let target = if rel_y <= 0 {
            &self.blocks[0]
        } else {
            self.blocks
                .iter()
                .find(|b| rel_y < b.top + b.height + sc(3, self.scale))
                .unwrap_or_else(|| self.blocks.last().unwrap())
        };
        if matches!(target.kind, BlockKind::Check { .. }) && rel_x < target.text_x {
            let bi = self.blocks.iter().position(|b| std::ptr::eq(b, target)).unwrap_or(0);
            return BodyHit::Checkbox(bi);
        }
        let local_x = (rel_x - target.text_x).max(0) as f32;
        let local_y = (rel_y - target.top).clamp(0, target.height.max(1) - 1) as f32;
        let disp_ch = match target.layout {
            Some(ref layout) => {
                let u16_pos = layout_hit_point(layout, local_x, local_y);
                block_utf16_to_char(&target.display_text, u16_pos)
            }
            None => 0,
        };
        let orig_ch = target.disp_to_orig_char(disp_ch);
        BodyHit::Char(target.flat_start + orig_ch)
    }

    fn caret_local(&self, flat: usize) -> Option<(&BlockLayout, i32, i32, i32)> {
        if self.blocks.is_empty() {
            return None;
        }
        let b = self
            .blocks
            .iter()
            .find(|b| flat <= b.flat_start + b.orig_char_len)
            .unwrap_or_else(|| self.blocks.last().unwrap());
        let orig_ch = flat.saturating_sub(b.flat_start).min(b.orig_char_len);
        let disp_ch = b.orig_to_disp_char(orig_ch);
        if b.display_text.is_empty() {
            return Some((b, b.text_x, b.top, b.line_h));
        }
        let u16_pos = block_char_to_utf16(&b.display_text, disp_ch);
        if let Some(ref layout) = b.layout
            && let Some((x, y, lh)) = layout_caret_pos(layout, u16_pos)
        {
            return Some((b, b.text_x + (x.round() as i32).clamp(0, b.text_w), b.top + y.floor() as i32, (lh.ceil() as i32).max(self.font_px)));
        }
        Some((b, b.text_x, b.top, b.line_h))
    }

    pub(crate) fn caret_rect(&self, flat: usize, origin: (i32, i32), clip: RECT, thickness: i32) -> Option<RECT> {
        let (_, lx, ly, lh) = self.caret_local(flat)?;
        let left = (origin.0 + lx).clamp(clip.left, (clip.right - thickness).max(clip.left));
        let top = (origin.1 + ly + 1).max(clip.top);
        let bottom = (origin.1 + ly + lh - 1).min(clip.bottom);
        (bottom > top).then_some(RECT { left, top, right: left + thickness, bottom })
    }

    pub(crate) fn caret_y_span(&self, flat: usize) -> (i32, i32) {
        self.caret_local(flat).map_or((0, self.font_px * 3 / 2), |(_, _, y, lh)| (y, y + lh))
    }

    pub(crate) fn move_vertical(&self, flat: usize, dir: i32, pref_x: &mut Option<i32>) -> usize {
        let Some((_, cx, cy, lh)) = self.caret_local(flat) else { return flat };
        let px = *pref_x.get_or_insert(cx);
        let probe_y = if dir < 0 { cy - (lh / 2).max(4) } else { cy + lh + (lh / 2).max(4) };
        if probe_y < 0 {
            return 0;
        }
        if probe_y > self.total_height {
            return self.blocks.last().map_or(0, |b| b.flat_start + b.orig_char_len);
        }
        match self.hit_test(px, probe_y) {
            BodyHit::Char(f) => f,
            BodyHit::Checkbox(bi) => self.blocks.get(bi).map_or(flat, |b| b.flat_start),
        }
    }

    /// Returns a screen/client anchor `(center_x, top_y)` just above the first visible selected line.
    pub(crate) fn selection_anchor_top(&self, lo: usize, hi: usize, origin: (i32, i32), clip: RECT) -> Option<(i32, i32)> {
        if lo >= hi {
            return None;
        }
        for b in &self.blocks {
            let b_end = b.flat_start + b.orig_char_len;
            if hi < b.flat_start || lo > b_end {
                continue;
            }
            let s_orig = lo.saturating_sub(b.flat_start).min(b.orig_char_len);
            let e_orig = hi.saturating_sub(b.flat_start).min(b.orig_char_len);
            if s_orig >= e_orig {
                continue;
            }
            let su = block_char_to_utf16(&b.display_text, b.orig_to_disp_char(s_orig));
            let eu = block_char_to_utf16(&b.display_text, b.orig_to_disp_char(e_orig));
            if let Some(ref layout) = b.layout {
                for (lx, ly, lw, lh) in layout_range_rects(layout, su, eu.saturating_sub(su)) {
                    let top = origin.1 + b.top + ly.floor() as i32;
                    let bot = top + lh.ceil() as i32;
                    if bot > clip.top && top < clip.bottom {
                        let cx = origin.0 + b.text_x + (lx + lw * 0.5).round() as i32;
                        return Some((cx.clamp(clip.left + 8, clip.right - 8), top.clamp(clip.top, clip.bottom)));
                    }
                }
            }
        }
        None
    }
}

fn quote_bar_rect(origin_x: i32, top: i32, bottom: i32, scale: f32) -> RECT {
    let w = sc(3, scale).max(3);
    RECT { left: origin_x, top, right: origin_x + w, bottom: bottom.max(top + sc(4, scale)) }
}

/// Paints the entire scrollable rich-text body inside `view`.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn paint_rich_body(
    dc: HDC,
    rl: &RichLayout,
    view: RECT,
    scroll_y_log: i32,
    sel: Option<(usize, usize)>,
    focused: bool,
    np: &NotePalette,
    placeholder: &str,
    f_body: HFONT,
    f_tiny: HFONT,
) {
    let origin = (view.left, view.top - sc(scroll_y_log, rl.scale));
    let clip = SaveDC(dc);
    IntersectClipRect(dc, view.left, view.top, view.right, view.bottom);

    let is_empty = rl.blocks.len() == 1 && rl.blocks[0].display_text.is_empty() && rl.blocks[0].kind == BlockKind::Paragraph;
    if is_empty {
        SelectObject(dc, f_body);
        nativebar_common::dwrite::draw_text_clipped(
            dc, placeholder,
            RECT { left: origin.0, top: origin.1 + sc(1, rl.scale), right: view.right, bottom: view.bottom },
            view, np.sec, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
        );
        let _ = focused;
        RestoreDC(dc, clip);
        return;
    }

    // Paint one continuous background and bar per quote before drawing text and selections.
    for run in rl.blocks.chunk_by(|a, b| a.kind == b.kind) {
        if run[0].kind != BlockKind::Quote {
            continue;
        }
        let last = &run[run.len() - 1];
        let top = origin.1 + run[0].top;
        let bottom = origin.1 + last.top + last.height;
        let pad = sc(1, rl.scale);
        let bg = RECT { left: origin.0, top: top - pad, right: view.right, bottom: bottom + pad };
        if bg.bottom > view.top && bg.top < view.bottom {
            draw_round_box(dc, bg, Some((np.accent, if np.dark { 26 } else { 18 })), None, 1.0, sc(4, rl.scale) as f32);
            let bar = quote_bar_rect(origin.0, top, bottom, rl.scale);
            fill(dc, bar, np.accent, sc(2, rl.scale));
        }
    }

    let sel_color = np.accent;
    let sel_alpha = if np.dark { 105 } else { 62 };
    let mark_color = if np.dark { rgb(245, 200, 75) } else { rgb(255, 224, 92) };
    let mark_alpha = if np.dark { 85 } else { 158 };
    let code_bg_alpha = if np.dark { 58 } else { 30 };

    for b in &rl.blocks {
        let bt = origin.1 + b.top;
        let bb = bt + b.height;
        if bb <= view.top || bt >= view.bottom {
            continue;
        }
        match b.kind {
            BlockKind::Check { done } => {
                let box_rc = b.checkbox_rect(origin, rl.scale);
                if done {
                    draw_round_box(dc, box_rc, Some((np.accent, 255)), None, 1.0, sc(4, rl.scale) as f32);
                    SelectObject(dc, f_tiny);
                    nativebar_common::dwrite::draw_text(dc, "✓", box_rc, np.on_accent, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                } else {
                    draw_round_box(dc, box_rc, None, Some((np.sec, 230)), 1.4 * rl.scale.max(0.75), sc(4, rl.scale) as f32);
                }
            }
            BlockKind::Bullet => {
                let mut g: *mut GpGraphics = null_mut();
                if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
                    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                    let mut br: *mut GpSolidFill = null_mut();
                    if GdipCreateSolidFill(argb(np.accent, 230), &mut br) == 0 && !br.is_null() {
                        let d = sc(5, rl.scale).max(4) as f32;
                        let cx = (origin.0 + sc(7, rl.scale)) as f32 - d * 0.5;
                        let cy = (bt + b.line_h / 2) as f32 - d * 0.5;
                        GdipFillEllipse(g, br as *mut GpBrush, cx, cy, d, d);
                        GdipDeleteBrush(br as *mut GpBrush);
                    }
                    GdipDeleteGraphics(g);
                }
            }
            BlockKind::Numbered => {
                SelectObject(dc, f_tiny);
                let lbl = format!("{}.", b.ordinal);
                let nrc = RECT { left: origin.0, top: bt, right: origin.0 + b.text_x - sc(3, rl.scale), bottom: bt + b.line_h };
                nativebar_common::dwrite::draw_text(dc, &lbl, nrc, np.sec, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            BlockKind::Quote | BlockKind::Heading(_) | BlockKind::Paragraph => {}
        }

        let Some(ref layout) = b.layout else { continue };
        let b_origin = (origin.0 + b.text_x, bt);
        let mut pills = Vec::new();
        let code_ranges = mark_utf16_ranges(&b.display_text, &b.display_marks, mark::CODE);
        for &(su, lu) in &code_ranges {
            for (lx, ly, lw, lh) in layout_range_rects(layout, su, lu) {
                pills.push(BgPill {
                    rect: RECT {
                        left: b_origin.0 + lx.floor() as i32 - sc(2, rl.scale),
                        top: b_origin.1 + ly.floor() as i32 + 1,
                        right: b_origin.0 + (lx + lw).ceil() as i32 + sc(2, rl.scale),
                        bottom: b_origin.1 + (ly + lh).ceil() as i32 - 1,
                    },
                    color: np.accent,
                    alpha: code_bg_alpha,
                    radius: sc(4, rl.scale) as f32,
                });
            }
        }
        for (su, lu) in mark_utf16_ranges(&b.display_text, &b.display_marks, mark::HIGHLIGHT) {
            for (lx, ly, lw, lh) in layout_range_rects(layout, su, lu) {
                pills.push(BgPill {
                    rect: RECT {
                        left: b_origin.0 + lx.floor() as i32 - 1,
                        top: b_origin.1 + ly.floor() as i32 + 1,
                        right: b_origin.0 + (lx + lw).ceil() as i32 + 1,
                        bottom: b_origin.1 + (ly + lh).ceil() as i32 - 1,
                    },
                    color: mark_color,
                    alpha: mark_alpha,
                    radius: sc(3, rl.scale) as f32,
                });
            }
        }
        if let Some((slo, shi)) = sel {
            let b_end = b.flat_start + b.orig_char_len;
            if shi > b.flat_start && slo <= b_end {
                let s_orig = slo.saturating_sub(b.flat_start).min(b.orig_char_len);
                let e_orig = shi.saturating_sub(b.flat_start).min(b.orig_char_len);
                if s_orig < e_orig {
                    let su = block_char_to_utf16(&b.display_text, b.orig_to_disp_char(s_orig));
                    let eu = block_char_to_utf16(&b.display_text, b.orig_to_disp_char(e_orig));
                    for (lx, ly, lw, lh) in layout_range_rects(layout, su, eu.saturating_sub(su)) {
                        pills.push(BgPill {
                            rect: RECT {
                                left: b_origin.0 + lx.floor() as i32,
                                top: b_origin.1 + ly.floor() as i32,
                                right: b_origin.0 + (lx + lw).ceil() as i32,
                                bottom: b_origin.1 + (ly + lh).ceil() as i32,
                            },
                            color: sel_color,
                            alpha: sel_alpha,
                            radius: sc(2, rl.scale) as f32,
                        });
                    }
                }
            }
        }

        let fg = match b.kind {
            BlockKind::Check { done: true } => mix(np.sec, np.bg_top, 0.35),
            BlockKind::Quote => np.sec,
            _ => np.ink,
        };
        draw_rich_layout(dc, layout, b_origin, view, fg, np.accent, &code_ranges, &pills);
    }

    RestoreDC(dc, clip);
}

pub(crate) unsafe fn paint_rich_caret(dc: HDC, rl: &RichLayout, caret_flat: usize, view: RECT, scroll_y_log: i32, np: &NotePalette) {
    let origin = (view.left, view.top - sc(scroll_y_log, rl.scale));
    let thick = sc(2, rl.scale).max(1);
    if let Some(rc) = rl.caret_rect(caret_flat, origin, view, thick) {
        fill(dc, rc, np.accent, 0);
    }
}

pub(crate) fn line_editor_scroll_x(ed: &LineEditor, text: &str, px: i32, weight: i32, view_w: i32, focused: bool, scale: f32) -> i32 {
    if !focused {
        return 0;
    }
    let (disp, caret_ch) = ed.display_with_preedit(text);
    let caret_x = single_line_x(&disp, ui_face(), px, weight, caret_ch);
    let max_w = (view_w - sc(2, scale)).max(8);
    if caret_x > max_w { caret_x - max_w } else { 0 }
}

pub(crate) fn line_editor_hit(ed: &LineEditor, text: &str, px: i32, weight: i32, rc: RECT, focused: bool, scale: f32, x: i32) -> usize {
    let scroll_x = line_editor_scroll_x(ed, text, px, weight, rc.right - rc.left, focused, scale);
    single_line_hit(text, ui_face(), px, weight, x - rc.left + scroll_x)
}

/// Paints a single-line input (`Title` or `Search`) with selection highlight, IME preedit, and caret.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn paint_line_editor(
    dc: HDC,
    ed: &LineEditor,
    text: &str,
    placeholder: &str,
    rc: RECT,
    font: HFONT,
    px: i32,
    weight: i32,
    ink: u32,
    sec: u32,
    accent: u32,
    bg: u32,
    dark: bool,
    focused: bool,
    scale: f32,
) {
    let face = ui_face();
    let (disp, caret_ch) = if focused { ed.display_with_preedit(text) } else { (text.to_string(), 0) };
    let clip = SaveDC(dc);
    IntersectClipRect(dc, rc.left, rc.top, rc.right, rc.bottom);

    let has_sel = focused && ed.has_sel(text) && ed.preedit.is_empty();
    let (caret_x_raw, sel_xs) = if has_sel {
        let (lo, hi) = ed.sel_range(text);
        let xs = single_line_xs(&disp, face, px, weight, &[caret_ch, lo, hi]);
        (xs[0], Some((xs[1], xs[2])))
    } else if focused {
        (single_line_x(&disp, face, px, weight, caret_ch), None)
    } else {
        (0, None)
    };
    let view_w = (rc.right - rc.left - sc(2, scale)).max(8);
    let scroll_x = if focused && caret_x_raw > view_w { caret_x_raw - view_w } else { 0 };

    if let Some((lx0, lx1)) = sel_xs {
        let x0 = rc.left + lx0 - scroll_x;
        let x1 = rc.left + lx1 - scroll_x;
        let sel_bg = mix(bg, accent, if dark { 0.42 } else { 0.28 });
        let sel_rc = RECT {
            left: x0.max(rc.left),
            top: rc.top + sc(4, scale),
            right: x1.min(rc.right),
            bottom: rc.bottom - sc(4, scale),
        };
        if sel_rc.right > sel_rc.left {
            fill(dc, sel_rc, sel_bg, sc(3, scale));
        }
    }

    SelectObject(dc, font);
    let draw_rc = RECT { left: rc.left - scroll_x, top: rc.top, right: rc.right.max(rc.left + caret_x_raw + sc(32, scale)), bottom: rc.bottom };
    let (shown, fg) = if disp.is_empty() { (placeholder, sec) } else { (disp.as_str(), ink) };
    let flags = DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | if focused { 0 } else { DT_END_ELLIPSIS };
    nativebar_common::dwrite::draw_text_clipped(dc, shown, draw_rc, rc, fg, flags);

    if focused {
        let cx = (rc.left + caret_x_raw - scroll_x).clamp(rc.left, (rc.right - sc(2, scale)).max(rc.left));
        fill(dc, RECT { left: cx, top: rc.top + sc(5, scale), right: cx + sc(1, scale).max(1), bottom: rc.bottom - sc(5, scale) }, accent, 0);
    }
    RestoreDC(dc, clip);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heading_heights_and_quote_bar_width_scale_properly() {
        let doc = RichDoc::parse("# One\n## Two\n### Three\nBody\n> Quote");
        let rl = RichLayout::build(&doc, None, 280, 13, 1.0);
        assert!(rl.blocks[0].height > rl.blocks[1].height);
        assert!(rl.blocks[1].height > rl.blocks[3].height);
        for scale in [1.0, 1.25, 1.5] {
            let bar = quote_bar_rect(40, 100, 120, scale);
            assert_eq!(bar.left, 40);
            assert!(bar.right - bar.left <= sc(4, scale).max(3));
            assert_eq!(bar.bottom, 120);
        }
    }

    #[test]
    fn adjacent_quotes_use_body_spacing_and_keep_outer_margins() {
        let doc = RichDoc::parse("One\nTwo\n> First\n> Second\n> Third\nEnd");
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            let rl = RichLayout::build(&doc, None, 280, sc(13, scale), scale);
            let blocks = &rl.blocks;
            let gap = |i: usize| blocks[i + 1].top - (blocks[i].top + blocks[i].height);
            assert_eq!(gap(2), gap(0));
            assert_eq!(gap(3), gap(0));
            assert_eq!(gap(1), sc(3, scale) + sc(4, scale));
            assert_eq!(gap(4), sc(4, scale) + sc(1, scale));
        }
    }

    #[test]
    fn quote_bar_and_background_span_adjacent_lines_but_stop_at_plain_blocks() {
        let doc = RichDoc::parse("> First\n> \n> Third\n\n> Fourth\nBody\n> Last");
        let np = crate::notes::note_palette(11);
        crate::main_tests::init_gdiplus();
        for scale in [1.0, 1.5, 2.0] {
            let rl = RichLayout::build(&doc, None, 180, sc(13, scale), scale);
            let view = RECT { left: 0, top: 0, right: 180, bottom: rl.total_height };
            let mut surface = crate::surface::Surface::default();
            unsafe {
                assert!(surface.resize(null_mut(), view.right, view.bottom, true));
                fill(surface.dc, view, np.bg_top, 0);
                paint_rich_body(surface.dc, &rl, view, 0, None, false, &np, "", null_mut(), null_mut());
                let accent_at = |y| GetPixel(surface.dc, sc(1, scale), y) == np.accent;
                let background_at = |y| GetPixel(surface.dc, view.right - sc(8, scale), y);
                let blocks = &rl.blocks;
                let tint = background_at(blocks[0].top + blocks[0].height / 2);
                assert_ne!(tint, np.bg_top);
                for y in blocks[0].top + 2..blocks[2].top + blocks[2].height - 2 {
                    assert!(accent_at(y), "gap at y={y}, scale={scale}");
                    assert_eq!(background_at(y), tint, "uneven background at y={y}, scale={scale}");
                }
                for i in [3, 5] {
                    assert!(!accent_at(blocks[i].top + blocks[i].height / 2));
                    assert_eq!(background_at(blocks[i].top + blocks[i].height / 2), np.bg_top);
                    assert!(accent_at(blocks[i + 1].top + blocks[i + 1].height / 2));
                    assert_eq!(background_at(blocks[i + 1].top + blocks[i + 1].height / 2), tint);
                }

                // Scroll both ends out of view. The quote should reach, but never cross, the clip.
                fill(surface.dc, view, np.bg_top, 0);
                let clip = RECT { top: 10, bottom: 10 + blocks[1].height, ..view };
                paint_rich_body(surface.dc, &rl, clip, 24, None, false, &np, "", null_mut(), null_mut());
                assert!(!accent_at(clip.top - 1) && !accent_at(clip.bottom));
                assert_eq!(background_at(clip.top - 1), np.bg_top);
                assert_eq!(background_at(clip.bottom), np.bg_top);
                assert!((clip.top..clip.bottom).all(|y| accent_at(y) && background_at(y) == tint));
            }
        }
    }

    #[test]
    fn rich_layout_builds_and_hit_tests_checkbox_and_chars() {
        let doc = RichDoc::parse("## Head\n- [ ] Task one\nHello world");
        let rl = RichLayout::build(&doc, None, 260, 13, 1.0);
        assert_eq!(rl.blocks.len(), 3);
        let chk_b = &rl.blocks[1];
        assert!(matches!(rl.hit_test(4, chk_b.top + 4), BodyHit::Checkbox(1)));
        assert!(matches!(rl.hit_test(chk_b.text_x + 4, chk_b.top + 4), BodyHit::Char(_)));
        let (y0, y1) = rl.caret_y_span(0);
        assert!(y1 > y0);
    }

    #[test]
    fn layout_cache_reuses_rebuilds_on_rev_and_clears() {
        let mut ed = RichEditor::new();
        ed.sync_from_note(1, "Hello");
        let cache = RichLayoutCache::default();
        let a = cache.get_or_build(&ed, None, 240, 13, 1.0);
        let b = cache.get_or_build(&ed, None, 240, 13, 1.0);
        assert!(Rc::ptr_eq(&a, &b));
        ed.insert_text(" world");
        let c = cache.get_or_build(&ed, None, 240, 13, 1.0);
        assert!(!Rc::ptr_eq(&a, &c));
        cache.clear();
        assert!(cache.inner.borrow().is_none());
    }
}
