#![allow(unsafe_op_in_unsafe_fn)]
//! The month's six weeks in the calendar: its days and the grey days of the months before and after that fill them.
//! While the weeks glide to another month (`cal_wheel::glide`), the ones in sight move with them.

use super::*;
use crate::fly::cal_wheel::glide;

/// Text centred in `r`, cut off where it leaves the month's `area`.
unsafe fn label(dc: HDC, s: &str, r: RECT, area: RECT, c: u32) {
    winrust_common::dwrite::draw_text_clipped(dc, s, r, area, c, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
}

/// The part of `r` inside `area`, and whether that is all of it.
fn cut(r: RECT, area: RECT) -> (RECT, bool) {
    let c = RECT { left: r.left.max(area.left), top: r.top.max(area.top), right: r.right.min(area.right), bottom: r.bottom.min(area.bottom) };
    (c, (c.top, c.bottom) == (r.top, r.bottom))
}

/// Paints the weeks of the shown month, whose grid starts `cy` below the top of the panel.
pub(super) unsafe fn paint(dc: HDC, cy: i32, g: &dyn Fn(Act, RECT, u32, u32, i32), picked: (i32, i32, i32), f_txt: HFONT) {
    let ((y, m), p, today) = (CAL.get(), pal(), local_ymd());
    let go = glide::step();
    let moving = go.left != 0.0 || go.lit < 1.0;
    if moving {
        BUSY.set(true); // another frame, at the screen's pace
    }
    let area = r(0, cy + 82, CAL_W, cy + 326);
    let off = (go.left * sc(40) as f64).round() as i32;
    let at = |l: i32, t: i32, rr: i32, b: i32| {
        let c = r(l, t, rr, b);
        RECT { top: c.top + off, bottom: c.bottom + off, ..c }
    };
    let first = days_from_civil(y, m as u32, 1);
    let monday = glide::week_day(glide::top_week((y, m)));
    // the rows in sight, counted from the month's first week
    let from = -(go.left.ceil() as i32) - 1;
    let rows = if go.left == 0.0 { 0..6 } else { from..from + 9 };
    let grey = mix(p.dim, p.bg, 0.35);
    let round = sc(18);
    SelectObject(dc, f_txt);
    for row in rows {
        let (top, bottom) = (cy + 84 + 40 * row, cy + 120 + 40 * row);
        let band = at(0, top, CAL_W, bottom);
        if band.bottom <= area.top || band.top >= area.bottom {
            continue;
        }
        for col in 0..7 {
            let day_no = monday + 7 * row + col;
            let date = glide::day_date(day_no);
            let cell = at(18 + 42 * col, top, 60 + 42 * col, bottom);
            let (seen, whole) = cut(cell, area);
            let is_today = today == date;
            if is_today {
                fill(dc, seen, p.accent, if whole { round } else { 0 });
            } else if picked == date {
                fill(dc, seen, mix(p.bg, p.text, 0.14), if whole { round } else { 0 });
            } else if !moving {
                g(Act::CalDay(day_no - first + 1), cell, p.bg, mix(p.bg, p.text, 0.07), round);
            }
            if (date.0, date.1) != (y, m) {
                // a day of the month before or after; the one just left fades to grey
                let ink = if is_today { p.bg } else if (date.0, date.1) == go.was { mix(grey, p.text, 1.0 - go.lit) } else { grey };
                label(dc, &date.2.to_string(), cell, area, ink);
                continue;
            }
            let ink = if is_today { p.bg } else { mix(grey, p.text, go.lit) };
            label(dc, &date.2.to_string(), cell, area, ink);
        }
    }
}
