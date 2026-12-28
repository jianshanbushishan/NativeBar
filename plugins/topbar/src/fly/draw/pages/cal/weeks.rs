#![allow(unsafe_op_in_unsafe_fn)]
//! The month's six weeks in the redesigned calendar: Gregorian day, Lunar/SolarTerm/Festival
//! sub-label, and a tiny indicator dot on dates with unfinished To-Do items.

use super::*;
use crate::fly::cal_wheel::glide;

/// Text centred in `rc`, cut off where it leaves the month's `area`.
unsafe fn label(dc: HDC, s: &str, rc: RECT, area: RECT, c: u32) {
    winrust_common::dwrite::draw_text_clipped(dc, s, rc, area, c, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
}

/// The part of `rc` inside `area`, and whether that is all of it.
fn cut(rc: RECT, area: RECT) -> (RECT, bool) {
    let c = RECT {
        left: rc.left.max(area.left),
        top: rc.top.max(area.top),
        right: rc.right.min(area.right),
        bottom: rc.bottom.min(area.bottom),
    };
    (c, (c.top, c.bottom) == (rc.top, rc.bottom))
}

/// Paints the 6 weeks of the shown month inside `cm.cal_grid_y .. cm.cal_grid_y + 6 * CAL_ROW_H`.
pub(super) unsafe fn paint(
    dc: HDC,
    cm: CalMetrics,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    picked: (i32, i32, i32),
    f_txt: HFONT,
    f_tiny: HFONT,
) {
    let ((y, m), p, today) = (CAL.get(), pal(), local_ymd());
    let card_bg = card();
    let go = glide::step();
    let moving = go.left != 0.0 || go.lit < 1.0;
    if moving {
        BUSY.set(true);
    }
    let area = r(0, cm.cal_grid_y, CAL_W, cm.cal_grid_y + 6 * CAL_ROW_H);
    let off = (go.left * sc(CAL_ROW_H) as f64).round() as i32;
    let at = |l: i32, t: i32, rr: i32, b: i32| {
        let c = r(l, t, rr, b);
        RECT { top: c.top + off, bottom: c.bottom + off, ..c }
    };
    let first = days_from_civil(y, m as u32, 1);
    let monday = glide::week_day(glide::top_week((y, m)));
    let from = -(go.left.ceil() as i32) - 1;
    let rows = if go.left == 0.0 { 0..6 } else { from..from + 9 };
    let grey = mix(p.dim, card_bg, 0.35);
    let round = sc(9);
    let on_acc = on_accent();

    for row in rows {
        let top = cm.cal_grid_y + CAL_ROW_H * row;
        let bottom = top + CAL_CELL_H;
        let band = at(0, top, CAL_W, bottom);
        if band.bottom <= area.top || band.top >= area.bottom {
            continue;
        }
        for col in 0..7 {
            let day_no = monday + 7 * row + col;
            let date = glide::day_date(day_no);
            let l = CAL_GRID_LEFT + CAL_COL_W * col + 2;
            let cell = at(l, top, l + CAL_CELL_W, bottom);
            let (seen, whole) = cut(cell, area);
            let is_today = today == date;
            let in_month = (date.0, date.1) == (y, m);
            let is_picked = picked == date;

            if is_today {
                fill(dc, seen, p.accent, if whole { round } else { 0 });
            } else if is_picked {
                let sel_bg = mix(card_bg, p.accent, 0.16);
                fill(dc, seen, p.accent, if whole { round } else { 0 });
                fill(dc, inset(seen, 1), sel_bg, if whole { (round - 1).max(0) } else { 0 });
            } else if !moving {
                g(Act::CalDay(day_no - first + 1), cell, card_bg, mix(card_bg, p.text, 0.07), round);
            }

            let lunar = crate::lunar::from_solar(date.0, date.1, date.2);
            let sub_text = lunar.as_ref().map(crate::lunar::LunarDate::cell_label).unwrap_or_default();
            let is_hi = lunar.as_ref().is_some_and(crate::lunar::LunarDate::is_highlight);

            let num_ink = if is_today {
                on_acc
            } else if !in_month {
                if (date.0, date.1) == go.was { mix(grey, p.text, 1.0 - go.lit) } else { grey }
            } else {
                mix(grey, p.text, go.lit)
            };
            let sub_ink = if is_today {
                mix(on_acc, p.accent, 0.12)
            } else if is_hi && in_month {
                p.accent
            } else if in_month {
                p.dim
            } else {
                grey
            };

            let num_rc = RECT { bottom: cell.top + sc(20), ..cell };
            let sub_rc = RECT { top: cell.top + sc(17), bottom: cell.bottom - sc(3), ..cell };
            SelectObject(dc, f_txt);
            label(dc, &date.2.to_string(), num_rc, area, num_ink);
            if !sub_text.is_empty() {
                SelectObject(dc, f_tiny);
                label(dc, &sub_text, sub_rc, area, sub_ink);
            }

            // Tiny To-Do dot indicator at bottom center for dates with unfinished tasks
            if crate::todo::has_undone_on(date) && whole {
                let d = sc(3);
                let cx = (cell.left + cell.right) / 2;
                let dy = cell.bottom - sc(4);
                let dot_col = if is_today { on_acc } else { p.accent };
                fill(dc, RECT { left: cx - d / 2, top: dy - d / 2, right: cx + d - d / 2, bottom: dy + d - d / 2 }, dot_col, d);
            }
        }
    }
}
