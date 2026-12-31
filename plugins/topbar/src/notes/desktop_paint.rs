//! Painting helpers for native floating desktop Sticky Notes (`desktop.rs`).
#![allow(unsafe_op_in_unsafe_fn)]

use super::{
    ACCENT_H, CHECK_ROW_H, FOOT_H, Focus, HEAD_H, Hit, WinState, body_top, swatch_rect,
};
use crate::{
    bar_state::GOOD,
    notes::{BODY_FLAGS, is_checklist, length_error, note_palette, parse_checklist},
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
            GdipDeletePen, GdipDrawLine, GdipDrawPath, GdipFillEllipse, GdipFillPath,
            GdipSetPenEndCap, GdipSetPenStartCap, GdipSetPixelOffsetMode, GdipSetSmoothingMode,
            GpBrush, GpGraphics, GpLineGradient, GpPath, GpPen, GpSolidFill, LineCapRound,
            PixelOffsetModeHalf, RectF, SmoothingModeAntiAlias, UnitPixel, WrapModeTileFlipXY,
        },
    },
};
use winrust_common::style::{COLOR_PRESETS, mix, rgb, style, ui_face};
use crate::notes::StickyNote;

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

unsafe fn draw_round_outline(dc: HDC, rc: RECT, fill_c: Option<u32>, stroke_c: Option<u32>, stroke_w: f32, diam: f32) {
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
        if let Some(fc) = fill_c {
            let mut br: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb(fc, 255), &mut br) == 0 && !br.is_null() {
                GdipFillPath(g, br as *mut GpBrush, path);
                GdipDeleteBrush(br as *mut GpBrush);
            }
        }
        if let Some(sc_col) = stroke_c {
            let mut pen: *mut GpPen = null_mut();
            if GdipCreatePen1(argb(sc_col, 255), stroke_w, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipDrawPath(g, pen, path);
                GdipDeletePen(pen);
            }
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
    let f_body = CreateFontW(-s.sc(12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
    let f_tiny = CreateFontW(-s.sc(11), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(face).as_ptr());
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
        let bt = body_top(s);
        let foot_top = h - s.sc(FOOT_H);
        if is_checklist(&note.content) {
            let clip = SaveDC(dc);
            IntersectClipRect(dc, 0, bt, w, foot_top);
            let items = parse_checklist(&note.content);
            for (i, (done, _)) in items.iter().enumerate() {
                let offset = 6 + i as i32 * CHECK_ROW_H - s.scroll_y;
                let row_t = bt + s.sc(offset);
                let row_b = bt + s.sc(offset + CHECK_ROW_H);
                if row_b <= bt || row_t >= foot_top { continue; }
                let box_rc = RECT { left: s.sc(12), top: row_t + s.sc(6), right: s.sc(26), bottom: row_t + s.sc(20) };
                if *done {
                    draw_round_outline(dc, box_rc, Some(np.accent), None, 1.0, s.sc(14) as f32);
                } else {
                    draw_round_outline(dc, box_rc, None, Some(np.sec), 1.4, s.sc(14) as f32);
                }
            }
            RestoreDC(dc, clip);
        }

        // Footer bar backgrounds & resize grip
        fill(dc, RECT { left: 0, top: foot_top, right: w, bottom: foot_top + 1 }, np.border, 0);
        let mode_rc = RECT { left: s.sc(8), top: foot_top + s.sc(4), right: s.sc(58), bottom: h - s.sc(4) };
        let copy_rc = RECT { left: s.sc(62), top: foot_top + s.sc(4), right: s.sc(118), bottom: h - s.sc(4) };
        let del_rc = RECT { left: w - s.sc(42), top: foot_top + s.sc(4), right: w - s.sc(18), bottom: h - s.sc(4) };
        if s.hover == Hit::ModeToggle { fill(dc, mode_rc, hover_bg, s.sc(6)); }
        if s.hover == Hit::Copy { fill(dc, copy_rc, hover_bg, s.sc(6)); }
        if s.hover == Hit::Delete { fill(dc, del_rc, mix(np.bg_bot, rgb(220, 68, 68), 0.2), s.sc(6)); }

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
    }

    // Batched DirectWrite text pass for crisp rendering and low paint cost.
    winrust_common::dwrite::begin_text_frame(dc, w, h);
    SelectObject(dc, f_ico);
    winrust_common::dwrite::draw_text(dc, "\u{E710}", new_rc, np.ink, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    for (_, left, glyph, _, col) in head_btns {
        let rc = RECT { left, top: btn_top, right: left + s.sc(24), bottom: btn_bot };
        winrust_common::dwrite::draw_text(dc, glyph, rc, col, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    }

    let title_rc = RECT { left: s.sc(34), top: s.sc(ACCENT_H), right: col_l - s.sc(6), bottom: s.sc(ACCENT_H + HEAD_H) };
    SelectObject(dc, f_semi);
    let shown_title = if s.focus == Focus::Title && !s.preedit.is_empty() {
        format!("{}{}", note.title, s.preedit)
    } else if note.title.is_empty() {
        t!("Без заголовка", "Untitled note", zh: "无标题便笺").to_string()
    } else {
        note.title.clone()
    };
    let t_col = if note.title.is_empty() && s.preedit.is_empty() { np.sec } else { np.ink };
    winrust_common::dwrite::draw_text(dc, &shown_title, title_rc, t_col, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

    let mut pending_caret: Option<RECT> = None;
    let mut pending_strikes: Vec<RECT> = Vec::new();
    if s.focus == Focus::Title {
        let (tw, _) = winrust_common::dwrite::measure_text(dc, if note.title.is_empty() { &s.preedit } else { &shown_title }, 0, DT_SINGLELINE | DT_NOPREFIX);
        let cx = (title_rc.left + tw + 1).min(title_rc.right);
        pending_caret = Some(RECT { left: cx, top: s.sc(ACCENT_H + 9), right: cx + s.sc(1).max(1), bottom: s.sc(ACCENT_H + HEAD_H - 9) });
    }

    if !note.folded {
        let bt = body_top(s);
        let foot_top = h - s.sc(FOOT_H);
        let clip = SaveDC(dc);
        IntersectClipRect(dc, 0, bt, w, foot_top);
        SelectObject(dc, f_body);
        if is_checklist(&note.content) {
            let items = parse_checklist(&note.content);
            for (i, (done, text)) in items.iter().enumerate() {
                let offset = 6 + i as i32 * CHECK_ROW_H - s.scroll_y;
                let row_t = bt + s.sc(offset);
                let row_b = bt + s.sc(offset + CHECK_ROW_H);
                if row_b <= bt || row_t >= foot_top { continue; }
                let box_rc = RECT { left: s.sc(12), top: row_t + s.sc(6), right: s.sc(26), bottom: row_t + s.sc(20) };
                if *done {
                    SelectObject(dc, f_tiny);
                    winrust_common::dwrite::draw_text(dc, "✓", box_rc, np.on_accent, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                    SelectObject(dc, f_body);
                }
                let tx_rc = RECT { left: s.sc(34), top: row_t, right: w - s.sc(12), bottom: row_b };
                let focused = s.focus == Focus::Check(i);
                let shown = if focused && !s.preedit.is_empty() { format!("{text}{}", s.preedit) } else { text.clone() };
                let fg = if *done { mix(np.sec, np.bg_top, 0.35) } else { np.ink };
                winrust_common::dwrite::draw_text(dc, &shown, tx_rc, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
                if *done && !text.is_empty() {
                    let (tw, _) = winrust_common::dwrite::measure_text(dc, text, 0, DT_SINGLELINE | DT_NOPREFIX);
                    let mid = (row_t + row_b) / 2;
                    pending_strikes.push(RECT { left: tx_rc.left, top: mid, right: (tx_rc.left + tw).min(tx_rc.right), bottom: mid + 1 });
                }
                if focused && row_t >= bt && row_b <= foot_top {
                    let (tw, _) = winrust_common::dwrite::measure_text(dc, &shown, 0, DT_SINGLELINE | DT_NOPREFIX);
                    let cx = (tx_rc.left + tw + 1).min(tx_rc.right);
                    pending_caret = Some(RECT { left: cx, top: row_t + s.sc(6), right: cx + s.sc(1).max(1), bottom: row_b - s.sc(6) });
                }
            }
        } else {
            let shown = s.plain_text(note);
            let metrics = s.plain_metrics(&shown, w);
            let view = RECT { left: s.sc(12), top: bt, right: w - s.sc(12), bottom: foot_top };
            let top = bt + s.sc(8) - s.sc(s.scroll_y);
            let pad = RECT { top, bottom: foot_top.max(top + metrics.height), ..view };
            let (text, color) = if shown.is_empty() {
                (t!("Записать мысль…", "Jot down a note…", zh: "随手记点什么…"), np.sec)
            } else {
                (shown.as_str(), np.ink)
            };
            winrust_common::dwrite::draw_text_clipped(dc, text, pad, view, color, BODY_FLAGS);
            if s.focus == Focus::Body {
                pending_caret = metrics.caret(pad, view, s.sc(1).max(1));
            }
        }
        RestoreDC(dc, clip);

        let mode_rc = RECT { left: s.sc(8), top: foot_top + s.sc(4), right: s.sc(58), bottom: h - s.sc(4) };
        let copy_rc = RECT { left: s.sc(62), top: foot_top + s.sc(4), right: s.sc(118), bottom: h - s.sc(4) };
        let del_rc = RECT { left: w - s.sc(42), top: foot_top + s.sc(4), right: w - s.sc(18), bottom: h - s.sc(4) };
        SelectObject(dc, f_tiny);
        let cl_lbl = if is_checklist(&note.content) { t!("Текст", "Text", zh: "文本") } else { t!("Список", "List", zh: "清单") };
        winrust_common::dwrite::draw_text(dc, cl_lbl, mode_rc, if is_checklist(&note.content) { np.accent } else { np.sec }, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        if s.too_long {
            let error = RECT { left: copy_rc.right, right: del_rc.left, ..copy_rc };
            winrust_common::dwrite::draw_text(dc, length_error(), error, np.ink, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        }
        let cp_lbl = if s.copied { t!("ОК", "Copied", zh: "已复制") } else { t!("Коп.", "Copy", zh: "复制") };
        winrust_common::dwrite::draw_text(dc, cp_lbl, copy_rc, if s.copied { GOOD } else { np.sec }, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, f_ico);
        winrust_common::dwrite::draw_text(dc, "\u{E74D}", del_rc, np.sec, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    }

    winrust_common::dwrite::finish_text_frame();

    for sr in pending_strikes {
        if sr.top >= body_top(s) && sr.bottom <= h - s.sc(FOOT_H) {
            fill(dc, sr, mix(np.sec, np.bg_top, 0.35), 0);
        }
    }
    if let Some(cr_bar) = pending_caret {
        fill(dc, cr_bar, np.accent, 0);
    }

    // Subtle 1px outer border (fallback for Win10 without DWMWA_BORDER_COLOR)
    let rim = RECT { left: 0, top: 0, right: w - 1, bottom: h - 1 };
    draw_round_outline(dc, rim, None, Some(np.border), 1.0, if style().square() { 0.0 } else { s.sc(16) as f32 });

    BitBlt(wdc, 0, 0, w, h, dc, 0, 0, SRCCOPY);
    SelectObject(dc, ob);
    DeleteObject(f_semi); DeleteObject(f_body); DeleteObject(f_tiny); DeleteObject(f_ico);
    DeleteObject(bmp); DeleteDC(dc);
}
