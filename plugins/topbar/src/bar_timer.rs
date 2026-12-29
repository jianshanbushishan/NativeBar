//! topbar: WM_TIMER dispatch for the main bar window.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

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
        Some(prev) if prev != cur => apply_style_change(hwnd),
        _ => {}
    }
}

/// Defers timer work only during an active in-flight slide; an overdue slide self-heals instead of stalling status/windows.
pub(crate) fn should_defer_for_slide(sliding: bool, overdue: bool) -> bool {
    sliding && !overdue
}

/// Smart Scene gate: pauses telemetry polling in fullscreen games/videos (when enabled)
/// and throttles polling to every 5s on DC battery when Battery Saver is active.
fn should_poll_widgets(game_silent: bool, fullscreen_or_busy: impl FnOnce() -> bool, battery_saver: bool, on_battery: bool, tick: u32) -> bool {
    if battery_saver && on_battery && !tick.is_multiple_of(5) {
        return false;
    }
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
        _ if wp == 4 => { InvalidateRect(hwnd, null(), 0); }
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
            events::apply_pending();
            keep_in_place(hwnd);
            repaint_if_changed(hwnd, false);
        }
        _ => {
            autodark_rt::tick(hwnd);
            poll_style_change(hwnd);
            if fly::is_open(fly::Kind::Start) { fly::poll_start_preferences(); }
            outside_click::sweep();
            fly::sweep_ghost();
            let now_cal = display_now();
            let today_cal = (now_cal.wYear as i32, now_cal.wMonth as i32, now_cal.wDay as i32);
            let due_todos = todo::poll_due(today_cal, now_cal.wHour as u8, now_cal.wMinute as u8);
            for item in due_todos {
                notif::push_local(
                    t!("Напоминание", "Reminder", zh: "待办提醒", tw: "待辦提醒", ja: "リマインダー").into(),
                    format!("{} ({:02}:{:02})", item.text, now_cal.wHour, now_cal.wMinute),
                );
            }
            let pomo_was_active = pomodoro::snapshot().active();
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
            if pomo_was_active || pomodoro::snapshot().active() {
                InvalidateRect(hwnd, null(), 0);
            }
            if bar_sliding() {
                if should_defer_for_slide(true, bar_slide_overdue()) {
                    return;
                }
                bar_step(hwnd);
            }
            hide_taskbar_if_shown();
            desk_icons::ensure();
            tray::appbar::prune_dead();
            if work_area_drifted() { if may_fix_drift() { fix_work_area_drift(hwnd); } } else { note_work_area_healthy(); }
            if wp == 1 {
                keep_maximized_clear_of_bar(GetForegroundWindow());
                residency::on_tick();
            }
            refresh_status();
            let (bat_pct, bat_ac) = BAT.get();
            let poll_ok = widgets::visible() && should_poll_widgets(
                opt(Opt::NoGameSilent) == 0,
                || FULLSCREEN.load(Relaxed) || winrust_common::install::is_fullscreen_or_busy(),
                opt(Opt::BatterySaver) != 0,
                bat_pct >= 0 && !bat_ac,
                TICK.get(),
            );
            if poll_ok && widgets::poll() {
                if HOT.get() == CPU_METER && IsWindowVisible(TIPWND.get()) != 0 {
                    show_tip(widgets::cpu_tip(), tip_cx(&bar_layout(hwnd), CPU_METER));
                }
                invalidate_widgets(BAR.load(Relaxed) as HWND);
                second::invalidate_widgets();
            }
            if TICK.get().is_multiple_of(30) {
                refresh_windows();
                i18n::shortcuts::reload();
                quiet::reload();
            }
            fs_update(hwnd);
            keep_in_place(hwnd);
            repaint_if_changed(hwnd, true);
        }
    }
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
        assert!(!should_poll_widgets(true, || true, false, false, 0));
        assert!(should_poll_widgets(false, || unreachable!(), false, false, 1));
        assert!(!should_poll_widgets(true, || unreachable!(), true, true, 3));
        assert!(should_poll_widgets(true, || false, true, true, 5));
        assert!(should_poll_widgets(true, || false, true, false, 3));
    }
}
