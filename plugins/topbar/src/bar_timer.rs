//! topbar: WM_TIMER dispatch for the main bar window.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;
mod scheduler;
use scheduler::{Demand, Scheduler};

pub(super) const RESCHEDULE: u32 = WM_APP + 162;
thread_local! {
    static SCHEDULE: RefCell<Scheduler> = RefCell::new(Scheduler::default());
    static POSTED: Cell<bool> = const { Cell::new(false) };
}

/// Coalesce edits. Never run a timer inline inside a settings or calendar callback.
pub(crate) fn wake() {
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() && !POSTED.replace(true) && unsafe { PostMessageW(bar, RESCHEDULE, 0, 0) } == 0 {
        POSTED.set(false);
    }
}

pub(super) unsafe fn start(hwnd: HWND) {
    SCHEDULE.with_borrow_mut(|s| s.start(now_ms()));
    SetTimer(hwnd, 1, 1000, None);
    wake();
}


#[derive(Clone, Copy, PartialEq, Eq)]
struct BarGeomKey {
    side: i18n::style::Side,
    bar_size: u8,
    autohide: i18n::style::AutoHide,
    floating: bool,
    dock: bool,
    corners: i18n::style::Corners,
}

fn current_geom_key() -> BarGeomKey {
    BarGeomKey {
        side: i18n::style::side(),
        bar_size: i18n::style::bar_size(),
        autohide: i18n::style::autohide_mode(),
        floating: i18n::style::floating(),
        dock: crate::dock(),
        corners: i18n::style::corners(),
    }
}

thread_local! {
    static LAST_STYLE: Cell<Option<i18n::style::Style>> = const { Cell::new(None) };
    static LAST_GEOM: Cell<Option<BarGeomKey>> = const { Cell::new(None) };
}

/// Records the geometry currently applied to the live bar so a following broadcast skips redundant relayout.
pub(crate) fn sync_geom_snapshot() {
    LAST_GEOM.set(Some(current_geom_key()));
}

/// Applies a style transition (from a broadcast or a direct `style.txt` edit on disk),
/// reloading icons only when `icon_px()` changed and re-placing only when geometry changed.
pub(crate) unsafe fn apply_style_change(hwnd: HWND) {
    LAST_STYLE.set(Some(style()));
    clear_clock_prefs();
    icon_contrast::clear_cache();
    reload_icons_if_needed();
    let geom = current_geom_key();
    let geom_changed = LAST_GEOM.replace(Some(geom)).is_none_or(|prev| prev != geom);
    if geom_changed {
        relook(true);
        second::invalidate();
    } else {
        settings::repaint_live_bar();
    }
    if !hwnd.is_null() {
        InvalidateRect(hwnd, null(), 0);
    }
}

/// Detects direct edits to `style.txt` that arrived without `WinRustStyleChanged`.
unsafe fn poll_style_change(hwnd: HWND) {
    let cur = style();
    match LAST_STYLE.replace(Some(cur)) {
        Some(prev) if prev != cur => {
            apply_style_change(hwnd);
            settings::invalidate();
        }
        _ => {}
    }
}

/// Defers timer work only during an active in-flight slide; an overdue slide self-heals instead of stalling status/windows.
pub(crate) fn should_defer_for_slide(sliding: bool, overdue: bool) -> bool {
    sliding && !overdue
}

/// Smart Scene gate: pauses telemetry polling in fullscreen games/videos (when enabled)
/// and throttles polling to every 5s on DC battery when Battery Saver is active.
fn should_poll_widgets(game_silent: bool, fullscreen_or_busy: impl FnOnce() -> bool) -> bool {
    !game_silent || !fullscreen_or_busy()
}

pub(super) unsafe fn on_timer(hwnd: HWND, wp: WPARAM) {
    match wp {
        _ if wp == DIM_TIMER => dim::tick(hwnd),
        _ if wp == 2 => {
            KillTimer(hwnd, 2);
            let h = HOT.get();
            if h != NONE && !fly::any_open() {
                let cx = tip_cx(&bar_layout(hwnd), h);
                if !thumbs::show_preview(h, cx) {
                    thumbs::hide_preview();
                    show_tip(tip_text(h), cx);
                }
            }
        }
        _ if wp == 6 => {
            let (mut pt, mut tr): (POINT, RECT) = (zeroed(), zeroed());
            GetCursorPos(&mut pt);
            GetWindowRect(TIPWND.get(), &mut tr);
            if !popups::tip_is_osd() && pt.x >= tr.left && pt.x < tr.right && pt.y >= tr.top && pt.y < tr.bottom {
                SetTimer(hwnd, 6, 1000, None);
            } else {
                KillTimer(hwnd, 6);
                hide_tip(hwnd);
            }
        }
        _ if wp == 3 => fs_update(hwnd),
        _ if wp == tray::hover::TIMER => tray::hover::show(hwnd),
        _ if wp == 44 => edge_watch(hwnd),
        _ if wp == 45 => drop_target::bring_rest(hwnd),
        _ if wp == 46 => drop_target::drag_tick(),
        _ if wp == EJECT_TIMER => {
            KillTimer(hwnd, EJECT_TIMER);
            buttons::prune_eject_icons();
        }
        _ if wp == HOST_TIMER => host_back(hwnd),
        _ if wp == UNLOCK_TIMER => unlock_look(hwnd),
        _ if wp == 7 => {
            KillTimer(hwnd, 7);
            let (tid, before, next, asked) = LANG_TRY.get();
            match lang_retry(before, GetKeyboardLayout(tid) as usize, asked, lang_target() as isize) {
                LangRetry::Cancel | LangRetry::Done => {}
                LangRetry::Retry if !system_switcher() => {
                    PostMessageW(app_window(), WM_INPUTLANGCHANGEREQUEST, 0, next as isize);
                }
                LangRetry::Retry if GetAsyncKeyState(VK_LWIN as i32) < 0 || GetAsyncKeyState(VK_RWIN as i32) < 0 => {
                    SetTimer(hwnd, 7, 50, None);
                }
                LangRetry::Retry => {
                    let w = app_window();
                    if GetForegroundWindow() != w {
                        force_fg(w);
                    }
                    keys(&[VK_LWIN, VK_SPACE]);
                }
            }
            refresh_lang();
        }
        _ if wp == FLASH_TIMER => {
            if blink_pending() {
                FLASH_ON.set(!FLASH_ON.get());
                redraw_attention(hwnd);
            } else {
                KillTimer(hwnd, FLASH_TIMER);
            }
        }
        _ if wp == LANG_TIMER => {
            lang::poll_language(hwnd);
            drop_target::poll();
            popups::poll_brightness_osd();
        }
        _ if wp == 9 => {
            let (pct, ac) = BAT.get();
            if IsWindowVisible(hwnd) == 0 || FULLSCREEN.load(Relaxed) || !winrust_common::motion::enabled() || !battery_moves(pct, ac) {
                KillTimer(hwnd, 9);
            } else {
                InvalidateRect(hwnd, null(), 0);
            }
        }
        _ if wp == 4 => paint::invalidate_animation(hwnd),
        _ if wp == 5 => bar_step(hwnd),
        _ if wp == 8 => {
            KillTimer(hwnd, 8);
            if bar_sliding() {
                if should_defer_for_slide(true, bar_slide_overdue()) {
                    WIN_DIRTY.set(true);
                    return;
                }
                bar_step(hwnd);
            }
            WIN_DIRTY.set(false);
            hide_taskbar_if_shown();
            if events::apply_pending(hwnd) {
                keep_in_place(hwnd);
                repaint_if_changed(hwnd, false);
            }
        }
        1 => pulse(hwnd, false),
        _ => {}
    }
}

unsafe fn calendar(now_cal: SYSTEMTIME, work: &scheduler::Work, hwnd: HWND) {
    let today_cal = (now_cal.wYear as i32, now_cal.wMonth as i32, now_cal.wDay as i32);
    if work.minute {
        let due_todos = todo::poll_due(today_cal, now_cal.wHour as u8, now_cal.wMinute as u8);
        if !vert() && opt(Opt::TodoPill) != 0 {
            thread_local! { static LAST: Cell<Option<((i32, i32, i32), u64)>> = const { Cell::new(None) }; }
            let key = Some((today_cal, todo::generation()));
            if LAST.replace(key) != key { paint::pills::invalidate(hwnd, TODO_PILL); }
        }
        for item in due_todos {
            let (h, m) = item.reminder.unwrap_or((now_cal.wHour as u8, now_cal.wMinute as u8));
            let (y, month, day) = item.date;
            notif::push_local(
                t!("Напоминание", "Reminder", zh: "待办提醒", tw: "待辦提醒", ja: "リマインダー").into(),
                format!("{} ({y:04}-{month:02}-{day:02} {h:02}:{m:02})", item.text),
            );
        }
    }
    if work.pomo {
        let running = pomodoro::next_tick_ms().is_some();
        if let Some(done) = pomodoro::tick(today_cal) {
            if done.was_focus {
                if let Some(tid) = done.linked_todo {
                    todo::bump_pomo(tid);
                }
            }
            let msg = if done.was_focus {
                let n = done.completed_today;
                tf!("Готово! Завершён цикл #{n}. Пора отдохнуть 5 мин.", "Focus #{n} done! Take a 5 min break.", zh: "已完成第 {n} 轮专注！建议休息 5 分钟。", tw: "已完成第 {n} 輪專注！建議休息 5 分鐘。", ja: "集中 #{n} 完了！5分間休憩しましょう。")
            } else {
                t!("Перерыв окончен — пора вернуться к работе.", "Break finished — ready to focus again?", zh: "休息结束，准备好开始下一轮专注了吗？", tw: "休息結束，準備好開始下一輪專注了嗎？", ja: "休憩終了。次の集中をはじめましょう。").into()
            };
            notif::push_local(
                t!("Помодоро", "Pomodoro", zh: "WinRust 番茄钟", tw: "WinRust 番茄鐘", ja: "ポモドーロ").into(),
                msg,
            );
        }
        if !vert() {
            // A transient pill changes the available window strip when it appears or disappears.
            thread_local! { static VISIBLE: Cell<bool> = const { Cell::new(false) }; }
            let snap = pomodoro::snapshot();
            let visible = opt(Opt::PomoPill) != 0 || snap.active();
            if VISIBLE.replace(visible) != visible {
                if fit_mode() { relook(false); }
                InvalidateRect(hwnd, null(), 0);
            } else if visible && (running || work.minute) {
                paint::pills::invalidate(hwnd, POMO);
            }
        }
    }
}

pub(crate) fn clock_visible() -> bool {
    opt(Opt::NoClock) == 0 || (opt(Opt::SecondNoClock) == 0 && second::any_bar())
}

fn demand() -> Demand {
    let (pct, ac) = BAT.get();
    let saving = opt(Opt::BatterySaver) != 0 && pct >= 0 && !ac;
    let interactive = TICK.get() < 60 || fly::any_open() || !EXPLORER_UP.load(Relaxed)
        || TAPPS.with_borrow(|icons| icons.is_empty()) || bar_sliding();
    Demand {
        status_ms: if interactive { 1000 } else { 3000 },
        sample_ms: widgets::visible().then_some(if saving { 5000 } else { 1000 }),
        seconds: clock_visible() && settings::clock_format::seconds(),
        trial: winrust_common::ipc::sandbox_remaining_secs().is_some(),
    }
}

pub(super) unsafe fn pulse(hwnd: HWND, changed: bool) {
    if changed { POSTED.set(false); }
    if winrust_common::ipc::sandbox_remaining_secs() == Some(0) {
        autodark_rt::stop_sandbox(hwnd);
        if IsWindow(hwnd) == 0 { return; }
    }
    let wall = display_now();
    let stamp = [wall.wYear, wall.wMonth, wall.wDay, wall.wHour, wall.wMinute];
    let d = demand();
    let work = SCHEDULE.with_borrow_mut(|s| s.due(now_ms(), stamp, wall.wSecond, d, changed));
    if work.minute { autodark_rt::tick(hwnd); }
    calendar(wall, &work, hwnd);
    if work.minute { settings::refresh_live(); }
    if work.status {
        poll_style_change(hwnd);
        if fly::is_open(fly::Kind::Start) { fly::poll_start_preferences(); }
        outside_click::sweep();
        fly::sweep_ghost();
    }
    if !bar_sliding() || bar_slide_overdue() {
        if bar_sliding() { bar_step(hwnd); }
        if work.status {
            hide_taskbar_if_shown();
            desk_icons::ensure();
            tray::appbar::prune_dead();
            if work_area_drifted() { if may_fix_drift() { fix_work_area_drift(hwnd); } } else { note_work_area_healthy(); }
            keep_maximized_clear_of_bar(GetForegroundWindow());
            residency::on_tick();
            refresh_status();
            fs_update(hwnd);
            keep_in_place(hwnd);
        }
        if work.sample && should_poll_widgets(
            opt(Opt::NoGameSilent) == 0,
            || FULLSCREEN.load(Relaxed) || winrust_common::install::is_fullscreen_or_busy(),
        ) && widgets::poll() {
            if HOT.get() == CPU_METER && IsWindowVisible(TIPWND.get()) != 0 {
                show_tip(widgets::cpu_tip(), tip_cx(&bar_layout(hwnd), CPU_METER));
            }
            invalidate_widgets(hwnd);
            second::invalidate_widgets();
        }
    }
    // Reconciliation deadlines must survive slides even when the animation defers painting.
    if work.reconcile {
        refresh_windows();
        i18n::shortcuts::reload();
        quiet::reload();
    }
    if work.status || work.clock || work.reconcile { repaint_if_changed(hwnd, true); }
    // Potentially slow shell calls can cross a wall-clock boundary.
    let wall_now = display_now();
    let wall_ms = u32::from(wall_now.wSecond) * 1000 + u32::from(wall_now.wMilliseconds);
    let countdown = pomodoro::countdown();
    let next = SCHEDULE.with_borrow_mut(|s| s.next(now_ms(), wall_ms, d, countdown));
    let missed = wall_now.wMinute != wall.wMinute || (d.seconds && wall_now.wSecond != wall.wSecond);
    if IsWindow(hwnd) != 0 { SetTimer(hwnd, 1, if missed { 10 } else { next }, None); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overdue_slide_does_not_defer_status_or_window_ticks() {
        assert!(!should_defer_for_slide(false, false));
        assert!(!should_defer_for_slide(false, true));
        assert!(should_defer_for_slide(true, false));
        assert!(!should_defer_for_slide(true, true));
    }

    #[test]
    fn smart_scenes_gate_widget_polling() {
        assert!(!should_poll_widgets(true, || true));
        assert!(should_poll_widgets(false, || unreachable!()));
        assert!(should_poll_widgets(true, || false));
    }
}
