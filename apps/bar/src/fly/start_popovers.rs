//! Floating Start Menu popovers:
//! 1) Custom City Search & Picker popover (anchored below Weather city trigger, full Chinese IME)
//! 2) Redesigned Floating To-Do Date & Time Reminder popover (zero layout shift + wheel support)

use super::*;
use super::start_bento::to_phys;
use windows_sys::Win32::UI::Input::Ime::*;

fn lrect(l: i32, t: i32, rr: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: rr, bottom: b }
}

thread_local! {
    static CITY_OPEN: Cell<bool> = const { Cell::new(false) };
    static CITY_FOCUS: Cell<bool> = const { Cell::new(false) };
    static CITY_QUERY: RefCell<String> = const { RefCell::new(String::new()) };
    static CITY_PREEDIT: RefCell<String> = const { RefCell::new(String::new()) };
    static CITY_LIST: RefCell<Vec<crate::weather::CityCandidate>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn reset_on_open() {
    CITY_OPEN.set(false);
    CITY_FOCUS.set(false);
    CITY_QUERY.set(String::new());
    CITY_PREEDIT.set(String::new());
    CITY_LIST.set(Vec::new());
}

pub(super) fn city_open() -> bool { CITY_OPEN.get() }
pub(super) fn city_focused() -> bool { CITY_OPEN.get() && CITY_FOCUS.get() }
pub(super) fn city_query() -> String { CITY_QUERY.with_borrow(Clone::clone) }
pub(super) fn city_preedit() -> String { CITY_PREEDIT.with_borrow(Clone::clone) }
pub(super) fn city_candidates() -> Vec<crate::weather::CityCandidate> { CITY_LIST.with_borrow(Clone::clone) }

pub(super) fn set_city_open(on: bool) {
    CITY_OPEN.set(on);
    CITY_FOCUS.set(on);
    if !on {
        CITY_PREEDIT.set(String::new());
    } else {
        CITY_QUERY.set(String::new());
        CITY_PREEDIT.set(String::new());
        refresh_city_candidates();
    }
    start_bento::invalidate_cache();
}

pub(super) fn toggle_city_open() {
    set_city_open(!CITY_OPEN.get());
}

pub(super) fn set_city_focused(on: bool) {
    if CITY_FOCUS.replace(on) != on && !on {
        CITY_PREEDIT.set(String::new());
    }
}

pub(super) fn refresh_city_candidates() -> Vec<crate::weather::CityCandidate> {
    let q = CITY_QUERY.with_borrow(|s| s.trim().to_string());
    let mut list = if q.is_empty() {
        crate::weather::search_offline("", 8)
    } else {
        let mut off = crate::weather::search_offline(&q, 6);
        let (_, online, _) = crate::weather::geocode_results_for(&q);
        for cand in online {
            if off.len() >= 6 { break; }
            if !off.iter().any(|e| e.name == cand.name && (e.lat - cand.lat).abs() < 0.2 && (e.lon - cand.lon).abs() < 0.2) {
                off.push(cand);
            }
        }
        off
    };
    if list.len() > 8 { list.truncate(8); }
    CITY_LIST.set(list.clone());
    list
}

pub(super) fn submit_city_search() -> bool {
    let q = CITY_QUERY.with_borrow(|s| s.trim().to_string());
    if q.is_empty() {
        return false;
    }
    let list = refresh_city_candidates();
    if let Some(exact) = list.iter().find(|c| c.name.eq_ignore_ascii_case(&q)) {
        apply_city_candidate(exact);
        set_city_open(false);
        return true;
    }
    // Always trigger online geocoding so any city worldwide can be resolved if not an exact offline match.
    let (searching, online, _) = crate::weather::geocode_results_for(&q);
    if !online.is_empty() {
        apply_city_candidate(&online[0]);
        set_city_open(false);
        return true;
    }
    if !searching {
        crate::weather::request_geocode(&q);
    }
    if let Some(first) = list.first() && list.len() == 1 {
        apply_city_candidate(first);
        set_city_open(false);
        return true;
    }
    start_bento::invalidate_cache();
    false
}

pub(super) fn pick_city_candidate(idx: usize) -> bool {
    let cand = CITY_LIST.with_borrow(|v| v.get(idx).cloned());
    let Some(c) = cand else { return false };
    apply_city_candidate(&c);
    set_city_open(false);
    true
}

fn apply_city_candidate(c: &crate::weather::CityCandidate) {
    if let Some(pidx) = c.preset_idx {
        crate::weather::select_preset(pidx);
    } else {
        crate::weather::select_custom(&c.name, c.lat, c.lon);
    }
    unsafe { crate::settings::invalidate(); }
}

fn append_city_text(s: &str) {
    CITY_QUERY.with_borrow_mut(|q| {
        let left = 32usize.saturating_sub(q.chars().count());
        q.extend(s.chars().filter(|ch| !ch.is_control()).take(left));
    });
    refresh_city_candidates();
    start_bento::invalidate_cache();
}

pub(super) unsafe fn handle_city_char(hw: HWND, c: u32) -> bool {
    if !city_focused() { return false; }
    match c {
        13 => { submit_city_search(); }
        8 => {
            CITY_QUERY.with_borrow_mut(|q| { let _ = q.pop(); });
            refresh_city_candidates();
            start_bento::invalidate_cache();
        }
        127 => {
            CITY_QUERY.with_borrow_mut(|q| {
                let end = q.trim_end().rfind(' ').map_or(0, |i| i + 1);
                q.truncate(end);
            });
            refresh_city_candidates();
            start_bento::invalidate_cache();
        }
        22 => {
            if let Some(clip) = crate::shared::get_clip_text_capped(hw, 32) {
                append_city_text(&clip.replace(['\r', '\n', '\t'], " "));
            }
        }
        c if c >= 32 => {
            if let Some(ch) = char::from_u32(c) {
                append_city_text(ch.encode_utf8(&mut [0; 4]));
            }
        }
        _ => return false,
    }
    true
}

unsafe fn read_ime(ctx: HIMC, kind: IME_COMPOSITION_STRING) -> Option<String> {
    let bytes = ImmGetCompositionStringW(ctx, kind, null_mut(), 0);
    if bytes < 0 || bytes % 2 != 0 { return None; }
    if bytes == 0 { return Some(String::new()); }
    let mut buf = vec![0u16; bytes as usize / 2];
    let n = ImmGetCompositionStringW(ctx, kind, buf.as_mut_ptr().cast(), bytes as u32);
    if n < 0 || n > bytes || n % 2 != 0 { return None; }
    Some(String::from_utf16_lossy(&buf[..n as usize / 2]))
}

pub(super) unsafe fn city_ime_message(hw: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_IME_SETCONTEXT => return Some(DefWindowProcW(hw, msg, wp, lp & !(ISC_SHOWUICOMPOSITIONWINDOW as isize))),
        WM_IME_STARTCOMPOSITION => {
            CITY_PREEDIT.set(String::new());
            let b = start_bento::bento_compute();
            if let Some(cp) = &b.city_pop {
                let ctx = ImmGetContext(hw);
                if !ctx.is_null() {
                    let pt = POINT { x: sc(cp.input.left + 8), y: sc(cp.input.bottom - 2) };
                    let area = to_phys(cp.input);
                    ImmSetCompositionWindow(ctx, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: pt, rcArea: area });
                    ImmSetCandidateWindow(ctx, &CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_EXCLUDE, ptCurrentPos: pt, rcArea: area });
                    ImmReleaseContext(hw, ctx);
                }
            }
        }
        WM_IME_COMPOSITION => {
            let ctx = ImmGetContext(hw);
            if ctx.is_null() { return None; }
            let flags = lp as u32;
            let result = (flags & GCS_RESULTSTR != 0).then(|| read_ime(ctx, GCS_RESULTSTR)).flatten();
            let pre = if flags & (GCS_COMPSTR | GCS_CURSORPOS) != 0 {
                read_ime(ctx, GCS_COMPSTR).unwrap_or_default()
            } else {
                String::new()
            };
            ImmReleaseContext(hw, ctx);
            CITY_PREEDIT.set(pre);
            if let Some(res) = result.filter(|s| !s.is_empty()) {
                append_city_text(&res);
            }
        }
        WM_IME_ENDCOMPOSITION => CITY_PREEDIT.set(String::new()),
        _ => return None,
    }
    InvalidateRect(hw, null(), 0);
    Some(0)
}

#[derive(Clone)]
pub(super) struct CityPopoverLayout {
    pub(super) card: RECT,
    pub(super) input: RECT,
    pub(super) search_btn: RECT,
    pub(super) is_grid: bool,
    pub(super) items: Vec<(RECT, usize)>,
}

pub(super) fn compute_city_popover(anchor: RECT, w: i32, footer_y: i32) -> Option<CityPopoverLayout> {
    if !CITY_OPEN.get() { return None; }
    let list = refresh_city_candidates();
    let q = CITY_QUERY.with_borrow(|s| s.trim().to_string());
    let is_grid = q.is_empty();
    let pop_w = 296;
    let body_h = if is_grid {
        let rows = list.len().div_ceil(2).max(1) as i32;
        rows * 34 + 8
    } else if list.is_empty() {
        48
    } else {
        (list.len().min(5) as i32) * 34 + 6
    };
    let pop_h = 48 + body_h + 10;
    let pop_l = anchor.left.clamp(14, (w - pop_w - 14).max(14));
    let pop_t = (anchor.bottom + 4).min((footer_y - pop_h - 8).max(14));
    let card = lrect(pop_l, pop_t, pop_l + pop_w, pop_t + pop_h);
    let input = lrect(card.left + 12, card.top + 12, card.right - 68, card.top + 40);
    let search_btn = lrect(card.right - 62, card.top + 12, card.right - 12, card.top + 40);

    let mut items = Vec::new();
    let y0 = card.top + 48;
    if is_grid {
        let cw = (pop_w - 24 - 6) / 2;
        for i in 0..list.len().min(8) {
            let (c, row) = ((i % 2) as i32, (i / 2) as i32);
            let il = card.left + 12 + c * (cw + 6);
            let it = y0 + row * 34;
            items.push((lrect(il, it, il + cw, it + 28), i));
        }
    } else {
        for i in 0..list.len().min(5) {
            let it = y0 + i as i32 * 34;
            items.push((lrect(card.left + 12, it, card.right - 12, it + 30), i));
        }
    }
    Some(CityPopoverLayout { card, input, search_btn, is_grid, items })
}

#[derive(Clone)]
pub(super) struct RemPopoverLayout {
    pub(super) card: RECT,
    pub(super) close_btn: RECT,
    pub(super) date_presets: [RECT; 4],
    pub(super) date_bar: RECT,
    pub(super) date_prev: RECT,
    pub(super) date_next: RECT,
    pub(super) time_quicks: [RECT; 6],
    pub(super) hour_box: RECT,
    pub(super) hour_dec: RECT,
    pub(super) hour_inc: RECT,
    pub(super) min_box: RECT,
    pub(super) min_dec5: RECT,
    pub(super) min_dec1: RECT,
    pub(super) min_inc1: RECT,
    pub(super) min_inc5: RECT,
    pub(super) clear_btn: Option<RECT>,
    pub(super) cancel_btn: RECT,
    pub(super) apply_btn: RECT,
}

pub(super) fn compute_rem_popover(todo_card: Option<RECT>, w: i32, footer_y: i32) -> Option<RemPopoverLayout> {
    let pending = cal_todo_input::pending_rem()?;
    let pop_w = 326;
    let pop_h = 266;
    let right_anchor = todo_card.map_or(w - 14, |c| c.right - 10);
    let pop_l = (right_anchor - pop_w).clamp(14, (w - pop_w - 14).max(14));
    let above_t = pending.anchor_y - pop_h - 8;
    let pop_t = if above_t >= 14 {
        above_t
    } else {
        (pending.anchor_y + 30).min((footer_y - pop_h - 8).max(14))
    };
    let card = lrect(pop_l, pop_t, pop_l + pop_w, pop_t + pop_h);
    let close_btn = lrect(card.right - 34, card.top + 10, card.right - 12, card.top + 32);

    // Date presets (4 equal pills)
    let inner_l = card.left + 14;
    let inner_r = card.right - 14;
    let inner_w = inner_r - inner_l;
    let gap = 6;
    let dp_w = (inner_w - gap * 3) / 4;
    let dp_y = card.top + 44;
    let date_presets = std::array::from_fn(|i| {
        let l = inner_l + i as i32 * (dp_w + gap);
        let r = if i == 3 { inner_r } else { l + dp_w };
        lrect(l, dp_y, r, dp_y + 26)
    });

    // Full date stepper bar
    let db_y = dp_y + 32;
    let date_bar = lrect(inner_l, db_y, inner_r, db_y + 28);
    let date_prev = lrect(inner_l + 2, db_y + 2, inner_l + 32, db_y + 26);
    let date_next = lrect(inner_r - 32, db_y + 2, inner_r - 2, db_y + 26);

    // Quick time shortcuts (6 equal chips in 1 row)
    let tq_y = db_y + 38;
    let tq_gap = 5;
    let tq_w = (inner_w - tq_gap * 5) / 6;
    let time_quicks = std::array::from_fn(|i| {
        let l = inner_l + i as i32 * (tq_w + tq_gap);
        let r = if i == 5 { inner_r } else { l + tq_w };
        lrect(l, tq_y, r, tq_y + 24)
    });

    // Dual-column Hour : Minute tactile dials
    let dial_y = tq_y + 32;
    let dial_h = 46;
    let hour_w = 124;
    let min_l = inner_l + hour_w + 18;
    let hour_box = lrect(inner_l, dial_y, inner_l + hour_w, dial_y + dial_h);
    let hour_dec = lrect(hour_box.left + 4, dial_y + 9, hour_box.left + 32, dial_y + 37);
    let hour_inc = lrect(hour_box.right - 32, dial_y + 9, hour_box.right - 4, dial_y + 37);

    let min_box = lrect(min_l, dial_y, inner_r, dial_y + dial_h);
    let min_dec5 = lrect(min_box.left + 4, dial_y + 9, min_box.left + 28, dial_y + 37);
    let min_dec1 = lrect(min_box.left + 30, dial_y + 9, min_box.left + 52, dial_y + 37);
    let min_inc1 = lrect(min_box.right - 52, dial_y + 9, min_box.right - 30, dial_y + 37);
    let min_inc5 = lrect(min_box.right - 28, dial_y + 9, min_box.right - 4, dial_y + 37);

    // Footer buttons: Clear (optional left) | Cancel + Apply (right)
    let foot_y = card.bottom - 40;
    let clear_btn = pending.has_existing.then(|| lrect(inner_l, foot_y, inner_l + 74, foot_y + 28));
    let cancel_btn = lrect(inner_r - 126, foot_y, inner_r - 68, foot_y + 28);
    let apply_btn = lrect(inner_r - 62, foot_y, inner_r, foot_y + 28);

    Some(RemPopoverLayout {
        card, close_btn, date_presets, date_bar, date_prev, date_next, time_quicks,
        hour_box, hour_dec, hour_inc, min_box, min_dec5, min_dec1, min_inc1, min_inc5,
        clear_btn, cancel_btn, apply_btn,
    })
}

pub(super) fn push_rem_hits(v: &mut Vec<(RECT, Act)>, w: i32, h: i32, pop: &RemPopoverLayout) {
    v.push((r(0, 0, w, h), Act::RemBackdrop));
    v.push((to_phys(pop.card), Act::RemPopover));
    v.push((to_phys(pop.close_btn), Act::RemCancel));
    for (i, rc) in pop.date_presets.iter().enumerate() {
        v.push((to_phys(*rc), Act::RemDatePreset(i as u8)));
    }
    v.push((to_phys(pop.date_prev), Act::RemDateStep(-1)));
    v.push((to_phys(pop.date_next), Act::RemDateStep(1)));
    for (i, rc) in pop.time_quicks.iter().enumerate() {
        v.push((to_phys(*rc), Act::RemTimeQuick(i as u8)));
    }
    v.push((to_phys(pop.hour_box), Act::RemHourBox));
    v.push((to_phys(pop.hour_dec), Act::RemHourStep(-1)));
    v.push((to_phys(pop.hour_inc), Act::RemHourStep(1)));
    v.push((to_phys(pop.min_box), Act::RemMinBox));
    v.push((to_phys(pop.min_dec5), Act::RemMinStep(-5)));
    v.push((to_phys(pop.min_dec1), Act::RemMinStep(-1)));
    v.push((to_phys(pop.min_inc1), Act::RemMinStep(1)));
    v.push((to_phys(pop.min_inc5), Act::RemMinStep(5)));
    if let Some(clr) = pop.clear_btn {
        v.push((to_phys(clr), Act::RemClear));
    }
    v.push((to_phys(pop.cancel_btn), Act::RemCancel));
    v.push((to_phys(pop.apply_btn), Act::RemApply));
}

pub(super) fn push_city_hits(v: &mut Vec<(RECT, Act)>, w: i32, h: i32, pop: &CityPopoverLayout) {
    v.push((r(0, 0, w, h), Act::StartCityBackdrop));
    v.push((to_phys(pop.card), Act::StartCityPopover));
    v.push((to_phys(pop.input), Act::StartCityInput));
    v.push((to_phys(pop.search_btn), Act::StartCitySearch));
    for &(irc, idx) in &pop.items {
        v.push((to_phys(irc), Act::StartCityPick(idx)));
    }
}

/// Mouse-wheel adjustments inside the floating To-Do Reminder popover (date / hour / minute).
pub(super) fn wheel_rem_popover(pop: &RemPopoverLayout, pt: POINT, steps: i32) -> bool {
    let inside = |rc: RECT| pt.x >= sc(rc.left) && pt.x < sc(rc.right) && pt.y >= sc(rc.top) && pt.y < sc(rc.bottom);
    if inside(pop.hour_box) {
        cal_todo_input::step_rem_hour(steps.clamp(-12, 12) as i8);
        return true;
    }
    if inside(pop.min_box) {
        cal_todo_input::step_rem_min(steps.clamp(-30, 30) as i8);
        return true;
    }
    if inside(pop.date_bar) {
        cal_todo_input::step_rem_date((-steps).clamp(-30, 30) as i16);
        return true;
    }
    false
}
