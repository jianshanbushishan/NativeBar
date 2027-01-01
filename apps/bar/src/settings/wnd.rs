//! NativeBar Studio Win32 window host, double-buffered Direct2D painting, inline hotkey capture,
//! live opacity dragging, and spring timer gating (0 idle wakeups).

use super::*;
use windows_sys::Win32::UI::{
    HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
    WindowsAndMessaging::SIZE_MINIMIZED,
};
use nativebar_common::{
    ipc::StudioAnchor,
    shortcuts::{self, Shortcut},
};

const ANIM_TIMER: usize = 1;
const LIVE_TIMER: usize = 2;
const SYSTEM_TIMER: usize = 3;
const TRAY_TIMER: usize = 4;
const GEOCODE_TIMER: usize = 6;
const MODE_TIP_TIMER: usize = 7;

pub(super) unsafe fn start_geocode_timer(h: HWND) {
    if !h.is_null() && IsWindow(h) != 0 {
        SetTimer(h, GEOCODE_TIMER, 150, None);
    }
}

thread_local! {
    static STUDIO: RefCell<StudioState> = RefCell::new(StudioState::closed());
}

pub(crate) unsafe fn finish_save(bar: HWND) { STUDIO.with(|s| save::check(s, bar)); }

pub(crate) unsafe fn hide_bar_pomo() {
    STUDIO.with(|s| {
        actions::dispatch_action(s, null_mut(), 0, StudioAction::SetOpt(Opt::HideBarPomo, 1));
    });
    invalidate();
}

pub(super) unsafe fn toggle_seconds() {
    STUDIO.with(|s| {
        if s.borrow().model.is_some() {
            actions::dispatch_action(s, null_mut(), 0, StudioAction::ToggleClockSeconds);
        } else if !bar_settings_locked() && s.borrow().can_edit() {
            save::toggle_seconds(s);
        }
    });
}

pub(crate) fn saving() -> bool {
    STUDIO.with(|cell| !cell.try_borrow().is_ok_and(|s| s.pending_save.is_none() && s.drag_slider.is_none()))
}

pub(crate) fn defer_trial_stop() -> bool {
    STUDIO.with_borrow_mut(save::defer_trial_stop)
}

pub(crate) unsafe fn is_open() -> bool {
    let w = STUDIO.with_borrow(|s| s.hwnd);
    !w.is_null() && IsWindow(w) != 0 && IsWindowVisible(w) != 0 && IsIconic(w) == 0
}

pub(crate) fn is_hwnd(w: HWND) -> bool {
    !w.is_null() && STUDIO.with(|cell| cell.try_borrow().is_ok_and(|s| s.hwnd == w))
}

pub(crate) fn has_window() -> bool {
    STUDIO.with(|cell| cell.try_borrow().is_ok_and(|s| !s.hwnd.is_null()))
}

/// A minimized Studio has discarded its drawing surface. Never release
/// graphics during a nested paint or while its window is being mutated.
pub(crate) fn can_release_frames() -> bool {
    STUDIO.with(|cell| cell.try_borrow().is_ok_and(|s| s.hwnd.is_null() || (s.was_iconic && s.frame.is_none())))
}

pub(crate) unsafe fn invalidate() {
    let (h, scale) = STUDIO.with_borrow(|s| (s.hwnd, s.dpi_scale));
    if h.is_null() || IsWindow(h) == 0 { return; }
    let model = view::StudioViewModel::capture(scale);
    let locked = bar_settings_locked();
    STUDIO.with_borrow_mut(|s| {
        if s.hwnd == h {
            s.model = Some(model);
            s.project_draft();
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
            s.modes.refresh();
            s.active_pillar = anchor.pillar_index().min(TAB_COUNT - 1);
            s.show_modified_only = false;
            s.anchor_highlight = (anchor != StudioAnchor::Overview).then_some(anchor);
            s.pending_scroll_anchor = (anchor != StudioAnchor::Overview).then_some(anchor);
            s.search_query.clear();
            s.location_input.clear();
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
        events::sync_own_window(None);
        return;
    }

    fly::close();
    let (hi, class) = (GetModuleHandleW(null()), wide(CLASS));
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: hi,
        hIcon: LoadIconW(hi, 2 as _),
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
    let ww = ((780.0 * dpi_scale).round() as i32).min(a.right - a.left);
    let wh = ((520.0 * dpi_scale).round() as i32).min(a.bottom - a.top);

    let h = CreateWindowExW(
        0,
        class.as_ptr(),
        wide(window_title()).as_ptr(),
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
        let login_task = if s.login_task.busy() { std::mem::take(&mut s.login_task) } else { Default::default() };
        *s = StudioState {
            hwnd: h,
            login_task,
            modes: std::mem::take(&mut s.modes),
            pending_save: s.pending_save.take(),
            status_msg: s.status_msg.take(),
            dpi_scale,
            active_pillar: p,
            anchor_highlight: (anchor != StudioAnchor::Overview).then_some(anchor),
            pending_scroll_anchor: (anchor != StudioAnchor::Overview).then_some(anchor),
            locked: bar_settings_locked(),
            model: Some(model),
            ..StudioState::closed()
        };
        s.modes.refresh();
        s.project_draft();
    });

    actions::apply_window_frame(h);
    nativebar_common::icons::apply(h, ICON_RES);
    sync_live_timer(h);
    repaint(h);
    crate::login_trace::event("studio-open");
    crate::panel_ime::defer(h, false);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
    events::sync_own_window(None);
}

unsafe fn sync_live_timer(h: HWND) {
    if STUDIO.with_borrow(|s| !s.was_iconic && s.model.as_ref().is_some_and(view::StudioViewModel::needs_timer)) {
        SetTimer(h, LIVE_TIMER, 1000, None);
    } else {
        KillTimer(h, LIVE_TIMER);
    }
}

/// The message that changes the view invalidates its retained frame. System
/// exposure damage goes straight to WM_PAINT and can reuse it.
unsafe fn repaint(h: HWND) {
    STUDIO.with_borrow_mut(|s| {
        if s.hwnd != h { return; }
        crate::run::set_recorder(if s.recording_action.is_some() { h } else { null_mut() });
        s.mark_dirty();
        if let Some(result) = s.modes.feedback.take() && !s.failed_save() {
            match result {
                Ok(text) => s.set_status(text, true),
                Err(text) => s.set_status(text, false),
            }
        }
        if s.modes.busy() && s.mode_tip.take().is_some() {
            KillTimer(h, MODE_TIP_TIMER);
        }
        if s.modes.outcome.is_some() && s.take_mode_result(crate::now_ms()) {
            SetTimer(h, MODE_TIP_TIMER, windows_modes::TIP_MS, None);
        }
        let show_admin = s.active_pillar == 5 && s.expand_system
            && !s.show_modified_only && s.search_query.trim().is_empty();
        if show_admin && !s.login_task.busy() { s.login_task.update(true); }
        // Resetting a running timer on every mouse move can starve completion.
        if !s.system_polling && (s.login_task.busy() || s.modes.busy()) {
            s.system_polling = SetTimer(h, SYSTEM_TIMER, 100, None) != 0;
        }
    });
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

impl StudioState {
    fn pointer_hit(&mut self, x: i32, y: i32) -> Option<(u32, nativebar_ui::UiRole, RectI)> {
        if self.mode_tip.as_ref().is_some_and(|tip| tip.bounds.contains(x, y)) { return None; }
        let hit = self.focus.hit_test(x, y).map(|n| (n.id, n.role, n.rect));
        self.focus.set_focus(hit.map(|n| n.0), false);
        self.active_input = ActiveInput::None;
        self.recording_action = None;
        hit
    }

    fn activate(&mut self) -> Option<(u32, StudioAction)> {
        match self.active_input {
            ActiveInput::LocationInput => return Some((5107, StudioAction::SubmitLocationInput)),
            ActiveInput::None => {}
            _ => {
                self.active_input = ActiveInput::None;
                return None;
            }
        }
        let id = self.focus.focused_node().filter(|n| n.enabled)?.id;
        Some((id, self.actions.get(&id)?.clone()))
    }

    fn lost_focus(&mut self) -> bool {
        let recording = self.recording_action.take();
        self.armed_confirm.take().is_some() || recording.is_some()
    }

    fn slider_key(&self, vk: u32) -> Option<(u32, StudioAction)> {
        if self.drag_slider.is_some() { return None; }
        let id = self.focus.focused_node().filter(|n| n.enabled && n.role == nativebar_ui::UiRole::Slider)?.id;
        // Use the same steps as the two buttons flanking the track.
        let button = match vk {
            0x25 | 0x6D | 0xBD => id - 1, // Left, numpad minus, minus
            0x27 | 0x6B | 0xBB => id + 1, // Right, numpad plus, plus
            _ => return None,
        };
        Some((button, self.actions.get(&button)?.clone()))
    }

    fn finish_slider(&mut self, released: bool) -> (Option<(u32, u8)>, Option<(Opt, u32)>) {
        self.dragging_slider = None;
        let restore = self.flyout_preview.take();
        let slider = self.drag_slider.take();
        // Losing capture cancels a temporary option override. The taskbar's own
        // style preview still follows its existing commit-on-release behavior.
        let commit = slider.filter(|_| released || restore.is_none());
        (commit, restore)
    }
}

unsafe fn dispatch(h: HWND, id: u32, action: StudioAction) {
    let editing = matches!(action, StudioAction::FocusSearch | StudioAction::FocusTraySearch | StudioAction::FocusLocationInput);
    STUDIO.with(|studio| actions::dispatch_action(studio, h, id, action));
    if editing { crate::panel_ime::editing(h); }
}

fn slider_pct(id: u32, x: i32, track: RectI) -> u8 {
    let frac = ((x - track.left) as f32 / track.w().max(1) as f32).clamp(0.0, 1.0);
    if slider_option(id).is_some() {
        let min = crate::MIN_FLYOUT_OPACITY as f32;
        (min + frac * (100.0 - min)).round() as u8
    } else {
        (frac * 100.0).round() as u8
    }
}

unsafe fn preview_slider(id: u32, pct: u8) {
    match slider_option(id) {
        Some(o) => actions::preview_flyout_opacity(o, pct),
        None => actions::preview_opacity_pct(pct),
    }
}

unsafe fn end_slider(released: bool) {
    let (commit, restore) = STUDIO.with_borrow_mut(|s| s.finish_slider(released));
    if let Some((id, pct)) = commit {
        let saved = STUDIO.with(|s| save::change(s, &StudioAction::SetOpacity(id, pct)));
        if saved && let Some((Opt::DesktopNotesOpacity, baseline)) = restore
            && STUDIO.with_borrow_mut(|s| s.keep_desktop_preview(baseline)) {
            return;
        }
    }
    if let Some((o, value)) = restore {
        crate::options::set_opt_memory(o, value);
        // A refresh during the drag may have sampled the temporary value.
        if commit.is_none() { invalidate(); }
    }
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
        WM_CLOSE => {
            if GetCapture() == h { ReleaseCapture(); }
            if !STUDIO.with_borrow_mut(save::defer_close) { return DefWindowProcW(h, msg, wp, lp); }
            repaint(h);
        }
        WM_SETFOCUS => {
            if STUDIO.with_borrow(|s| s.frame.is_some()) { invalidate(); }
        }
        WM_TIMECHANGE => {
            update_live(h);
            repaint(h);
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_THEMECHANGED | WM_FONTCHANGE => invalidate(),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            let now_iconic = wp == SIZE_MINIMIZED as usize;
            let iconic_changed = STUDIO.with_borrow_mut(|s| {
                if s.hwnd != h { return false; }
                s.set_minimized(now_iconic)
            });
            if iconic_changed && now_iconic {
                crate::paint::panel_closed();
                KillTimer(h, LIVE_TIMER);
            } else if iconic_changed {
                // Restore the clock, protection state and live timer even when
                // focus arrives before the first replacement frame exists.
                invalidate();
            } else if !now_iconic {
                repaint(h);
            }
            if iconic_changed {
                events::sync_own_window(None);
            }
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            let s = STUDIO.with_borrow(|st| st.dpi_scale);
            mm.ptMinTrackSize = POINT {
                x: (680.0 * s).round() as i32,
                y: (460.0 * s).round() as i32,
            };
        }
        WM_DPICHANGED => {
            let dpi = (wp & 0xFFFF) as u32;
            let new_scale = if dpi > 0 { dpi } else { GetDpiForWindow(h) } as f32 / 96.0;
            let scale = new_scale.clamp(0.75, 4.0);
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
            } else if wp == LIVE_TIMER {
                update_live(h);
                repaint(h);
            } else if wp == TRAY_TIMER {
                KillTimer(h, TRAY_TIMER);
                let tray = view::TraySnapshot::capture();
                STUDIO.with_borrow_mut(|s| {
                    s.tray_pending = false;
                    if let Some(model) = &mut s.model { model.tray = tray; }
                    s.project_draft();
                });
                repaint(h);
            } else if wp == SYSTEM_TIMER {
                let changed = STUDIO.with_borrow_mut(|s| {
                    let login_pending = s.login_task.busy();
                    s.login_task.update(false);
                    let finished = s.modes.poll();
                    if !s.login_task.busy() && !s.modes.busy() {
                        KillTimer(h, SYSTEM_TIMER);
                        s.system_polling = false;
                    }
                    finished || (login_pending && !s.login_task.busy())
                });
                if changed { update_live(h); repaint(h); }
            } else if wp == MODE_TIP_TIMER {
                KillTimer(h, wp);
                let remaining = STUDIO.with_borrow_mut(|s| s.expire_mode_tip(crate::now_ms()));
                if remaining == 0 { repaint(h); }
                else { SetTimer(h, wp, remaining, None); }
            } else if wp == GEOCODE_TIMER {
                if !crate::weather::geocode_is_searching() {
                    KillTimer(h, GEOCODE_TIMER);
                }
                repaint(h);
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
                if let Some((id, track)) = s.dragging_slider {
                    if !s.locked {
                        let pct = slider_pct(id, x, track);
                        if s.drag_slider != Some((id, pct)) {
                            s.drag_slider = Some((id, pct));
                            preview = Some((id, pct));
                            return true;
                        }
                        return false;
                    }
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
            if let Some((id, pct)) = preview { preview_slider(id, pct); }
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
                let hit = s.pointer_hit(x, y);
                if s.layout.is_some_and(|layout| layout.scrollbar.contains(x, y)) && s.scroll.max_offset() > 0 {
                    return Press::Scroll(y, s.scroll.offset);
                }
                if let Some((id, role, track)) = hit {
                    if role == nativebar_ui::UiRole::Slider && !s.locked && s.can_edit() {
                        return Press::Slider(id, track, slider_pct(id, x, track));
                    }
                    s.pressed_id = Some(id);
                    return Press::Node(id);
                }
                s.armed_confirm = None;
                Press::None
            });
            match press {
                Press::Slider(id, track, pct) => {
                    STUDIO.with_borrow_mut(|s| {
                        s.flyout_preview = slider_option(id).map(|o| (o, crate::opt(o)));
                        s.dragging_slider = Some((id, track));
                        s.drag_slider = Some((id, pct));
                    });
                    SetCapture(h);
                    preview_slider(id, pct);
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
            STUDIO.with_borrow_mut(|s| {
                s.pressed_id = None;
                s.dragging_scroll = None;
            });
            end_slider(msg == WM_LBUTTONUP || crate::bar_proc::stopping());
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
            if STUDIO.with_borrow_mut(StudioState::lost_focus) {
                repaint(h);
            }
        }
        crate::run::RECORDED_SHORTCUT => {
            if GetFocus() == h && let Some(act) = STUDIO.with_borrow(|s| s.recording_action) {
                handle_shortcut_key(h, act, Shortcut::unpack(wp as u32));
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wp as u32;
            if vk == 0x1B && STUDIO.with_borrow(|s| s.flyout_preview.is_some()) && GetCapture() == h {
                // Consume the explicit cancellation before ReleaseCapture sends
                // WM_CAPTURECHANGED, even while Setup is draining pending edits.
                end_slider(false);
                ReleaseCapture();
                return 0;
            }
            if matches!(vk, 0x20 | 0x0D) && !nativebar_ui::focus::first_key_press(lp) {
                return 0;
            }
            if let Some(act) = STUDIO.with_borrow(|s| s.recording_action) {
                if nativebar_ui::focus::first_key_press(lp) {
                    handle_shortcut_key(h, act, Shortcut::new(shortcuts::current_mods(), vk));
                }
                return 0;
            }
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            if ctrl && (vk == b'F' as u32 || vk == b'K' as u32) {
                STUDIO.with_borrow_mut(|s| {
                    s.armed_confirm = None;
                    s.active_input = ActiveInput::GlobalSearch;
                    s.focus.set_focus(Some(1), true);
                });
                crate::panel_ime::editing(h);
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
                                ActiveInput::LocationInput => &mut s.location_input,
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
                            ActiveInput::LocationInput => { s.location_input.pop(); }
                            ActiveInput::None => {}
                        });
                        repaint(h);
                        return 0;
                    }
                    0x0D => {}
                    0x09 => {
                        STUDIO.with_borrow_mut(|s| s.active_input = ActiveInput::None);
                    }
                    _ => return 0,
                }
            }
            if !ctrl && msg == WM_KEYDOWN && let Some((id, action)) = STUDIO.with_borrow(|s| s.slider_key(vk)) {
                dispatch(h, id, action);
                repaint(h);
                return 0;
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
                    if let Some((id, a)) = STUDIO.with_borrow_mut(StudioState::activate) {
                        dispatch(h, id, a);
                    }
                    repaint(h);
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
                        let is_loc = s.active_input == ActiveInput::LocationInput;
                        let max_chars = if is_loc { 40 } else { 80 };
                        let buf = match s.active_input {
                            ActiveInput::GlobalSearch => &mut s.search_query,
                            ActiveInput::TraySearch => &mut s.tray_search,
                            ActiveInput::ShortcutSearch => &mut s.shortcut_search,
                            ActiveInput::LocationInput => &mut s.location_input,
                            ActiveInput::None => unreachable!(),
                        };
                        if buf.chars().count() < max_chars {
                            buf.push(c);
                            if !is_loc {
                                s.scroll.offset = 0;
                            }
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
            crate::login_trace::event("studio-close");
            crate::run::set_recorder(null_mut());
            KillTimer(h, TRAY_TIMER);
            KillTimer(h, ANIM_TIMER);
            KillTimer(h, LIVE_TIMER);
            KillTimer(h, SYSTEM_TIMER);
            KillTimer(h, MODE_TIP_TIMER);
            KillTimer(h, GEOCODE_TIMER);
            STUDIO.with_borrow_mut(|s| {
                *s = StudioState {
                    login_task: std::mem::take(&mut s.login_task),
                    modes: std::mem::take(&mut s.modes),
                    pending_save: s.pending_save.take(),
                    ..StudioState::closed()
                };
            });
            events::sync_own_window(Some(h));
            crate::paint::panel_closed();
            crate::residency::after_burst();
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

unsafe fn step_and_reveal(forward: bool) {
    STUDIO.with_borrow_mut(|s| {
        s.armed_confirm = None;
        s.focus.step_and_reveal(forward, &mut s.scroll);
    });
}

unsafe fn handle_shortcut_key(h: HWND, act: shortcuts::Action, key: Shortcut) {
    if shortcuts::is_modifier_vk(key.vk) {
        return;
    }
    if key.vk == VK_ESCAPE as u32 {
        STUDIO.with_borrow_mut(|s| s.recording_action = None);
        repaint(h);
        return;
    }
    let next = if key.vk == VK_BACK as u32 { shortcuts::NONE } else { key };
    if act.global() && !next.valid_global() {
        STUDIO.with_borrow_mut(|s| {
            s.set_status(t!("Global shortcut requires a modifier key", "全局快捷键需搭配修饰键（Ctrl/Alt/Shift/Win）"), false);
        });
        repaint(h);
        return;
    }
    let prev = shortcuts::cached_table()[act as usize];
    STUDIO.with(|s| save::start(s, save::Request::Bind(act, next, prev)));
    repaint(h);
}

#[cfg(test)]
mod input_tests {
    use super::*;

    #[test]
    fn minimized_studio_allows_graphics_cleanup_but_keeps_heap_work_deferred() {
        assert!(can_release_frames());
        STUDIO.with_borrow_mut(|s| {
            assert!(!can_release_frames());
            s.hwnd = std::ptr::dangling_mut();
        });
        assert!(!can_release_frames());
        STUDIO.with_borrow_mut(|s| assert!(s.set_minimized(true)));
        assert!(can_release_frames() && has_window());
        STUDIO.with_borrow_mut(|s| assert!(s.set_minimized(false)));
        assert!(!can_release_frames());
        STUDIO.with_borrow_mut(|s| s.hwnd = null_mut());
        assert!(can_release_frames() && !has_window());
    }

    fn draw(s: &mut StudioState, keys: &[&str]) {
        s.model.as_mut().unwrap().tray.rows = keys.iter().map(|&key| crate::tray::TrayEntry {
            key: key.into(), title: key.into(), app: key.into(),
            online: true, icon: None, rule: TrayRule::Bar,
        }).collect();
        let tokens = s.view().tokens;
        nativebar_ui::render_offscreen(&tokens, 780, 520, None, None, |ctx| unsafe {
            s.mark_dirty();
            s.present(ctx.cv.dc(), ctx.cv.bounds());
        });
    }

    #[test]
    fn losing_studio_focus_cancels_shortcut_capture_without_saving() {
        let mut s = StudioState { recording_action: Some(shortcuts::Action::ShellQuick), ..StudioState::closed() };
        assert!(s.lost_focus());
        assert!(s.recording_action.is_none());
        assert!(s.pending_save.is_none());
        assert!(!s.lost_focus());
    }

    #[test]
    fn escape_consumes_the_drag_before_capture_loss_can_commit_it_during_shutdown() {
        let mut s = StudioState {
            drag_slider: Some((SLIDER_DESKTOP_NOTES, 55)),
            flyout_preview: Some((Opt::DesktopNotesOpacity, 85)),
            ..StudioState::closed()
        };
        // Escape, followed synchronously by WM_CAPTURECHANGED while stopping.
        assert_eq!(s.finish_slider(false), (None, Some((Opt::DesktopNotesOpacity, 85))));
        assert_eq!(s.finish_slider(true), (None, None));
        assert!(s.pending_save.is_none());
    }

    #[test]
    fn notes_tracks_support_keyboard_steps_and_cancel_or_commit_one_drag() {
        let mut s = StudioState::default();
        draw(&mut s, &[]);
        for (id, opt) in [(SLIDER_NOTES, Opt::NotesOpacity), (SLIDER_DESKTOP_NOTES, Opt::DesktopNotesOpacity)] {
            let track = s.focus.nodes().iter().find(|n| n.id == id).unwrap().rect;
            assert_eq!(slider_option(id), Some(opt));
            assert_eq!(slider_pct(id, track.left - 10, track), 55);
            assert_eq!(slider_pct(id, track.right + 10, track), 100);
            s.focus.set_focus(Some(id), true);
            for (vk, step) in [(0xBD, -5), (0xBB, 5), (0x25, -5), (0x27, 5)] {
                assert!(matches!(s.slider_key(vk), Some((_, StudioAction::StepFlyoutOpacity(o, n))) if o == opt && n == step));
            }
            for released in [false, true] {
                s.dragging_slider = Some((id, track));
                s.drag_slider = Some((id, 70));
                s.flyout_preview = Some((opt, 0));
                let (commit, restore) = s.finish_slider(released);
                assert_eq!(restore, Some((opt, 0)));
                assert_eq!(commit, released.then_some((id, 70)));
                assert_eq!(s.finish_slider(false), (None, None));
            }
        }
    }

    #[test]
    fn tray_focus_follows_app_and_rule_then_search_consumes_enter() {
        let mut s = StudioState { active_pillar: 3, ..Default::default() };
        draw(&mut s, &["a.exe", "b.exe"]);
        let hide = s.tray_bases["a.exe"] + 2;
        s.focus.set_focus(Some(hide), true);
        draw(&mut s, &["b.exe", "a.exe"]);
        assert!(matches!(s.activate(), Some((_, StudioAction::SetTrayRule(k, TrayRule::Hidden))) if k == "a.exe"));
        let r = s.focus.nodes().iter().find(|n| n.id == 3206).unwrap().rect;
        assert_eq!(s.pointer_hit(r.left + 1, r.top + 1).unwrap().0, 3206);
        assert_eq!(s.focus.focused_id(), Some(3206));
        s.active_input = ActiveInput::TraySearch;
        s.tray_search = "b.exe".into();
        assert!(!s.visible_tray_key("a.exe"));
        draw(&mut s, &["a.exe", "b.exe"]);
        assert!(s.activate().is_none());
        assert_eq!(s.active_input, ActiveInput::None);
        assert!(!s.actions.contains_key(&hide));
        assert!(s.view().tray.rows.iter().all(|e| e.rule == TrayRule::Bar));
        s.tray_search.clear();
        draw(&mut s, &["a.exe", "b.exe"]);
        s.focus.set_focus(Some(s.tray_bases["a.exe"] + 2), true);
        draw(&mut s, &["b.exe"]);
        assert!(s.activate().is_none());
    }

    #[test]
    fn only_city_input_submits_on_enter_even_if_another_button_has_focus() {
        let mut s = StudioState::closed();
        for mode in [ActiveInput::GlobalSearch, ActiveInput::TraySearch, ActiveInput::ShortcutSearch] {
            s.active_input = mode;
            s.focus.set_focus(Some(30), true);
            assert!(s.activate().is_none());
            assert_eq!(s.active_input, ActiveInput::None);
        }
        s.active_input = ActiveInput::LocationInput;
        assert!(matches!(s.activate(), Some((5107, StudioAction::SubmitLocationInput))));
    }
}
