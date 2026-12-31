#![allow(unsafe_op_in_unsafe_fn)]
//! High-craft Bento widget card painters matching the V2 frosted glass design:
//! - Editorial Weather (155° sky gradient, airy light hero temp, layered atmospheric icon,
//!   top+bottom hairline metrics, smooth cubic Bezier curve with gradient area fill & hollow future nodes)
//! - Museum Classical Poetry (paper-wash gradient, generous Songti verse, carved double-line Cinnabar seal,
//!   neutral dynasty pill & quiet icon actions)
//! - Precision Pomodoro (pill segmented switcher, crisp ring, linked task pill with unlink, true pill CTA)
//! - Airy Today's To-Do (collapsible inline add, transparent resting rows, linked accent strip,
//!   circular checkboxes, muted time chips, hover-reveal actions)
//! - Media Deck (accent EQ badge & circular accent play/pause).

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
    f_serif_sm: HFONT,
    f_tiny: HFONT,
    f_seal: HFONT,
    f_glyph: HFONT,
) {
    let Some(c) = b.poetry else { return };
    // Song Editorial stationery wash (CSS 160deg -> GDI+ 70°) + soft shadow + corner glow
    let card_phys = to_phys(c);
    draw_glass_card(dc, card_phys, gt.poem_from, gt.poem_to, 70.0, gt.card_border, sc(32), gt);
    draw_corner_glow(dc, card_phys, sc(32), gt.accent, gt.dark);

    let footer_top = c.bottom - 38;
    draw_card_footer_band(dc, card_phys, sc(footer_top), sc(32), gt.poem_footer_bg, gt.poem_divider);

    // Left vertical gradient ink-accent bar anchoring the verse couplet
    let bar_w = sc(3).max(2);
    let bar_rc = RECT {
        left: sc(c.left + 16),
        top: sc(c.top + 25),
        right: sc(c.left + 16) + bar_w,
        bottom: sc(c.top + 83),
    };
    draw_vertical_accent_bar(dc, bar_rc, argb(gt.accent, 184), argb(gt.accent, 42));

    let poem = crate::poetry::current();

    // Traditional carved double-line square-cornered Cinnabar seal stamp (朱砂方角竖印)
    let seal_rc = r(c.right - 36, c.top + 18, c.right - 15, c.top + 56);
    fill(dc, seal_rc, gt.seal_bg, sc(6));
    let seal_stroke = RECT { left: seal_rc.left, top: seal_rc.top, right: seal_rc.right - 1, bottom: seal_rc.bottom - 1 };
    fill_outline_alpha(dc, seal_stroke, 0, argb(gt.seal_border, 255), 1.1, sc(6));
    fill_outline_alpha(dc, inset(seal_stroke, sc(2).max(2)), 0, argb(gt.seal_inner, 255), 1.0, sc(3));
    SelectObject(dc, f_seal);
    let mut chars = poem.seal.chars();
    if let Some(c0) = chars.next() {
        text(dc, &c0.to_string(), r(c.right - 36, c.top + 20, c.right - 15, c.top + 38), gt.seal_ink, DT_CENTER);
    }
    if let Some(c1) = chars.next() {
        text(dc, &c1.to_string(), r(c.right - 36, c.top + 36, c.right - 15, c.top + 54), gt.seal_ink, DT_CENTER);
    }

    // Adaptive Songti verse couplet: larger for short verses, measured fit for long lines
    let verse_l = c.left + 28;
    let verse_r = c.right - 44;
    let max_chars = poem.lines[0].chars().count().max(poem.lines[1].chars().count());
    let mut verse_font = if max_chars <= 9 { f_serif } else { f_serif_sm };
    SelectObject(dc, verse_font);
    if verse_font == f_serif {
        let avail_px = sc(verse_r - verse_l);
        let fits = poem.lines.iter().all(|line| {
            winrust_common::dwrite::measure_text(dc, line, 0, DT_SINGLELINE | DT_NOPREFIX).0 <= avail_px
        });
        if !fits {
            verse_font = f_serif_sm;
            SelectObject(dc, verse_font);
        }
    }
    text(dc, poem.lines[0], r(verse_l, c.top + 22, verse_r, c.top + 52), gt.ink, DT_LEFT);
    text(dc, poem.lines[1], r(verse_l, c.top + 56, verse_r, c.top + 86), gt.ink, DT_LEFT);

    // Footer band: accented square dynasty badge + author + unified action cluster
    let dyn_rc = r(c.left + 16, footer_top + 10, c.left + 35, footer_top + 29);
    draw_bordered_pill(dc, dyn_rc, gt.pill_accent_bg, gt.pill_accent_border, sc(10));
    SelectObject(dc, f_tiny);
    text(dc, poem.dynasty, dyn_rc, gt.accent, DT_CENTER);
    text(dc, poem.author, r(c.left + 42, footer_top + 7, b.poem_note.left - 6, footer_top + 31), gt.sec, DT_LEFT);

    let note_hot = over == Some(Act::StartPoemNote);
    let note_rc = to_phys(b.poem_note);
    if note_hot {
        draw_bordered_pill(dc, note_rc, gt.pill_accent_bg, gt.pill_accent_border, sc(12));
    } else {
        g(Act::StartPoemNote, note_rc, gt.poem_footer_bg, gt.hover_card, sc(12));
    }
    let note_fg = if note_hot { gt.accent } else { gt.sec };
    SelectObject(dc, f_glyph);
    text(dc, "\u{E736}", RECT { left: note_rc.left + sc(4), right: note_rc.left + sc(18), ..note_rc }, note_fg, DT_CENTER);
    SelectObject(dc, f_tiny);
    text(dc, t!("О", "N", zh: "赏", tw: "賞"), RECT { left: note_rc.left + sc(18), right: note_rc.right - sc(4), ..note_rc }, note_fg, DT_CENTER);

    let copy_rc = to_phys(b.poem_copy);
    let copied = crate::poetry::recently_copied();
    if copied {
        fill(dc, copy_rc, gt.pill_accent_bg, sc(12));
    } else {
        g(Act::StartPoemCopy, copy_rc, gt.poem_footer_bg, gt.hover_card, sc(12));
    }
    SelectObject(dc, f_glyph);
    text(dc, if copied { "\u{E73E}" } else { "\u{E8C8}" }, copy_rc, if copied { gt.accent } else { gt.sec }, DT_CENTER);

    let next_rc = to_phys(b.poem_next);
    g(Act::StartPoemNext, next_rc, gt.poem_footer_bg, gt.hover_card, sc(12));
    text(dc, "\u{E72C}", next_rc, if over == Some(Act::StartPoemNext) { gt.ink } else { gt.sec }, DT_CENTER);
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

/// Shared vector Pomodoro tomato-clock icon beside the "番茄专注" header.
unsafe fn draw_pomo_tomato_icon(dc: HDC, rc: RECT) {
    crate::paint::draw_pomo_tomato_icon(dc, rc, SCALE.get().max(0.5));
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint_pomo_card(
    dc: HDC,
    b: &BentoLayout,
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    f_glyph: HFONT,
    f_title: HFONT,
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

    // Keep the round count next to the title, leaving the full lower row for actions.
    let p = crate::fly::start_bento::pomo_layout(c);
    let f_rc = to_phys(p.focus);
    let b_rc = to_phys(p.rest);
    let seg_rc = r(p.focus.left - 2, p.focus.top - 2, p.rest.right + 2, p.rest.bottom + 2);
    draw_pomo_tomato_icon(dc, r(c.left + 12, c.top + 12, c.left + 30, c.top + 30));
    SelectObject(dc, f_semi);
    let hdr = t!("Помодоро", "Pomodoro", zh: "番茄专注", tw: "番茄專注");
    let (tw, _) = winrust_common::dwrite::measure_text(dc, hdr, 0, DT_SINGLELINE | DT_NOPREFIX);
    let title = RECT { left: sc(c.left + 35), right: seg_rc.left - sc(74), ..f_rc };
    text(dc, hdr, title, gt.ink, DT_LEFT);
    SelectObject(dc, f_tiny);
    let rounds = tf!("{} шт", "{} done", zh: "{} 轮", tw: "{} 輪", snap.completed_today);
    let (rw, _) = winrust_common::dwrite::measure_text(dc, &rounds, 0, DT_SINGLELINE | DT_NOPREFIX);
    let left = (title.left + tw).min(title.right) + sc(8);
    let badge = RECT { left, right: (left + rw + sc(14)).min(seg_rc.left - sc(6)),
        top: f_rc.top + sc(2), bottom: f_rc.bottom - sc(2) };
    fill(dc, badge, gt.hover_card, badge.bottom - badge.top);
    text(dc, &rounds, badge, gt.sec, DT_CENTER);

    fill(dc, seg_rc, gt.hover_card, seg_rc.bottom - seg_rc.top);
    let active = if is_focus { f_rc } else { b_rc };
    fill(dc, active, pomo_col, active.bottom - active.top);
    text(dc, t!("25м", "Focus", zh: "专注", tw: "專注"), f_rc, if is_focus { btn_ink } else { gt.sec }, DT_CENTER);
    text(dc, t!("5м", "Break", zh: "休息", tw: "休息"), b_rc, if !is_focus { btn_ink } else { gt.sec }, DT_CENTER);

    let ring = to_phys(p.ring);
    draw_pomo_ring(dc, ring, snap.progress(), mix(gt.card_bg, gt.rail, 0.58), pomo_col);
    SelectObject(dc, f_title);
    text(dc, &snap.mmss(), ring, gt.ink, DT_CENTER);

    let goal = to_phys(p.goal);
    let icon = RECT { right: goal.left + sc(26), ..goal };
    let caption = RECT { left: icon.right, right: goal.right - sc(6), ..goal };
    SelectObject(dc, f_tiny);
    if let Some(id) = b.pomo_linked && let Some(name) = crate::todo::get_text(id) {
        let unlink = to_phys(p.unlink);
        draw_bordered_pill(dc, goal, gt.pill_accent_bg, gt.pill_accent_border, sc(14));
        text(dc, &name, RECT { right: unlink.left - sc(2), ..caption }, gt.ink, DT_LEFT);
        g(Act::PomoUnlink(id), inset(unlink, sc(2)), gt.pill_accent_bg, mix(gt.pill_accent_bg, pomo_col, 0.16), sc(10));
        text(dc, "×", unlink, gt.ink, DT_CENTER);
    } else {
        let hint = t!("Выберите задачу", "Link a task from To-Do", zh: "从待办中关联专注目标", tw: "從待辦中關聯專注目標");
        fill(dc, goal, gt.hover_card, sc(14));
        text(dc, hint, caption, gt.sec, DT_LEFT);
    }
    SelectObject(dc, f_glyph);
    text(dc, "\u{E916}", icon, gt.sec, DT_CENTER);

    let toggle = to_phys(p.toggle);
    let d = toggle.bottom - toggle.top;
    fill(dc, toggle, pomo_col, d);
    g(Act::PomoToggle, toggle, pomo_col, pomo_hot, d);
    SelectObject(dc, f_semi);
    let label = if snap.running {
        t!("Пауза", "Pause", zh: "暂停", tw: "暫停")
    } else {
        t!("Старт", "Start", zh: "开始", tw: "開始")
    };
    let (lw, _) = winrust_common::dwrite::measure_text(dc, label, 0, DT_SINGLELINE | DT_NOPREFIX);
    let x = (toggle.left + toggle.right - lw - sc(18)) / 2;
    draw_pomo_play_glyph(dc, RECT { left: x, right: x + sc(10), ..toggle }, snap.running, btn_ink);
    text(dc, label, RECT { left: x + sc(18), ..toggle }, btn_ink, DT_LEFT);

    let reset = to_phys(p.reset);
    fill(dc, reset, gt.hover_card, d);
    g(Act::PomoReset, reset, gt.hover_card, gt.pill_accent_bg, d);
    SelectObject(dc, f_glyph);
    text(dc, "\u{E72C}", reset, gt.ink, DT_CENTER);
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
