//! WinRust Studio Win32 window host, double-buffered Direct2D painting, inline hotkey capture,
//! and spring timer gating (0 idle wakeups). Action dispatch lives in `actions.rs`.

use super::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use winrust_common::{
    ipc::StudioAnchor,
    shortcuts::{self, Shortcut},
};

const ANIM_TIMER: usize = 1;
const LIVE_TIMER: usize = 2;
const LOGIN_TASK_TIMER: usize = 3;
const TRAY_TIMER: usize = 4;
const WATCHDOG_TIMER: usize = 5;

thread_local! {
    static STUDIO: RefCell<StudioState> = RefCell::new(StudioState::closed());
}

pub(crate) unsafe fn finish_save(bar: HWND) { STUDIO.with(|s| save::check(s, bar)); }

pub(super) unsafe fn edit(patch: ConfigPatch) {
    if !bar_settings_locked() { STUDIO.with(|s| save::edit(s, patch)); }
}

pub(crate) fn defer_trial_stop() -> bool {
    STUDIO.with_borrow_mut(save::defer_trial_stop)
}

pub(crate) unsafe fn is_open() -> bool {
    let w = STUDIO.with_borrow(|s| s.hwnd);
    !w.is_null() && IsWindow(w) != 0 && IsWindowVisible(w) != 0 && IsIconic(w) == 0
}

/// A minimized window still owns its frame. A nested bar tick during an edit
/// must also defer reclamation until the window has finished tearing down.
pub(crate) fn can_reclaim() -> bool {
    STUDIO.with(|cell| cell.try_borrow().is_ok_and(|s| s.hwnd.is_null()))
}

pub(crate) unsafe fn invalidate() {
    let (h, scale) = STUDIO.with_borrow(|s| (s.hwnd, s.dpi_scale));
    if h.is_null() || IsWindow(h) == 0 { return; }
    preferences::invalidate();
    let model = view::StudioViewModel::capture(scale);
    let locked = bar_settings_locked();
    STUDIO.with_borrow_mut(|s| {
        if s.hwnd == h {
            s.model = Some(model);
            s.locked = locked;
        }
    });
    sync_live_timer(h);
    repaint(h);
}

/// Merge bursts of notification-icon updates. Never enumerate icons while the
/// tray's WM_COPYDATA handler is updating its own collection.
pub(crate) unsafe fn tray_changed() {
    STUDIO.with_borrow_mut(|s| {
        if !s.hwnd.is_null() && !s.tray_pending {
            s.tray_pending = SetTimer(s.hwnd, TRAY_TIMER, 80, None) != 0;
        }
    });
}

pub(crate) unsafe fn bar_settings() {
    open_studio_at(StudioAnchor::Overview);
}

pub(crate) unsafe fn open_studio_at(anchor: StudioAnchor) {
    let existing = STUDIO.with_borrow(|s| s.hwnd);
    if !existing.is_null() && IsWindow(existing) != 0 {
        STUDIO.with_borrow_mut(|s| {
            let p = anchor.pillar_index().min(TAB_COUNT - 1);
            s.active_pillar = p;
            s.sub_tabs[p] = anchor.sub_tab_index();
            s.anchor_highlight = (anchor != StudioAnchor::Overview).then_some(anchor);
            s.pending_scroll_anchor = (anchor != StudioAnchor::Overview).then_some(anchor);
            s.search_query.clear();
            s.active_input = ActiveInput::None;
            s.recording_action = None;
            s.armed_confirm = None;
            s.locked = bar_settings_locked();
        });
        if IsIconic(existing) != 0 {
            ShowWindow(existing, SW_RESTORE);
        }
        SetForegroundWindow(existing);
        invalidate();
        return;
    }

    fly::close();
    let (hi, class) = (GetModuleHandleW(null()), wide(CLASS));
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: hi,
        hIcon: LoadIconW(hi, 1 as _),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    RegisterClassW(&wc);

    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let hmon = crate::barmon::hmon();
    GetMonitorInfoW(hmon, &mut mi);
    let (mut dx, mut dy) = (96u32, 96u32);
    if !hmon.is_null() {
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    }
    let dpi_scale = (dx.max(72) as f32 / 96.0).clamp(0.75, 4.0);
    let a = mi.rcWork;
    let ww = ((960.0 * dpi_scale).round() as i32).min(a.right - a.left);
    let wh = ((720.0 * dpi_scale).round() as i32).min(a.bottom - a.top);

    let h = CreateWindowExW(
        0,
        class.as_ptr(),
        wide("WinRust Studio").as_ptr(),
        WS_OVERLAPPEDWINDOW,
        a.left + (a.right - a.left - ww) / 2,
        a.top + (a.bottom - a.top - wh) / 2,
        ww,
        wh,
        null_mut(),
        null_mut(),
        hi,
        null(),
    );
    if h.is_null() {
        return;
    }

    let model = view::StudioViewModel::capture(dpi_scale);
    STUDIO.with_borrow_mut(|s| {
        let p = anchor.pillar_index().min(TAB_COUNT - 1);
        let mut sub_tabs = [0; TAB_COUNT];
        sub_tabs[p] = anchor.sub_tab_index();
        // Closing Studio during a UAC prompt must not launch a second change on reopen.
        let login_task = if s.login_task.busy() { std::mem::take(&mut s.login_task) } else { Default::default() };
        *s = StudioState {
            hwnd: h,
            login_task,
            pending_save: s.pending_save.take(),
            dpi_scale,
            active_pillar: p,
            sub_tabs,
            anchor_highlight: (anchor != StudioAnchor::Overview).then_some(anchor),
            pending_scroll_anchor: (anchor != StudioAnchor::Overview).then_some(anchor),
            locked: bar_settings_locked(),
            model: Some(model),
            ..StudioState::closed()
        };
    });

    actions::apply_window_frame(h);
    winrust_common::icons::apply(h, 1);
    sync_live_timer(h);
    repaint(h);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
}

unsafe fn sync_live_timer(h: HWND) {
    if STUDIO.with_borrow(|s| s.model.as_ref().is_some_and(view::StudioViewModel::needs_timer)) {
        SetTimer(h, LIVE_TIMER, 1000, None);
    } else {
        KillTimer(h, LIVE_TIMER);
    }
}

/// The message that changes the view invalidates its retained frame. System
/// exposure damage goes straight to WM_PAINT and can reuse it.
unsafe fn repaint(h: HWND) {
    let poll = STUDIO.with_borrow_mut(|s| {
        if s.hwnd != h { return false; }
        s.mark_dirty();
        let safety = s.active_pillar == 8 && s.sub_tabs[8] == 1
            && !s.show_modified_only && s.search_query.trim().is_empty();
        if safety && !s.login_task.busy() { s.login_task.update(true); }
        s.login_task.busy()
    });
    if poll { SetTimer(h, LOGIN_TASK_TIMER, 100, None); }
    InvalidateRect(h, null(), 0);
}

/// Reuse the bar's minute boundary instead of running a dedicated clock timer.
pub(crate) unsafe fn refresh_live() {
    let h = STUDIO.with_borrow(|s| s.hwnd);
    if !h.is_null() && is_open() && !STUDIO.with_borrow(|s| s.view().needs_timer()) {
        update_live(h);
        repaint(h);
    }
}

unsafe fn update_live(h: HWND) {
    let live = view::LiveStatus::capture();
    STUDIO.with_borrow_mut(|s| {
        if let Some(model) = &mut s.model { model.live = live; }
    });
    sync_live_timer(h);
}

unsafe fn dispatch(h: HWND, id: u32, action: StudioAction) {
    let live = matches!(action, StudioAction::TogglePomodoro | StudioAction::ResetPomodoro);
    let watchdog = matches!(action, StudioAction::StartWatchdog);
    STUDIO.with(|studio| actions::dispatch_action(studio, h, id, action));
    if live { update_live(h); }
    // The watchdog creates its heartbeat after process startup.
    if watchdog { SetTimer(h, WATCHDOG_TIMER, 1000, None); }
}

unsafe fn paint_studio(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(h, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(h, &mut cr);
    if !wdc.is_null() && cr.right > 0 && cr.bottom > 0 {
        let active = STUDIO.with_borrow_mut(|s| {
            if s.hwnd != h { return false; }
            s.present(wdc, RectI::from_xywh(0, 0, cr.right, cr.bottom));
            s.springs.any_active()
        });
        if active { SetTimer(h, ANIM_TIMER, 16, None); }
        else { KillTimer(h, ANIM_TIMER); }
    }
    EndPaint(h, &ps);
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xFFFF) as i16 as i32;
    let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
    match msg {
        WM_PAINT => paint_studio(h),
        save::READY => finish_save(h),
        WM_TIMER if wp == save::TIMER => finish_save(h),
        WM_CLOSE if STUDIO.with_borrow_mut(save::defer_close) => return 0,
        WM_SETFOCUS => {
            // Opening already captured the settings before the very first paint.
            if STUDIO.with_borrow(|s| s.frame.is_some()) { invalidate(); }
        }
        WM_TIMECHANGE => {
            update_live(h);
            repaint(h);
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_THEMECHANGED | WM_FONTCHANGE => invalidate(),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            repaint(h);
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            let s = STUDIO.with_borrow(|st| st.dpi_scale);
            mm.ptMinTrackSize = POINT {
                x: (760.0 * s).round() as i32,
                y: (520.0 * s).round() as i32,
            };
        }
        WM_DPICHANGED => {
            let dpi = (wp & 0xFFFF) as u32;
            let new_scale = if dpi > 0 { dpi } else { GetDpiForWindow(h) } as f32 / 96.0;
            let scale = new_scale.clamp(0.75, 4.0);
            // A captured drag uses the old window's pixel coordinates. Finish
            // it before relayout. WM_CAPTURECHANGED re-enters this procedure.
            let end_drag = STUDIO.with_borrow(|s| {
                s.dpi_scale != scale && (s.dragging_scroll.is_some() || s.dragging_slider.is_some())
            });
            if end_drag && GetCapture() == h { ReleaseCapture(); }
            STUDIO.with_borrow_mut(|s| {
                s.scroll.rescale(s.dpi_scale, scale);
                s.dpi_scale = scale;
            });
            if lp != 0 {
                let r = &*(lp as *const RECT);
                SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            invalidate();
        }
        WM_TIMER => {
            if wp == ANIM_TIMER {
                let active = STUDIO.with_borrow_mut(|s| s.springs.tick(crate::now_ms()));
                if !active {
                    KillTimer(h, ANIM_TIMER);
                }
                repaint(h);
            } else if wp == LIVE_TIMER || wp == WATCHDOG_TIMER {
                if wp == WATCHDOG_TIMER { KillTimer(h, wp); }
                update_live(h);
                repaint(h);
            } else if wp == TRAY_TIMER {
                KillTimer(h, TRAY_TIMER);
                let tray = view::TraySnapshot::capture();
                STUDIO.with_borrow_mut(|s| {
                    s.tray_pending = false;
                    if let Some(model) = &mut s.model { model.tray = tray; }
                });
                repaint(h);
            } else if wp == LOGIN_TASK_TIMER {
                // No redraws while waiting for UAC. Stop polling as soon as the worker replies.
                let busy = STUDIO.with_borrow_mut(|s| {
                    s.login_task.update(false);
                    s.login_task.busy()
                });
                if !busy {
                    KillTimer(h, LOGIN_TASK_TIMER);
                    repaint(h);
                }
            }
        }
        WM_MOUSEMOVE => {
            let mut te = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut te);
            let mut preview = None;
            let handled_drag = STUDIO.with_borrow_mut(|s| {
                if let Some((_id, track)) = s.dragging_slider {
                    if !s.locked && s.pending_save.is_none() {
                        let frac = ((x - track.left) as f32 / track.w().max(1) as f32).clamp(0.0, 1.0);
                        let pct = (frac * 100.0).round() as u8;
                        if s.drag_opacity_pct != Some(pct) {
                            s.drag_opacity_pct = Some(pct);
                            preview = Some(pct);
                            return true;
                        }
                        return false;
                    }
                    s.dragging_slider = None;
                    s.drag_opacity_pct = None;
                    return false;
                }
                if let Some((start_y, start_off)) = s.dragging_scroll {
                    let travel = s.layout.map_or(1, |layout| layout.scrollbar.h().max(1));
                    let delta = ((y - start_y) as i64 * s.scroll.content_h.max(1) as i64 / travel as i64) as i32;
                    s.scroll.offset = (start_off + delta).clamp(0, s.scroll.max_offset());
                    return true;
                }
                false
            });
            // Changing layered window styles may dispatch synchronous messages.
            if let Some(pct) = preview { actions::preview_opacity_pct(pct); }
            if handled_drag {
                repaint(h);
                return 0;
            }
            let changed = STUDIO.with_borrow_mut(|s| {
                let now = s.focus.hit_test(x, y).map(|n| n.id);
                let prev = std::mem::replace(&mut s.hover_id, now);
                prev != now
            });
            if changed {
                repaint(h);
            }
        }
        WM_MOUSELEAVE => {
            let changed = STUDIO.with_borrow_mut(|s| s.hover_id.take().is_some());
            if changed {
                repaint(h);
            }
        }
        WM_LBUTTONDOWN => {
            SetFocus(h);
            enum Press { Slider(u32, RectI, u8), Scroll(i32, i32), Node(u32), None }
            let press = STUDIO.with_borrow_mut(|s| {
                s.focus.set_pointer_mode();
                if s.layout.is_some_and(|layout| layout.scrollbar.contains(x, y)) && s.scroll.max_offset() > 0 {
                    return Press::Scroll(y, s.scroll.offset);
                }
                if let Some(node) = s.focus.hit_test(x, y) {
                    let id = node.id;
                    if node.role == winrust_ui::UiRole::Slider && !s.locked && s.pending_save.is_none() {
                        let track = node.rect;
                        let frac = ((x - track.left) as f32 / track.w().max(1) as f32).clamp(0.0, 1.0);
                        return Press::Slider(id, track, (frac * 100.0).round() as u8);
                    }
                    s.pressed_id = Some(id);
                    if !matches!(id, 1 | 3206 | 4096) {
                        s.active_input = ActiveInput::None;
                    }
                    return Press::Node(id);
                }
                s.active_input = ActiveInput::None;
                s.recording_action = None;
                s.armed_confirm = None;
                Press::None
            });
            match press {
                Press::Slider(id, track, pct) => {
                    STUDIO.with_borrow_mut(|s| {
                        s.dragging_slider = Some((id, track));
                        s.drag_opacity_pct = Some(pct);
                    });
                    SetCapture(h);
                    actions::preview_opacity_pct(pct);
                }
                Press::Scroll(sy, off) => {
                    STUDIO.with_borrow_mut(|s| s.dragging_scroll = Some((sy, off)));
                    SetCapture(h);
                }
                Press::Node(id) => {
                    let act = STUDIO.with_borrow(|s| s.actions.get(&id).cloned());
                    if let Some(a) = act {
                        dispatch(h, id, a);
                    }
                }
                Press::None => {}
            }
            repaint(h);
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let commit_opacity = STUDIO.with_borrow_mut(|s| {
                s.pressed_id = None;
                s.dragging_slider = None;
                s.dragging_scroll = None;
                s.drag_opacity_pct.take()
            });
            if let Some(pct) = commit_opacity {
                STUDIO.with(|s| save::edit(s, actions::opacity_patch(pct)));
                STUDIO.with_borrow_mut(|s| {
                    if s.pending_save.is_some() && let Some(model) = &mut s.model { model.opacity = pct; }
                });
            }
            if msg == WM_LBUTTONUP {
                ReleaseCapture();
            }
            repaint(h);
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as i16 as i32;
            let step = STUDIO.with_borrow_mut(|s| {
                let px = ((delta as f32 / 120.0) * -64.0 * s.dpi_scale).round() as i32;
                s.scroll.scroll_by(px);
                px
            });
            if step != 0 {
                repaint(h);
            }
        }
        WM_KILLFOCUS => {
            if STUDIO.with_borrow_mut(|s| s.armed_confirm.take().is_some()) {
                repaint(h);
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wp as u32;
            if matches!(vk, 0x20 | 0x0D) && !winrust_ui::focus::first_key_press(lp) {
                return 0;
            }
            if let Some(act) = STUDIO.with_borrow(|s| s.recording_action) {
                handle_shortcut_key(h, act, vk);
                return 0;
            }
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            if ctrl && (vk == b'F' as u32 || vk == b'K' as u32) {
                STUDIO.with_borrow_mut(|s| {
                    s.armed_confirm = None;
                    s.active_input = ActiveInput::GlobalSearch;
                    s.focus.set_focus(Some(1), true);
                });
                repaint(h);
                return 0;
            }
            if ctrl && vk == b'Z' as u32 && STUDIO.with_borrow(|s| s.active_input == ActiveInput::None) {
                dispatch(h, 32, StudioAction::UndoLast);
                repaint(h);
                return 0;
            }
            let input_mode = STUDIO.with_borrow(|s| s.active_input);
            if input_mode != ActiveInput::None {
                match vk {
                    0x1B => {
                        STUDIO.with_borrow_mut(|s| {
                            let buf = match s.active_input {
                                ActiveInput::GlobalSearch => &mut s.search_query,
                                ActiveInput::TraySearch => &mut s.tray_search,
                                ActiveInput::ShortcutSearch => &mut s.shortcut_search,
                                ActiveInput::None => unreachable!(),
                            };
                            if buf.is_empty() {
                                s.active_input = ActiveInput::None;
                            } else {
                                buf.clear();
                            }
                        });
                        repaint(h);
                        return 0;
                    }
                    0x08 => {
                        STUDIO.with_borrow_mut(|s| match s.active_input {
                            ActiveInput::GlobalSearch => { s.search_query.pop(); }
                            ActiveInput::TraySearch => { s.tray_search.pop(); }
                            ActiveInput::ShortcutSearch => { s.shortcut_search.pop(); }
                            ActiveInput::None => {}
                        });
                        repaint(h);
                        return 0;
                    }
                    0x0D | 0x09 => {
                        STUDIO.with_borrow_mut(|s| s.active_input = ActiveInput::None);
                    }
                    _ => return 0,
                }
            }
            match vk {
                0x1B => {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
                0x09 => {
                    let shift = GetKeyState(VK_SHIFT as i32) < 0;
                    step_and_reveal(!shift);
                    repaint(h);
                }
                0x28 | 0x27 => {
                    step_and_reveal(true);
                    repaint(h);
                }
                0x26 | 0x25 => {
                    step_and_reveal(false);
                    repaint(h);
                }
                0x20 | 0x0D => {
                    let hit = STUDIO.with_borrow(|s| {
                        let id = s.focus.focused_id()?;
                        Some((id, s.actions.get(&id).cloned()?))
                    });
                    if let Some((id, a)) = hit {
                        dispatch(h, id, a);
                        repaint(h);
                    }
                }
                _ => return DefWindowProcW(h, msg, wp, lp),
            }
        }
        WM_CHAR => {
            let ch = char::from_u32(wp as u32);
            let typing = STUDIO.with_borrow_mut(|s| {
                if s.active_input == ActiveInput::None || s.recording_action.is_some() {
                    return false;
                }
                if let Some(c) = ch {
                    if !c.is_control() {
                        let buf = match s.active_input {
                            ActiveInput::GlobalSearch => &mut s.search_query,
                            ActiveInput::TraySearch => &mut s.tray_search,
                            ActiveInput::ShortcutSearch => &mut s.shortcut_search,
                            ActiveInput::None => unreachable!(),
                        };
                        if buf.len() < 80 {
                            buf.push(c);
                            s.scroll.offset = 0;
                            return true;
                        }
                    }
                }
                false
            });
            if typing {
                repaint(h);
                return 0;
            }
        }
        WM_DESTROY => {
            KillTimer(h, WATCHDOG_TIMER);
            KillTimer(h, TRAY_TIMER);
            KillTimer(h, ANIM_TIMER);
            KillTimer(h, LIVE_TIMER);
            KillTimer(h, LOGIN_TASK_TIMER);
            STUDIO.with_borrow_mut(|s| {
                *s = StudioState {
                    login_task: std::mem::take(&mut s.login_task),
                    pending_save: s.pending_save.take(),
                    ..StudioState::closed()
                };
            });
            // The frame and text layouts are gone. Let the existing bar tick
            // reclaim their heap pages only after repeated opens have stopped.
            crate::residency::after_burst();
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

#[test]
fn reclamation_defers_during_studio_mutation() {
    assert!(can_reclaim());
    STUDIO.with_borrow_mut(|_| assert!(!can_reclaim()));
    assert!(can_reclaim());
}

unsafe fn step_and_reveal(forward: bool) {
    STUDIO.with_borrow_mut(|s| {
        s.armed_confirm = None;
        s.focus.step_and_reveal(forward, &mut s.scroll);
    });
}

unsafe fn handle_shortcut_key(h: HWND, act: shortcuts::Action, vk: u32) {
    if shortcuts::is_modifier_vk(vk) {
        return;
    }
    if vk == VK_ESCAPE as u32 {
        STUDIO.with_borrow_mut(|s| s.recording_action = None);
        repaint(h);
        return;
    }
    let next = if vk == VK_BACK as u32 {
        shortcuts::NONE
    } else {
        Shortcut::new(shortcuts::current_mods(), vk)
    };
    if act.global() && !next.valid_global() {
        STUDIO.with_borrow_mut(|s| {
            s.set_status(t!("Нужен модификатор (Ctrl / Alt / Shift / Win)", "Global shortcut requires a modifier key", zh: "全局快捷键需搭配修饰键（Ctrl/Alt/Shift/Win）"), false);
        });
        repaint(h);
        return;
    }
    let prev = shortcuts::cached_table()[act as usize];
    STUDIO.with(|s| save::start(s, save::Request::Bind(act, next, prev)));
    repaint(h);
}
