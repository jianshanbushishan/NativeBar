//! topbar: WM_TIMER dispatch for the main bar window.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

thread_local! {
    static LAST_STYLE: Cell<Option<i18n::style::Style>> = const { Cell::new(None) };
}

/// Applies a full style transition (from a broadcast or a direct `style.txt` edit on disk).
pub(crate) unsafe fn apply_style_change(hwnd: HWND) {
    LAST_STYLE.set(Some(style()));
    clear_clock_prefs();
    reload_icons();
    relook(true);
    second::invalidate();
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
            if opt(Opt::NoLang) == 0 {
                refresh_lang();
            }
            drop_target::poll();
            popups::poll_brightness_osd();
            lang::sync_poll_rate(hwnd);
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
            refresh_windows();
            keep_in_place(hwnd);
            repaint_if_changed(hwnd, false);
        }
        _ => {
            autodark_rt::tick(hwnd);
            poll_style_change(hwnd);
            outside_click::sweep();
            fly::sweep_ghost();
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
            if wp == 1 { keep_maximized_clear_of_bar(GetForegroundWindow()); }
            refresh_status();
            if widgets::poll() {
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
}
