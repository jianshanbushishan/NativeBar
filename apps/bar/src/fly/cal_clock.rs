//! Calendar flyout live clock formatting and adaptive vertical card metrics.
//! Pure layout helpers keep `calendar.rs`, `cal_wheel.rs`, and `draw/pages/cal.rs` in sync.

use super::*;

pub(super) const PAD: i32 = 12;
pub(super) const CARD_GAP: i32 = 10;
pub(super) const CARD_L: i32 = PAD;
pub(super) const CARD_R: i32 = CAL_W - PAD;
pub(super) const CAL_GRID_LEFT: i32 = 21;
pub(super) const CAL_COL_W: i32 = 50;
pub(super) const CAL_CELL_W: i32 = 46;
pub(super) const CAL_CELL_H: i32 = 36;
pub(super) const CAL_ROW_H: i32 = 38;
pub(super) const CAL_HDR_H: i32 = 58;
pub(super) const CD_COLS: usize = 2;
pub(super) const CD_ROWS: usize = 2;
pub(super) const CD_ROW_H: i32 = 44;

/// Whether the Notifications card is shown above the calendar.
pub(super) fn cal_show_notifs(hide_opt: bool) -> bool { !hide_opt }
pub(super) fn cal_notifs_on() -> bool { cal_show_notifs(crate::opt(Opt::CalNoNotifs) != 0) }

/// Available logical height above/below the taskbar for the open flyout.
pub(super) fn logical_room() -> i32 {
    let room = BAR_ROOM.get();
    let s = SCALE.get();
    if room <= 0 || s <= 0.0 {
        return 960;
    }
    (room as f32 / s).floor() as i32
}

/// Vertical layout of the calendar flyout's 3 stacked frosted cards (logical px):
/// Notifications + Lunar Calendar + Countdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CalMetrics {
    pub(super) show_notifs: bool,
    pub(super) notif_collapsed: bool,
    pub(super) notif_rows: usize,
    pub(super) cd_vis_rows: usize,
    pub(super) notif_y: i32,
    pub(super) notif_h: i32,
    pub(super) cal_y: i32,
    pub(super) cal_grid_y: i32,
    pub(super) cal_sel_y: i32,
    pub(super) cal_sel_h: i32,
    pub(super) cal_h: i32,
    pub(super) bottom_y: i32,
    pub(super) cd_form_y: i32,
    pub(super) cd_form_h: i32,
    pub(super) cd_list_y: i32,
    pub(super) cd_list_h: i32,
    pub(super) bottom_h: i32,
    pub(super) total_h: i32,
}

fn build_metrics(
    show_notifs: bool,
    notif_collapsed: bool,
    notif_rows: usize,
    note_count: usize,
    reading_note: bool,
    cal_sel_h: i32,
    cd_form_open: bool,
    cd_vis_rows: usize,
) -> CalMetrics {
    let notif_y = PAD;
    let notif_h = if !show_notifs {
        0
    } else if notif_collapsed {
        36
    } else if reading_note {
        154
    } else if note_count == 0 {
        62
    } else {
        36 + 46 * notif_rows as i32 + 4
    };

    let cal_y = if show_notifs { notif_y + notif_h + CARD_GAP } else { PAD };
    let cal_grid_y = cal_y + 112;
    let cal_sel_y = cal_grid_y + 6 * CAL_ROW_H + 2;
    let cal_h = 112 + 6 * CAL_ROW_H + if cal_sel_h > 0 { cal_sel_h + 8 } else { 6 };

    let bottom_y = cal_y + cal_h + CARD_GAP;
    let cd_form_y = bottom_y + 34;
    let cd_form_h = if cd_form_open { 32 } else { 0 };
    let cd_list_y = cd_form_y + if cd_form_h > 0 { cd_form_h + 4 } else { 0 };
    let vis = cd_vis_rows.max(1);
    let cd_list_h = CD_ROW_H * vis as i32;
    let bottom_h = (cd_list_y + cd_list_h + 8) - bottom_y;
    let total_h = bottom_y + bottom_h + PAD;

    CalMetrics {
        show_notifs,
        notif_collapsed,
        notif_rows,
        cd_vis_rows: vis,
        notif_y,
        notif_h,
        cal_y,
        cal_grid_y,
        cal_sel_y,
        cal_sel_h,
        cal_h,
        bottom_y,
        cd_form_y,
        cd_form_h,
        cd_list_y,
        cd_list_h,
        bottom_h,
        total_h,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cal_metrics_for(
    hide_notifs: bool,
    notif_collapsed: bool,
    note_count: usize,
    reading_note: bool,
    show_sel_strip: bool,
    cd_form_open: bool,
    cd_rows: usize,
    avail_h: i32,
) -> CalMetrics {
    let show_notifs = cal_show_notifs(hide_notifs);
    let mut notif_rows = if !show_notifs || notif_collapsed || note_count == 0 {
        0
    } else if reading_note {
        1
    } else {
        note_count.min(crate::notif::ROWS)
    };
    let mut cd_vis_rows = cd_rows.clamp(1, CD_ROWS);

    // Gracefully reduce visible rows when monitor height is tight (e.g. 1080p @ 150% DPI).
    let strip = if show_sel_strip { 24 } else { 0 };
    let build = |rows, height, tiles| build_metrics(show_notifs, notif_collapsed, rows, note_count, reading_note, height, cd_form_open, tiles);
    let mut m = build(notif_rows, strip, cd_vis_rows);
    while m.total_h > avail_h && (notif_rows > 1 || cd_vis_rows > 1) {
        if notif_rows > 1 && !reading_note {
            notif_rows -= 1;
        } else if cd_vis_rows > 1 {
            cd_vis_rows -= 1;
        } else {
            break;
        }
        m = build(notif_rows, strip, cd_vis_rows);
    }
    // Reserve the second line across date changes so selecting a holiday never moves the grid.
    // A short screen keeps every existing row and uses the compact single-line holiday text.
    if show_sel_strip && nativebar_common::lang!() == nativebar_common::Lang::Zh && m.total_h + 16 <= avail_h {
        m = build(notif_rows, strip + 16, cd_vis_rows);
    }
    m
}

pub(super) fn cal_metrics_with_count(show_notifs: bool, note_count: usize) -> CalMetrics {
    let today = local_ymd();
    let cd_items = crate::countdown::entries(today, CD_COLS * CD_ROWS).len().max(1);
    let cd_rows = cd_items.div_ceil(CD_COLS).clamp(1, CD_ROWS);
    cal_metrics_for(
        !show_notifs,
        cal_todo_input::notif_collapsed(),
        note_count,
        READING.get().is_some(),
        true,
        cal_cd_input::open(),
        cd_rows,
        logical_room(),
    )
}

pub(super) fn cal_metrics() -> CalMetrics {
    let show_notifs = cal_notifs_on();
    let note_count = if show_notifs {
        crate::notif::merged_snapshot().map_or(0, |v| v.len())
    } else {
        0
    };
    cal_metrics_with_count(show_notifs, note_count)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClockMode {
    H12,
    H24,
}

/// Default calendar clock is always 24h unless the user explicitly selected 12h.
pub(super) fn resolve_clock_mode(hour_setting: u8, forced_24h: Option<bool>) -> ClockMode {
    match hour_setting {
        12 => ClockMode::H12,
        24 => ClockMode::H24,
        _ if forced_24h == Some(false) => ClockMode::H12,
        _ => ClockMode::H24,
    }
}

/// Returns `(main_hm, muted_sec_suffix)` for the tight baseline clock in 方案 C header.
pub(super) unsafe fn cal_clock_hm_sec(t: &SYSTEMTIME) -> (String, String) {
    let (_, h24) = crate::clock_prefs();
    let mode = resolve_clock_mode(crate::settings::clock_format::hour_mode(), h24);
    let (h, m, s) = (t.wHour % 24, t.wMinute % 60, t.wSecond % 60);
    match mode {
        ClockMode::H24 => (format!("{h:02}:{m:02}"), format!(":{s:02}")),
        ClockMode::H12 => {
            let h12 = match h % 12 { 0 => 12, v => v };
            (format!("{h12}:{m:02}"), format!(":{s:02}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_metrics_stack_and_adapt_to_tight_room() {
        let empty = cal_metrics_for(false, false, 0, false, false, false, 3, 960);
        assert!(empty.notif_y < empty.cal_y);
        assert!(empty.cal_y + empty.cal_h < empty.bottom_y);
        assert!(empty.bottom_y < empty.cd_list_y);
        assert_eq!(empty.notif_h, 62);

        let collapsed = cal_metrics_for(false, true, 3, false, false, false, 3, 960);
        assert_eq!(collapsed.notif_h, 36);
        assert!(collapsed.total_h < empty.total_h);

        let hidden = cal_metrics_for(true, false, 3, false, false, false, 3, 960);
        assert_eq!(hidden.notif_h, 0);
        assert_eq!(hidden.cal_y, PAD);
        assert!(hidden.total_h < collapsed.total_h);

        // At 150% DPI on 1080p (~653 logical px room), rows adapt cleanly to fit without clipping.
        let tight = cal_metrics_for(false, false, 3, false, false, false, 3, 653);
        assert!(tight.total_h <= 653, "tight total_h {} exceeded 653", tight.total_h);
        assert!(tight.notif_rows >= 1 && tight.cd_vis_rows >= 1);

        // Single-row Calendar-linked composer stays compact (32 logical px) and fits tight rooms too.
        let open_form = cal_metrics_for(false, false, 0, false, true, true, 2, 653);
        assert_eq!(open_form.cd_form_h, 32);
        assert!(open_form.total_h <= 653, "open composer total_h {} exceeded 653", open_form.total_h);
        assert!(open_form.cd_list_y > open_form.cd_form_y + open_form.cd_form_h);
    }

    #[test]
    fn clock_mode_defaults_to_24h() {
        assert_eq!(resolve_clock_mode(0, None), ClockMode::H24);
        assert_eq!(resolve_clock_mode(0, Some(true)), ClockMode::H24);
        assert_eq!(resolve_clock_mode(0, Some(false)), ClockMode::H12);
        assert_eq!(resolve_clock_mode(12, None), ClockMode::H12);
        assert_eq!(resolve_clock_mode(24, Some(false)), ClockMode::H24);
    }
}
