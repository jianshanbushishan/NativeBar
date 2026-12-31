use super::*;
use notes::NotesPos;

pub(crate) fn layout(w: i32) -> Layout {
    BarContent::current().place(w, 0)
}

pub(crate) fn natural_bar_width() -> i32 {
    BarContent::current().natural_width()
}

/// One snapshot for sizing the bar, laying it out and resolving the resulting button slots.
/// The compact path doesn't allocate any label or position vectors.
struct BarContent {
    primary: i32,
    lead: &'static [i32],
    labels: Vec<bool>,
    start_left: bool,
    align_left: bool,
    gear: bool,
    fit: bool,
    gap: i32,
    icon_min: i32,
    icon_max: i32,
    label_max: i32,
    tray_slots: i32,
    sys: i32,
    clock: i32,
    notes: NotesPos,
    pomo: i32,
}

impl BarContent {
    fn current() -> Self {
        let primary = primary_n();
        let labeled = show_labels();
        let labels = if labeled {
            BTNS.with_borrow(|b| b.iter().take(primary).enumerate().map(|(i, b)| i > 0 && !b.wins.is_empty()).collect())
        } else {
            Vec::new()
        };
        let (icon_min, icon_slot, label_max) = bar_button_limits();
        let icon_max = fit::compact_reserve(labeled, icon_slot, fit::compact_width(icon_px(), icon_air()));
        let pomo = if opt(Opt::HideBarPomo) != 0 { 0 } else if vert() { sc(POMO_VERT_H) } else { sc(POMO_BAR_W) };
        Self {
            primary: primary as i32, lead: lead_keys(), labels,
            start_left: i18n::style::start_left(), align_left: i18n::style::align_left(), gear: gear_on_bar(),
            fit: labeled && fit_mode(), gap: bar_gap(), icon_min, icon_max, label_max,
            tray_slots: tray_count() as i32, sys: sys_w(), clock: clock_w(), notes: notes::bar_pos(), pomo,
        }
    }

    fn gear_space(&self) -> i32 {
        if self.gear { sc(GEAR_X.1 + 6) } else { 0 }
    }

    fn notes_space(&self) -> i32 {
        match self.notes {
            NotesPos::Left => sc(NOTES_BAR_W + 6),
            NotesPos::TrayRight => sc(NOTES_BAR_W) + 2 * sc(2),
            NotesPos::ClockLeft => sc(NOTES_BAR_W) + sc(4),
            NotesPos::Hidden => 0,
        }
    }

    fn natural_width(&self) -> i32 {
        let labeled = self.labels.iter().filter(|&&on| on).count() as i32;
        let compact = self.primary + self.lead.len() as i32 - labeled - i32::from(self.start_left);
        let left = sc(GEAR_X.0) + self.gear_space() + if self.start_left { self.icon_max + self.gap } else { 0 };
        let right = sc(6) + self.clock + sc(4) + self.sys + self.tray_slots * sc(24) + sc(16);
        let widgets = self.notes_space() + if self.pomo > 0 { self.pomo + sc(4) } else { 0 };
        fit::content_width(compact, labeled, self.gap, self.icon_max, self.label_max, left, right + widgets)
    }

    fn place(&self, w: i32, inset: i32) -> Layout {
        let (gap, lead, sl) = (self.gap, self.lead.len() as i32, self.start_left);
        // Show Desktop always reaches the screen edge. The other groups move with the inset.
        let showdesk_x = w - sc(6);
        let end = showdesk_x - inset;
        let clock = (end - self.clock, end);
        let mut cur_r = if self.clock > 0 { clock.0 - sc(4) } else { end };
        let tray_w = sc(24) * self.tray_slots;
        let left = sc(GEAR_X.0) + self.gear_space();
        // Reserve every button (including a corner Start) before optional widgets. On short bars
        // keep Notes first, then Pomodoro. Never change the saved choices when space runs out.
        let total = (self.primary + lead).max(1);
        let min_row = total * self.icon_min + (total - 1) * gap;
        let spare = cur_r - self.sys - tray_w - sc(8) - left - min_row;
        let notes_w = self.notes_space();
        let pos = if notes_w <= spare { self.notes } else { NotesPos::Hidden };
        let remaining = if pos == NotesPos::Hidden { spare } else { spare - notes_w };
        let pomo = (self.pomo > 0 && self.pomo + sc(4) <= remaining).then(|| {
            let span = (cur_r - self.pomo, cur_r);
            cur_r = span.0 - sc(4);
            span
        });
        let mut notes = (pos == NotesPos::ClockLeft).then(|| {
            let span = (cur_r - sc(NOTES_BAR_W), cur_r);
            cur_r -= notes_w;
            span
        });
        let sys = (cur_r - self.sys, cur_r);
        let mut tray_end = sys.0;
        if pos == NotesPos::TrayRight {
            let b = tray_end - sc(2);
            notes = Some((b - sc(NOTES_BAR_W), b));
            tray_end -= notes_w;
        }
        let apps = (tray_end - tray_w, tray_end);
        let right = apps.0 - sc(8);
        let notes_left = if pos == NotesPos::Left { notes_w } else { 0 };
        let room = (right - left - notes_left).max(1);
        let labeled = self.labels.iter().filter(|&&on| on).count() as i32;
        let compact = total - labeled;
        // A detached Start uses the same width as the other compact slots. Shrink them
        // together so reserving a full-size Start cannot push the last app under the tray.
        let (bw, lw) = if self.labels.is_empty() {
            let bw = fit::compact_slot(total, room, gap, self.icon_max, self.icon_min);
            (bw, bw)
        } else {
            compute_widths(room, gap, compact, labeled, self.icon_min, self.icon_max, self.label_max, self.fit)
        };
        let gear_x = sc(GEAR_X.0) + if sl { bw + gap } else { 0 };
        let nx = gear_x + self.gear_space();
        if pos == NotesPos::Left {
            notes = Some((nx, nx + sc(NOTES_BAR_W)));
        }
        let left_min = nx + notes_left;
        let group_w = fit::content_width(compact - i32::from(sl), labeled, gap, bw, lw, 0, 0);
        let right_limit = (right - group_w).max(left_min);
        let x0 = if self.align_left { left_min } else { ((w - group_w) / 2).clamp(left_min, right_limit) };
        let start_x = if sl { sc(GEAR_X.0) } else { x0 };
        let mut btn_x = Vec::with_capacity(self.labels.len());
        let mut btn_w = Vec::with_capacity(self.labels.len());
        if !self.labels.is_empty() {
            btn_x.push(start_x);
            btn_w.push(bw);
            let mut cur = x0 + (lead + i32::from(!sl)) * (bw + gap);
            for &on in self.labels.iter().skip(1) {
                let width = if on { lw } else { bw };
                btn_x.push(cur);
                btn_w.push(width);
                cur += width + gap;
            }
        }
        Layout {
            lead, lead_keys: self.lead, start_left: sl, gear_x, start_x, x0, bw, gap,
            apps, sys, notes, pomo, clock, showdesk_x, btn_x, btn_w, edge: x0 == left_min,
        }
    }
}

pub(crate) unsafe fn hit(hwnd: HWND, x: i32, y: i32) -> i32 {
    let mut r: RECT = zeroed();
    GetClientRect(hwnd, &mut r);
    if !dropopen::inside(r.right, r.bottom, x, y) { return NONE; } // captured mouse events can be outside the bar
    // a side bar runs the same layout along its height
    let (x, w) = if vert() { (y, r.bottom) } else { (x, r.right) };
    let content = BarContent::current();
    hit_axis(&content.place(w, 0), x, content.primary, content.gear, || {
        let (bx, by) = bar_pos();
        if vert() { by <= 0 } else { bx <= 0 }
    })
}

fn hit_axis(l: &Layout, x: i32, primary: i32, gear: bool, at_edge: impl FnOnce() -> bool) -> i32 {
    let sl = l.start_left;
    if sl {
        if x < l.start_x + l.bw {
            return 0; // Start reaches all the way to the screen corner
        }
        if gear && x >= l.gear_x && x < l.gear_x + sc(GEAR_X.1) {
            return GEAR;
        }
    } else if gear && x < l.gear_x + sc(GEAR_X.1) {
        return GEAR;
    } else if let Some((_, b)) = l.notes && b <= l.x0 && x >= 0 && x < b {
        return NOTES_I;
    }
    // Start pinned left and the gear already reach the corner. Without them the row's first button takes the padding
    // before it when the row starts at the bar's start and the bar at the screen's edge: the corner pixel opens it (#675)
    let corner = x >= 0 && !sl && !gear && l.edge && at_edge();
    let first = || slot_key(0, l.lead_keys, true, sl);
    if x >= l.clock.1 {
        return if x < l.showdesk_x { NONE } else { SHOWDESK };
    }
    if x >= l.clock.0 && l.clock.1 > l.clock.0 {
        return CLOCK;
    }
    if let Some((a, b)) = l.pomo && x >= a && x < b {
        return POMO_I;
    }
    if let Some((a, b)) = l.notes && x >= a && x < b {
        return NOTES_I;
    }
    if x >= l.sys.0 && x < l.sys.1 {
        let d = x - l.sys.0;
        let (lw, ww, vw) = (sc(lang_slot()), sc(net_slot()), sc(vol_slot()));
        let vol_end = lw + ww + vw;
        return if d < lw { LANG } else if ww > 0 && d < lw + ww { WIFI_I } else if vw > 0 && d < vol_end { VOL_I } else if BAT.get().0 >= 0 { BAT_I } else { NONE };
    }
    if x >= l.apps.0 && x < l.apps.1 {
        // no chevron when nothing is hidden: the first kept icon then sits in its slot
        return TAPP + (x - l.apps.0) / sc(24).max(1) + i32::from(!tray::chevron_shown());
    }
    if !l.btn_x.is_empty() {
        let lead_n = l.lead + i32::from(!sl);
        let d = x - l.x0;
        if d < 0 {
            return if corner { first() } else { NONE };
        }
        let step = (l.bw + l.gap).max(1);
        let slot = d / step;
        if slot < lead_n {
            return if d % step >= l.bw { NONE } else { slot_key(slot, l.lead_keys, true, sl) };
        }
        for i in 1..l.btn_x.len() {
            let bx = l.btn_x[i];
            if x >= bx && x < bx + l.btn_w[i] {
                return i as i32;
            }
        }
        return NONE;
    }
    let n = primary + l.lead - i32::from(sl);
    let step = (l.bw + l.gap).max(1);
    let (d, i) = (x - l.x0, (x - l.x0) / step);
    if d < 0 && corner && n > 0 { first() } else if d < 0 || d % step >= l.bw || i >= n { NONE } else { slot_key(i, l.lead_keys, true, sl) }
}

#[cfg(test)]
mod tests {
    use super::*;

    // SCALE is thread-local. Keep all options, buttons and measurements in the fixture
    // instead of editing process-wide preferences while other tests are reading them.
    fn with_bar(test: impl FnOnce(BarContent)) {
        let prev = SCALE.replace(1.0);
        test(BarContent {
            primary: 2, lead: &[TASKVIEW], labels: Vec::new(),
            start_left: false, align_left: false, gear: false, fit: false,
            gap: 4, icon_min: 16, icon_max: 40, label_max: 160,
            tray_slots: 8, sys: 168, clock: 44, notes: NotesPos::Left, pomo: POMO_BAR_W,
        });
        SCALE.set(prev);
    }

    fn check_buttons(bar: &BarContent, l: &Layout) {
        let hit = |x| hit_axis(l, x, bar.primary, bar.gear, || true);
        assert_eq!(hit(l.start_x), 0);
        if let Some(x) = l.lead_pos(TASKVIEW) {
            assert_eq!(hit(x), TASKVIEW);
        }
        assert_eq!(hit(l.btn_pos(1)), 1);
        let app_end = l.btn_pos(1) + l.btn_width(1);
        assert_eq!(hit(app_end - 1), 1);
        assert!(app_end + 8 <= l.apps.0);
        assert!(l.apps.1 <= l.sys.0 && l.sys.1 <= l.clock.0);
        if let Some((a, b)) = l.notes {
            assert!(a < b && a >= 0 && b <= l.showdesk_x);
            assert_eq!(hit(a), NOTES_I);
            assert_eq!(hit(b - 1), NOTES_I);
            match bar.notes {
                NotesPos::Left => assert!(b <= l.x0 && (!bar.start_left || a >= l.start_x + l.bw)),
                NotesPos::TrayRight => assert!(a >= l.apps.1 && b <= l.sys.0),
                NotesPos::ClockLeft => assert!(a >= l.sys.1 && b <= l.pomo.map_or(l.clock.0, |p| p.0)),
                NotesPos::Hidden => panic!("hidden Notes took a slot"),
            }
        }
        if let Some((a, b)) = l.pomo {
            assert!(a < b && a >= l.sys.1 && b <= l.clock.0);
            assert_eq!(hit(a), POMO_I);
            assert_eq!(hit(b - 1), POMO_I);
        }
    }

    #[test]
    fn notes_and_pomo_never_overlap_across_all_positions_and_toggles() {
        with_bar(|mut bar| {
            for pos in 0..=3 {
                bar.notes = NotesPos::from_opt(pos);
                for pomo in [0, POMO_BAR_W] {
                    bar.pomo = pomo;
                    let l = bar.place(1440, 0);
                    assert_eq!(l.notes.is_some(), pos != 3);
                    assert_eq!(l.pomo.is_some(), pomo > 0);
                    check_buttons(&bar, &l);
                }
            }
        });
    }

    #[test]
    fn left_notes_claims_corner_margin_when_gear_is_hidden() {
        with_bar(|bar| {
            let l = bar.place(1440, 0);
            let (a, b) = l.notes.unwrap();
            assert!(a > 0 && a < b && b <= l.x0);
            assert_eq!(hit_axis(&l, 0, bar.primary, bar.gear, || true), NOTES_I);
        });
    }

    #[test]
    fn task_view_sits_right_of_start_in_compact_and_labeled_modes() {
        with_bar(|mut bar| {
            for labels in [vec![], vec![false, true]] {
                bar.labels = labels;
                bar.lead = &[TASKVIEW];
                let l = bar.place(1440, 0);
                assert_eq!(l.start_x, l.x0);
                let tv_x = l.lead_pos(TASKVIEW).unwrap();
                assert_eq!(tv_x, l.start_x + l.bw + l.gap);
                assert_eq!(l.btn_pos(1), tv_x + l.bw + l.gap);
                check_buttons(&bar, &l);

                bar.lead = &[];
                let l = bar.place(1440, 0);
                assert_eq!(l.lead_pos(TASKVIEW), None);
                assert_eq!(l.btn_pos(1), l.start_x + l.bw + l.gap);
                check_buttons(&bar, &l);
            }
        });
    }

    #[test]
    fn short_side_bar_keeps_start_task_view_and_app_clear_of_eight_tray_slots() {
        with_bar(|mut bar| {
            bar.pomo = POMO_VERT_H;
            for pos in 0..=3 {
                bar.notes = NotesPos::from_opt(pos);
                for start_left in [false, true] {
                    bar.start_left = start_left;
                    let l = bar.place(540, 0);
                    assert_eq!(l.notes.is_some(), pos != 3);
                    assert_eq!(l.pomo.is_some(), pos == 3);
                    assert_eq!(l.apps.1 - l.apps.0, 8 * 24);
                    assert!(l.bw >= 16);
                    check_buttons(&bar, &l);
                    let tiny = bar.place(490, 0);
                    assert!(tiny.notes.is_none() && tiny.pomo.is_none());
                    check_buttons(&bar, &tiny);
                    assert_eq!(hit_axis(&tiny, 0, bar.primary, bar.gear, || true), 0);
                }
            }
        });
    }

    #[test]
    fn fitted_bar_requests_both_widgets_but_uses_actual_client_length() {
        with_bar(|mut bar| {
            bar.fit = true;
            bar.labels = vec![false, true];
            for start_left in [false, true] {
                bar.start_left = start_left;
                let full = bar.place(bar.natural_width(), 0);
                assert_eq!(full.btn_width(1), bar.label_max);
                assert!(full.notes.is_some() && full.pomo.is_some());
                check_buttons(&bar, &full);
                let capped = bar.place(540, 0);
                assert!(capped.notes.is_some() && capped.pomo.is_none());
                check_buttons(&bar, &capped);
            }
        });
    }
}
