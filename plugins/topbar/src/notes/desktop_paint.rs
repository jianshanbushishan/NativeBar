//! Painting helpers for native floating desktop Sticky Notes (`desktop.rs`).
//! Uses shared `rich_view` for DirectWrite rich-text body, single-line title editing,
//! floating selection popover, and in-window context menu.
#![allow(unsafe_op_in_unsafe_fn)]

use super::{
    ACCENT_H, FOOT_H, Focus, HEAD_H, Hit, WinState,
    desktop_input::{FOOT_MARKS, body_layout, body_rect, body_top, foot_copy_rect, foot_del_rect, foot_fmt_rect, popover_for, swatch_rect, title_rect},
};
use crate::{
    bar_state::GOOD,
    notes::{
        StickyNote, doc::mark, length_error, note_palette,
        rich_view::{paint_line_editor, paint_rich_body, paint_rich_caret, paint_selection_popover},
    },
    paint::fill,
    wide,
};
use std::{mem::zeroed, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Gdi::*,
        GdiPlus::{
            FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC,
            GdipCreateLineBrushFromRectWithAngle, GdipCreatePath, GdipCreatePen1,
            GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath,
            GdipDeletePen, GdipDrawLine, GdipDrawPath, GdipFillEllipse,
            GdipSetPenEndCap, GdipSetPenStartCap, GdipSetPixelOffsetMode, GdipSetSmoothingMode,
            GpBrush, GpGraphics, GpLineGradient, GpPath, GpPen, GpSolidFill, LineCapRound,
            PixelOffsetModeHalf, RectF, SmoothingModeAntiAlias, UnitPixel, WrapModeTileFlipXY,
        },
    },
};
use winrust_common::style::{COLOR_PRESETS, mix, rgb, style, ui_face};

fn argb(c: u32, a: u8) -> u32 {
    ((a as u32) << 24) | ((c & 255) << 16) | (c & 0xFF00) | ((c >> 16) & 255)
}

unsafe fn draw_grad(dc: HDC, rc: RECT, c0: u32, c1: u32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() { fill(dc, rc, c0, 0); return; }
    let rf = RectF { X: rc.left as f32, Y: rc.top as f32, Width: (rc.right - rc.left) as f32, Height: (rc.bottom - rc.top) as f32 };
    let mut br: *mut GpLineGradient = null_mut();
    if GdipCreateLineBrushFromRectWithAngle(&rf, argb(c0, 255), argb(c1, 255), 90.0, 0, WrapModeTileFlipXY, &mut br) == 0 && !br.is_null() {
        windows_sys::Win32::Graphics::GdiPlus::GdipFillRectangle(g, br as *mut GpBrush, rf.X, rf.Y, rf.Width, rf.Height);
        GdipDeleteBrush(br as *mut GpBrush);
    } else {
        fill(dc, rc, c0, 0);
    }
    GdipDeleteGraphics(g);
}

unsafe fn draw_round_outline(dc: HDC, rc: RECT, stroke_c: u32, stroke_w: f32, diam: f32) {
    let (w, h) = ((rc.right - rc.left) as f32, (rc.bottom - rc.top) as f32);
    if w <= 1.0 || h <= 1.0 { return; }
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() { return; }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path) == 0 && !path.is_null() {
        let d = diam.min(w).min(h).max(1.0);
        let (x, y) = (rc.left as f32, rc.top as f32);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(stroke_c, 255), stroke_w, UnitPixel, &mut pen) == 0 && !pen.is_null() {
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }
    GdipDeleteGraphics(g);
}

unsafe fn draw_dot(dc: HDC, cx: i32, cy: i32, r: i32, col: u32, ring: Option<u32>) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() { return; }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    if let Some(rc) = ring {
        let mut pen: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(rc, 255), 1.8, UnitPixel, &mut pen) == 0 && !pen.is_null() {
            windows_sys::Win32::Graphics::GdiPlus::GdipDrawEllipse(g, pen, (cx - r - 2) as f32, (cy - r - 2) as f32, ((r + 2) * 2) as f32, ((r + 2) * 2) as f32);
            GdipDeletePen(pen);
        }
    }
    let mut br: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(argb(col, 255), &mut br) == 0 && !br.is_null() {
        GdipFillEllipse(g, br as *mut GpBrush, (cx - r) as f32, (cy - r) as f32, (r * 2) as f32, (r * 2) as f32);
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
}

unsafe fn create_dib_backbuffer(wdc: HDC, w: i32, h: i32) -> HBITMAP {
    let mut bmi: BITMAPINFO = zeroed();
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = w.max(1);
    bmi.bmiHeader.biHeight = -h.max(1);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut bits = null_mut();
    let dib = CreateDIBSection(wdc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !dib.is_null() { dib } else { CreateCompatibleBitmap(wdc, w, h) }
}

pub(super) unsafe fn paint_note(_hw: HWND, wdc: HDC, cr: RECT, s: &WinState, note: &StickyNote) {
    let (w, h) = (cr.right, cr.bottom);
    if w <= 0 || h <= 0 { return; }

    let dc = CreateCompatibleDC(wdc);
    if dc.is_null() { return; }
    let bmp = create_dib_backbuffer(wdc, w, h);
    if bmp.is_null() { DeleteDC(dc); return; }
    let ob = SelectObject(dc, bmp);
    let np = note_palette(note.color);
    let face = ui_face();
    let gface = winrust_common::style::icon_face();
    let f_semi = CreateFontW(-s.sc(12), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    let f_bold = CreateFontW(-s.sc(11), 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    let f_ital = CreateFontW(-s.sc(11), 0, 0, 0, 600, 1, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    let f_body = CreateFontW(-s.sc(12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    let f_tiny = CreateFontW(-s.sc(10), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    let f_ico = CreateFontW(-s.sc(12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(gface).as_ptr());
    SetBkMode(dc, TRANSPARENT as i32);

    draw_grad(dc, cr, np.bg_top, np.bg_bot);
    fill(dc, RECT { left: 0, top: 0, right: w, bottom: s.sc(ACCENT_H) }, np.accent, 0);
    let head_rc = RECT { left: 0, top: s.sc(ACCENT_H), right: w, bottom: s.sc(ACCENT_H + HEAD_H) };
    fill(dc, head_rc, np.head_bg, 0);

    let hover_bg = mix(np.head_bg, np.ink, 0.12);
    let new_rc = RECT { left: s.sc(6), top: s.sc(ACCENT_H + 5), right: s.sc(30), bottom: s.sc(ACCENT_H + 29) };
    if s.hover == Hit::New { fill(dc, new_rc, hover_bg, s.sc(8)); }

    let tuck_l = w - s.sc(28);
    let fold_l = tuck_l - s.sc(24);
    let pin_l = fold_l - s.sc(24);
    let col_l = pin_l - s.sc(24);
    let btn_top = s.sc(ACCENT_H + 5);
    let btn_bot = s.sc(ACCENT_H + 29);
    let head_btns = [
        (Hit::ColorBtn, col_l, "\u{E790}", s.color_open, if s.color_open { np.accent } else { np.sec }),
        (Hit::PinTop, pin_l, "\u{E718}", note.always_on_top, if note.always_on_top { np.accent } else { np.sec }),
        (Hit::Fold, fold_l, if note.folded { "\u{E70D}" } else { "\u{E70E}" }, false, np.sec),
        (Hit::Tuck, tuck_l, "\u{E711}", false, np.sec),
    ];
    for &(hit, left, _, active, _) in &head_btns {
        let rc = RECT { left, top: btn_top, right: left + s.sc(24), bottom: btn_bot };
        if active { fill(dc, rc, mix(np.head_bg, np.accent, 0.22), s.sc(8)); }
        else if s.hover == hit { fill(dc, rc, hover_bg, s.sc(8)); }
    }

    // Header icons
    SelectObject(dc, f_ico);
    winrust_common::dwrite::draw_text(dc, "\u{E710}", new_rc, np.ink, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    for (_, left, glyph, _, col) in head_btns {
        let rc = RECT { left, top: btn_top, right: left + s.sc(24), bottom: btn_bot };
        winrust_common::dwrite::draw_text(dc, glyph, rc, col, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    }

    // Title with full mouse selection & caret
    let tr = title_rect(s, w);
    paint_line_editor(
        dc, &s.title_ed, &note.title,
        t!("Без заголовка", "Untitled note", zh: "无标题便笺"),
        tr, f_semi, s.sc(12), 600, np.ink, np.sec, np.accent, s.focus == Focus::Title, s.scale,
    );

    if !note.folded {
        if s.color_open {
            let pal_rc = RECT { left: 0, top: s.sc(ACCENT_H + HEAD_H), right: w, bottom: body_top(s) };
            fill(dc, pal_rc, np.head_bg, 0);
            fill(dc, RECT { left: 0, top: pal_rc.bottom - 1, right: w, bottom: pal_rc.bottom }, np.border, 0);
            for (idx, pr) in COLOR_PRESETS.iter().enumerate() {
                let rc = swatch_rect(s, w, idx);
                let active = note.color as usize == idx;
                draw_dot(dc, (rc.left + rc.right) / 2, (rc.top + rc.bottom) / 2, s.sc(7), pr.accent, active.then_some(np.ink));
            }
        }

        // Rich-text body
        let brc = body_rect(s, w, h);
        let rl = body_layout(s, brc.right - brc.left);
        let sel = (s.focus == Focus::Body && s.body_ed.has_sel()).then(|| s.body_ed.sel_range());
        paint_rich_body(
            dc, &rl, brc, s.scroll_y, sel, s.focus == Focus::Body, &np,
            t!("Записать мысль…", "Jot down a note…", zh: "随手记点什么… 支持 # / [] / - / > / `代码`"),
            f_body, f_tiny,
        );
        if s.focus == Focus::Body && sel.is_none() {
            paint_rich_caret(dc, &rl, s.body_ed.cursor, brc, s.scroll_y, &np);
        }

        // Compact footer: B/I/U/S/HL + selection-aware Copy + Delete + Resize grip
        let foot_top = h - s.sc(FOOT_H);
        fill(dc, RECT { left: 0, top: foot_top, right: w, bottom: foot_top + 1 }, np.border, 0);
        let active_marks = if s.focus == Focus::Body { s.body_ed.active_marks() } else { 0 };
        let labels = ["B", "I", "U", "S", "H"];
        for (i, &bit) in FOOT_MARKS.iter().enumerate() {
            let rc = foot_fmt_rect(s, h, i);
            let on = active_marks & bit != 0;
            if on { fill(dc, rc, mix(np.bg_bot, np.accent, 0.22), s.sc(5)); }
            else if s.hover == Hit::FormatBtn(bit) { fill(dc, rc, hover_bg, s.sc(5)); }
            let is_hl = bit == mark::HIGHLIGHT;
            let fg = if on { np.accent } else if is_hl { rgb(180, 130, 12) } else { np.sec };
            SelectObject(dc, if bit == mark::ITALIC { f_ital } else { f_bold });
            winrust_common::dwrite::draw_text(dc, labels[i], rc, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            if bit == mark::UNDERLINE {
                let y = rc.bottom - s.sc(5);
                fill(dc, RECT { left: rc.left + s.sc(6), top: y, right: rc.right - s.sc(6), bottom: y + 1 }, fg, 0);
            } else if bit == mark::STRIKE {
                let y = (rc.top + rc.bottom) / 2;
                fill(dc, RECT { left: rc.left + s.sc(5), top: y, right: rc.right - s.sc(5), bottom: y + 1 }, fg, 0);
            } else if is_hl {
                let bar = RECT { left: rc.left + s.sc(4), top: rc.bottom - s.sc(5), right: rc.right - s.sc(4), bottom: rc.bottom - s.sc(2) };
                fill(dc, bar, if np.dark { rgb(245, 200, 75) } else { rgb(255, 224, 92) }, 2);
            }
        }

        let copy_rc = foot_copy_rect(s, w, h);
        let del_rc = foot_del_rect(s, w, h);
        if s.hover == Hit::Copy { fill(dc, copy_rc, hover_bg, s.sc(6)); }
        if s.hover == Hit::Delete { fill(dc, del_rc, mix(np.bg_bot, rgb(220, 68, 68), 0.2), s.sc(6)); }
        SelectObject(dc, f_tiny);
        let sel_len = if s.focus == Focus::Body { s.body_ed.selected_len() } else { 0 };
        let cp_lbl = if s.copied {
            t!("ОК", "Copied", zh: "已复制").to_string()
        } else if s.too_long {
            length_error().to_string()
        } else if sel_len > 0 {
            tf!("({sel_len})", "({sel_len})", zh: "复制({sel_len})")
        } else {
            t!("Коп.", "Copy", zh: "复制").to_string()
        };
        winrust_common::dwrite::draw_text(dc, &cp_lbl, copy_rc, if s.copied { GOOD } else { np.sec }, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, f_ico);
        winrust_common::dwrite::draw_text(dc, "\u{E74D}", del_rc, np.sec, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

        // Resize grip
        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb(np.sec, 140), 1.3, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipSetPenStartCap(pen, LineCapRound);
                GdipSetPenEndCap(pen, LineCapRound);
                GdipDrawLine(g, pen, (w - s.sc(5)) as f32, (h - s.sc(12)) as f32, (w - s.sc(12)) as f32, (h - s.sc(5)) as f32);
                GdipDrawLine(g, pen, (w - s.sc(5)) as f32, (h - s.sc(8)) as f32, (w - s.sc(8)) as f32, (h - s.sc(5)) as f32);
                GdipDeletePen(pen);
            }
            GdipDeleteGraphics(g);
        }

        // Floating selection popover (above selected text)
        if let Some(pop) = popover_for(s, w, h) {
            paint_selection_popover(dc, &pop, &np, s.body_ed.active_marks(), s.pop_hover, s.scale);
        }
        // In-window right-click context menu
        if let Some(ref menu) = s.ctx_menu {
            menu.paint(dc, &np, s.ctx_hover, s.scale);
        }
    }

    let rim = RECT { left: 0, top: 0, right: w - 1, bottom: h - 1 };
    draw_round_outline(dc, rim, np.border, 1.0, if style().square() { 0.0 } else { s.sc(16) as f32 });

    BitBlt(wdc, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    SelectObject(dc, ob);
    DeleteObject(f_semi); DeleteObject(f_bold); DeleteObject(f_ital);
    DeleteObject(f_body); DeleteObject(f_tiny); DeleteObject(f_ico);
    DeleteObject(bmp); DeleteDC(dc);
}
