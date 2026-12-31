//! Floating selection format popover and in-window right-click context menu for Sticky Notes.
//! Shared by both the taskbar Notes flyout and floating desktop Sticky Notes.
#![allow(unsafe_op_in_unsafe_fn)]

use super::{argb, draw_round_box, pt_in, sc};
use crate::{
    notes::{NotePalette, doc::mark},
    paint::fill,
    wide,
};
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::{
        Gdi::*,
        GdiPlus::{
            GdipCreateBitmapFromScan0, GdipCreateFromHDC, GdipCreateSolidFill, GdipDeleteBrush,
            GdipDeleteGraphics, GdipDisposeImage, GdipDrawImageRect, GdipFillEllipse,
            GdipSetInterpolationMode, GdipSetPixelOffsetMode, GdipSetSmoothingMode, GpBitmap,
            GpBrush, GpGraphics, GpImage, GpSolidFill, InterpolationModeHighQualityBicubic,
            PixelOffsetModeHalf, SmoothingModeAntiAlias,
        },
    },
};
use winrust_common::style::{mix, rgb, ui_face};

/// Floating selection format popover buttons (minimal: B/I/U/S/Highlight/Tx).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PopAct {
    Mark(u8),
    ClearFmt,
}

pub(crate) struct SelectionPopover {
    pub(crate) frame: RECT,
    pub(crate) items: Vec<(RECT, PopAct, &'static str)>,
}

pub(crate) fn compute_selection_popover(anchor: (i32, i32), bounds: RECT, scale: f32) -> SelectionPopover {
    let btn_w = sc(24, scale);
    let clear_w = sc(26, scale);
    let h = sc(28, scale);
    let pad = sc(4, scale);
    let gap = sc(2, scale);
    let total_w = pad * 2 + btn_w * 5 + clear_w + gap * 5;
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
    items.push((RECT { left: x, top: top + sc(2, scale), right: x + clear_w, bottom: top + h - sc(2, scale) }, PopAct::ClearFmt, "Tx"));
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
        if act == PopAct::ClearFmt {
            if is_hov {
                fill(dc, rc, mix(bg, np.ink, 0.08), sc(5, scale));
            }
            SelectObject(dc, f_norm);
            winrust_common::dwrite::draw_text(dc, lbl, rc, if is_hov { np.ink } else { np.sec }, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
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

const HELP_ICON_PX: i32 = 48;
const PIXEL_FORMAT_32BPP_PARGB: i32 = 0x000E_200B;
static HELP_ICON_48_ALPHA: &[u8; (HELP_ICON_PX * HELP_ICON_PX) as usize] = include_bytes!("help_icon_48.alpha");

/// Draws the embedded Fluent outline Help icon dynamically tinted with `fg` (COLORREF `0x00BBGGRR`)
/// so it matches neighboring Segoe Fluent Icons across all 12 light and dark themes.
pub(crate) unsafe fn draw_help_icon(dc: HDC, rc: RECT, fg: u32, _active: bool, scale: f32) {
    winrust_common::dwrite::flush_text_frame();
    let sz = (15.5 * scale.max(0.75))
        .min((rc.right - rc.left - 2).max(12) as f32)
        .min((rc.bottom - rc.top - 2).max(12) as f32);
    let x = (rc.left + rc.right) as f32 * 0.5 - sz * 0.5;
    let y = (rc.top + rc.bottom) as f32 * 0.5 - sz * 0.5;

    let r = fg & 0xFF;
    let g_ch = (fg >> 8) & 0xFF;
    let b = (fg >> 16) & 0xFF;
    let mut pargb = [0u8; (HELP_ICON_PX * HELP_ICON_PX * 4) as usize];
    for (i, &alpha) in HELP_ICON_48_ALPHA.iter().enumerate() {
        let a = alpha as u32;
        if a == 0 {
            continue;
        }
        let o = i * 4;
        pargb[o] = ((b * a + 127) / 255) as u8;
        pargb[o + 1] = ((g_ch * a + 127) / 255) as u8;
        pargb[o + 2] = ((r * a + 127) / 255) as u8;
        pargb[o + 3] = a as u8;
    }

    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);

    let mut bmp: *mut GpBitmap = null_mut();
    if GdipCreateBitmapFromScan0(
        HELP_ICON_PX,
        HELP_ICON_PX,
        HELP_ICON_PX * 4,
        PIXEL_FORMAT_32BPP_PARGB,
        pargb.as_ptr(),
        &mut bmp,
    ) == 0 && !bmp.is_null()
    {
        GdipDrawImageRect(g, bmp as *mut GpImage, x, y, sz, sz);
        GdipDisposeImage(bmp as *mut GpImage);
    }

    GdipDeleteGraphics(g);
}

/// Floating Markdown editing rules reference card triggered by the `?` help button.
pub(crate) struct MdHelpCard {
    pub(crate) frame: RECT,
}

impl MdHelpCard {
    pub(crate) fn compute(anchor: (i32, i32), bounds: RECT, prefer_above: bool, scale: f32) -> Self {
        let pad_y = sc(10, scale);
        let head_h = sc(26, scale);
        let row_h = sc(25, scale);
        let foot_h = sc(30, scale);
        let max_w = (bounds.right - bounds.left - 8).max(sc(184, scale));
        let max_h = (bounds.bottom - bounds.top - 8).max(sc(96, scale));
        let w = sc(248, scale).min(max_w);
        let h = (pad_y + head_h + sc(4, scale) + row_h * 5 + sc(6, scale) + foot_h).min(max_h);
        let margin = sc(5, scale);
        let left = (anchor.0 - w / 2).clamp(bounds.left + 4, (bounds.right - w - 4).max(bounds.left + 4));
        let above_top = anchor.1 - h - margin;
        let top = if prefer_above && above_top >= bounds.top + 4 {
            above_top
        } else {
            (anchor.1 + margin).clamp(bounds.top + 4, (bounds.bottom - h - 4).max(bounds.top + 4))
        };
        Self { frame: RECT { left, top, right: left + w, bottom: top + h } }
    }

    pub(crate) unsafe fn paint(&self, dc: HDC, np: &NotePalette, scale: f32) {
        let bg = if np.dark { mix(np.head_bg, rgb(255, 255, 255), 0.06) } else { rgb(255, 255, 255) };
        let rad = sc(10, scale) as f32;
        let shadow = RECT { left: self.frame.left + 2, top: self.frame.top + sc(4, scale), right: self.frame.right + 2, bottom: self.frame.bottom + sc(4, scale) };
        draw_round_box(dc, shadow, Some((rgb(0, 0, 0), if np.dark { 92 } else { 30 })), None, 1.0, rad + 1.0);
        draw_round_box(dc, self.frame, Some((bg, 254)), Some((np.border, 255)), 1.0, rad);

        let clip = SaveDC(dc);
        IntersectClipRect(dc, self.frame.left + 1, self.frame.top + 1, self.frame.right - 1, self.frame.bottom - 1);

        let f_title = CreateFontW(-sc(12, scale), 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
        let f_tag = CreateFontW(-sc(9, scale), 0, 0, 0, 500, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
        let f_code = CreateFontW(-sc(10, scale), 0, 0, 0, 600, 0, 0, 0, 1, 0, 0, 5, 0, wide("Consolas").as_ptr());
        let f_desc = CreateFontW(-sc(11, scale), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
        let f_chip = CreateFontW(-sc(10, scale), 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
        let f_chip_i = CreateFontW(-sc(10, scale), 0, 0, 0, 600, 1, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());

        let pad_x = sc(12, scale);
        let pad_y = sc(10, scale);
        let inner_l = self.frame.left + pad_x;
        let inner_r = self.frame.right - pad_x;
        let head_h = sc(24, scale);
        let head_top = self.frame.top + pad_y;
        let head_bot = head_top + head_h;

        // Header dot + title + right hint badge
        let dot_d = sc(6, scale) as f32;
        let mut g: *mut GpGraphics = null_mut();
        if GdipCreateFromHDC(dc, &mut g) == 0 && !g.is_null() {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            let mut br: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(argb(np.accent, 235), &mut br) == 0 && !br.is_null() {
                GdipFillEllipse(g, br as *mut GpBrush, inner_l as f32, (head_top + head_bot) as f32 * 0.5 - dot_d * 0.5, dot_d, dot_d);
                GdipDeleteBrush(br as *mut GpBrush);
            }
            GdipDeleteGraphics(g);
        }
        let tag_w = sc(66, scale);
        let tag_rc = RECT { left: inner_r - tag_w, top: head_top + sc(3, scale), right: inner_r, bottom: head_bot - sc(3, scale) };
        let show_tag = tag_rc.left > inner_l + sc(105, scale);
        if show_tag {
            draw_round_box(dc, tag_rc, Some((mix(bg, np.ink, if np.dark { 0.08 } else { 0.05 }), 255)), None, 1.0, sc(5, scale) as f32);
            SelectObject(dc, f_tag);
            winrust_common::dwrite::draw_text(
                dc,
                t!("В начале + Пробел", "Start + Space", zh: "行首 + 空格"),
                tag_rc, np.sec, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
        }
        SelectObject(dc, f_title);
        winrust_common::dwrite::draw_text(
            dc,
            t!("Правила Markdown", "Markdown Rules", zh: "Markdown 编辑规则"),
            RECT { left: inner_l + sc(11, scale), top: head_top - 1, right: if show_tag { tag_rc.left - sc(6, scale) } else { inner_r }, bottom: head_bot },
            np.ink,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        let div_col = mix(np.border, bg, 0.35);
        fill(dc, RECT { left: inner_l, top: head_bot + sc(2, scale), right: inner_r, bottom: head_bot + sc(3, scale) }, div_col, 0);

        let rows: [(&str, &str); 5] = [
            ("#  ##  ###", t!("Заголовки H1–H3", "Headings H1–H3", zh: "一级 / 二级 / 三级标题")),
            ("[]  [x]", t!("Чекбокс (задача)", "Todo / Done", zh: "待办 / 已办复选框")),
            ("-  *  1.", t!("Списки", "Bullet / Numbered", zh: "无序 / 有序列表")),
            (">", t!("Цитата", "Blockquote", zh: "引用块")),
            ("`code`", t!("Встроенный код", "Inline code", zh: "行内代码")),
        ];
        let pill_w = sc(76, scale);
        let pill_h = sc(19, scale);
        let pill_bg = mix(bg, np.accent, if np.dark { 0.18 } else { 0.10 });
        let pill_bd = mix(bg, np.accent, if np.dark { 0.34 } else { 0.24 });
        let row_h = sc(25, scale);
        let foot_h = sc(30, scale);
        let foot_y = (self.frame.bottom - foot_h).max(head_bot + sc(4, scale));
        let mut y = head_bot + sc(6, scale);
        for (syntax, desc) in rows {
            if y + row_h > foot_y { break; }
            let pt = y + (row_h - pill_h) / 2;
            let pill_rc = RECT { left: inner_l, top: pt, right: (inner_l + pill_w).min(inner_r), bottom: pt + pill_h };
            draw_round_box(dc, pill_rc, Some((pill_bg, 255)), Some((pill_bd, 255)), 1.0, sc(5, scale) as f32);
            SelectObject(dc, f_code);
            winrust_common::dwrite::draw_text(dc, syntax, pill_rc, np.accent, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(dc, f_desc);
            let drc = RECT { left: pill_rc.right + sc(10, scale), top: y, right: inner_r, bottom: y + row_h };
            winrust_common::dwrite::draw_text(dc, desc, drc, np.ink, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS);
            y += row_h;
        }

        // Subtle tinted footer strip with mini styled format badges
        let strip_bg = mix(bg, np.ink, if np.dark { 0.05 } else { 0.03 });
        fill(dc, RECT { left: self.frame.left, top: foot_y, right: self.frame.right, bottom: self.frame.bottom }, strip_bg, 0);
        fill(dc, RECT { left: self.frame.left, top: foot_y, right: self.frame.right, bottom: foot_y + 1 }, div_col, 0);
        let chip_w = sc(18, scale);
        let chip_h = sc(17, scale);
        let chip_gap = sc(3, scale);
        let chips_total = chip_w * 6 + chip_gap * 5;
        let show_chips = inner_r - inner_l >= chips_total + sc(52, scale);
        let lbl_r = if show_chips { inner_r - chips_total - sc(6, scale) } else { inner_r };
        SelectObject(dc, f_tag);
        winrust_common::dwrite::draw_text(
            dc,
            t!("Выделение:", "Select:", zh: "选中文本"),
            RECT { left: inner_l, top: foot_y, right: lbl_r, bottom: self.frame.bottom },
            np.sec,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        if show_chips {
            let cy = foot_y + (foot_h - chip_h) / 2;
            let mut cx = inner_r - chips_total;
            for (i, lbl) in ["B", "I", "U", "S", "H", "Tx"].iter().enumerate() {
                let crc = RECT { left: cx, top: cy, right: cx + chip_w, bottom: cy + chip_h };
                let is_hl = i == 4;
                let cbg = if is_hl { mix(bg, if np.dark { rgb(245, 200, 75) } else { rgb(255, 224, 92) }, if np.dark { 0.28 } else { 0.55 }) } else { bg };
                let cbd = if is_hl { mix(cbg, rgb(180, 130, 12), 0.35) } else { div_col };
                draw_round_box(dc, crc, Some((cbg, 255)), Some((cbd, 255)), 1.0, sc(4, scale) as f32);
                SelectObject(dc, if i == 1 { f_chip_i } else { f_chip });
                let cfg = if is_hl { rgb(156, 108, 8) } else if i == 5 { np.sec } else { np.ink };
                winrust_common::dwrite::draw_text(dc, lbl, crc, cfg, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
                if i == 2 {
                    let ly = crc.bottom - sc(4, scale);
                    fill(dc, RECT { left: crc.left + sc(5, scale), top: ly, right: crc.right - sc(5, scale), bottom: ly + 1 }, cfg, 0);
                } else if i == 3 {
                    let ly = (crc.top + crc.bottom) / 2;
                    fill(dc, RECT { left: crc.left + sc(4, scale), top: ly, right: crc.right - sc(4, scale), bottom: ly + 1 }, cfg, 0);
                }
                cx += chip_w + chip_gap;
            }
        }

        winrust_common::dwrite::flush_text_frame();
        DeleteObject(f_title);
        DeleteObject(f_tag);
        DeleteObject(f_code);
        DeleteObject(f_desc);
        DeleteObject(f_chip);
        DeleteObject(f_chip_i);
        RestoreDC(dc, clip);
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
        let last = pop.items[5];
        assert_eq!(last.1, PopAct::ClearFmt);
        assert_eq!(hit_selection_popover(&pop, (last.0.left + last.0.right) / 2, (last.0.top + last.0.bottom) / 2), Some(PopAct::ClearFmt));

        let ctx = EditorCtxMenu::open((300, 240), bounds, false, 0, true, 1.0);
        assert!(ctx.frame.left >= bounds.left && ctx.frame.right <= bounds.right);
        assert!(ctx.frame.top >= bounds.top && ctx.frame.bottom <= bounds.bottom);
        assert_eq!(ctx.items.len(), 5);
        // Cut is disabled when there is no selection.
        let cut_rc = ctx.items[0].0;
        assert_eq!(ctx.hit((cut_rc.left + cut_rc.right) / 2, (cut_rc.top + cut_rc.bottom) / 2), None);
    }

    #[test]
    fn md_help_card_stays_inside_narrow_desktop_and_flyout_bounds() {
        for scale in [1.0f32, 1.25, 1.5] {
            let desk = RECT { left: 0, top: 0, right: (224.0 * scale) as i32, bottom: (152.0 * scale) as i32 };
            let c1 = MdHelpCard::compute((desk.right - 90, desk.bottom - 10), desk, true, scale);
            assert!(c1.frame.left >= desk.left && c1.frame.right <= desk.right);
            assert!(c1.frame.top >= desk.top && c1.frame.bottom <= desk.bottom);

            let fly = RECT { left: 0, top: 0, right: (368.0 * scale) as i32, bottom: (492.0 * scale) as i32 };
            let c2 = MdHelpCard::compute(((120.0 * scale) as i32, (42.0 * scale) as i32), fly, false, scale);
            assert!(c2.frame.left >= fly.left && c2.frame.right <= fly.right);
            assert!(c2.frame.top >= fly.top && c2.frame.bottom <= fly.bottom);
        }
    }

    #[test]
    fn help_icon_renders_balanced_inner_mark_at_multiple_scales() {
        unsafe {
            let mut tok = 0usize;
            let si = windows_sys::Win32::Graphics::GdiPlus::GdiplusStartupInput {
                GdiplusVersion: 1,
                DebugEventCallback: 0,
                SuppressBackgroundThread: 0,
                SuppressExternalCodecs: 0,
            };
            if windows_sys::Win32::Graphics::GdiPlus::GdiplusStartup(&mut tok, &si, null_mut()) != 0 {
                return;
            }
            for scale in [1.0f32, 1.25, 1.5] {
                let sz = (28.0 * scale).round() as i32;
                let mut bmi: BITMAPINFO = std::mem::zeroed();
                bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = sz;
                bmi.bmiHeader.biHeight = -sz;
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB;
                let mut bits: *mut core::ffi::c_void = null_mut();
                let dc = CreateCompatibleDC(null_mut());
                let bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
                if !dc.is_null() && !bmp.is_null() && !bits.is_null() {
                    let old = SelectObject(dc, bmp);
                    let px = std::slice::from_raw_parts_mut(bits as *mut u32, (sz * sz) as usize);
                    px.fill(0x00FF_FFFF);
                    draw_help_icon(dc, RECT { left: 0, top: 0, right: sz, bottom: sz }, rgb(20, 120, 80), false, scale);
                    // Outer corners must remain pure white (transparent icon background).
                    assert_eq!(px[0] & 0x00FF_FFFF, 0x00FF_FFFF, "corner not transparent at scale={scale}");
                    assert_eq!(px[(sz - 1) as usize] & 0x00FF_FFFF, 0x00FF_FFFF);
                    let c = sz as f32 * 0.5;
                    let mut ring = 0usize;
                    let mut inner_upper = 0usize;
                    let mut inner_lower = 0usize;
                    for y in 0..sz {
                        for x in 0..sz {
                            let v = px[(y * sz + x) as usize];
                            let r = (v >> 16) & 0xFF;
                            let g = (v >> 8) & 0xFF;
                            let b = v & 0xFF;
                            if g <= r + 8 || g <= b { continue; }
                            let dx = x as f32 + 0.5 - c;
                            let dy = y as f32 + 0.5 - c;
                            let d = (dx * dx + dy * dy).sqrt();
                            if d > 4.5 * scale {
                                ring += 1;
                            } else if dy < 1.0 * scale {
                                inner_upper += 1;
                            } else {
                                inner_lower += 1;
                            }
                        }
                    }
                    assert!(
                        ring > 15 && inner_upper > 4 && inner_lower > 1,
                        "scale={scale}: ring={ring} inner_upper={inner_upper} inner_lower={inner_lower}"
                    );
                    SelectObject(dc, old);
                }
                if !bmp.is_null() { DeleteObject(bmp); }
                if !dc.is_null() { DeleteDC(dc); }
            }
            windows_sys::Win32::Graphics::GdiPlus::GdiplusShutdown(tok);
        }
    }
}
