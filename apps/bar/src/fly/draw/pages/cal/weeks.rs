#![allow(unsafe_op_in_unsafe_fn)]
//! The month's six weeks in the redesigned calendar: Gregorian day, Lunar/SolarTerm/Festival
//! sub-label, subtle custom-countdown indicator dots, and active target-date picking state.

use super::*;
use crate::fly::cal_wheel::glide;

pub(super) struct Marks {
    pub(super) schedule: std::sync::Arc<crate::cn_holidays::Schedule>,
    off: &'static str,
    work: &'static str,
}

impl Marks {
    pub(super) fn new(off: &'static str, work: &'static str) -> Self {
        Self { schedule: crate::cn_holidays::snapshot(), off, work }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mark { Off, Work, Weekend, Plain }

fn mark(date: (i32, i32, i32), col: i32, schedule: Option<&crate::cn_holidays::Schedule>) -> Mark {
    let Some(schedule) = schedule else { return Mark::Plain };
    match schedule.lookup(date) {
        Some(h) if h.work => Mark::Work,
        Some(_) => Mark::Off,
        None if col >= 5 => Mark::Weekend,
        None => Mark::Plain,
    }
}

/// Keep the 46×36 hit target. The upper row has room for a dot, two digits and a badge.
fn cell_layout(cell: RECT, marked: bool) -> (RECT, RECT, RECT) {
    let badge = RECT {
        left: cell.right - sc(17), right: cell.right - sc(2),
        top: cell.top + sc(2), bottom: cell.top + sc(17),
    };
    let number = RECT {
        left: if marked { cell.left + sc(8) } else { cell.left },
        right: if marked { badge.left } else { cell.right },
        bottom: cell.top + sc(20), ..cell
    };
    let x = if marked { cell.left + sc(4) } else { cell.right - sc(8) };
    let y = cell.top + sc(5);
    let size = sc(3).max(3);
    (number, badge, RECT { left: x, top: y, right: x + size, bottom: y + size })
}

/// Text centred in `rc`, cut off where it leaves the month's `area`.
unsafe fn label(dc: HDC, s: &str, rc: RECT, area: RECT, c: u32) {
    nativebar_common::dwrite::draw_text_clipped(dc, s, rc, area, c, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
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
    gt: &GlassTokens,
    g: &dyn Fn(Act, RECT, u32, u32, i32),
    picked: (i32, i32, i32),
    f_txt: HFONT,
    f_tiny: HFONT,
    marks: Option<&Marks>,
) {
    let ((y, m), today) = (CAL.get(), local_ymd());
    let card_bg = gt.card_bg;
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
    let today_s = days_from_civil(today.0, today.1 as u32, today.2 as u32);
    let monday = glide::week_day(glide::top_week((y, m)));
    let from = -(go.left.ceil() as i32) - 1;
    let rows = if go.left == 0.0 { 0..6 } else { from..from + 9 };
    let grey = mix(gt.sec, card_bg, 0.55);
    let round = sc(20);
    let on_acc = gt.on_accent;
    let scale = SCALE.get().max(1.0);
    let cd_open = cal_cd_input::open();
    let cd_target = cd_open.then(cal_cd_input::target_date);

    // Precompute zero-allocation day bitmasks for prev / current / next months for countdown dots.
    let prev_ym = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
    let next_ym = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let mask_prev = crate::countdown::custom_day_mask(prev_ym.0, prev_ym.1);
    let mask_cur = crate::countdown::custom_day_mask(y, m);
    let mask_next = crate::countdown::custom_day_mask(next_ym.0, next_ym.1);
    let holiday_bg = mix(card_bg, gt.seal_ink, if gt.dark { 0.17 } else { 0.11 });
    let holiday_ink = if gt.dark { rgb(255, 166, 161) } else { rgb(164, 40, 43) };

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
            let is_past = day_no < today_s;
            let is_cd_target = cd_target == Some(date);
            let kind = mark(date, col, marks.map(|m| m.schedule.as_ref()));
            let marked = matches!(kind, Mark::Off | Mark::Work);
            let cell_rad = if !whole { 0 } else if marked { sc(14) } else { round };
            let (num_rc, badge, dot_rc) = cell_layout(cell, marked);
            let off_day = kind == Mark::Off;

            if off_day && !is_today {
                let bg = if in_month { holiday_bg } else { mix(holiday_bg, card_bg, 0.36) };
                fill(dc, seen, bg, cell_rad);
                if (is_picked && !cd_open) || is_cd_target {
                    if whole {
                        let ring = inset(cell, sc(1));
                        fill_outline_alpha(dc, ring, 0, argb(gt.accent, 255), (1.8 * scale).min(3.5), sc(12));
                    }
                } else if !moving && !(cd_open && is_past) {
                    g(Act::CalDay(day_no - first + 1), cell, bg, mix(bg, holiday_ink, 0.09), cell_rad);
                }
            } else if is_today && is_cd_target {
                fill(dc, seen, gt.accent, cell_rad);
                if whole {
                    let inner = inset(seen, sc(2).max(2));
                    let ring = RECT { left: inner.left, top: inner.top, right: inner.right - 1, bottom: inner.bottom - 1 };
                    fill_outline_alpha(dc, ring, 0, argb(on_acc, 225), (1.5 * scale).min(3.0), (round - sc(4)).max(2));
                }
            } else if is_cd_target {
                let target_bg = mix(card_bg, gt.accent, if gt.dark { 0.24 } else { 0.17 });
                fill(dc, seen, target_bg, cell_rad);
                if whole {
                    let ring = RECT { left: seen.left + 1, top: seen.top + 1, right: seen.right - 2, bottom: seen.bottom - 2 };
                    fill_outline_alpha(dc, ring, 0, argb(gt.accent, 255), (1.8 * scale).min(3.5), (round - 2).max(2));
                }
            } else if is_today {
                fill(dc, seen, gt.accent, cell_rad);
            } else if is_picked {
                if cd_open && is_past {
                    draw_bordered_pill(dc, seen, mix(card_bg, gt.sec, 0.06), gt.card_border, cell_rad);
                } else {
                    draw_bordered_pill(dc, seen, gt.pill_accent_bg, gt.pill_accent_border, cell_rad);
                }
            } else if !moving && !(cd_open && is_past) {
                g(Act::CalDay(day_no - first + 1), cell, card_bg, gt.hover_card, round);
            }

            let lunar = crate::lunar::from_solar(date.0, date.1, date.2);
            let sub_text = lunar.as_ref().map(crate::lunar::LunarDate::cell_label).unwrap_or_default();
            let is_hi = lunar.as_ref().is_some_and(crate::lunar::LunarDate::is_highlight);

            let red = if in_month { holiday_ink } else { mix(holiday_ink, card_bg, 0.32) };
            let num_ink = if is_today {
                on_acc
            } else if off_day && !(cd_open && is_past) {
                red
            } else if is_cd_target {
                gt.accent
            } else if cd_open && is_past {
                if in_month { grey } else { mix(grey, card_bg, 0.35) }
            } else if !in_month {
                if (date.0, date.1) == go.was { mix(grey, gt.ink, 1.0 - go.lit) } else { grey }
            } else if kind == Mark::Weekend {
                mix(grey, holiday_ink, go.lit)
            } else {
                mix(grey, gt.ink, go.lit)
            };
            let sub_ink = if is_today {
                mix(on_acc, gt.accent, 0.14)
            } else if off_day && !(cd_open && is_past) {
                red
            } else if is_cd_target {
                gt.accent
            } else if cd_open && is_past {
                mix(grey, card_bg, if in_month { 0.22 } else { 0.45 })
            } else if is_hi && in_month {
                gt.accent
            } else if in_month {
                gt.sec
            } else {
                grey
            };

            let sub_rc = RECT { top: cell.top + sc(17), bottom: cell.bottom - sc(3), ..cell };
            SelectObject(dc, f_txt);
            label(dc, &date.2.to_string(), num_rc, area, num_ink);
            if !sub_text.is_empty() {
                SelectObject(dc, f_tiny);
                label(dc, &sub_text, sub_rc, area, sub_ink);
            }

            if marked && let Some(marks) = marks {
                let (visible, full) = cut(badge, area);
                if visible.bottom > visible.top {
                    let (tag, color) = if off_day {
                        (marks.off, rgb(194, 48, 54))
                    } else {
                        (marks.work, rgb(82, 101, 124))
                    };
                    fill(dc, visible, color, if full { sc(7) } else { 0 });
                    SelectObject(dc, f_tiny);
                    label(dc, tag, badge, area, rgb(255, 255, 255));
                }
            }

            // Move the countdown dot to the left only when a badge occupies its usual corner.
            let has_cd = if (date.0, date.1) == (y, m) {
                (mask_cur & (1u32 << (date.2 as u32 - 1))) != 0
            } else if (date.0, date.1) == prev_ym {
                (mask_prev & (1u32 << (date.2 as u32 - 1))) != 0
            } else if (date.0, date.1) == next_ym {
                (mask_next & (1u32 << (date.2 as u32 - 1))) != 0
            } else {
                crate::countdown::has_custom_on(date)
            };
            if has_cd {
                if dot_rc.top >= area.top && dot_rc.bottom <= area.bottom {
                    let dot_col = if is_today {
                        on_acc
                    } else if cd_open && is_past {
                        mix(gt.accent, card_bg, 0.50)
                    } else if !in_month {
                        mix(gt.accent, card_bg, 0.40)
                    } else {
                        gt.accent
                    };
                    fill(dc, dot_rc, dot_col, dot_rc.right - dot_rc.left);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_overrides_weekends_but_only_in_the_mainland_calendar() {
        let schedule = crate::cn_holidays::snapshot();
        assert_eq!(mark((2026, 2, 14), 5, Some(&schedule)), Mark::Work);
        assert_eq!(mark((2026, 2, 15), 6, Some(&schedule)), Mark::Off);
        assert_eq!(mark((2026, 2, 24), 1, Some(&schedule)), Mark::Plain);
        assert_eq!(mark((2026, 2, 7), 5, Some(&schedule)), Mark::Weekend);
        assert_eq!(mark((2026, 2, 15), 6, None), Mark::Plain);
    }

    #[test]
    fn holiday_badge_clears_the_number_lunar_text_and_countdown() {
        let old = SCALE.get();
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5] {
            SCALE.set(scale);
            let cell = r(23, 114, 23 + CAL_CELL_W, 114 + CAL_CELL_H);
            let (num, badge, dot) = cell_layout(cell, true);
            assert!(cell.left < dot.left && dot.right <= num.left);
            assert!(num.right - num.left >= sc(20) && num.right <= badge.left);
            assert!(badge.right < cell.right && badge.bottom <= cell.top + sc(17));
            assert!(badge.right - badge.left >= sc(14));
        }
        SCALE.set(old);
    }

    #[test]
    #[ignore = "writes offscreen calendar grids to NATIVEBAR_SNAP_DIR"]
    fn render_holiday_grids() {
        let out = std::path::PathBuf::from(std::env::var_os("NATIVEBAR_SNAP_DIR").unwrap());
        assert!(std::env::var_os("NATIVEBAR_TEST_ROOT").is_some());
        std::fs::create_dir_all(&out).unwrap();
        let old_month = CAL.replace((2026, 2));
        let old_scale = SCALE.get();
        let marks = Marks::new("休", "班");
        unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput { GdiplusVersion: 1, ..zeroed() };
            assert_eq!(GdiplusStartup(&mut token, &input, null_mut()), 0);
            for (theme, scale) in [("sunset", 1.0), ("iris", 1.25), ("graphite", 1.5)] {
                nativebar_common::style::preset_by_id(theme).unwrap().apply();
                nativebar_common::style::reload();
                SCALE.set(scale);
                glide::rest();
                let gt = glass_tokens();
                let mut cm = cal_metrics_for(true, false, 0, false, false, false, 1, 960);
                cm.cal_grid_y = 4;
                let (w, h) = (sc(CAL_W), sc(6 * CAL_ROW_H + 8));
                let mut canvas = crate::surface::Surface::default();
                assert!(canvas.resize(null_mut(), w, h, true));
                let dc = canvas.dc;
                let txt = canvas.font(ui_face(), sc(13), 400);
                let tiny = canvas.font(ui_face(), sc(11), 400);
                fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, gt.card_bg, 0);
                SetBkMode(dc, TRANSPARENT as i32);
                nativebar_common::dwrite::begin_text_frame(dc, w, h);
                paint(dc, cm, &gt, &|_, _, _, _, _| {}, (2026, 2, 17), txt, tiny, Some(&marks));
                nativebar_common::dwrite::finish_text_frame();
                GdiFlush();
                let mut bgra = std::slice::from_raw_parts(canvas.bits.cast::<u8>(), (w * h * 4) as usize).to_vec();
                for px in bgra.chunks_exact_mut(4) { px[3] = 255; }
                let frame = nativebar_ui::headless::OffscreenFrame {
                    width: w, height: h, bgra, focus: nativebar_ui::focus::FocusTree::new(),
                };
                std::fs::write(out.join(format!("holiday-{theme}.png")), frame.to_png()).unwrap();
            }
        }
        SCALE.set(old_scale);
        CAL.set(old_month);
    }
}
