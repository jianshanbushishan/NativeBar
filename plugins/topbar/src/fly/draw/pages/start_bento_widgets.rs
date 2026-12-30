#![allow(unsafe_op_in_unsafe_fn)]
//! High-craft Bento widget card painters matching the V2 frosted glass design:
//! - Editorial Weather (155° sky gradient, airy light hero temp, layered atmospheric icon,
//!   top+bottom hairline metrics, smooth cubic Bezier curve with gradient area fill & hollow future nodes)
//! - Museum Classical Poetry (paper-wash gradient, generous Songti verse, carved double-line Cinnabar seal,
//!   neutral dynasty pill & quiet icon actions)
//! - Precision Pomodoro (pill segmented switcher, crisp ring, linked task pill with unlink, true pill CTA)
//! - Airy Today's To-Do (collapsible inline add, transparent resting rows, linked accent strip,
//!   circular checkboxes, muted time chips, hover-reveal actions)
//! - Media Deck (accent EQ badge & circular accent play/pause) and Scratchpad.

use super::*;
use crate::fly::start_bento::{BentoLayout, TODO_ROW_H_BENTO, to_phys, todo_row_action_rects};
use windows_sys::Win32::Graphics::GdiPlus::{
    GdipFillPolygon, GdipSetPenEndCap, GdipSetPenStartCap, LineCapRound, PointF,
};

const POMO_CORAL: u32 = rgb(230, 88, 72);

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_poetry_card(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    over: Option<Act>,
    f_serif: HFONT,
    f_big: HFONT,
    f_tiny: HFONT,
    f_seal: HFONT,
    f_glyph: HFONT,
) {
    let Some(c) = b.poetry else { return };
    // Theme-harmonious paper-wash diagonal gradient (CSS 165deg -> GDI+ 75°) + soft shadow
    draw_glass_card(dc, to_phys(c), gt.poem_from, gt.poem_to, 75.0, gt.card_border, sc(32), gt);

    // Subtle literary opening quote watermark at top-left (9% opacity)
    SelectObject(dc, f_big);
    text(dc, "「", r(c.left + 5, c.top + 4, c.left + 38, c.top + 40), mix(gt.poem_from, gt.accent, if gt.dark { 0.14 } else { 0.09 }), DT_LEFT);

    let poem = crate::poetry::current();

    // Traditional carved double-line vertical Cinnabar seal stamp (朱砂印章)
    let seal_rc = r(c.right - 37, c.top + 15, c.right - 15, c.top + 55);
    fill(dc, seal_rc, gt.seal_bg, sc(10));
    let seal_stroke = RECT { left: seal_rc.left, top: seal_rc.top, right: seal_rc.right - 1, bottom: seal_rc.bottom - 1 };
    fill_outline_alpha(dc, seal_stroke, 0, argb(gt.seal_border, 255), 1.0, sc(10));
    fill_outline_alpha(dc, inset(seal_stroke, sc(2).max(2)), 0, argb(gt.seal_inner, 255), 1.0, sc(6));
    SelectObject(dc, f_seal);
    let mut chars = poem.seal.chars();
    if let Some(c0) = chars.next() {
        text(dc, &c0.to_string(), r(c.right - 37, c.top + 17, c.right - 15, c.top + 36), gt.seal_ink, DT_CENTER);
    }
    if let Some(c1) = chars.next() {
        text(dc, &c1.to_string(), r(c.right - 37, c.top + 34, c.right - 15, c.top + 53), gt.seal_ink, DT_CENTER);
    }

    // Generous museum-grade Songti verse couplet (cleanly starting from top — no noisy header!)
    SelectObject(dc, f_serif);
    text(dc, poem.lines[0], r(c.left + 16, c.top + 18, c.right - 44, c.top + 48), gt.ink, DT_LEFT);
    text(dc, poem.lines[1], r(c.left + 16, c.top + 50, c.right - 44, c.top + 80), gt.ink, DT_LEFT);

    // Refined short accent rule
    fill(dc, r(c.left + 16, c.top + 96, c.left + 44, c.top + 98), mix(gt.poem_to, gt.accent, 0.55), sc(2));

    // Neutral bordered dynasty chip (.t-pill) + Author + quiet compact icon actions (赏 · Copy · Next)
    let dyn_rc = r(c.left + 16, c.top + 114, c.left + 35, c.top + 132);
    draw_bordered_pill(dc, dyn_rc, gt.pill_bg, gt.card_border, sc(8));
    SelectObject(dc, f_tiny);
    text(dc, poem.dynasty, dyn_rc, gt.sec, DT_CENTER);
    text(dc, poem.author, r(c.left + 41, c.top + 111, c.right - 96, c.top + 135), gt.sec, DT_LEFT);

    let note_hot = over == Some(Act::StartPoemNote);
    let note_rc = to_phys(b.poem_note);
    let note_bg = if note_hot { gt.pill_accent_bg } else { gt.poem_to };
    if note_hot {
        fill(dc, note_rc, note_bg, sc(14));
    }
    g(Act::StartPoemNote, note_rc, note_bg, gt.hover_card, sc(14));
    SelectObject(dc, f_tiny);
    text(dc, t!("О", "N", zh: "赏", tw: "賞"), note_rc, if note_hot { gt.accent } else { gt.sec }, DT_CENTER);

    let copy_rc = to_phys(b.poem_copy);
    g(Act::StartPoemCopy, copy_rc, gt.poem_to, gt.hover_card, sc(14));
    let copied = crate::fly::start_bento::poem_recently_copied();
    SelectObject(dc, f_glyph);
    text(dc, if copied { "\u{E73E}" } else { "\u{E8C8}" }, copy_rc, if copied { gt.accent } else { gt.sec }, DT_CENTER);

    let next_rc = to_phys(b.poem_next);
    g(Act::StartPoemNext, next_rc, gt.poem_to, gt.hover_card, sc(14));
    text(dc, "\u{E72C}", next_rc, gt.sec, DT_CENTER);
}

unsafe fn draw_pomo_ring(dc: HDC, rc: RECT, frac: f32, track_col: u32, arc_col: u32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let stroke = (sc(4) as f32).max(3.2);
    let x = rc.left as f32 + stroke;
    let y = rc.top as f32 + stroke;
    let d = ((rc.right - rc.left) as f32 - stroke * 2.0).max(8.0);
    let mut p_bg: *mut GpPen = null_mut();
    if GdipCreatePen1(argb(track_col, 255), stroke, UnitPixel, &mut p_bg) == 0 && !p_bg.is_null() {
        GdipDrawArc(g, p_bg, x, y, d, d, 0.0, 360.0);
        GdipDeletePen(p_bg);
    }
    if frac > 0.005 {
        let mut p_fg: *mut GpPen = null_mut();
        if GdipCreatePen1(argb(arc_col, 255), stroke, UnitPixel, &mut p_fg) == 0 && !p_fg.is_null() {
            GdipSetPenStartCap(p_fg, LineCapRound);
            GdipSetPenEndCap(p_fg, LineCapRound);
            GdipDrawArc(g, p_fg, x, y, d, d, -90.0, frac.clamp(0.0, 1.0) * 360.0);
            GdipDeletePen(p_fg);
        }
    }
    GdipDeleteGraphics(g);
}

/// Draws a crisp filled play triangle or paired pause bars inside the Pomodoro CTA pill.
unsafe fn draw_pomo_play_glyph(dc: HDC, rc: RECT, running: bool, col: u32) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let cx = (rc.left + rc.right) as f32 * 0.5;
    let cy = (rc.top + rc.bottom) as f32 * 0.5;
    let s = SCALE.get().max(0.5);
    let mut br: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(argb(col, 255), &mut br) == 0 && !br.is_null() {
        if running {
            let bw = 2.4 * s;
            let bh = 8.4 * s;
            let gap = 2.2 * s;
            windows_sys::Win32::Graphics::GdiPlus::GdipFillRectangle(g, br as *mut GpBrush, cx - gap * 0.5 - bw, cy - bh * 0.5, bw, bh);
            windows_sys::Win32::Graphics::GdiPlus::GdipFillRectangle(g, br as *mut GpBrush, cx + gap * 0.5, cy - bh * 0.5, bw, bh);
        } else {
            let pts = [
                PointF { X: cx - 3.0 * s, Y: cy - 4.4 * s },
                PointF { X: cx + 4.4 * s, Y: cy },
                PointF { X: cx - 3.0 * s, Y: cy + 4.4 * s },
            ];
            GdipFillPolygon(g, br as *mut GpBrush, pts.as_ptr(), 3, FillModeAlternate);
        }
        GdipDeleteBrush(br as *mut GpBrush);
    }
    GdipDeleteGraphics(g);
}

/// Draws a crisp antialiased vector Pomodoro tomato-clock icon beside the "番茄专注" header.
unsafe fn draw_pomo_tomato_icon(dc: HDC, rc: RECT) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let cx = (rc.left + rc.right) as f32 * 0.5;
    let cy = (rc.top + rc.bottom) as f32 * 0.5;
    let s = SCALE.get().max(0.5);
    let rx = 7.4 * s;
    let ry = 6.2 * s;
    let by = cy + 1.5 * s;

    // Plump tomato body
    let mut br: *mut GpSolidFill = null_mut();
    if GdipCreateSolidFill(argb(rgb(232, 76, 65), 255), &mut br) == 0 && !br.is_null() {
        GdipFillEllipse(g, br as *mut GpBrush, cx - rx, by - ry, rx * 2.0, ry * 2.0);
        GdipDeleteBrush(br as *mut GpBrush);
    }
    // Crisp emerald-green stem & calyx leaves on top
    let mut lpen: *mut GpPen = null_mut();
    if GdipCreatePen1(argb(rgb(68, 178, 86), 255), (1.5 * s).max(1.2), UnitPixel, &mut lpen) == 0 && !lpen.is_null() {
        GdipSetPenStartCap(lpen, LineCapRound);
        GdipSetPenEndCap(lpen, LineCapRound);
        let crown_y = by - ry + 0.6 * s;
        GdipDrawLine(g, lpen, cx, crown_y + 0.2 * s, cx + 0.6 * s, crown_y - 2.6 * s);
        GdipDrawLine(g, lpen, cx, crown_y + 0.8 * s, cx - 3.6 * s, crown_y - 0.8 * s);
        GdipDrawLine(g, lpen, cx, crown_y + 0.8 * s, cx + 3.6 * s, crown_y - 0.8 * s);
        GdipDeletePen(lpen);
    }
    // Crisp white clock hands inside the tomato face
    let mut hpen: *mut GpPen = null_mut();
    if GdipCreatePen1(argb(rgb(255, 255, 255), 245), (1.45 * s).max(1.15), UnitPixel, &mut hpen) == 0 && !hpen.is_null() {
        GdipSetPenStartCap(hpen, LineCapRound);
        GdipSetPenEndCap(hpen, LineCapRound);
        GdipDrawLine(g, hpen, cx, by + 0.4 * s, cx, by - 2.8 * s);
        GdipDrawLine(g, hpen, cx, by + 0.4 * s, cx + 2.7 * s, by + 1.5 * s);
        GdipDeletePen(hpen);
    }
    GdipDeleteGraphics(g);
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_pomo_card(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_txt: HFONT,
    f_semi: HFONT,
    f_tiny: HFONT,
) {
    let Some(c) = b.pomo else { return };
    draw_glass_card(dc, to_phys(c), gt.card_bg, gt.card_bg, 90.0, gt.card_border, sc(32), gt);

    let snap = crate::pomodoro::snapshot();
    let is_focus = snap.mode == crate::pomodoro::PomoMode::Focus;
    let pomo_col = if is_focus { gt.accent } else { GOOD };
    let pomo_hot = if is_focus { gt.hot } else { mix(GOOD, rgb(255, 255, 255), 0.14) };
    let btn_ink = if is_focus { gt.on_accent } else { rgb(12, 16, 24) };

    // Header: "番茄专注" + vector tomato-clock icon | true rounded-full pill segmented toggle (专注 / 休息)
    SelectObject(dc, f_semi);
    let hdr = t!("Помодоро", "Pomodoro", zh: "番茄专注", tw: "番茄專注");
    let (hw_px, _) = winrust_common::dwrite::measure_text(dc, hdr, 0, DT_SINGLELINE | DT_NOPREFIX);
    let hw_log = ((hw_px as f32) / SCALE.get().max(0.5)).ceil() as i32;
    text(dc, hdr, r(c.left + 14, c.top + 10, c.left + 18 + hw_log, c.top + 30), gt.ink, DT_LEFT);
    let icon_l = (c.left + 14 + hw_log + 7).min(b.pomo_focus.left - 24);
    draw_pomo_tomato_icon(dc, r(icon_l, c.top + 11, icon_l + 18, c.top + 29));

    let seg_rc = r(b.pomo_focus.left - 2, b.pomo_focus.top - 2, b.pomo_break.right + 2, b.pomo_break.bottom + 2);
    fill(dc, seg_rc, gt.hover_card, seg_rc.bottom - seg_rc.top);
    let f_rc = to_phys(b.pomo_focus);
    let b_rc = to_phys(b.pomo_break);
    if is_focus {
        fill(dc, f_rc, pomo_col, f_rc.bottom - f_rc.top);
    } else {
        fill(dc, b_rc, GOOD, b_rc.bottom - b_rc.top);
    }
    SelectObject(dc, f_tiny);
    text(dc, t!("25м", "Focus", zh: "专注", tw: "專注"), f_rc, if is_focus { btn_ink } else { gt.sec }, DT_CENTER);
    text(dc, t!("5м", "Break", zh: "休息", tw: "休息"), b_rc, if !is_focus { rgb(12, 16, 24) } else { gt.sec }, DT_CENTER);

    // Body left: circular progress ring + bold centered MM:SS
    let ring_rc = r(c.left + 14, c.top + 42, c.left + 74, c.top + 102);
    draw_pomo_ring(dc, ring_rc, snap.progress(), mix(gt.card_bg, gt.rail, 0.58), pomo_col);
    SelectObject(dc, f_semi);
    text(dc, &snap.mmss(), ring_rc, gt.ink, DT_CENTER);

    // Body right top: linked To-Do accent pill with subtle unlink × (or soft neutral hint)
    let pill_rc = r(c.left + 84, c.top + 42, c.right - 14, c.top + 63);
    let linked_name = snap.linked_todo.and_then(crate::todo::get_text);
    if let Some(name) = linked_name {
        draw_bordered_pill(dc, pill_rc, gt.pill_accent_bg, gt.pill_accent_border, sc(12));
        SelectObject(dc, f_tiny);
        let text_r = b.pomo_unlink.map_or(pill_rc.right - sc(6), |(u, _)| sc(u.left) - sc(2));
        text(dc, &format!("◎ {name}"), RECT { left: pill_rc.left + sc(7), right: text_r, ..pill_rc }, pomo_col, DT_LEFT);
        if let Some((urc, id)) = b.pomo_unlink {
            let upr = to_phys(urc);
            g(Act::PomoUnlink(id), upr, gt.pill_accent_bg, mix(gt.pill_accent_bg, pomo_col, 0.16), sc(10));
            text(dc, "×", upr, pomo_col, DT_CENTER);
        }
    } else {
        fill(dc, pill_rc, gt.hover_card, sc(12));
        SelectObject(dc, f_tiny);
        let hint = t!("Нажмите ◎ в задачах", "Link a task from To-Do", zh: "点击待办关联专注目标", tw: "點擊待辦關聯專注目標");
        text(dc, hint, RECT { left: pill_rc.left + sc(7), right: pill_rc.right - sc(7), ..pill_rc }, gt.sec, DT_LEFT);
    }

    // Body right bottom: true rounded-full ▶ 开始 pill + circular ↺ reset + session count
    let tog_rc = to_phys(b.pomo_toggle);
    let tog_d = tog_rc.bottom - tog_rc.top;
    fill(dc, tog_rc, pomo_col, tog_d);
    g(Act::PomoToggle, tog_rc, pomo_col, pomo_hot, tog_d);
    draw_pomo_play_glyph(dc, RECT { left: tog_rc.left + sc(10), right: tog_rc.left + sc(25), ..tog_rc }, snap.running, btn_ink);
    SelectObject(dc, f_tiny);
    let tog_lbl = if snap.running {
        t!("Пауза", "Pause", zh: "暂停", tw: "暫停")
    } else {
        t!("Старт", "Start", zh: "开始", tw: "開始")
    };
    text(dc, tog_lbl, RECT { left: tog_rc.left + sc(22), right: tog_rc.right - sc(8), ..tog_rc }, btn_ink, DT_CENTER);

    let rst_rc = to_phys(b.pomo_reset);
    let rst_d = rst_rc.bottom - rst_rc.top;
    draw_bordered_pill(dc, rst_rc, gt.card_bg, gt.card_border, rst_d);
    g(Act::PomoReset, inset(rst_rc, 1), gt.card_bg, gt.hover_card, (rst_d - 2).max(2));
    SelectObject(dc, f_txt);
    text(dc, "↺", rst_rc, gt.sec, DT_CENTER);

    SelectObject(dc, f_tiny);
    text(
        dc,
        &tf!("{} шт", "{} done", zh: "{} 轮", tw: "{} 輪", snap.completed_today),
        r(c.left + 194, c.top + 72, c.right - 14, c.top + 98),
        gt.sec,
        DT_RIGHT,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_todo_card(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    over: Option<Act>,
    f_small: HFONT,
    f_semi: HFONT,
    f_label: HFONT,
    f_tiny: HFONT,
    f_glyph: HFONT,
) {
    let Some(c) = b.todo_card else { return };
    draw_glass_card(dc, to_phys(c), gt.card_bg, gt.card_bg, 90.0, gt.card_border, sc(32), gt);

    let today = local_ymd();
    let show_all = cal_todo_input::show_all();
    let todos = crate::todo::list_for(today, show_all);
    let done_cnt = todos.iter().filter(|it| it.done).count();

    // Header: "今日待办" + .t-pill-accent ("1 / 4") | subtle scope toggle + .t-pill-accent "＋ 新建"
    SelectObject(dc, f_semi);
    let err = crate::todo::error_text();
    let title = err.unwrap_or_else(|| t!("Задачи дня", "Today's To-Do", zh: "今日待办", tw: "今日待辦"));
    let (tw_px, _) = winrust_common::dwrite::measure_text(dc, title, 0, DT_SINGLELINE | DT_NOPREFIX);
    let tw_log = ((tw_px as f32) / SCALE.get().max(0.5)).ceil() as i32;
    let prog_l = (c.left + 14 + tw_log + 8).min(b.todo_scope.left - 48);
    text(dc, title, r(c.left + 14, c.top + 10, prog_l - 4, c.top + 32), if err.is_some() { POMO_CORAL } else { gt.ink }, DT_LEFT);

    let prog_rc = r(prog_l, c.top + 12, prog_l + 40, c.top + 30);
    draw_bordered_pill(dc, prog_rc, gt.pill_accent_bg, gt.pill_accent_border, prog_rc.bottom - prog_rc.top);
    SelectObject(dc, f_tiny);
    text(dc, &format!("{done_cnt} / {}", todos.len()), prog_rc, gt.accent, DT_CENTER);

    // Subtle scope button ("看全部" / "仅今日")
    let sc_rc = to_phys(b.todo_scope);
    g(Act::TodoScope, sc_rc, gt.card_bg, gt.hover_card, sc(14));
    text(dc, if show_all { t!("Сегодня", "Today", zh: "仅今日", tw: "僅今日") } else { t!("Все", "All", zh: "全部", tw: "全部") }, sc_rc, gt.sec, DT_CENTER);

    // Sleek .t-pill-accent "＋ 新建" toggle button (exact V2!)
    let tog_rc = to_phys(b.todo_add_toggle);
    draw_bordered_pill(dc, tog_rc, gt.pill_accent_bg, gt.pill_accent_border, sc(16));
    g(Act::TodoAddToggle, inset(tog_rc, 1), gt.pill_accent_bg, mix(gt.pill_accent_bg, gt.accent, 0.14), sc(14));
    let add_lbl = if b.todo_add_open {
        t!("Скрыть", "Close", zh: "收起", tw: "收起")
    } else {
        t!("+ Новая", "+ New", zh: "+ 新建", tw: "+ 新增")
    };
    text(dc, add_lbl, tog_rc, gt.accent, DT_CENTER);

    // Collapsible inline quick-add input row (expands smoothly when "+ 新建" is clicked)
    if b.todo_add_open {
        let in_rc = to_phys(b.todo_input);
        let focused = cal_todo_input::focused();
        draw_bordered_pill(dc, in_rc, gt.pill_bg, if focused { gt.accent } else { gt.card_border }, sc(16));
        let draft = cal_todo_input::draft();
        let pre = cal_todo_input::preedit();
        SelectObject(dc, f_small);
        let disp = r(b.todo_input.left + 9, b.todo_input.top, b.todo_input.right - 6, b.todo_input.bottom);
        if draft.is_empty() && pre.is_empty() {
            let ph = t!("Новая задача (Enter)…", "New task (Enter)…", zh: "输入待办内容，按 Enter 添加…", tw: "輸入待辦內容，按 Enter 新增…");
            text(dc, ph, disp, gt.sec, DT_LEFT);
            if focused {
                fill(dc, r(b.todo_input.left + 9, b.todo_input.top + 6, b.todo_input.left + 11, b.todo_input.bottom - 6), gt.accent, 0);
            }
        } else {
            let shown = if pre.is_empty() { draft } else { format!("{draft}{pre}") };
            text(dc, &shown, disp, gt.ink, DT_LEFT);
            if focused {
                let (tw, _) = winrust_common::dwrite::measure_text(dc, &shown, 0, DT_SINGLELINE | DT_NOPREFIX);
                let cx = (disp.left + tw + sc(1)).min(disp.right);
                fill(dc, RECT { left: cx, top: sc(b.todo_input.top + 6), right: cx + sc(1).max(1), bottom: sc(b.todo_input.bottom - 6) }, gt.accent, 0);
            }
        }

        let drem_rc = to_phys(b.todo_draft_rem);
        let drem = cal_todo_input::draft_rem_moment();
        let rem_on = drem.is_some()
            || cal_todo_input::pending_rem().is_some_and(|p| p.target == cal_todo_input::RemTarget::Draft);
        let drem_bg = if rem_on { gt.pill_accent_bg } else { gt.pill_bg };
        draw_bordered_pill(dc, drem_rc, drem_bg, if rem_on { gt.pill_accent_border } else { gt.card_border }, sc(16));
        g(Act::TodoDraftRem, inset(drem_rc, 1), drem_bg, gt.hover_card, sc(14));
        SelectObject(dc, f_tiny);
        let drem_lbl = drem.map_or_else(
            || t!("⏰", "Alert", zh: "提醒", tw: "提醒").to_string(),
            |(d, (h, m))| {
                if d == today { format!("{h:02}:{m:02}") } else { format!("{}/{} {h:02}:{m:02}", d.1, d.2) }
            },
        );
        text(dc, &drem_lbl, drem_rc, if rem_on { gt.accent } else { gt.sec }, DT_CENTER);

        let add_rc = to_phys(b.todo_add);
        fill(dc, add_rc, gt.accent, sc(16));
        g(Act::TodoAdd, add_rc, gt.accent, gt.hot, sc(16));
        text(dc, t!("+", "Add", zh: "添加", tw: "新增"), add_rc, gt.on_accent, DT_CENTER);
    }

    // Airy V2 To-Do rows: transparent at rest, subtle hover pill, linked accent pill + left bar
    let ly = b.todo_list_y;
    let pomo_snap = crate::pomodoro::snapshot();
    let pomo_col = if pomo_snap.mode == crate::pomodoro::PomoMode::Break { GOOD } else { gt.accent };
    if todos.is_empty() {
        SelectObject(dc, f_small);
        text(
            dc,
            t!("Список пуст — нажмите «+ Новая»", "No tasks yet — click + New", zh: "暂无待办，点击右上角「+ 新建」开始", tw: "尚無待辦，點擊右上角「+ 新增」開始"),
            r(c.left + 16, ly + 8, c.right - 16, ly + TODO_ROW_H_BENTO + 8),
            gt.sec,
            DT_CENTER,
        );
        return;
    }
    let vis = b.todo_vis_rows;
    let start = cal_todo_input::scroll().min(todos.len().saturating_sub(vis));
    for (i, item) in todos.iter().skip(start).take(vis).enumerate() {
        let row_y = ly + TODO_ROW_H_BENTO * i as i32;
        let row_rc = r(c.left + 10, row_y + 2, c.right - 10, row_y + TODO_ROW_H_BENTO - 2);
        let linked = pomo_snap.linked_todo == Some(item.id) && !item.done;
        let row_hot = matches!(
            over,
            Some(Act::TodoRow(id) | Act::TodoToggle(id) | Act::TodoRemind(id) | Act::TodoLinkPomo(id) | Act::TodoDelete(id)) if id == item.id
        );

        let row_bg = if linked {
            draw_bordered_pill(dc, row_rc, gt.row_linked_bg, gt.row_linked_border, sc(20));
            // Signature 3px left vertical accent bar on linked focus task
            fill(dc, r(c.left + 11, row_y + 8, c.left + 14, row_y + TODO_ROW_H_BENTO - 8), pomo_col, sc(3));
            gt.row_linked_bg
        } else if row_hot {
            fill(dc, row_rc, gt.hover_card, sc(20));
            gt.hover_card
        } else {
            gt.card_bg
        };

        // Refined circular checkbox (exact V2!)
        let chk = r(c.left + 20, row_y + 9, c.left + 35, row_y + 24);
        let chk_d = chk.bottom - chk.top;
        if item.done {
            fill(dc, chk, gt.accent, chk_d);
            SelectObject(dc, f_tiny);
            text(dc, "✓", chk, gt.on_accent, DT_CENTER);
        } else {
            let stroke_chk = RECT { left: chk.left, top: chk.top, right: chk.right - 1, bottom: chk.bottom - 1 };
            fill_outline_alpha(dc, stroke_chk, 0, argb(gt.rail, 255), 1.3, chk_d);
        }

        // Right-side layout: quiet hover-reveal action icons so resting rows look clean & serene!
        let actions_r = if row_hot { c.right - 108 } else { c.right - 18 };
        let mut text_r = actions_r;
        if let Some((h, m)) = item.reminder {
            let chip_lbl = if item.date == today {
                format!("{h:02}:{m:02}")
            } else {
                format!("{}/{} {h:02}:{m:02}", item.date.1, item.date.2)
            };
            let chip_w = if item.date == today { 44 } else { 76 };
            let chip_r = actions_r;
            let chip_l = chip_r - chip_w;
            let brc = r(chip_l, row_y + 9, chip_r, row_y + 25);
            text_r = chip_l - 6;
            SelectObject(dc, f_tiny);
            let (bg, fg) = if item.done {
                (row_bg, mix(gt.sec, row_bg, 0.35))
            } else if item.reminded {
                (mix(row_bg, POMO_CORAL, 0.16), POMO_CORAL)
            } else {
                (gt.time_chip_bg, gt.sec)
            };
            if !item.done {
                fill(dc, brc, bg, sc(10));
            }
            text(dc, &chip_lbl, brc, fg, DT_CENTER);
        }

        SelectObject(dc, if item.done { f_small } else { f_label });
        let ink = if item.done { mix(gt.sec, row_bg, 0.38) } else { gt.ink };
        text(dc, &item.text, r(c.left + 42, row_y + 2, text_r, row_y + TODO_ROW_H_BENTO - 2), ink, DT_LEFT);
        if item.done {
            let (tw, _) = winrust_common::dwrite::measure_text(dc, &item.text, 0, DT_SINGLELINE | DT_NOPREFIX);
            let lr = (sc(c.left + 42) + tw).min(sc(text_r));
            fill(dc, RECT { left: sc(c.left + 42), top: sc(row_y + 17), right: lr, bottom: sc(row_y + 18) }, ink, 0);
        }

        if row_hot {
            let (bell_rc, link_rc, del_rc) = todo_row_action_rects(c, row_y);
            let rem_active = item.reminder.is_some() && !item.done;
            let bell_hot = over == Some(Act::TodoRemind(item.id));
            let link_hot = over == Some(Act::TodoLinkPomo(item.id));
            let del_hot = over == Some(Act::TodoDelete(item.id));

            let (bell_bg, bell_bd, bell_fg) = if bell_hot {
                (gt.pill_accent_bg, gt.accent, gt.accent)
            } else if rem_active {
                (gt.pill_accent_bg, gt.pill_accent_border, gt.accent)
            } else {
                (gt.card_bg, gt.card_border, gt.ink)
            };
            let (link_bg, link_bd, link_fg) = if link_hot {
                (mix(row_bg, pomo_col, 0.18), pomo_col, pomo_col)
            } else if linked {
                (mix(row_bg, pomo_col, 0.12), mix(gt.card_border, pomo_col, 0.55), pomo_col)
            } else {
                (gt.card_bg, gt.card_border, gt.ink)
            };
            let (del_bg, del_bd, del_fg) = if del_hot {
                (mix(row_bg, BAD, 0.18), BAD, BAD)
            } else {
                (gt.card_bg, gt.card_border, gt.sec)
            };

            draw_bordered_pill(dc, bell_rc, bell_bg, bell_bd, sc(12));
            draw_bordered_pill(dc, link_rc, link_bg, link_bd, sc(12));
            draw_bordered_pill(dc, del_rc, del_bg, del_bd, sc(12));

            SelectObject(dc, f_glyph);
            text(dc, "\u{EA8F}", bell_rc, bell_fg, DT_CENTER);
            text(dc, "\u{E916}", link_rc, link_fg, DT_CENTER);
            text(dc, "\u{E74D}", del_rc, del_fg, DT_CENTER);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_media_card(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_small: HFONT,
    f_semi: HFONT,
    f_glyph: HFONT,
) {
    let Some(c) = b.media_card else { return };
    draw_glass_card(dc, to_phys(c), gt.card_bg, gt.card_bg, 90.0, gt.card_border, sc(32), gt);
    let (title, artist, playing) = crate::quick::MEDIA
        .lock()
        .ok()
        .and_then(|m| m.clone())
        .map(|m| (m.title, m.artist, m.playing))
        .unwrap_or_default();

    // Solid accent rounded-xl badge with crisp equalizer bars (exact V2!)
    let badge = r(c.left + 14, c.top + 14, c.left + 50, c.top + 50);
    fill(dc, badge, gt.accent, sc(20));
    let bar_w = sc(2).max(2);
    let gap = sc(3).max(2);
    let total_eq = bar_w * 4 + gap * 3;
    let bx0 = (badge.left + badge.right - total_eq) / 2;
    let by_bot = badge.bottom - sc(10);
    let heights = if playing { [8, 15, 11, 14] } else { [5, 7, 5, 6] };
    for (i, &bh) in heights.iter().enumerate() {
        let x = bx0 + i as i32 * (bar_w + gap);
        fill(dc, RECT { left: x, top: by_bot - sc(bh), right: x + bar_w, bottom: by_bot }, gt.on_accent, bar_w);
    }

    let shown_t = if title.is_empty() { t!("Нет воспроизведения", "Not playing", zh: "暂无正在播放", tw: "目前沒有播放") } else { &title };
    let shown_a = if artist.is_empty() { t!("Системный медиаплеер", "System media controls", zh: "系统媒体控制 · SMTC", tw: "系統媒體控制") } else { &artist };
    SelectObject(dc, f_semi);
    text(dc, shown_t, r(c.left + 60, c.top + 13, c.right - 122, c.top + 32), gt.ink, DT_LEFT);
    SelectObject(dc, f_small);
    text(dc, shown_a, r(c.left + 60, c.top + 33, c.right - 122, c.top + 51), gt.sec, DT_LEFT);

    let icons = ["\u{E892}", if playing { "\u{E769}" } else { "\u{E768}" }, "\u{E893}"];
    SelectObject(dc, f_glyph);
    for (j, (rc, ic)) in b.media_btns.iter().zip(icons).enumerate() {
        let prc = to_phys(*rc);
        let d = prc.bottom - prc.top;
        if j == 1 {
            fill(dc, prc, gt.accent, d);
            g(Act::Media(1), prc, gt.accent, gt.hot, d);
            text(dc, ic, prc, gt.on_accent, DT_CENTER);
        } else {
            g(Act::Media(j as u8), prc, gt.card_bg, gt.hover_card, d);
            text(dc, ic, prc, gt.sec, DT_CENTER);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_note_card(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_small: HFONT,
    f_semi: HFONT,
    f_tiny: HFONT,
) {
    let Some(c) = b.note_card else { return };
    draw_glass_card(dc, to_phys(c), gt.card_bg, gt.card_bg, 90.0, gt.card_border, sc(32), gt);
    SelectObject(dc, f_semi);
    text(dc, crate::scratchpad::status().unwrap_or_else(|| t!("Заметки", "Quick Note", zh: "灵感便签", tw: "靈感便籤")), r(c.left + 14, c.top + 7, c.right - 64, c.top + 27), gt.ink, DT_LEFT);

    let cp_rc = to_phys(b.note_copy);
    g(Act::StartNoteCopy, cp_rc, gt.card_bg, gt.hover_card, sc(12));
    SelectObject(dc, f_tiny);
    let copied = crate::fly::start_bento::note_recently_copied();
    text(dc, if copied { t!("ОК", "Done", zh: "已复制", tw: "已複製") } else { t!("Коп.", "Copy", zh: "复制", tw: "複製") }, cp_rc, if copied { gt.accent } else { gt.sec }, DT_CENTER);

    let in_rc = to_phys(b.note_input);
    let focused = crate::fly::start_bento::note_focused();
    draw_bordered_pill(dc, in_rc, gt.pill_bg, if focused { gt.accent } else { gt.card_border }, sc(16));
    let txt = crate::scratchpad::text();
    let pre = crate::fly::start_bento::note_preedit();
    SelectObject(dc, f_small);
    let pad = inset(in_rc, sc(6));
    if txt.is_empty() && pre.is_empty() {
        let ph = t!("Записать мысль…", "Jot down a quick note…", zh: "随手记下灵感或临时片段…", tw: "隨手記下靈感或臨時片段…");
        winrust_common::dwrite::draw_text(dc, ph, pad, gt.sec, DT_LEFT | DT_TOP | DT_WORDBREAK | DT_NOPREFIX);
    } else {
        let shown = if pre.is_empty() { txt } else { format!("{txt}{pre}") };
        winrust_common::dwrite::draw_text(dc, &shown, pad, gt.ink, DT_LEFT | DT_TOP | DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX);
    }
}
