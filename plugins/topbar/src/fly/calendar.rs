//! topbar flyouts: the lunar month grid, top notifications, To-Do list, and Pomodoro hit layout.

use super::*;

/// January..December in the UI language; Japanese and Chinese name the month by its number (see `month_title`).
pub(super) fn month_name(m: i32) -> &'static str {
    [
        t!("Январь", "January", ar: "يناير", ja: "1月", pt: "Janeiro", zh: "1月", es: "Enero", de: "Januar", fr: "Janvier", tr: "Ocak", tw: "1月", uk: "Січень", pl: "Styczeń"),
        t!("Февраль", "February", ar: "فبراير", ja: "2月", pt: "Fevereiro", zh: "2月", es: "Febrero", de: "Februar", fr: "Février", tr: "Şubat", tw: "2月", uk: "Лютий", pl: "Luty"),
        t!("Март", "March", ar: "مارس", ja: "3月", pt: "Março", zh: "3月", es: "Marzo", de: "März", fr: "Mars", tr: "Mart", tw: "3月", uk: "Березень", pl: "Marzec"),
        t!("Апрель", "April", ar: "أبريل", ja: "4月", pt: "Abril", zh: "4月", es: "Abril", de: "April", fr: "Avril", tr: "Nisan", tw: "4月", uk: "Квітень", pl: "Kwiecień"),
        t!("Май", "May", ar: "مايو", ja: "5月", pt: "Maio", zh: "5月", es: "Mayo", de: "Mai", fr: "Mai", tr: "Mayıs", tw: "5月", uk: "Травень", pl: "Maj"),
        t!("Июнь", "June", ar: "يونيو", ja: "6月", pt: "Junho", zh: "6月", es: "Junio", de: "Juni", fr: "Juin", tr: "Haziran", tw: "6月", uk: "Червень", pl: "Czerwiec"),
        t!("Июль", "July", ar: "يوليو", ja: "7月", pt: "Julho", zh: "7月", es: "Julio", de: "Juli", fr: "Juillet", tr: "Temmuz", tw: "7月", uk: "Липень", pl: "Lipiec"),
        t!("Август", "August", ar: "أغسطس", ja: "8月", pt: "Agosto", zh: "8月", es: "Agosto", de: "August", fr: "Août", tr: "Ağustos", tw: "8月", uk: "Серпень", pl: "Sierpień"),
        t!("Сентябрь", "September", ar: "سبتمبر", ja: "9月", pt: "Setembro", zh: "9月", es: "Septiembre", fr: "Septembre", tr: "Eylül", tw: "9月", uk: "Вересень", pl: "Wrzesień"),
        t!("Октябрь", "October", ar: "أكتوبر", ja: "10月", pt: "Outubro", zh: "10月", es: "Octubre", de: "Oktober", fr: "Octobre", tr: "Ekim", tw: "10月", uk: "Жовтень", pl: "Październik"),
        t!("Ноябрь", "November", ar: "نوفمبر", ja: "11月", pt: "Novembro", zh: "11月", es: "Noviembre", fr: "Novembre", tr: "Kasım", tw: "11月", uk: "Листопад", pl: "Listopad"),
        t!("Декабрь", "December", ar: "ديسمبر", ja: "12月", pt: "Dezembro", zh: "12月", es: "Diciembre", de: "Dezember", fr: "Décembre", tr: "Aralık", tw: "12月", uk: "Грудень", pl: "Grudzień"),
    ][(m.clamp(1, 12) - 1) as usize]
}

/// The calendar header: "Сентябрь 2026", "2026年9月".
pub(super) fn month_title(y: i32, m: i32) -> String {
    match winrust_common::lang!() {
        winrust_common::Lang::Ja | winrust_common::Lang::Zh | winrust_common::Lang::ZhTw => format!("{y}年{m}月"),
        _ => format!("{} {y}", month_name(m)),
    }
}

/// Weekday initials of the calendar's first row, Monday first.
pub(super) fn weekday_initials() -> [&'static str; 7] {
    [
        t!("Пн", "Mo", ar: "ا", ja: "月", pt: "seg", zh: "一", es: "Lu", fr: "Lu", tr: "Pt", tw: "一", uk: "Пн", de: "Mo", pl: "pn"),
        t!("Вт", "Tu", ar: "ث", ja: "火", pt: "ter", zh: "二", es: "Ma", de: "Di", fr: "Ma", tr: "Sa", tw: "二", uk: "Вт", pl: "wt"),
        t!("Ср", "We", ar: "ر", ja: "水", pt: "qua", zh: "三", es: "Mi", de: "Mi", fr: "Me", tr: "Ça", tw: "三", uk: "Ср", pl: "śr"),
        t!("Чт", "Th", ar: "خ", ja: "木", pt: "qui", zh: "四", es: "Ju", de: "Do", fr: "Je", tr: "Pe", tw: "四", uk: "Чт", pl: "cz"),
        t!("Пт", "Fr", ar: "ج", ja: "金", pt: "sex", zh: "五", es: "Vi", fr: "Ve", tr: "Cu", tw: "五", uk: "Пт", pl: "pt"),
        t!("Сб", "Sa", ar: "س", ja: "土", pt: "sáb", zh: "六", es: "Sá", tr: "Ct", tw: "六", uk: "Сб", pl: "so"),
        t!("Вс", "Su", ar: "أ", ja: "日", pt: "dom", zh: "日", es: "Do", de: "So", fr: "Di", tr: "Pz", tw: "日", uk: "Нд", pl: "nd"),
    ]
}

/// Notification cards in the top card; card rect ends left of the dismiss button for zero overlap.
/// Returned `RECT`s are ALREADY DPI-scaled physical pixels (produced by `r(...)`).
pub(super) fn note_cards(list: &[crate::notif::Note], w: i32, cm: CalMetrics) -> impl Iterator<Item = (&crate::notif::Note, RECT, RECT)> {
    let reading = READING.get().filter(|id| list.iter().any(|n| n.id == *id));
    let limit = if reading.is_some() { 1 } else { cm.notif_rows.max(1) };
    list.iter()
        .filter(move |n| reading.is_none_or(|id| id == n.id))
        .take(limit)
        .enumerate()
        .map(move |(i, n)| {
            let top = cm.notif_y + 36 + 46 * i as i32;
            let bottom = if reading.is_some() { cm.notif_y + cm.notif_h - 8 } else { top + 42 };
            (n, r(18, top, w - 48, bottom), r(w - 46, top + 7, w - 20, top + 33))
        })
}

/// Monday-first column of the 1st, and the days in month `m` of year `y`.
pub(super) fn cal_grid(y: i32, m: i32) -> (i32, i32) {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let yy = if m < 3 { y - 1 } else { y };
    let first = ((yy + yy / 4 - yy / 100 + yy / 400 + t[m as usize - 1] + 1) % 7 + 6) % 7;
    let dim = match m {
        2 => if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 },
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (first, dim)
}

/// Days since 1970-01-01 for a Gregorian civil date (Howard Hinnant's algorithm).
pub(super) fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = y - i32::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u32;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i32 - 719_468
}

/// Today's `(year, month, day)` in the displayed time zone.
pub(super) fn local_ymd() -> (i32, i32, i32) {
    let t = unsafe { display_now() };
    (t.wYear as i32, t.wMonth as i32, t.wDay as i32)
}

/// Compare local calendar dates, not elapsed hours across a clock change.
pub(super) fn day_distance(today: (i32, i32, i32), picked: (i32, i32, i32)) -> Option<String> {
    let serial = |(y, m, d)| days_from_civil(y, m as u32, d as u32);
    let delta = serial(picked) - serial(today);
    let n = delta.abs();
    match delta.cmp(&0) {
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(tf!("Дней до даты: {n}", "Days ahead: {n}", ar: "بعد أيام: {n}",
            ja: "あと{n}日", pt: "Dias restantes: {n}", zh: "距今天还有 {n} 天", tw: "距今天還有 {n} 天",
            cs: "Zbývá dní: {n}", es: "Días restantes: {n}", de: "Tage bis dahin: {n}", fr: "Jours restants : {n}",
            tr: "Kalan gün: {n}", ko: "오늘부터 {n}일 후", uk: "Днів до дати: {n}", pl: "Za dni: {n}")),
        std::cmp::Ordering::Less => Some(tf!("Дней назад: {n}", "Days ago: {n}", ar: "قبل أيام: {n}",
            ja: "{n}日前", pt: "Dias atrás: {n}", zh: "已过 {n} 天", tw: "已過 {n} 天",
            cs: "Uplynulo dní: {n}", es: "Días transcurridos: {n}", de: "Vor {n} Tagen", fr: "Jours écoulés : {n}",
            tr: "Geçen gün: {n}", ko: "오늘부터 {n}일 전", uk: "Днів тому: {n}", pl: "Dni temu: {n}")),
    }
}

/// The day picked in the month, else today.
pub(super) fn pick_day() -> (i32, i32, i32) {
    let p = SELDAY.get();
    if p.0 == 0 { local_ymd() } else { p }
}

pub(super) fn browsing_away() -> bool {
    let today = local_ymd();
    CAL.get() != (today.0, today.1) || pick_day() != today
}

/// Keep the two header actions together at the right edge, including when Clear is hidden.
pub(super) fn note_buttons(w: i32, cm: CalMetrics, count: usize) -> (RECT, Option<RECT>) {
    let button = |left, right| r(left, cm.notif_y + 4, right, cm.notif_y + 32);
    let right = w - 16;
    let clear = !cm.notif_collapsed && count > 0;
    let dnd_right = if clear { right - 68 - 4 } else { right };
    (button(dnd_right - 64, dnd_right), clear.then(|| button(right - 68, right)))
}

/// Whether `day` is today or a future civil date relative to `today`.
pub(super) fn day_ge_today(day: (i32, i32, i32), today: (i32, i32, i32)) -> bool {
    days_from_civil(day.0, day.1 as u32, day.2 as u32) >= days_from_civil(today.0, today.1 as u32, today.2 as u32)
}

/// Selected-day "+ Countdown" pill rect in the calendar detail strip (DPI-scaled physical px).
pub(super) fn cal_pick_cd_rect(w: i32, cm: CalMetrics) -> RECT {
    r(w - 92, cm.cal_sel_y + 3, w - 22, cm.cal_sel_y + cm.cal_sel_h - 1)
}

/// Logical Y top of the single-row Calendar-linked countdown composer inside `cm.cd_form_y..`.
pub(super) fn cd_form_row_y(cm: CalMetrics) -> i32 {
    cm.cd_form_y + 2
}

/// Non-overlapping hit/draw rects for the 1-row countdown composer:
/// `(target_date_chip, name_input, save_button)` in DPI-scaled physical px.
pub(super) fn cd_form_rects(w: i32, cm: CalMetrics) -> (RECT, RECT, RECT) {
    let fy = cd_form_row_y(cm);
    (
        r(22, fy, 120, fy + 28),
        r(126, fy, w - 72, fy + 28),
        r(w - 66, fy, w - 22, fy + 28),
    )
}

/// Visual and hit rects for countdown tile `idx`: `(card_rc, jump_hit_rc, delete_rc)`.
/// For custom tiles, `jump_hit_rc` stops left of `delete_rc` so hit rects never overlap.
pub(super) fn cd_tile_rects(w: i32, cm: CalMetrics, idx: usize, has_delete: bool) -> (RECT, RECT, Option<RECT>) {
    let tile_gap = 6;
    let tile_w = (w - 44 - tile_gap) / 2;
    let (col, row) = ((idx % CD_COLS) as i32, (idx / CD_COLS) as i32);
    let tx = 22 + col * (tile_w + tile_gap);
    let ty = cm.cd_list_y + CD_ROW_H * row;
    let card_rc = r(tx, ty + 2, tx + tile_w, ty + CD_ROW_H - 4);
    if has_delete {
        let jump_rc = r(tx, ty + 2, tx + tile_w - 24, ty + CD_ROW_H - 4);
        let del_rc = r(tx + tile_w - 22, ty + 3, tx + tile_w - 3, ty + 22);
        (card_rc, jump_rc, Some(del_rc))
    } else {
        (card_rc, card_rc, None)
    }
}

/// All non-overlapping hit-test rectangles for `Kind::Cal`.
pub(super) fn cal_rects(w: i32) -> Vec<(RECT, Act)> {
    let cm = active_cal_metrics();
    let today = local_ymd();
    let mut v = Vec::new();

    // Card 1 (TOP): Notifications
    if cm.show_notifs {
        v.push((r(16, cm.notif_y + 4, 174, cm.notif_y + 32), Act::NoteCollapse));
        let page = calendar_page();
        let (dnd, clear) = note_buttons(w, cm, page.total);
        v.push((dnd, Act::NoteDnd));
        if let (Some(clear), Some(list)) = (clear, page.notes.as_deref()) {
            v.push((clear, Act::NoteClear));
            v.extend(note_cards(list, w, cm).flat_map(|(n, rect, x)| [(rect, Act::NoteOpen(n.id)), (x, Act::Note(n.id))]));
        }
    }

    // Card 2 (MIDDLE): Month navigation + 42 calendar day cells + Selected-Day "+ Countdown" pill
    if browsing_away() {
        v.push((r(w - 138, cm.cal_y + 63, w - 88, cm.cal_y + 87), Act::CalToday));
    }
    v.push((r(w - 82, cm.cal_y + 62, w - 54, cm.cal_y + 88), Act::CalPrev));
    v.push((r(w - 50, cm.cal_y + 62, w - 22, cm.cal_y + 88), Act::CalNext));

    let (y, m) = CAL.get();
    let first = cal_grid(y, m).0;
    v.extend((1 - first..=42 - first).map(|d| {
        let (col, row) = ((first + d - 1) % 7, (first + d - 1) / 7);
        let l = CAL_GRID_LEFT + CAL_COL_W * col + 2;
        let t = cm.cal_grid_y + CAL_ROW_H * row;
        (r(l, t, l + CAL_CELL_W, t + CAL_CELL_H), Act::CalDay(d))
    }));
    if cm.cal_sel_h > 0 && !cal_cd_input::open() && day_ge_today(pick_day(), today) {
        v.push((cal_pick_cd_rect(w, cm), Act::CdPickSelected));
    }

    // Card 3 (BOTTOM): Countdowns (1-row Calendar-linked composer + clickable 2-column tile grid)
    v.push((r(w - 94, cm.bottom_y + 8, w - 22, cm.bottom_y + 30), Act::CdToggleAdd));
    if cm.cd_form_h > 0 {
        let (chip_rc, in_rc, ok_rc) = cd_form_rects(w, cm);
        v.push((chip_rc, Act::CdTargetJump));
        v.push((in_rc, Act::CdInput));
        v.push((ok_rc, Act::CdAdd));
    }
    let cds = crate::countdown::entries(today, CD_COLS * cm.cd_vis_rows);
    for (i, item) in cds.iter().enumerate() {
        let (_, jump_rc, del_rc) = cd_tile_rects(w, cm, i, item.custom_id.is_some());
        v.push((jump_rc, Act::CdJump(item.date.0, item.date.1, item.date.2)));
        if let (Some(id), Some(del_rc)) = (item.custom_id, del_rc) {
            v.push((del_rc, Act::CdDelete(id)));
        }
    }
    v
}

pub(super) const CAL_NOTES_READY: u32 = WM_APP + 6;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum NoteLoad {
    #[default]
    Ready,
    Loading, // slow read: show the calendar with room for the incoming rows
    Reserved, // keep the loading height while the list is populated
}

impl NoteLoad {
    fn initial(started: bool, collapsed: bool, count: usize) -> Self {
        if started && !collapsed && count == 0 { Self::Loading } else { Self::Ready }
    }

    fn completed(self) -> Self {
        if self == Self::Loading { Self::Reserved } else { self }
    }

    fn layout(self, total: usize) -> (Self, usize) {
        match (self, total) {
            // Release the reservation both on an empty read and after the last dismissal.
            (Self::Reserved, 0) => (Self::Ready, 0),
            (Self::Loading | Self::Reserved, _) => (self, crate::notif::ROWS),
            _ => (self, total),
        }
    }
}

#[derive(Default, PartialEq)]
pub(super) struct CalendarPage {
    month: (i32, i32),
    today: (i32, i32, i32),
    picked: (i32, i32, i32),
    pub(super) metrics: Option<CalMetrics>,
    scale: i32,
    pub(super) notes: Option<Vec<crate::notif::Note>>,
    note_load: NoteLoad,
    pub(super) first: usize,
    pub(super) total: usize,
    reading: Option<u32>,
    local_gen: u64,
    dnd: bool,
    cd_gen: u64,
    cd_open: bool,
    cd_focus: bool,
    cd_draft: String,
    cd_preedit: String,
    cd_date: (i32, i32, i32),
}

impl CalendarPage {
    pub(super) fn loading(&self) -> bool { self.note_load == NoteLoad::Loading }
}

thread_local! {
    static PAGE: RefCell<std::rc::Rc<CalendarPage>> = RefCell::default();
    static HITS: RefCell<Vec<(RECT, Act)>> = const { RefCell::new(Vec::new()) };
    static FIRST: Cell<usize> = const { Cell::new(0) };
    static WHEEL: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
}

pub(super) fn calendar_page() -> std::rc::Rc<CalendarPage> {
    PAGE.with_borrow(std::rc::Rc::clone)
}

/// Metrics matching the currently rendered `CalendarPage` while the Calendar flyout is open.
pub(super) fn active_cal_metrics() -> CalMetrics {
    if FLY.get() == Some(Kind::Cal) {
        calendar_page().metrics.unwrap_or_else(cal_metrics)
    } else {
        cal_metrics()
    }
}

pub(super) fn reset_notes() {
    PAGE.take();
    FIRST.set(0);
    WHEEL.set((0, 0));
    READING.set(None);
}

/// The worker only signals its own window. The UI takes the latest merged snapshot,
/// so a dismissal or a local reminder during the read cannot be overwritten here.
pub(super) unsafe fn begin_calendar(hw: HWND) {
    let target = hw as isize;
    let started = cal_notifs_on() && crate::notif::opened(move || {
        if active_hwnd() as isize == target {
            unsafe { PostMessageW(target as HWND, CAL_NOTES_READY, 0, 0); }
        }
    });
    refresh_calendar_with(|count| NoteLoad::initial(started, cal_todo_input::notif_collapsed(), count));
    // The date and todos can paint immediately. Only the notification card is pending.
}

pub(super) unsafe fn calendar_read_event(hw: HWND) {
    let load = calendar_page().note_load;
    if refresh_calendar_with(|_| load.completed()) {
        hover_calendar(hw);
        InvalidateRect(hw, null(), 0);
    }
}

pub(super) fn reset_note_scroll() {
    NOTE_SCROLL.set(0);
    WHEEL.set((WHEEL.get().0, 0));
}

fn note_start(first: usize, total: usize, steps: i32, visible: usize) -> usize {
    first.saturating_add_signed(steps as isize).min(total.saturating_sub(visible.max(1)))
}

/// Scrolls the top notifications card under the pointer.
pub(super) unsafe fn wheel_notes(hw: HWND, mut pt: POINT, delta: i16) {
    if ScreenToClient(hw, &mut pt) == 0 || pt.x < 0 || pt.x >= sc(CAL_W) {
        return;
    }
    let cm = active_cal_metrics();
    let in_notifs = cm.show_notifs && !cm.notif_collapsed
        && pt.y >= sc(cm.notif_y + 32) && pt.y < sc(cm.notif_y + cm.notif_h);
    if !in_notifs {
        return;
    }
    let (mut acc, mut rem) = WHEEL.get();
    if READING.get().is_some() {
        let px = wheel_scroll_px(&mut rem, delta, sc(36));
        WHEEL.set((acc, rem));
        if px == 0 { return; }
        NOTE_SCROLL.set(NOTE_SCROLL.get().saturating_sub(px).max(0));
    } else {
        let steps = wheel_detents(&mut acc, delta);
        WHEEL.set((acc, rem));
        let page = calendar_page();
        let first = note_start(page.first, page.total, -steps, cm.notif_rows);
        if first == page.first { return; }
        FIRST.set(first);
        refresh_calendar();
        hover_calendar(hw);
    }
    InvalidateRect(hw, null(), 0);
}

pub(super) fn refresh_calendar() -> bool {
    refresh_calendar_with(|_| calendar_page().note_load)
}

fn refresh_calendar_with(load: impl FnOnce(usize) -> NoteLoad) -> bool {
    let show_notifs = cal_notifs_on();
    let raw_notes = if show_notifs { crate::notif::merged_snapshot() } else { None };
    apply_calendar_snapshot(show_notifs, raw_notes, load)
}

fn apply_calendar_snapshot(show_notifs: bool, raw_notes: Option<Vec<crate::notif::Note>>, load: impl FnOnce(usize) -> NoteLoad) -> bool {
    let today = local_ymd();
    let picked = pick_day();
    let month = CAL.get();
    let open = READING.get().and_then(|id| raw_notes.as_ref()?.iter().find(|n| n.id == id));
    READING.set(open.map(|n| n.id));
    let prev = calendar_page();
    let total = raw_notes.as_ref().map_or(0, Vec::len);
    let (note_load, layout_count) = load(total).layout(total);
    let cm = cal_metrics_with_count(show_notifs, layout_count);
    let mut first = 0;
    let notes = if !cm.show_notifs {
        None
    } else {
        raw_notes.as_ref().map(|list| {
            let vis = cm.notif_rows.max(1);
            first = note_start(FIRST.get(), total, 0, vis);
            FIRST.set(first);
            if let Some(open) = open {
                return vec![open.clone()];
            }
            list.iter().skip(first).take(vis).cloned().collect()
        })
    };
    let next = CalendarPage {
        month,
        today,
        picked,
        metrics: Some(cm),
        scale: sc(96),
        notes,
        note_load,
        first,
        total,
        reading: READING.get(),
        local_gen: crate::notif::local_gen(),
        dnd: crate::quiet::on(),
        cd_gen: crate::countdown::generation(),
        cd_open: cal_cd_input::open(),
        cd_focus: cal_cd_input::focused(),
        cd_draft: cal_cd_input::draft(),
        cd_preedit: cal_cd_input::preedit(),
        cd_date: cal_cd_input::target_date(),
    };
    if *prev == next {
        return false;
    }
    PAGE.set(std::rc::Rc::new(next));
    HITS.set(cal_rects(CAL_W));
    // The next paint submits the new bounds and pixels together.
    true
}

pub(super) fn calendar_hit(x: i32, y: i32) -> Option<(RECT, Act)> {
    HITS.with_borrow(|v| v.iter().rev().copied().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom))
}

pub(super) unsafe fn sync_calendar_hover(hw: HWND) -> bool {
    let mut pt = POINT::default();
    if GetCursorPos(&mut pt) != 0 && ScreenToClient(hw, &mut pt) != 0 {
        // Hit targets already use the next layout, but the window moves only at paint.
        let mut cr = RECT::default();
        if !FIN_TOP.get() && GetClientRect(hw, &mut cr) != 0 {
            pt.y -= cr.bottom - sc(active_cal_metrics().total_h);
        }
        let item = calendar_hit(pt.x, pt.y).map(|hit| hit.1);
        return OVER.replace(item) != item;
    }
    false
}

pub(super) unsafe fn hover_calendar(hw: HWND) {
    if sync_calendar_hover(hw) {
        InvalidateRect(hw, null(), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_read_never_hides_the_calendar() {
        assert_eq!(NoteLoad::initial(true, false, 2), NoteLoad::Ready);
        assert_eq!(NoteLoad::initial(true, true, 0), NoteLoad::Ready);
        assert_eq!(NoteLoad::initial(false, false, 0), NoteLoad::Ready);
        let pending = NoteLoad::initial(true, false, 0);
        assert_eq!(pending, NoteLoad::Loading);
        assert_eq!(pending.completed().layout(0), (NoteLoad::Ready, 0));
    }

    #[test]
    fn calendar_paints_before_read_completion_and_handles_duplicate_events() {
        unsafe {
            let hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, wide("STATIC").as_ptr(),
                null(), WS_POPUP, -32000, -32000, 100, 100, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            assert!(!hw.is_null());
            FH.set(hw);
            FLY.set(Some(Kind::Cal));
            refresh_calendar_with(|_| NoteLoad::Loading);
            proc(hw, WM_PAINT, 0, 0);
            assert!(!draw::cached_canvas_dc().is_null());
            proc(hw, CAL_NOTES_READY, 0, 0);
            assert!(!calendar_page().loading());
            proc(hw, CAL_NOTES_READY, 0, 0);
            assert!(!calendar_page().loading());
            draw::release_canvas();
            FH.set(null_mut());
            FLY.set(None);
            reset_notes();
            DestroyWindow(hw);
        }
    }

    #[test]
    fn slow_read_keeps_reserved_space_only_for_a_populated_list() {
        let slow = NoteLoad::initial(true, false, 0);
        assert_eq!(slow, NoteLoad::Loading);
        let done = slow.completed();
        assert_eq!(done, NoteLoad::Reserved);
        for room in [653, 960] {
            let metrics = |load: NoteLoad, count| cal_metrics_for(false, false, load.layout(count).1, false, false, false, 3, room);
            let loading = metrics(slow, 0);
            for count in [1, 2, 8] {
                assert_eq!(metrics(done, count), loading);
            }
            assert!(loading.notif_rows > 0);
            assert_eq!(done.layout(0), (NoteLoad::Ready, 0));
            assert_eq!(metrics(done, 0).notif_h, 62);
        }
    }

    #[test]
    fn calendar_distance_counts_civil_days_in_both_directions() {
        let leap = (2024, 2, 29);
        assert_eq!(day_distance(leap, leap), None);
        assert_eq!(day_distance((2024, 2, 28), (2024, 3, 1)).as_deref(), Some("Дней до даты: 2"));
        assert_eq!(day_distance((2024, 3, 1), leap).as_deref(), Some("Дней назад: 1"));
        assert_eq!(day_distance((2025, 1, 1), (2024, 12, 31)).as_deref(), Some("Дней назад: 1"));
        assert_eq!(day_distance((2023, 12, 31), (2024, 12, 31)).as_deref(), Some("Дней до даты: 366"));
    }

    #[test]
    fn clearing_notifications_immediately_restores_compact_layout_and_hit_targets() {
        let old = FLY.replace(Some(Kind::Cal));
        let prev_scale = SCALE.replace(2.0);
        let prev_room = BAR_ROOM.get();
        for (room, count, reading, load) in [
            (960, 1, false, NoteLoad::Ready),
            (960, 3, false, NoteLoad::Ready),
            (960, 2, true, NoteLoad::Ready),
            (653, 3, false, NoteLoad::Reserved),
        ] {
            BAR_ROOM.set(sc(room));
            let notes = (1..=count).map(|id| crate::notif::Note {
                id, aumid: String::new(), app: String::new(), text: String::new(),
            }).collect();
            READING.set(reading.then_some(1));
            apply_calendar_snapshot(true, Some(notes), |_| load);
            let before = active_cal_metrics();
            let header_hit = |x| calendar_hit(sc(CAL_W - x), sc(before.notif_y + 18)).map(|h| h.1);
            assert_eq!(header_hit(36), Some(Act::NoteClear));
            assert_eq!(header_hit(120), Some(Act::NoteDnd));
            let clear = || apply_calendar_snapshot(true, Some(Vec::new()), |_| calendar_page().note_load);
            assert!(clear());
            let empty = active_cal_metrics();
            assert_eq!(empty.notif_h, 62);
            assert_eq!(empty.notif_rows, 0);
            assert!(empty.cal_y < before.cal_y);
            assert_eq!(size(Kind::Cal), (CAL_W, empty.total_h));
            assert_eq!(calendar_page().note_load, NoteLoad::Ready);
            assert_eq!(READING.get(), None);
            assert_eq!(calendar_hit(sc(CAL_W - 36), sc(empty.cal_y + 75)).map(|h| h.1), Some(Act::CalNext));
            assert_eq!(header_hit(36), Some(Act::NoteDnd));
            assert_eq!(header_hit(120), None);
            clear();
            assert_eq!(active_cal_metrics(), empty);
        }
        reset_notes();
        BAR_ROOM.set(prev_room);
        SCALE.set(prev_scale);
        FLY.set(old);
    }

    #[test]
    fn clearing_waits_for_the_new_bitmap_and_keeps_the_docked_edge_fixed() {
        unsafe {
            let hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED, wide("STATIC").as_ptr(),
                null(), WS_POPUP, 20, 20, 100, 100, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            assert!(!hw.is_null());
            FH.set(hw);
            FLY.set(Some(Kind::Cal));
            FIN.set((20, 20));
            let scale = SCALE.replace(1.0);
            let bounds = || {
                let mut rc = RECT::default();
                assert_ne!(GetWindowRect(hw, &mut rc), 0);
                (rc.top, rc.bottom)
            };
            for top in [true, false] {
                FIN_TOP.set(top);
                let notes = (1..=2).map(|id| crate::notif::Note {
                    id, aumid: String::new(), app: String::new(), text: String::new(),
                }).collect();
                apply_calendar_snapshot(true, Some(notes), |_| NoteLoad::Ready);
                paint(hw, Kind::Cal);
                anim_step(hw);
                let mut flags = 0;
                assert_eq!(GetLayeredWindowAttributes(hw, null_mut(), null_mut(), &mut flags), 0,
                    "the fade must keep the window in UpdateLayeredWindow mode");
                let before = bounds();
                let month = before.0 + sc(active_cal_metrics().cal_y);
                apply_calendar_snapshot(true, Some(Vec::new()), |_| NoteLoad::Ready);
                assert_eq!(bounds(), before, "old pixels must stay put until paint");
                paint(hw, Kind::Cal);
                let after = bounds();
                assert_eq!(after.1 - after.0, sc(active_cal_metrics().total_h));
                assert!(after.1 - after.0 < before.1 - before.0);
                if top {
                    assert_eq!(after.0, before.0);
                } else {
                    assert_eq!(after.1, before.1);
                    assert_eq!(after.0 + sc(active_cal_metrics().cal_y), month);
                }
            }
            draw::release_canvas();
            SCALE.set(scale);
            FH.set(null_mut());
            FLY.set(None);
            reset_notes();
            DestroyWindow(hw);
        }
    }

    #[test]
    fn rightmost_header_button_follows_clear_visibility() {
        let previous = SCALE.get();
        for scale in [1.0, 1.25, 2.0] {
            SCALE.set(scale);
            for (collapsed, count) in [(false, 0), (false, 2), (true, 2)] {
                let cm = cal_metrics_for(false, collapsed, count, false, false, false, 1, 960);
                let (dnd, clear) = note_buttons(CAL_W, cm, count);
                assert_eq!(clear.is_some(), !collapsed && count > 0);
                assert_eq!(clear.unwrap_or(dnd).right, sc(CAL_W - 16));
                if let Some(clear) = clear { assert!(dnd.right < clear.left); }
            }
        }
        SCALE.set(previous);
    }

    #[test]
    fn notification_page_stays_full_and_reclamps_after_dismissals() {
        let rows = crate::notif::ROWS;
        assert_eq!(note_start(0, rows + 3, 1, rows), 1);
        assert_eq!(note_start(1, rows + 3, 8, rows), 3);
        assert_eq!(note_start(3, rows + 1, 0, rows), 1);
        assert_eq!(note_start(1, rows, -3, rows), 0);
        assert_eq!(note_start(1, 0, 0, rows), 0);
        assert_eq!(note_start(0, 4, 2, 2), 2);
        assert_eq!(note_start(2, 4, 5, 2), 2);
    }

    #[test]
    fn countdown_composer_and_strip_hit_rects_never_overlap_across_scales() {
        let overlaps = |a: RECT, b: RECT| a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top;
        let prev_scale = SCALE.get();
        let prev_room = BAR_ROOM.replace(0);
        let prev_cal = CAL.get();
        let prev_sel = SELDAY.get();
        let prev_fly = FLY.replace(None);
        cal_cd_input::reset_on_open();

        let today = local_ymd();
        let today_s = days_from_civil(today.0, today.1 as u32, today.2 as u32);
        let past = crate::lunar::civil_from_days(today_s - 3);
        let future = crate::lunar::civil_from_days(today_s + 2);
        let custom_id = crate::countdown::add("测试倒计时", today);

        for scale in [1.0, 1.25, 1.5, 2.0] {
            SCALE.set(scale);
            // Closed composer on today/future shows CdPickSelected and clickable CdJump + CdDelete
            CAL.set((future.0, future.1));
            SELDAY.set(future);
            cal_cd_input::reset_on_open();
            let closed = cal_rects(CAL_W);
            assert!(closed.iter().any(|(_, a)| *a == Act::CdPickSelected));
            assert!(closed.iter().any(|(_, a)| matches!(a, Act::CdJump(_, _, _))));
            if let Some(id) = custom_id {
                assert!(closed.iter().any(|(_, a)| *a == Act::CdDelete(id)));
            }
            for (i, &(a, aa)) in closed.iter().enumerate() {
                for &(b, ab) in &closed[i + 1..] {
                    assert!(!overlaps(a, b), "closed scale {scale}: {aa:?} overlapped {ab:?}");
                }
            }

            // Closed composer on past date hides CdPickSelected
            CAL.set((past.0, past.1));
            SELDAY.set(past);
            let closed_past = cal_rects(CAL_W);
            assert!(!closed_past.iter().any(|(_, a)| *a == Act::CdPickSelected));

            // Open composer replaces CdPickSelected with 1-row CdTargetJump + CdInput + CdAdd
            cal_cd_input::open_for_day(future);
            let open = cal_rects(CAL_W);
            assert!(!open.iter().any(|(_, a)| *a == Act::CdPickSelected));
            assert!(open.iter().any(|(_, a)| *a == Act::CdTargetJump));
            assert!(open.iter().any(|(_, a)| *a == Act::CdInput));
            assert!(open.iter().any(|(_, a)| *a == Act::CdAdd));
            for (i, &(a, aa)) in open.iter().enumerate() {
                for &(b, ab) in &open[i + 1..] {
                    assert!(!overlaps(a, b), "open scale {scale}: {aa:?} overlapped {ab:?}");
                }
            }
        }

        if let Some(id) = custom_id {
            crate::countdown::delete(id);
        }
        cal_cd_input::reset_on_open();
        FLY.set(prev_fly);
        SELDAY.set(prev_sel);
        CAL.set(prev_cal);
        BAR_ROOM.set(prev_room);
        SCALE.set(prev_scale);
    }
}
