//! Shared DirectWrite rich-text view, single-line input painter, floating selection popover,
//! and in-window right-click context menu for both the taskbar Notes flyout and desktop Sticky Notes.
#![allow(unsafe_op_in_unsafe_fn)]

use super::{
    NotePalette,
    doc::{BlockKind, RichDoc, block_char_to_utf16, block_utf16_to_char, build_style_runs, mark, mark_utf16_ranges},
    editor::LineEditor,
};
use crate::{paint::fill, wide};
use std::ptr::null_mut;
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
use winrust_common::{
    dwrite::{
        BgPill, build_rich_layout, draw_rich_layout, layout_caret_pos, layout_hit_point,
        layout_range_rects, layout_size, single_line_x,
    },
    style::{mix, rgb, ui_face},
};

fn argb(c: u32, a: u8) -> u32 {
    ((a as u32) << 24) | ((c & 255) << 16) | (c & 0xFF00) | ((c >> 16) & 255)
}

fn sc(v: i32, scale: f32) -> i32 {
    ((v as f32) * scale.max(0.5)).round() as i32
}

fn pt_in(rc: RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

unsafe fn draw_round_box(dc: HDC, rc: RECT, fill_c: Option<(u32, u8)>, stroke_c: Option<(u32, u8)>, stroke_w: f32, rad: f32) {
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

        for (bi, b) in doc.blocks.iter().enumerate() {
            let (indent, top_gap, bot_gap, px, base_weight) = match b.kind {
                BlockKind::Heading => (0, sc(if bi == 0 { 0 } else { 6 }, scale), sc(4, scale), font_px + sc(2, scale).max(2), 700),
                BlockKind::Check { .. } => (sc(21, scale), sc(2, scale), sc(3, scale), font_px, 400),
                BlockKind::Bullet => (sc(16, scale), sc(1, scale), sc(3, scale), font_px, 400),
                BlockKind::Numbered => (sc(20, scale), sc(1, scale), sc(3, scale), font_px, 400),
                BlockKind::Quote => (sc(11, scale), sc(3, scale), sc(4, scale), font_px, 400),
                BlockKind::Paragraph => (0, sc(1, scale), sc(3, scale), font_px, 400),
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
            let force_bold = b.kind == BlockKind::Heading;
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
        winrust_common::dwrite::draw_text_clipped(
            dc, placeholder,
            RECT { left: origin.0, top: origin.1 + sc(1, rl.scale), right: view.right, bottom: view.bottom },
            view, np.sec, DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
        );
        if focused && let Some(caret) = rl.caret_rect(0, origin, view, sc(1, rl.scale).max(1)) {
            fill(dc, caret, np.accent, 0);
        }
        RestoreDC(dc, clip);
        return;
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
                    winrust_common::dwrite::draw_text(dc, "✓", box_rc, np.on_accent, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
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
                winrust_common::dwrite::draw_text(dc, &lbl, nrc, np.sec, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            BlockKind::Quote => {
                let bar = RECT {
                    left: origin.0 + sc(1, rl.scale),
                    top: bt + sc(2, rl.scale),
                    right: origin.0 + sc(4, rl.scale).max(origin.0 + 3),
                    bottom: (bb - sc(2, rl.scale)).max(bt + sc(4, rl.scale)),
                };
                fill(dc, bar, np.accent, sc(2, rl.scale));
            }
            BlockKind::Heading | BlockKind::Paragraph => {}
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
    focused: bool,
    scale: f32,
) {
    let face = ui_face();
    let (disp, caret_ch) = if focused { ed.display_with_preedit(text) } else { (text.to_string(), 0) };
    let clip = SaveDC(dc);
    IntersectClipRect(dc, rc.left, rc.top, rc.right, rc.bottom);

    let caret_x_raw = single_line_x(&disp, face, px, weight, caret_ch);
    let view_w = (rc.right - rc.left - sc(2, scale)).max(8);
    let scroll_x = if focused && caret_x_raw > view_w { caret_x_raw - view_w } else { 0 };

    if focused && ed.has_sel(text) && ed.preedit.is_empty() {
        let (lo, hi) = ed.sel_range(text);
        let x0 = rc.left + single_line_x(&disp, face, px, weight, lo) - scroll_x;
        let x1 = rc.left + single_line_x(&disp, face, px, weight, hi) - scroll_x;
        let sel_bg = mix(accent, rgb(255, 255, 255), 0.72);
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
    winrust_common::dwrite::draw_text_clipped(dc, shown, draw_rc, rc, fg, flags);

    if focused {
        let cx = (rc.left + caret_x_raw - scroll_x).clamp(rc.left, (rc.right - sc(2, scale)).max(rc.left));
        fill(dc, RECT { left: cx, top: rc.top + sc(5, scale), right: cx + sc(1, scale).max(1), bottom: rc.bottom - sc(5, scale) }, accent, 0);
    }
    RestoreDC(dc, clip);
}

/// Floating selection format popover buttons (minimal: B/I/U/S/Highlight | Copy).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PopAct {
    Mark(u8),
    Copy,
}

pub(crate) struct SelectionPopover {
    pub(crate) frame: RECT,
    pub(crate) items: Vec<(RECT, PopAct, &'static str)>,
}

pub(crate) fn compute_selection_popover(anchor: (i32, i32), bounds: RECT, scale: f32) -> SelectionPopover {
    let btn_w = sc(24, scale);
    let copy_w = sc(40, scale);
    let h = sc(28, scale);
    let pad = sc(4, scale);
    let gap = sc(2, scale);
    let div_w = sc(7, scale);
    let total_w = pad * 2 + btn_w * 5 + gap * 4 + div_w + copy_w;
    let margin = sc(6, scale);
    let left = (anchor.0 - total_w / 2).clamp(bounds.left + 4, (bounds.right - total_w - 4).max(bounds.left + 4));
    let above_top = anchor.1 - h - margin;
    let top = if above_top >= bounds.top + 4 {
        above_top
    } else {
        (anchor.1 + sc(22, scale)).min((bounds.bottom - h - 4).max(bounds.top + 4))
    };
    let frame = RECT { left, top, right: left + total_w, bottom: top + h };
    let mut x = left + pad;
    let mut items = Vec::with_capacity(6);
    for (act, lbl) in [
        (PopAct::Mark(mark::BOLD), "B"),
        (PopAct::Mark(mark::ITALIC), "I"),
        (PopAct::Mark(mark::UNDERLINE), "U"),
        (PopAct::Mark(mark::STRIKE), "S"),
        (PopAct::Mark(mark::HIGHLIGHT), "H"),
    ] {
        items.push((RECT { left: x, top: top + sc(2, scale), right: x + btn_w, bottom: top + h - sc(2, scale) }, act, lbl));
        x += btn_w + gap;
    }
    x += div_w;
    items.push((RECT { left: x, top: top + sc(2, scale), right: x + copy_w, bottom: top + h - sc(2, scale) }, PopAct::Copy, t!("Коп.", "Copy", zh: "复制")));
    SelectionPopover { frame, items }
}

pub(crate) fn hit_selection_popover(pop: &SelectionPopover, x: i32, y: i32) -> Option<PopAct> {
    if !pt_in(pop.frame, x, y) {
        return None;
    }
    pop.items.iter().find(|(rc, _, _)| pt_in(*rc, x, y)).map(|(_, act, _)| *act)
}

pub(crate) unsafe fn paint_selection_popover(
    dc: HDC,
    pop: &SelectionPopover,
    np: &NotePalette,
    active_marks: u8,
    hover: Option<PopAct>,
    scale: f32,
) {
    let bg = if np.dark { mix(np.head_bg, rgb(255, 255, 255), 0.06) } else { rgb(255, 255, 255) };
    let shadow = RECT { left: pop.frame.left + 1, top: pop.frame.top + sc(2, scale), right: pop.frame.right + 1, bottom: pop.frame.bottom + sc(2, scale) };
    draw_round_box(dc, shadow, Some((rgb(0, 0, 0), if np.dark { 75 } else { 28 })), None, 1.0, sc(9, scale) as f32);
    draw_round_box(dc, pop.frame, Some((bg, 252)), Some((np.border, 255)), 1.0, sc(8, scale) as f32);

    let face = ui_face();
    let f_norm = CreateFontW(-sc(11, scale), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    let f_ital = CreateFontW(-sc(11, scale), 0, 0, 0, 600, 1, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    for &(rc, act, lbl) in &pop.items {
        let is_on = matches!(act, PopAct::Mark(b) if active_marks & b != 0);
        let is_hov = hover == Some(act);
        if act == PopAct::Copy {
            fill(dc, rc, if is_hov { mix(np.accent, rgb(255, 255, 255), 0.12) } else { np.accent }, sc(6, scale));
            SelectObject(dc, f_norm);
            winrust_common::dwrite::draw_text(dc, lbl, rc, np.on_accent, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            continue;
        }
        if is_on {
            fill(dc, rc, mix(bg, np.accent, 0.2), sc(5, scale));
        } else if is_hov {
            fill(dc, rc, mix(bg, np.ink, 0.08), sc(5, scale));
        }
        let is_hl = act == PopAct::Mark(mark::HIGHLIGHT);
        let fg = if is_on { np.accent } else if is_hl { rgb(180, 130, 12) } else { np.ink };
        SelectObject(dc, if act == PopAct::Mark(mark::ITALIC) { f_ital } else { f_norm });
        winrust_common::dwrite::draw_text(dc, lbl, rc, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        if act == PopAct::Mark(mark::UNDERLINE) {
            let y = rc.bottom - sc(5, scale);
            fill(dc, RECT { left: rc.left + sc(7, scale), top: y, right: rc.right - sc(7, scale), bottom: y + 1 }, fg, 0);
        } else if act == PopAct::Mark(mark::STRIKE) {
            let y = (rc.top + rc.bottom) / 2;
            fill(dc, RECT { left: rc.left + sc(6, scale), top: y, right: rc.right - sc(6, scale), bottom: y + 1 }, fg, 0);
        } else if is_hl {
            let bar = RECT { left: rc.left + sc(5, scale), top: rc.bottom - sc(5, scale), right: rc.right - sc(5, scale), bottom: rc.bottom - sc(2, scale) };
            fill(dc, bar, if np.dark { rgb(245, 200, 75) } else { rgb(255, 224, 92) }, 2);
        }
    }
    winrust_common::dwrite::flush_text_frame();
    DeleteObject(f_norm);
    DeleteObject(f_ital);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CtxAct {
    Cut,
    Copy,
    Paste,
    SelectAll,
    ClearFmt,
}

pub(crate) struct EditorCtxMenu {
    pub(crate) frame: RECT,
    pub(crate) items: Vec<(RECT, CtxAct, String, &'static str, bool)>, // (rc, act, label, hint, enabled)
}

impl EditorCtxMenu {
    pub(crate) fn open(pt: (i32, i32), bounds: RECT, has_sel: bool, sel_chars: usize, for_body: bool, scale: f32) -> Self {
        let copy_lbl = if has_sel {
            tf!("Коп. ({sel_chars})", "Copy ({sel_chars})", zh: "复制选中 ({sel_chars})")
        } else {
            t!("Копировать всё", "Copy All", zh: "复制全文").to_string()
        };
        let mut defs: Vec<(CtxAct, String, &'static str, bool)> = vec![
            (CtxAct::Cut, t!("Вырезать", "Cut", zh: "剪切").to_string(), "Ctrl+X", has_sel),
            (CtxAct::Copy, copy_lbl, "Ctrl+C", true),
            (CtxAct::Paste, t!("Вставить", "Paste", zh: "粘贴").to_string(), "Ctrl+V", true),
            (CtxAct::SelectAll, t!("Выбрать всё", "Select All", zh: "全选").to_string(), "Ctrl+A", true),
        ];
        if for_body {
            defs.push((CtxAct::ClearFmt, t!("Сброс формата", "Clear Format", zh: "清除格式").to_string(), "Tx", true));
        }
        let w = sc(168, scale);
        let row_h = sc(26, scale);
        let pad = sc(4, scale);
        let h = pad * 2 + row_h * defs.len() as i32;
        let left = pt.0.clamp(bounds.left + 4, (bounds.right - w - 4).max(bounds.left + 4));
        let top = pt.1.clamp(bounds.top + 4, (bounds.bottom - h - 4).max(bounds.top + 4));
        let frame = RECT { left, top, right: left + w, bottom: top + h };
        let items = defs
            .into_iter()
            .enumerate()
            .map(|(i, (act, lbl, hint, en))| {
                let y = top + pad + i as i32 * row_h;
                (RECT { left: left + pad, top: y, right: left + w - pad, bottom: y + row_h }, act, lbl, hint, en)
            })
            .collect();
        Self { frame, items }
    }

    pub(crate) fn hit(&self, x: i32, y: i32) -> Option<CtxAct> {
        if !pt_in(self.frame, x, y) {
            return None;
        }
        self.items.iter().find(|(rc, _, _, _, en)| *en && pt_in(*rc, x, y)).map(|(_, act, _, _, _)| *act)
    }

    pub(crate) unsafe fn paint(&self, dc: HDC, np: &NotePalette, hover: Option<CtxAct>, scale: f32) {
        let bg = if np.dark { mix(np.head_bg, rgb(255, 255, 255), 0.06) } else { rgb(255, 255, 255) };
        let shadow = RECT { left: self.frame.left + 2, top: self.frame.top + sc(3, scale), right: self.frame.right + 2, bottom: self.frame.bottom + sc(3, scale) };
        draw_round_box(dc, shadow, Some((rgb(0, 0, 0), if np.dark { 85 } else { 32 })), None, 1.0, sc(9, scale) as f32);
        draw_round_box(dc, self.frame, Some((bg, 254)), Some((np.border, 255)), 1.0, sc(8, scale) as f32);

        let f_lbl = CreateFontW(-sc(11, scale), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
        SelectObject(dc, f_lbl);
        for (rc, act, lbl, hint, enabled) in &self.items {
            if *enabled && hover == Some(*act) {
                fill(dc, *rc, mix(bg, np.accent, 0.14), sc(5, scale));
            }
            let fg = if !*enabled { mix(np.sec, bg, 0.4) } else { np.ink };
            let hfg = mix(np.sec, bg, if *enabled { 0.1 } else { 0.45 });
            let lrc = RECT { left: rc.left + sc(8, scale), right: rc.right - sc(50, scale), ..*rc };
            let hrc = RECT { left: rc.right - sc(52, scale), right: rc.right - sc(8, scale), ..*rc };
            winrust_common::dwrite::draw_text(dc, lbl, lrc, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            winrust_common::dwrite::draw_text(dc, hint, hrc, hfg, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
        winrust_common::dwrite::flush_text_frame();
        DeleteObject(f_lbl);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_popover_and_context_menu_stay_inside_bounds() {
        let bounds = RECT { left: 0, top: 0, right: 320, bottom: 260 };
        let pop = compute_selection_popover((310, 8), bounds, 1.0);
        assert!(pop.frame.left >= bounds.left && pop.frame.right <= bounds.right);
        assert!(pop.frame.top >= bounds.top && pop.frame.bottom <= bounds.bottom);
        assert_eq!(pop.items.len(), 6);
        let first = pop.items[0].0;
        assert_eq!(hit_selection_popover(&pop, (first.left + first.right) / 2, (first.top + first.bottom) / 2), Some(PopAct::Mark(mark::BOLD)));

        let ctx = EditorCtxMenu::open((300, 240), bounds, false, 0, true, 1.0);
        assert!(ctx.frame.left >= bounds.left && ctx.frame.right <= bounds.right);
        assert!(ctx.frame.top >= bounds.top && ctx.frame.bottom <= bounds.bottom);
        assert_eq!(ctx.items.len(), 5);
        // Cut is disabled when there is no selection.
        let cut_rc = ctx.items[0].0;
        assert_eq!(ctx.hit((cut_rc.left + cut_rc.right) / 2, (cut_rc.top + cut_rc.bottom) / 2), None);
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
}
