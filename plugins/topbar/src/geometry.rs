//! topbar: where the bar and its parts go: sides, floating mode, DPI scaling and widths.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// A corner radius in logical px, 0 in square corners mode.
pub(super) fn rr(v: i32) -> i32 {
    if style().square() { 0 } else { sc(v) }
}

/// The bar sits at the top of the screen.
pub(super) fn at_top() -> bool {
    !vert() && i18n::style::side() == i18n::style::Side::Top
}

/// The bar stands on the left or right edge of the screen.
pub(super) fn vert() -> bool {
    matches!(i18n::style::side(), i18n::style::Side::Left | i18n::style::Side::Right)
}

/// Whether the bottom-edge bar uses the floating layout.
pub(super) fn floats(s: Style, side: i18n::style::Side, autohide: bool, enabled: bool, float_dock: bool) -> bool {
    side == i18n::style::Side::Bottom && (s == Style::Dock || float_dock || (autohide && enabled))
}

pub(super) fn floating_bar() -> bool {
    style() != Style::Dock && floats(style(), i18n::style::side(), i18n::style::autohide(), i18n::style::floating(), opt(Opt::FloatDock) != 0)
}

/// The floating dock (a pill in the middle of the bottom edge).
pub(super) fn dock() -> bool {
    floats(style(), i18n::style::side(), i18n::style::autohide(), i18n::style::floating(), opt(Opt::FloatDock) != 0)
}

/// Screen x of a side bar's current left edge, slid away by the show/hide animation.
pub(super) unsafe fn bar_x() -> i32 {
    let left = barmon::left();
    if i18n::style::side() == i18n::style::Side::Left { left - bar_off() } else { left + barmon::width() - bar_h() + bar_off() }
}

/// Top-left of the bar window now.
pub(super) unsafe fn bar_pos() -> (i32, i32) {
    if vert() { (bar_x(), barmon::top()) } else { (bar_x_w().0, bar_y()) }
}

/// Screen x of a popup of width `w` next to a side bar.
pub(super) unsafe fn side_x(w: i32) -> i32 {
    if i18n::style::side() == i18n::style::Side::Left { barmon::left() + bar_h() + sc(8) } else { barmon::left() + barmon::width() - bar_h() - sc(8) - w }
}

/// Length of the bar's long axis: the screen height for a side bar, the width otherwise.
pub(super) unsafe fn axis_len() -> i32 {
    if vert() { barmon::height() } else { barmon::width() }
}

/// Gap under the floating dock.
pub(super) fn dock_gap() -> i32 {
    if dock() { sc(8) } else { 0 }
}

/// Screen x and width of the bar: the whole screen, the dock, or a centered bar sized to its contents.
pub(super) unsafe fn bar_x_w() -> (i32, i32) {
    let (cx, left) = (barmon::width(), barmon::left());
    if dock() {
        let default_w = (cx * 3 / 5).max(sc(720));
        let w = fit::dock_width(cx, default_w, fit_content_w(), sc(720), sc(240));
        (left + fit::centered_x(cx, w), w)
    } else if let Some(w) = fit_content_w() {
        let w = fit::fitted_width(cx, w, sc(240));
        (left + fit::centered_x(cx, w), w)
    } else {
        (left, cx)
    }
}

/// Natural width needed by the current buttons and the controls to their right.
pub(super) unsafe fn fit_content_w() -> Option<i32> {
    if !fit::keep_natural_widths(opt(Opt::FitContent) != 0, floating_bar()) || vert() {
        return None;
    }
    let (_, icon_slot, label_max) = bar_button_limits();
    let start_left = i18n::style::start_left();
    let gap = bar_gap();
    let (compact_n, labeled_n) = if show_labels() {
        let n = primary_n();
        BTNS.with_borrow(|buttons| {
            let labeled: Vec<bool> = buttons.iter().take(n).enumerate().map(|(i, b)| i > 0 && !b.wins.is_empty()).collect();
            let labeled_n = labeled.iter().filter(|&&on| on).count() as i32;
            let idle_pins = labeled.iter().skip(1).filter(|&&on| !on).count() as i32;
            (lead_keys().len() as i32 + i32::from(!start_left) + idle_pins, labeled_n)
        })
    } else {
        ((primary_n() as i32 + lead_keys().len() as i32 - i32::from(start_left)).max(0), 0)
    };
    let compact_w = fit::compact_reserve(show_labels(), icon_slot, fit::compact_width(icon_px(), icon_air()));
    let left = sc(GEAR_X.0)
        + if start_left { compact_w + gap } else { 0 }
        + if gear_on_bar() { sc(GEAR_X.1 + 6) } else { 0 };
    let pomo_w = if (opt(Opt::PomoPill) != 0 || crate::pomodoro::snapshot().active()) && !vert() { sc(72) } else { 0 };
    let todo_w = if opt(Opt::TodoPill) != 0 && !vert() { sc(60) } else { 0 };
    let right = sc(6) + clock_w() + pomo_w + todo_w + sc(4) + sc(32) * power_keys().len() as i32
        + sc(4) + sys_w() + widgets::width() + sc(24) * tray_count() as i32 + sc(16);
    Some(fit::content_width(compact_n, labeled_n, gap, compact_w, label_max, left, right))
}

/// Screen y of the bar's current top edge, slid away by the show/hide animation.
pub(super) unsafe fn bar_y() -> i32 {
    if at_top() { barmon::top() - bar_off() } else { bar_top() + bar_off() }
}

/// Screen y of a popup of height `h` next to the bar.
pub(super) unsafe fn pop_y(h: i32) -> i32 {
    if vert() { barmon::top() + barmon::height() - sc(8) - h } else if at_top() { barmon::top() + bar_h() + sc(8) } else { bar_top() - sc(8) - h }
}

/// Height in px a popup next to the bar can take without leaving the screen.
pub(super) unsafe fn pop_room() -> i32 {
    let sh = barmon::height();
    if vert() { sh - sc(16) } else if at_top() { sh - bar_h() - sc(16) } else { bar_top() - barmon::top() - sc(16) }
}

pub(super) fn display_scale() -> f32 {
    pick_scale(SCALE.get(), f32::from_bits(SCALE_BITS.load(Relaxed)))
}

fn pick_scale(own: f32, shared: f32) -> f32 {
    if own > 0.0 { own } else { shared }
}

pub(super) fn sc(v: i32) -> i32 {
    (v as f32 * display_scale()) as i32
}

/// Taskbar symbols use the chosen size; slots and hit targets stay unchanged.
pub(super) fn icon_sc(v: i32) -> i32 {
    sc((v as f32 * i18n::style::icon_size() as f32 / 100.0).round() as i32).max(1)
}

/// Network, volume, battery and the tray arrow: the size of the tray icons they stand next to (`v` is for 16 px).
pub(super) fn status_sc(v: i32) -> i32 {
    sc((v as f32 * tray::tray_px() as f32 / 16.0).round() as i32).max(1)
}

pub(super) fn bar_h() -> i32 {
    let d = [-6, 0, 8, -12][i18n::style::bar_size() as usize % 4];
    if vert() { sc(fit::side_width(d, side_titles())) } else { sc(BAR_H + d) }
}

pub(super) fn lang_slot() -> i32 {
    if opt(Opt::NoLang) != 0 {
        return 0;
    }
    if !vert() && !has_icon() && LANG_LABEL.with_borrow(|s| s.chars().count() == 1) { 28 } else { SYS_LANG }
}

pub(super) fn net_slot() -> i32 {
    if opt(Opt::NoNet) != 0 { 0 } else { SYS_WIFI }
}

pub(super) fn vol_slot() -> i32 {
    if opt(Opt::NoSound) != 0 { 0 } else { SYS_VOL }
}

/// The width of the right group: language + wifi + volume + battery.
pub(super) fn sys_w() -> i32 {
    let pill = net_slot() + vol_slot() + if BAT.get().0 >= 0 { SYS_BAT } else { 0 };
    sc(lang_slot() + if pill > 0 { pill + SYS_END } else { 0 })
}

/// Width and height of `s` in the font `f` of `dc`.
pub(super) unsafe fn text_size(dc: HDC, f: HFONT, s: &str) -> (i32, i32) {
    SelectObject(dc, f);
    winrust_common::dwrite::measure_text(dc, s, 0, DT_SINGLELINE | DT_NOPREFIX)
}

/// The clock cell width (or height on a vertical bar).
pub(super) fn clock_w() -> i32 {
    if opt(Opt::NoClock) != 0 {
        return 0;
    }
    if vert() {
        return paint::vert_clock_h();
    }
    clock_width_for()
}

pub(super) fn clock_width_for() -> i32 {
    unsafe {
        let [_, f_small, _, f_bold] = bar_fonts();
        let dc = CreateCompatibleDC(null_mut());
        let (tm, dt) = clock_texts();
        let w = clock_cell_w(text_size(dc, f_bold, &tm).0, text_size(dc, f_small, &dt).0);
        DeleteDC(dc);
        w
    }
}

pub(super) fn clock_cell_w(tw: i32, dw: i32) -> i32 {
    (tw.max(dw) + 2 * sc(CLOCK_PAD)).max(sc(CLOCK_MIN))
}

/// Screen y of the bar's top edge when it is in place.
pub(super) unsafe fn bar_top() -> i32 {
    if at_top() { barmon::top() } else { barmon::top() + barmon::height() - bar_h() - dock_gap() }
}

#[cfg(test)]
mod scale_tests {
    #[test]
    fn a_monitor_at_100_percent_keeps_its_own_scale() {
        assert_eq!(super::pick_scale(1.0, 1.5), 1.0);
        assert_eq!(super::pick_scale(2.0, 1.5), 2.0);
        assert_eq!(super::pick_scale(0.0, 1.5), 1.5);
    }
}
