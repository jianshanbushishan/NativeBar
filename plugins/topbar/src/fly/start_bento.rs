//! Redesigned 2-column Bento Start Menu geometry, pagination, hit-testing, and inline scratchpad input.
//! Shared between `layout.rs`, `draw/pages/start.rs`, `start_pins_ui/drag*.rs`, and `wheel.rs`.

use std::rc::Rc;
use super::*;

pub(super) const BENTO_W: i32 = 756;
pub(super) const BENTO_PAD: i32 = 14;
pub(super) const BENTO_GAP: i32 = 14;
pub(super) const BENTO_ROW_GAP: i32 = 10;
pub(super) const BENTO_LEFT_W: i32 = 286;
pub(super) const BENTO_FOOT_H: i32 = 52;
pub(super) const TODO_ROW_H_BENTO: i32 = 34;

#[derive(Clone, Copy, PartialEq, Eq)]
struct BentoKey {
    scale_bits: u32,
    room: i32,
    viewport: Viewport,
    prefs_gen: u64,
    pins_gen: u64,
    pin_page: usize,
    todo_gen: u64,
    todo_show_all: bool,
    todo_add_open: bool,
    todo_scroll: usize,
    rem_open: bool,
    rem_anchor_y: i32,
    rem_has_existing: bool,
    pomo_linked: Option<u64>,
    city_open: bool,
    weather_gen: u64,
    theme_open: bool,
    confirm: i32,
    hidden_power: u32,
    open_group: Option<(usize, usize)>,
}

impl BentoKey {
    fn current() -> Self {
        let pending_rem = cal_todo_input::pending_rem();
        Self {
            scale_bits: SCALE.get().to_bits(),
            room: BAR_ROOM.get(),
            viewport: VIEW.get(),
            prefs_gen: crate::start_prefs::generation(),
            pins_gen: PINNED_GEN.get(),
            pin_page: PIN_PAGE.get(),
            todo_gen: crate::todo::generation(),
            todo_show_all: cal_todo_input::show_all(),
            todo_add_open: cal_todo_input::add_open(),
            todo_scroll: cal_todo_input::scroll(),
            rem_open: pending_rem.is_some(),
            rem_anchor_y: pending_rem.map_or(0, |p| p.anchor_y),
            rem_has_existing: pending_rem.is_some_and(|p| p.has_existing),
            pomo_linked: crate::pomodoro::snapshot().linked_todo,
            city_open: start_popovers::city_open(),
            weather_gen: crate::weather::generation(),
            theme_open: THEME_OPEN.get(),
            confirm: CONFIRM.get(),
            hidden_power: opt(Opt::HideStartPower),
            open_group: OPEN_PIN_GROUP.get().map(|g| (g.idx, g.scroll_row)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TickStamp {
    pomo_rem: u32,
    pomo_run: bool,
    weather_gen: u64,
    todo_gen: u64,
    media_gen: u64,
    poem_copied: bool,
    note_copied: bool,
    note_gen: u64,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Viewport { width: i32, offset: i32 }

pub(super) fn set_width(px: i32) {
    let width = ((px as f32 / SCALE.get().max(0.5)).floor() as i32).clamp(360, BENTO_W);
    VIEW.set(Viewport { width, ..VIEW.get() });
}

pub(super) fn panel_width() -> i32 {
    match VIEW.get().width { 0 => BENTO_W, w => w }
}

thread_local! {
    static VIEW: Cell<Viewport> = const { Cell::new(Viewport { width: 0, offset: 0 }) };
    static PIN_PAGE: Cell<usize> = const { Cell::new(0) };
    static THEME_OPEN: Cell<bool> = const { Cell::new(false) };
    static NOTE_FOCUS: Cell<bool> = const { Cell::new(false) };
    static NOTE_PREEDIT: RefCell<String> = const { RefCell::new(String::new()) };
    static POEM_COPIED_AT: Cell<u64> = const { Cell::new(0) };
    static NOTE_COPIED_AT: Cell<u64> = const { Cell::new(0) };
    static BENTO_CACHE: RefCell<Option<(BentoKey, Rc<BentoLayout>, Rc<Vec<(RECT, Act)>>)>> = const { RefCell::new(None) };
    static LAST_TICK: Cell<Option<TickStamp>> = const { Cell::new(None) };
}

pub(super) fn reset_on_open() {
    panel_keys::clear();
    VIEW.set(Viewport::default());
    PIN_PAGE.set(0);
    THEME_OPEN.set(false);
    NOTE_FOCUS.set(false);
    NOTE_PREEDIT.set(String::new());
    start_popovers::reset_on_open();
    BENTO_CACHE.set(None);
    LAST_TICK.set(None);
}

pub(super) fn invalidate_cache() {
    BENTO_CACHE.set(None);
}

/// Preserve full invalidation for reflow and overlays. A running timer changes only its own card.
pub(super) unsafe fn tick_widgets(hw: HWND) {
    if app_search::showing() { return; }
    if crate::start_prefs::current().show_weather { crate::weather::trigger_refresh_if_stale(); }
    let pomo = crate::pomodoro::snapshot();
    let cur = TickStamp {
        pomo_rem: pomo.remaining,
        pomo_run: pomo.running,
        weather_gen: crate::weather::generation(),
        todo_gen: crate::todo::generation(),
        media_gen: crate::quick::media_generation(),
        poem_copied: poem_recently_copied(),
        note_copied: note_recently_copied(),
        note_gen: crate::scratchpad::generation(),
    };
    let Some(old) = LAST_TICK.replace(Some(cur)) else { InvalidateRect(hw, null(), 0); return };
    if old == cur { return; }
    let b = bento_compute();
    if b.city_pop.is_some() || b.theme_pop.is_some() || b.rem_pop.is_some()
        || OPEN_PIN_GROUP.get().is_some() || old.todo_gen != cur.todo_gen || old.pomo_run != cur.pomo_run {
        InvalidateRect(hw, null(), 0);
        return;
    }
    for (changed, card) in [
        (old.pomo_rem != cur.pomo_rem, b.pomo),
        (old.weather_gen != cur.weather_gen, b.weather),
        (old.media_gen != cur.media_gen, b.media_card),
        (old.poem_copied != cur.poem_copied, b.poetry),
        (old.note_copied != cur.note_copied || old.note_gen != cur.note_gen, b.note_card),
    ] {
        if changed && let Some(mut rc) = card {
            rc.top = rc.top.max(0);
            rc.bottom = rc.bottom.min(b.footer_y);
            if rc.bottom > rc.top { InvalidateRect(hw, &to_phys(rc), 0); }
        }
    }
}

pub(super) fn theme_open() -> bool { THEME_OPEN.get() }
pub(super) fn set_theme_open(on: bool) { THEME_OPEN.set(on); }
pub(super) fn toggle_theme_open() { THEME_OPEN.set(!THEME_OPEN.get()); }

pub(super) fn note_focused() -> bool { NOTE_FOCUS.get() }
pub(super) fn set_note_focused(on: bool) {
    if NOTE_FOCUS.replace(on) != on && !on {
        NOTE_PREEDIT.set(String::new());
    }
}
pub(super) fn note_preedit() -> String { NOTE_PREEDIT.with_borrow(Clone::clone) }

pub(super) fn mark_poem_copied() { POEM_COPIED_AT.set(unsafe { now_ms() }); }
pub(super) fn poem_recently_copied() -> bool {
    let t = POEM_COPIED_AT.get();
    t > 0 && unsafe { now_ms() }.saturating_sub(t) < 1600
}
pub(super) fn mark_note_copied() { NOTE_COPIED_AT.set(unsafe { now_ms() }); }
pub(super) fn note_recently_copied() -> bool {
    let t = NOTE_COPIED_AT.get();
    t > 0 && unsafe { now_ms() }.saturating_sub(t) < 1600
}

pub(super) fn set_pin_page(page: usize, total_pages: usize) -> bool {
    let clamped = page.min(total_pages.saturating_sub(1));
    PIN_PAGE.replace(clamped) != clamped
}

pub(super) fn step_pin_page(delta: i8) -> bool {
    let prefs = crate::start_prefs::current();
    let total = lock_pins().items.len();
    let per = prefs.pins_per_page().max(1);
    let pages = total.div_ceil(per).max(1);
    let cur = PIN_PAGE.get().min(pages - 1);
    let next = if delta < 0 { cur.saturating_sub(1) } else { (cur + 1).min(pages - 1) };
    PIN_PAGE.replace(next) != next
}

pub(super) fn pin_tile_h(rows: usize) -> i32 {
    match rows {
        1 | 2 => 74,
        3 => 66,
        _ => 60,
    }
}

/// Complete logical-pixel layout of the redesigned Start Menu.
#[derive(Clone)]
pub(super) struct BentoLayout {
    pub(super) w: i32,
    pub(super) h: i32,
    pub(super) cabin_x: i32,
    pub(super) scroll_max: i32,
    pub(super) scroll_offset: i32,
    // Left column
    pub(super) weather: Option<RECT>,
    pub(super) weather_city: RECT,
    pub(super) poetry: Option<RECT>,
    pub(super) poem_note: RECT,
    pub(super) poem_copy: RECT,
    pub(super) poem_next: RECT,
    pub(super) pomo: Option<RECT>,
    pub(super) pomo_toggle: RECT,
    pub(super) pomo_reset: RECT,
    pub(super) pomo_focus: RECT,
    pub(super) pomo_break: RECT,
    pub(super) pomo_unlink: Option<(RECT, u64)>,
    // Right column: Pinned Apps
    pub(super) pins_card: RECT,
    pub(super) pin_rows: usize,
    pub(super) pin_page: usize,
    pub(super) pin_pages: usize,
    pub(super) pin_total: usize,
    pub(super) pin_prev: Option<RECT>,
    pub(super) pin_next: Option<RECT>,
    pub(super) pin_dots: Vec<(RECT, usize)>,
    pub(super) pin_tiles: Vec<(usize, RECT)>, // (absolute pin idx, logical rect)
    // Right column: To-Do
    pub(super) todo_card: Option<RECT>,
    pub(super) todo_scope: RECT,
    pub(super) todo_add_toggle: RECT,
    pub(super) todo_add_open: bool,
    pub(super) todo_input: RECT,
    pub(super) todo_draft_rem: RECT,
    pub(super) todo_add: RECT,
    pub(super) todo_list_y: i32,
    pub(super) todo_vis_rows: usize,
    // Right column: Optional Media & Scratchpad
    pub(super) media_card: Option<RECT>,
    pub(super) media_btns: [RECT; 3],
    pub(super) note_card: Option<RECT>,
    pub(super) note_input: RECT,
    pub(super) note_copy: RECT,
    // Footer
    pub(super) footer_y: i32,
    pub(super) avatar_rc: RECT,
    pub(super) user_rc: RECT,
    pub(super) divider_x: i32,
    pub(super) theme_btn: RECT,
    pub(super) light_dark_btn: RECT,
    pub(super) settings_btn: RECT,
    // Floating popovers (zero layout shift)
    pub(super) theme_pop: Option<RECT>,
    pub(super) theme_items: Vec<(RECT, usize)>,
    pub(super) city_pop: Option<start_popovers::CityPopoverLayout>,
    pub(super) rem_pop: Option<start_popovers::RemPopoverLayout>,
}

fn lrect(l: i32, t: i32, rr: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: rr, bottom: b }
}

pub(super) fn to_phys(rc: RECT) -> RECT {
    r(rc.left, rc.top, rc.right, rc.bottom)
}

pub(super) fn bento_compute_fresh() -> BentoLayout {
    let prefs = crate::start_prefs::current();
    let w = panel_width();
    let stacked = w < 720;
    let has_left = prefs.show_weather || prefs.show_poetry || prefs.show_pomo;
    let lx = BENTO_PAD;
    let lw = if stacked { w - 2 * BENTO_PAD } else { BENTO_LEFT_W };
    let lr = lx + lw;
    let cabin_x = if has_left && !stacked { lr + BENTO_GAP } else { 0 };
    let rx = if cabin_x > 0 { cabin_x + BENTO_PAD } else { BENTO_PAD };
    let rr = w - BENTO_PAD;

    // ---- Left column stack ----
    let mut ly = BENTO_PAD;
    let weather = if prefs.show_weather {
        let rc = lrect(lx, ly, lr, ly + 178);
        ly = rc.bottom + BENTO_ROW_GAP;
        Some(rc)
    } else {
        None
    };
    let weather_city = weather.map_or(lrect(0, 0, 0, 0), |c| lrect(c.left + 12, c.top + 8, c.left + 132, c.top + 30));

    let poetry = if prefs.show_poetry {
        let rc = lrect(lx, ly, lr, ly + 146);
        ly = rc.bottom + BENTO_ROW_GAP;
        Some(rc)
    } else {
        None
    };
    let (poem_note, poem_copy, poem_next) = poetry.map_or((lrect(0, 0, 0, 0), lrect(0, 0, 0, 0), lrect(0, 0, 0, 0)), |c| {
        let by = c.top + 111;
        (
            lrect(c.right - 92, by, c.right - 68, by + 24),
            lrect(c.right - 66, by, c.right - 42, by + 24),
            lrect(c.right - 40, by, c.right - 16, by + 24),
        )
    });

    let pomo = if prefs.show_pomo {
        let rc = lrect(lx, ly, lr, ly + 114);
        ly = rc.bottom + BENTO_ROW_GAP;
        Some(rc)
    } else {
        None
    };
    let linked_todo_id = crate::pomodoro::snapshot()
        .linked_todo
        .filter(|&id| crate::todo::get_text(id).is_some());
    let (pomo_toggle, pomo_reset, pomo_focus, pomo_break, pomo_unlink) = pomo.map_or(
        (lrect(0, 0, 0, 0), lrect(0, 0, 0, 0), lrect(0, 0, 0, 0), lrect(0, 0, 0, 0), None),
        |c| (
            lrect(c.left + 84, c.top + 72, c.left + 158, c.top + 98),
            lrect(c.left + 164, c.top + 72, c.left + 190, c.top + 98),
            lrect(c.right - 90, c.top + 11, c.right - 52, c.top + 31),
            lrect(c.right - 52, c.top + 11, c.right - 14, c.top + 31),
            linked_todo_id.map(|id| (lrect(c.right - 34, c.top + 42, c.right - 14, c.top + 62), id)),
        ),
    );

    // ---- Right cabin stack (Pinned Apps open on cabin + Glass To-Do card + optional decks) ----
    let mut ry = BENTO_PAD;
    let pin_cols = prefs.cols();
    let pin_rows = prefs.rows();
    let per_page = (pin_cols * pin_rows).max(1);
    let pin_total = lock_pins().items.len();
    let pin_pages = pin_total.div_ceil(per_page).max(1);
    let page = PIN_PAGE.get().min(pin_pages - 1);
    PIN_PAGE.set(page);

    let th = pin_tile_h(pin_rows);
    let pins_hdr_h = 30;
    let pins_h = pins_hdr_h + pin_rows as i32 * th + 4;
    let pins_card = lrect(rx, ry, rr, ry + pins_h);
    ry = pins_card.bottom + BENTO_ROW_GAP;

    let (pin_prev, pin_next, pin_dots) = if pin_pages > 1 {
        let next = lrect(rr - 24, pins_card.top + 2, rr - 2, pins_card.top + 24);
        let prev = lrect(rr - 50, pins_card.top + 2, rr - 28, pins_card.top + 24);
        let mut dots = Vec::with_capacity(pin_pages.min(8));
        let shown_pages = pin_pages.min(8);
        let mut dx = prev.left - 8 - (shown_pages as i32) * 12;
        for p_idx in 0..shown_pages {
            dots.push((lrect(dx, pins_card.top + 6, dx + 10, pins_card.top + 20), p_idx));
            dx += 12;
        }
        (Some(prev), Some(next), dots)
    } else {
        (None, None, Vec::new())
    };

    let grid_l = rx;
    let grid_w = (rr - rx).max(60);
    let cw = grid_w / pin_cols as i32;
    let start_idx = page * per_page;
    let end_idx = (start_idx + per_page).min(pin_total);
    let mut pin_tiles = Vec::with_capacity(end_idx.saturating_sub(start_idx));
    for (slot, abs_idx) in (start_idx..end_idx).enumerate() {
        let c = (slot % pin_cols) as i32;
        let row = (slot / pin_cols) as i32;
        let tl = grid_l + c * cw;
        let tt = pins_card.top + pins_hdr_h + row * th;
        pin_tiles.push((abs_idx, lrect(tl, tt, tl + cw, tt + th)));
    }

    // Today's To-Do card: collapsible inline input matching V2 design + flush alignment with left column
    let todo_add_open = cal_todo_input::add_open();
    let room_px = match BAR_ROOM.get() { 0 => unsafe { pop_room() }, other => other };
    let room = ((room_px as f32) / SCALE.get().max(0.5)).floor() as i32;
    let extra_right_h = (if prefs.show_media { 66 + BENTO_ROW_GAP } else { 0 })
        + (if prefs.show_note { 78 + BENTO_ROW_GAP } else { 0 });
    let header_and_input = 42 + if todo_add_open { 34 } else { 0 } + 10;
    let left_target_bot = if stacked { 0 } else { (ly - BENTO_ROW_GAP - extra_right_h).min(room.max(460) - BENTO_FOOT_H - extra_right_h - BENTO_ROW_GAP) };
    let fit_to_left = ((left_target_bot - ry - header_and_input) / TODO_ROW_H_BENTO).clamp(1, 8) as usize;
    let mut todo_vis_rows = if prefs.show_media || prefs.show_note {
        fit_to_left.clamp(2, 4)
    } else {
        fit_to_left.max(4)
    };
    if prefs.show_todo {
        while todo_vis_rows > 1 {
            let todo_h = header_and_input + TODO_ROW_H_BENTO * todo_vis_rows as i32;
            let est_h = ry + todo_h + BENTO_ROW_GAP + extra_right_h + BENTO_FOOT_H;
            if est_h <= room.max(460) { break; }
            todo_vis_rows -= 1;
        }
    }
    let (todo_card, todo_scope, todo_add_toggle, todo_input, todo_draft_rem, todo_add, todo_list_y) = if prefs.show_todo {
        let top = ry;
        let in_y = top + 40;
        let list_y = in_y + if todo_add_open { 34 } else { 0 };
        let list_h = TODO_ROW_H_BENTO * todo_vis_rows as i32;
        let min_bot = list_y + list_h + 10;
        let bot = min_bot.max(left_target_bot);
        let card = lrect(rx, top, rr, bot);
        ry = card.bottom + BENTO_ROW_GAP;
        (
            Some(card),
            lrect(rr - 134, top + 9, rr - 82, top + 33),
            lrect(rr - 76, top + 9, rr - 14, top + 33),
            if todo_add_open { lrect(rx + 14, in_y, rr - 126, in_y + 28) } else { lrect(0, 0, 0, 0) },
            if todo_add_open { lrect(rr - 120, in_y, rr - 64, in_y + 28) } else { lrect(0, 0, 0, 0) },
            if todo_add_open { lrect(rr - 58, in_y, rr - 14, in_y + 28) } else { lrect(0, 0, 0, 0) },
            list_y,
        )
    } else {
        (None, lrect(0, 0, 0, 0), lrect(0, 0, 0, 0), lrect(0, 0, 0, 0), lrect(0, 0, 0, 0), lrect(0, 0, 0, 0), 0)
    };

    // Optional SMTC Media card
    let media_card = if prefs.show_media {
        let rc = lrect(rx, ry, rr, ry + 64);
        ry = rc.bottom + BENTO_ROW_GAP;
        Some(rc)
    } else {
        None
    };
    let media_btns = media_card.map_or([lrect(0, 0, 0, 0); 3], |c| {
        let my = c.top + 16;
        [
            lrect(c.right - 112, my, c.right - 82, my + 32),
            lrect(c.right - 78, my, c.right - 46, my + 32),
            lrect(c.right - 42, my, c.right - 12, my + 32),
        ]
    });

    // Optional Scratchpad card
    let note_card = if prefs.show_note {
        let rc = lrect(rx, ry, rr, ry + 78);
        ry = rc.bottom + BENTO_ROW_GAP;
        Some(rc)
    } else {
        None
    };
    let (note_input, note_copy) = note_card.map_or((lrect(0, 0, 0, 0), lrect(0, 0, 0, 0)), |c| (
        lrect(c.left + 14, c.top + 30, c.right - 14, c.bottom - 10),
        lrect(c.right - 56, c.top + 6, c.right - 14, c.top + 26),
    ));

    let below = if stacked && has_left { ry - BENTO_PAD } else { 0 };
    let body_h = ((ly + below).max(ry) + 4).max(BENTO_PAD + 340);
    let total_h = (body_h + BENTO_FOOT_H).max(460).min(room.max(1));
    let footer_y = total_h - BENTO_FOOT_H;

    // ---- Footer left controls: Avatar + Username | Swatch pill · Moon/Sun icon · Gear icon ----
    let avatar_rc = lrect(18, footer_y + 11, 48, footer_y + 41);
    let user_rc = lrect(56, footer_y + 11, 134, footer_y + 41);
    let compact = w < 624;
    let divider_x = if compact { 0 } else { 140 };
    let end = if compact { 50 } else { 250 };
    let theme_btn = lrect(if compact { 8 } else { 150 }, footer_y + 11, end, footer_y + 41);
    let light_dark_btn = lrect(end + 6, footer_y + 11, end + 36, footer_y + 41);
    let settings_btn = lrect(end + 40, footer_y + 11, end + 70, footer_y + 41);

    // ---- Upward floating 12-theme swatch popover ----
    let (theme_pop, theme_items) = if THEME_OPEN.get() {
        let pop_w = (w - 28).min(428);
        let pop_h = 196;
        let pop_l = (theme_btn.left - 8).clamp(14, w - pop_w - 14);
        let pop_b = footer_y - 10;
        let pop = lrect(pop_l, pop_b - pop_h, pop_l + pop_w, pop_b);
        let mut items = Vec::with_capacity(12);
        let cell_w = (pop_w - 28 - 18) / 4;
        for i in 0..8usize {
            let (c, row) = ((i % 4) as i32, (i / 4) as i32);
            let il = pop.left + 14 + c * (cell_w + 6);
            let it = pop.top + 34 + row * 36;
            items.push((lrect(il, it, il + cell_w, it + 30), i));
        }
        for i in 8..12usize {
            let c = (i - 8) as i32;
            let il = pop.left + 14 + c * (cell_w + 6);
            let it = pop.top + 132;
            items.push((lrect(il, it, il + cell_w, it + 30), i));
        }
        (Some(pop), items)
    } else {
        (None, Vec::new())
    };

    let scroll_max = (body_h - footer_y).max(0);
    let scroll_offset = VIEW.get().offset.min(scroll_max);
    VIEW.set(Viewport { width: VIEW.get().width, offset: scroll_offset });
    let mut b = BentoLayout {
        scroll_max, scroll_offset,
        w, h: total_h, cabin_x,
        weather, weather_city,
        poetry, poem_note, poem_copy, poem_next,
        pomo, pomo_toggle, pomo_reset, pomo_focus, pomo_break, pomo_unlink,
        pins_card, pin_rows, pin_page: page, pin_pages, pin_total,
        pin_prev, pin_next, pin_dots, pin_tiles,
        todo_card, todo_scope, todo_add_toggle, todo_add_open, todo_input, todo_draft_rem, todo_add, todo_list_y, todo_vis_rows,
        media_card, media_btns,
        note_card, note_input, note_copy,
        footer_y, avatar_rc, user_rc, divider_x, theme_btn, light_dark_btn, settings_btn,
        theme_pop, theme_items, city_pop: None, rem_pop: None,
    };
    b.move_body(below - scroll_offset, -scroll_offset);
    b.city_pop = start_popovers::compute_city_popover(b.weather_city, w, footer_y);
    b.rem_pop = start_popovers::compute_rem_popover(b.todo_card, w, footer_y);
    b
}

impl BentoLayout {
    // Apply one transform to both the painted cards and all their child controls.
    fn move_body(&mut self, left: i32, right: i32) {
        let shift = |rc: &mut RECT, dy| { rc.top += dy; rc.bottom += dy; };
        for rc in [&mut self.weather, &mut self.poetry, &mut self.pomo].into_iter().flatten() { shift(rc, left); }
        for rc in [&mut self.weather_city, &mut self.poem_note, &mut self.poem_copy, &mut self.poem_next,
            &mut self.pomo_toggle, &mut self.pomo_reset, &mut self.pomo_focus, &mut self.pomo_break] {
            shift(rc, left);
        }
        if let Some((rc, _)) = &mut self.pomo_unlink { shift(rc, left); }
        for rc in [&mut self.pin_prev, &mut self.pin_next, &mut self.todo_card, &mut self.media_card,
            &mut self.note_card].into_iter().flatten() { shift(rc, right); }
        for rc in [&mut self.pins_card, &mut self.todo_scope, &mut self.todo_add_toggle, &mut self.todo_input,
            &mut self.todo_draft_rem, &mut self.todo_add, &mut self.note_input, &mut self.note_copy] {
            shift(rc, right);
        }
        for (_, rc) in &mut self.pin_tiles { shift(rc, right); }
        for (rc, _) in &mut self.pin_dots { shift(rc, right); }
        for rc in &mut self.media_btns { shift(rc, right); }
        self.todo_list_y += right;
    }
}

pub(super) fn scroll_body(delta: i32) -> bool {
    let b = bento_compute();
    if b.city_pop.is_some() || b.rem_pop.is_some() || b.theme_pop.is_some() || OPEN_PIN_GROUP.get().is_some() { return false; }
    let offset = b.scroll_offset.saturating_add(delta).clamp(0, b.scroll_max);
    if offset == b.scroll_offset { return false; }
    VIEW.set(Viewport { offset, ..VIEW.get() });
    OVER.set(None);
    true
}

pub(super) fn bento_cached() -> (Rc<BentoLayout>, Rc<Vec<(RECT, Act)>>) {
    let key = BentoKey::current();
    if let Some((layout, hits)) = BENTO_CACHE.with_borrow(|c| {
        c.as_ref().filter(|(k, _, _)| *k == key).map(|(_, l, h)| (Rc::clone(l), Rc::clone(h)))
    }) {
        return (layout, hits);
    }
    let layout = Rc::new(bento_compute_fresh());
    let hits = Rc::new(build_bento_hits(&layout));
    let actual_key = BentoKey::current();
    BENTO_CACHE.set(Some((actual_key, Rc::clone(&layout), Rc::clone(&hits))));
    (layout, hits)
}

pub(super) fn bento_compute() -> Rc<BentoLayout> {
    bento_cached().0
}

pub(super) fn bento_size() -> (i32, i32) {
    let b = bento_compute();
    (b.w, b.h)
}

pub(super) fn bento_pin_tile_rect(idx: usize) -> Option<RECT> {
    let b = bento_compute();
    b.pin_tiles.iter().find(|&&(i, _)| i == idx).map(|&(_, rc)| to_phys(rc))
}

pub(super) fn all_apps_rect(b: &BentoLayout) -> RECT {
    let c = b.pins_card;
    r(c.left, c.top, c.left + 146, c.top + 28)
}

pub(super) fn bento_hits() -> Vec<(RECT, Act)> {
    bento_cached().1.as_ref().clone()
}

/// Physical hit/draw rects `(bell, link_pomo, delete)` for a To-Do row at logical `row_y`.
pub(super) fn todo_row_action_rects(card: RECT, row_y: i32) -> (RECT, RECT, RECT) {
    let top = row_y + 4;
    let bot = row_y + TODO_ROW_H_BENTO - 4;
    (
        r(card.right - 102, top, card.right - 76, bot),
        r(card.right - 72, top, card.right - 46, bot),
        r(card.right - 42, top, card.right - 16, bot),
    )
}

pub(super) fn bento_hit_at(x: i32, y: i32) -> Option<(RECT, Act)> {
    let (_, hits) = bento_cached();
    hits.iter().rev().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).copied()
}

/// All hit-test targets in physical pixels (back-to-front; `act_at` searches backwards).
fn build_bento_hits(b: &BentoLayout) -> Vec<(RECT, Act)> {
    let mut v = Vec::with_capacity(64);

    if b.weather.is_some() {
        v.push((to_phys(b.weather_city), Act::StartWeatherCity));
    }
    if b.poetry.is_some() {
        v.push((to_phys(b.poem_note), Act::StartPoemNote));
        v.push((to_phys(b.poem_copy), Act::StartPoemCopy));
        v.push((to_phys(b.poem_next), Act::StartPoemNext));
    }
    if b.pomo.is_some() {
        v.push((to_phys(b.pomo_toggle), Act::PomoToggle));
        v.push((to_phys(b.pomo_reset), Act::PomoReset));
        v.push((to_phys(b.pomo_focus), Act::PomoMode(0)));
        v.push((to_phys(b.pomo_break), Act::PomoMode(1)));
        if let Some((urc, id)) = b.pomo_unlink {
            v.push((to_phys(urc), Act::PomoUnlink(id)));
        }
    }

    // Pinned Apps header + visible page tiles
    v.push((all_apps_rect(b), Act::StartAll));
    if let Some(prev) = b.pin_prev { v.push((to_phys(prev), Act::StartPinPage(-1))); }
    if let Some(next) = b.pin_next { v.push((to_phys(next), Act::StartPinPage(1))); }
    for &(dot, p) in &b.pin_dots { v.push((to_phys(dot), Act::StartPinDot(p))); }
    for &(abs_idx, rc) in &b.pin_tiles { v.push((to_phys(rc), Act::PinItem(abs_idx))); }

    // Today's To-Do card
    if let Some(tc) = b.todo_card {
        v.push((to_phys(b.todo_scope), Act::TodoScope));
        v.push((to_phys(b.todo_add_toggle), Act::TodoAddToggle));
        if b.todo_add_open {
            v.push((to_phys(b.todo_input), Act::TodoInput));
            v.push((to_phys(b.todo_draft_rem), Act::TodoDraftRem));
            v.push((to_phys(b.todo_add), Act::TodoAdd));
        }
        let todos = crate::todo::list_for(local_ymd(), cal_todo_input::show_all());
        let start = cal_todo_input::scroll().min(todos.len().saturating_sub(b.todo_vis_rows));
        for (i, item) in todos.iter().skip(start).take(b.todo_vis_rows).enumerate() {
            let row_y = b.todo_list_y + TODO_ROW_H_BENTO * i as i32;
            let (bell_rc, link_rc, del_rc) = todo_row_action_rects(tc, row_y);
            v.push((r(tc.left + 10, row_y + 2, tc.right - 10, row_y + TODO_ROW_H_BENTO - 2), Act::TodoRow(item.id)));
            v.push((r(tc.left + 14, row_y + 4, tc.left + 40, row_y + TODO_ROW_H_BENTO - 4), Act::TodoToggle(item.id)));
            v.push((bell_rc, Act::TodoRemind(item.id)));
            v.push((link_rc, Act::TodoLinkPomo(item.id)));
            v.push((del_rc, Act::TodoDelete(item.id)));
        }
    }

    // Optional Media & Scratchpad
    if b.media_card.is_some() {
        for (j, rc) in b.media_btns.iter().enumerate() {
            v.push((to_phys(*rc), Act::Media(j as u8)));
        }
    }
    if b.note_card.is_some() {
        v.push((to_phys(b.note_input), Act::StartNoteInput));
        v.push((to_phys(b.note_copy), Act::StartNoteCopy));
    }

    // Footer gaps must never activate a control hidden by the body clip.
    v.retain_mut(|(rc, _)| {
        rc.top = rc.top.max(0);
        rc.bottom = rc.bottom.min(sc(b.footer_y));
        rc.bottom > rc.top && rc.right > rc.left
    });

    // Footer controls (hide 3 middle buttons while power confirmation prompt occupies the middle strip)
    if !asks_power() {
        v.push((to_phys(b.theme_btn), Act::StartThemeToggle));
        v.push((to_phys(b.light_dark_btn), Act::StartLightDark));
        v.push((to_phys(b.settings_btn), Act::StartOpenSettings));
    }
    v.extend(power_rects(b.w, b.h));

    // Floating 12-theme picker overlay (above cards & footer)
    if let Some(pop) = b.theme_pop {
        v.push((r(0, 0, b.w, b.h), Act::StartThemeBackdrop));
        v.push((to_phys(pop), Act::StartThemePopover)); // absorb empty clicks inside the popover without dismissing
        for &(irc, idx) in &b.theme_items {
            v.push((to_phys(irc), Act::StartThemePick(idx)));
        }
    }

    // Floating Custom City Picker overlay
    if let Some(cp) = &b.city_pop {
        start_popovers::push_city_hits(&mut v, b.w, b.h, cp);
    }

    // Floating To-Do Date & Time Reminder overlay
    if let Some(rp) = &b.rem_pop {
        start_popovers::push_rem_hits(&mut v, b.w, b.h, rp);
    }

    // Floating Pinned Folder overlay (topmost; never shifts Bento layout underneath)
    if let Some((og, _, members)) = open_group_snapshot_for_h(b.h) {
        let vis_rows = group_visible_rows(b.h, members.len());
        let card = group_card_rect(b.w, b.h, members.len());
        v.push((r(0, 0, b.w, b.h), Act::PinGroupBackdrop));
        v.push((card, Act::PinGroupCard));
        let title_rc = group_title_rect(card);
        v.push((RECT { right: title_rc.right - sc(32), ..title_rc }, Act::PinGroupTitle));
        v.push((RECT { left: card.right - sc(42), top: card.top + sc(10), right: card.right - sc(14), bottom: card.top + sc(38) }, Act::StartPinGroupClose));
        for j in 0..members.len() {
            if let Some(mrc) = group_member_rect(card, j, og.scroll_row, vis_rows) {
                v.push((mrc, Act::PinGroupMember(j)));
            }
        }
    }
    v
}

/// Handles `WM_MOUSEWHEEL` inside the redesigned Start Menu:
/// Scroll the active list first, then the panel, then turn pin pages at its edges.
pub(super) unsafe fn wheel_bento(hw: HWND, delta: i16) {
    if delta == 0 { return; }
    if OPEN_PIN_GROUP.get().is_some() {
        let steps = start_wheel_steps(delta);
        let mut changed = false;
        for _ in 0..steps.unsigned_abs().min(32) {
            changed |= scroll_pin_group(steps > 0);
        }
        if changed { InvalidateRect(hw, null(), 0); }
        return;
    }
    let mut pt = POINT::default();
    let have_pt = GetCursorPos(&mut pt) != 0 && ScreenToClient(hw, &mut pt) != 0;
    let b = bento_compute();
    if let Some(rp) = &b.rem_pop {
        if have_pt {
            let steps = start_wheel_steps(delta);
            if steps != 0 && start_popovers::wheel_rem_popover(rp, pt, steps) {
                InvalidateRect(hw, null(), 0);
            }
        }
        return;
    }
    if b.city_pop.is_some() || b.theme_pop.is_some() {
        return;
    }
    let in_rect = |rc: RECT| have_pt && pt.x >= sc(rc.left) && pt.x < sc(rc.right) && pt.y >= sc(rc.top) && pt.y < sc(rc.bottom);
    let steps = start_wheel_steps(delta);
    if let Some(tc) = b.todo_card && in_rect(tc) && pt.y < sc(b.footer_y) {
        if steps == 0 { return; }
        let total = crate::todo::list_for(local_ymd(), cal_todo_input::show_all()).len();
        let max_start = total.saturating_sub(b.todo_vis_rows);
        let next = cal_todo_input::scroll().saturating_add_signed(-steps as isize).min(max_start);
        if next != cal_todo_input::scroll() {
            cal_todo_input::set_scroll(next);
            InvalidateRect(hw, null(), 0);
            return;
        }
    }
    if b.scroll_max > 0 && scroll_body(-steps * 64) {
        InvalidateRect(hw, null(), 0);
        return;
    }
    // Default wheel on Pinned card (or anywhere else when multi-page): turn pinned apps page
    if b.pin_pages > 1 {
        if steps != 0 && step_pin_page(if steps > 0 { -1 } else { 1 }) {
            InvalidateRect(hw, null(), 0);
        }
    }
}

pub(super) unsafe fn handle_note_char(hw: HWND, c: u32) -> bool {
    if !NOTE_FOCUS.get() { return false; }
    let mut cur = crate::scratchpad::text();
    match c {
        8 => { let _ = cur.pop(); }
        13 => { cur.push(' '); }
        22 => {
            if let Some(clip) = crate::shared::get_clip_text_capped(hw, 200) {
                cur.push_str(&clip.replace(['\r', '\n', '\t'], " "));
            }
        }
        c if c >= 32 => {
            if let Some(ch) = char::from_u32(c) { cur.push(ch); }
        }
        _ => return false,
    }
    let _ = crate::scratchpad::set(&cur);
    true
}

#[path = "note_ime.rs"]
mod note_ime;
pub(super) use note_ime::{note_ime_message, read_ime};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipped_controls_never_receive_footer_clicks() {
        let _guard = pin_test_guard();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            SCALE.set(scale);
            for width in [384, 600, 756] {
                set_width(sc(width));
                for room in [410, 460, 480, 500, 540, 900] {
                    BAR_ROOM.set(sc(room));
                    scroll_body(i32::MIN);
                    let b = bento_compute();
                    assert!(sc(b.h) <= sc(room) && b.w <= width);
                    let ok = |(rc, a): &(RECT, Act)| matches!(a, Act::Power(_) | Act::StartOpenSettings |
                        Act::StartThemeToggle | Act::StartLightDark) || rc.bottom <= sc(b.footer_y);
                    assert!(bento_hits().iter().all(ok));
                    scroll_body(i32::MAX);
                    let end = bento_compute();
                    assert!(end.pomo_toggle.bottom <= end.footer_y);
                    assert!(bento_hits().iter().all(ok));
                }
            }
        }
    }

    #[test]
    fn compact_full_deck_keeps_last_card_and_footer_reachable() {
        let _guard = pin_test_guard();
        let original = crate::start_prefs::current();
        cal_todo_input::reset_on_open();
        if !cal_todo_input::add_open() { cal_todo_input::toggle_add_open(); }
        for pin_rows in 1..=4 {
            crate::start_prefs::replace(winrust_common::startmenu::StartPrefs {
                show_media: true, show_note: true, pin_rows, ..original.clone()
            });
            for scale in [1.0, 1.25, 1.5, 2.0] {
                SCALE.set(scale);
                set_width(sc(360));
                BAR_ROOM.set(sc(410));
                scroll_body(i32::MIN);
                let first = bento_compute();
                assert!(first.todo_add_open && first.scroll_max > 0);
                assert!(first.media_card.unwrap().bottom < first.note_card.unwrap().top);
                assert!(first.note_card.unwrap().bottom < first.weather.unwrap().top);
                assert!(scroll_body(i32::MAX));
                let last = bento_compute();
                assert!(last.pomo_reset.bottom <= last.footer_y && last.pomo_reset.top >= 0);
                assert_eq!(first.settings_btn.top, last.settings_btn.top);
                assert!(power_rects(last.w, last.h).iter().all(|(rc, _)| rc.left >= sc(last.settings_btn.right)));
            }
        }
        crate::start_prefs::replace(original);
    }

    #[test]
    fn bento_layout_respects_pin_cols_rows_and_never_overlaps_columns() {
        let _guard = pin_test_guard();
        let prev_scale = SCALE.replace(1.0);
        let prev_room = BAR_ROOM.replace(900);
        invalidate_cache();
        let b = bento_compute();
        assert_eq!(b.w, BENTO_W);
        assert!(b.h >= 460);
        if let Some(w) = b.weather {
            assert!(w.right < b.pins_card.left, "left and right columns must stay cleanly separated");
        }
        assert!(b.pins_card.bottom <= b.footer_y);
        if let (Some(pomo), Some(todo)) = (b.pomo, b.todo_card) {
            assert_eq!(todo.bottom, pomo.bottom, "default right column aligns flush with left column bottom");
        }
        assert!(b.theme_btn.left > b.user_rc.right);
        assert!(b.light_dark_btn.left > b.theme_btn.right);
        assert!(b.settings_btn.left > b.light_dark_btn.right);
        SCALE.set(prev_scale);
        BAR_ROOM.set(prev_room);
        invalidate_cache();
    }

    #[test]
    fn open_pin_group_builds_floating_overlay_hits_without_deadlock_or_layout_shift() {
        let _guard = pin_test_guard();
        let prev_pins = lock_pins().items.clone();
        let prev_group = OPEN_PIN_GROUP.get();
        let prev_scale = SCALE.replace(1.0);
        let prev_room = BAR_ROOM.replace(900);

        lock_pins().items = vec![
            crate::start_pins::StartItem::App(r"C:\A.exe".into()),
            crate::start_pins::StartItem::Group {
                name: "Office".into(),
                apps: vec![r"C:\One.exe".into(), r"C:\Two.exe".into()],
            },
        ];
        PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
        invalidate_cache();
        let before = bento_compute();

        OPEN_PIN_GROUP.set(Some(OpenPinGroup {
            idx: 1,
            from: RECT { left: 400, top: 80, right: 500, bottom: 150 },
            t0: std::time::Instant::now(),
            scroll_row: 0,
            sel: 0,
            kbd_sel: false,
        }));
        let hits = bento_hits();
        let after = bento_compute();
        assert_eq!(before.pins_card.bottom, after.pins_card.bottom, "opening folder overlay must never shift Start layout");
        assert!(hits.iter().any(|(_, a)| *a == Act::PinGroupBackdrop));
        assert!(hits.iter().any(|(_, a)| *a == Act::StartPinGroupClose));
        assert!(hits.iter().any(|(_, a)| *a == Act::PinGroupMember(0)));
        assert!(hits.iter().any(|(_, a)| *a == Act::PinGroupMember(1)));
        assert!(open_group_snapshot().is_some());

        OPEN_PIN_GROUP.set(prev_group);
        lock_pins().items = prev_pins;
        PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
        SCALE.set(prev_scale);
        BAR_ROOM.set(prev_room);
        invalidate_cache();
    }

    #[test]
    fn theme_picker_emits_all_12_presets_and_power_confirm_hides_middle_buttons() {
        let _guard = pin_test_guard();
        let prev_scale = SCALE.replace(1.0);
        let prev_theme = theme_open();
        let prev_confirm = CONFIRM.get();

        set_theme_open(true);
        let hits = bento_hits();
        for i in 0..12 {
            assert!(hits.iter().any(|(_, a)| *a == Act::StartThemePick(i)), "missing preset {i}");
        }
        assert!(hits.iter().any(|(_, a)| *a == Act::StartThemeBackdrop));

        set_theme_open(false);
        CONFIRM.set(3);
        let confirm_hits = bento_hits();
        assert!(!confirm_hits.iter().any(|(_, a)| matches!(a, Act::StartThemeToggle | Act::StartLightDark | Act::StartOpenSettings)));
        assert!(confirm_hits.iter().any(|(_, a)| *a == Act::PowerNo));

        CONFIRM.set(prev_confirm);
        set_theme_open(prev_theme);
        SCALE.set(prev_scale);
        invalidate_cache();
    }

    #[test]
    fn todo_add_form_toggles_cleanly_and_cabin_splits_columns() {
        let _guard = pin_test_guard();
        let prev_scale = SCALE.replace(1.0);
        let prev_room = BAR_ROOM.replace(900);
        cal_todo_input::reset_on_open();
        invalidate_cache();

        let closed = bento_compute();
        assert!(closed.cabin_x > 0);
        if let Some(w) = closed.weather {
            assert!(w.right < closed.cabin_x && closed.cabin_x < closed.pins_card.left);
        }
        assert!(!closed.todo_add_open);
        let closed_hits = bento_hits();
        assert!(closed_hits.iter().any(|(_, a)| *a == Act::TodoAddToggle));
        assert!(!closed_hits.iter().any(|(_, a)| *a == Act::TodoInput));

        cal_todo_input::toggle_add_open();
        invalidate_cache();
        let opened = bento_compute();
        assert!(opened.todo_add_open);
        let opened_hits = bento_hits();
        assert!(opened_hits.iter().any(|(_, a)| *a == Act::TodoInput));
        assert!(opened_hits.iter().any(|(_, a)| *a == Act::TodoDraftRem));
        assert!(opened_hits.iter().any(|(_, a)| *a == Act::TodoAdd));

        cal_todo_input::reset_on_open();
        SCALE.set(prev_scale);
        BAR_ROOM.set(prev_room);
        invalidate_cache();
    }

    #[test]
    fn floating_reminder_and_city_popovers_never_shift_bento_layout() {
        let _guard = pin_test_guard();
        let prev_scale = SCALE.replace(1.0);
        let prev_room = BAR_ROOM.replace(900);
        reset_on_open();
        cal_todo_input::reset_on_open();

        let rt = |o: Option<RECT>| o.map(|r| (r.left, r.top, r.right, r.bottom));
        let base = bento_compute();
        let fake_item = crate::todo::TodoItem {
            id: 99,
            date: local_ymd(),
            text: "Test".into(),
            done: false,
            reminder: Some((14, 30)),
            reminded: false,
            pomos: 0,
        };
        cal_todo_input::toggle_edit_rem(&fake_item, 360);
        let with_rem = bento_compute();
        assert_eq!(base.h, with_rem.h, "floating reminder popover must never resize Start");
        assert_eq!(rt(base.todo_card), rt(with_rem.todo_card), "floating reminder popover must never shift To-Do card");
        assert_eq!(rt(base.poetry), rt(with_rem.poetry));
        let rhits = bento_hits();
        assert!(rhits.iter().any(|(_, a)| *a == Act::RemBackdrop));
        assert!(rhits.iter().any(|(_, a)| *a == Act::RemDatePreset(1)));
        assert!(rhits.iter().any(|(_, a)| *a == Act::RemHourStep(1)));
        assert!(rhits.iter().any(|(_, a)| *a == Act::RemMinStep(5)));
        assert!(rhits.iter().any(|(_, a)| *a == Act::RemClear));
        assert!(rhits.iter().any(|(_, a)| *a == Act::RemApply));
        cal_todo_input::close_rem_picker();

        start_popovers::set_city_open(true);
        let with_city = bento_compute();
        assert_eq!(base.h, with_city.h, "floating city picker must never resize Start");
        assert_eq!(rt(base.weather), rt(with_city.weather));
        let chits = bento_hits();
        assert!(chits.iter().any(|(_, a)| *a == Act::StartCityBackdrop));
        assert!(chits.iter().any(|(_, a)| *a == Act::StartCityInput));
        assert!(chits.iter().any(|(_, a)| *a == Act::StartCitySearch));
        assert!(chits.iter().any(|(_, a)| *a == Act::StartCityPick(0)));

        reset_on_open();
        cal_todo_input::reset_on_open();
        SCALE.set(prev_scale);
        BAR_ROOM.set(prev_room);
        invalidate_cache();
    }
}
