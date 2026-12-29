//! WinRust Studio Win32 window host, double-buffered Direct2D painting, inline hotkey capture,
//! and spring timer gating (0 idle wakeups). Action dispatch lives in `actions.rs`.

use super::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use winrust_common::{
    ipc::{self, StudioAnchor},
    shortcuts::{self, Shortcut},
};
use winrust_ui::D2dCanvas;

const ANIM_TIMER: usize = 1;
const LIVE_TIMER: usize = 2;
const LOGIN_TASK_TIMER: usize = 3;

thread_local! {
    static STUDIO: RefCell<StudioState> = RefCell::new(StudioState::default());
}

pub(crate) fn defer_trial_stop() -> bool {
    STUDIO.with_borrow_mut(save::defer_trial_stop)
}

pub(crate) unsafe fn is_open() -> bool {
    let w = STUDIO.with_borrow(|s| s.hwnd);
    !w.is_null() && IsWindow(w) != 0 && IsWindowVisible(w) != 0 && IsIconic(w) == 0
}

pub(crate) unsafe fn invalidate() {
    let w = STUDIO.with_borrow(|s| s.hwnd);
    if !w.is_null() && IsWindow(w) != 0 {
        preferences::invalidate();
        STUDIO.with_borrow_mut(|s| { s.modified = None; s.locked = bar_settings_locked(); });
        InvalidateRect(w, null(), 0);
    }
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
        InvalidateRect(existing, null(), 0);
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

    STUDIO.with_borrow_mut(|s| {
        let p = anchor.pillar_index().min(TAB_COUNT - 1);
        let mut sub_tabs = [0; TAB_COUNT];
        sub_tabs[p] = anchor.sub_tab_index();
        // Closing Studio during a UAC prompt must not launch a second change on reopen.
        let login_task = if s.login_task.busy() { std::mem::take(&mut s.login_task) } else { Default::default() };
        *s = StudioState {
            hwnd: h,
            login_task,
            dpi_scale,
            active_pillar: p,
            sub_tabs,
            anchor_highlight: (anchor != StudioAnchor::Overview).then_some(anchor),
            pending_scroll_anchor: (anchor != StudioAnchor::Overview).then_some(anchor),
            locked: bar_settings_locked(),
            ..StudioState::default()
        };
    });

    actions::apply_window_frame(h);
    winrust_common::icons::apply(h, 1);
    sync_live_timer(h);
    ShowWindow(h, SW_SHOW);
    SetForegroundWindow(h);
}

unsafe fn needs_live_timer() -> bool {
    ipc::sandbox_remaining_secs().is_some()
        || crate::pomodoro::snapshot().running
        || clock_format::seconds()
}

unsafe fn sync_live_timer(h: HWND) {
    if needs_live_timer() {
        SetTimer(h, LIVE_TIMER, 1000, None);
    } else {
        KillTimer(h, LIVE_TIMER);
    }
}

unsafe fn paint_studio(h: HWND) {
    let mut ps: PAINTSTRUCT = zeroed();
    let wdc = BeginPaint(h, &mut ps);
    let mut cr: RECT = zeroed();
    GetClientRect(h, &mut cr);
    let (cw, ch) = (cr.right.max(1), cr.bottom.max(1));

    let mem = CreateCompatibleDC(wdc);
    let bmp = CreateCompatibleBitmap(wdc, cw, ch);
    if !mem.is_null() && !bmp.is_null() {
        let old = SelectObject(mem, bmp as HGDIOBJ);
        let bounds = RectI::from_xywh(0, 0, cw, ch);
        let dpi_scale = STUDIO.with_borrow(|s| s.dpi_scale);
        let font_pct = match crate::opt(Opt::FontPct) { 0 => 100, v => v };
        let tok = Tokens::active(dpi_scale, font_pct);

        let mut cv = D2dCanvas::new(mem, bounds);
        cv.fill_rect(bounds, tok.bg_window);

        let any_active = STUDIO.with_borrow_mut(|state| {
            let safety_visible = state.active_pillar == 8 && state.sub_tabs[8] == 1
                && !state.show_modified_only && state.search_query.trim().is_empty();
            state.login_task.update(safety_visible);
            let mut focus = std::mem::take(&mut state.focus);
            focus.begin_frame();
            {
                let mut ctx = UiCtx {
                    cv: &mut cv,
                    tok: &tok,
                    focus: &mut focus,
                    hover_id: state.hover_id,
                    pressed_id: state.pressed_id,
                };
                render_studio(state, &mut ctx);
            }
            state.focus = focus;
            state.springs.any_active()
        });

        BitBlt(wdc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);

        if any_active {
            SetTimer(h, ANIM_TIMER, 16, None);
        } else {
            KillTimer(h, ANIM_TIMER);
        }
        sync_live_timer(h);
        if STUDIO.with_borrow(|s| s.login_task.busy()) {
            SetTimer(h, LOGIN_TASK_TIMER, 100, None);
        }
    } else {
        if !bmp.is_null() { DeleteObject(bmp as HGDIOBJ); }
        if !mem.is_null() { DeleteDC(mem); }
    }
    EndPaint(h, &ps);
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xFFFF) as i16 as i32;
    let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
    match msg {
        WM_PAINT => paint_studio(h),
        WM_CLOSE if STUDIO.with_borrow_mut(save::defer_close) => return 0,
        WM_SETTINGCHANGE | WM_SETFOCUS => {
            preferences::invalidate();
            STUDIO.with_borrow_mut(|s| s.modified = None);
            InvalidateRect(h, null(), 0);
        }
        WM_TIMER if wp == save::TIMER => STUDIO.with(|s| save::check(s, h)),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(h, null(), 0);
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
            let dpi = GetDpiForWindow(h);
            let new_scale = if dpi > 0 { dpi as f32 / 96.0 } else { (wp & 0xFFFF) as f32 / 96.0 };
            STUDIO.with_borrow_mut(|s| s.dpi_scale = new_scale.clamp(0.75, 4.0));
            if lp != 0 {
                let r = &*(lp as *const RECT);
                SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            InvalidateRect(h, null(), 0);
        }
        WM_TIMER => {
            if wp == ANIM_TIMER {
                let active = STUDIO.with_borrow_mut(|s| s.springs.tick(crate::now_ms()));
                if !active {
                    KillTimer(h, ANIM_TIMER);
                }
                InvalidateRect(h, null(), 0);
            } else if wp == LIVE_TIMER {
                if !needs_live_timer() {
                    KillTimer(h, LIVE_TIMER);
                }
                InvalidateRect(h, null(), 0);
            } else if wp == LOGIN_TASK_TIMER {
                // No redraws while waiting for UAC. Stop polling as soon as the worker replies.
                let busy = STUDIO.with_borrow_mut(|s| {
                    s.login_task.update(false);
                    s.login_task.busy()
                });
                if !busy {
                    KillTimer(h, LOGIN_TASK_TIMER);
                    InvalidateRect(h, null(), 0);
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
            let handled_drag = STUDIO.with_borrow_mut(|s| {
                if let Some((_id, track)) = s.dragging_slider {
                    if !s.locked && s.pending_save.is_none() {
                        let frac = ((x - track.left) as f32 / track.w().max(1) as f32).clamp(0.0, 1.0);
                        let pct = (frac * 100.0).round() as u8;
                        if s.drag_opacity_pct != Some(pct) {
                            s.drag_opacity_pct = Some(pct);
                            actions::preview_opacity_pct(pct);
                            return true;
                        }
                        return false;
                    }
                    s.dragging_slider = None;
                    s.drag_opacity_pct = None;
                    return false;
                }
                if let Some((start_y, start_off)) = s.dragging_scroll {
                    let travel = s.scroll_track.h().max(1);
                    let delta = ((y - start_y) as i64 * s.scroll.content_h.max(1) as i64 / travel as i64) as i32;
                    s.scroll.offset = (start_off + delta).clamp(0, s.scroll.max_offset());
                    return true;
                }
                false
            });
            if handled_drag {
                InvalidateRect(h, null(), 0);
                return 0;
            }
            let changed = STUDIO.with_borrow_mut(|s| {
                let now = s.focus.hit_test(x, y).map(|n| n.id);
                let prev = std::mem::replace(&mut s.hover_id, now);
                prev != now
            });
            if changed {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            let changed = STUDIO.with_borrow_mut(|s| s.hover_id.take().is_some());
            if changed {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_LBUTTONDOWN => {
            SetFocus(h);
            enum Press { Slider(u32, RectI, u8), Scroll(i32, i32), Node(u32), None }
            let press = STUDIO.with_borrow_mut(|s| {
                s.focus.set_pointer_mode();
                if s.scroll_track.contains(x, y) && s.scroll.max_offset() > 0 {
                    return Press::Scroll(y, s.scroll.offset);
                }
                if let Some(&(id, track)) = s.slider_tracks.iter().find(|(_, tr)| tr.contains(x, y)) {
                    if !s.locked && s.pending_save.is_none() {
                        let frac = ((x - track.left) as f32 / track.w().max(1) as f32).clamp(0.0, 1.0);
                        return Press::Slider(id, track, (frac * 100.0).round() as u8);
                    }
                }
                if let Some(id) = s.focus.hit_test(x, y).map(|n| n.id) {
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
                        STUDIO.with(|studio| actions::dispatch_action(studio, h, id, a));
                    }
                }
                Press::None => {}
            }
            InvalidateRect(h, null(), 0);
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let commit_opacity = STUDIO.with_borrow_mut(|s| {
                s.pressed_id = None;
                s.dragging_slider = None;
                s.dragging_scroll = None;
                s.drag_opacity_pct.take()
            });
            if let Some(pct) = commit_opacity {
                STUDIO.with_borrow_mut(|s| s.modified = None);
                actions::apply_opacity_pct(pct);
            }
            if msg == WM_LBUTTONUP {
                ReleaseCapture();
            }
            InvalidateRect(h, null(), 0);
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as i16 as i32;
            let step = STUDIO.with_borrow_mut(|s| {
                let px = ((delta as f32 / 120.0) * -64.0 * s.dpi_scale).round() as i32;
                s.scroll.scroll_by(px);
                px
            });
            if step != 0 {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_KILLFOCUS => {
            if STUDIO.with_borrow_mut(|s| s.armed_confirm.take().is_some()) {
                InvalidateRect(h, null(), 0);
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
                InvalidateRect(h, null(), 0);
                return 0;
            }
            if ctrl && vk == b'Z' as u32 && STUDIO.with_borrow(|s| s.active_input == ActiveInput::None) {
                STUDIO.with(|studio| actions::dispatch_action(studio, h, 32, StudioAction::UndoLast));
                InvalidateRect(h, null(), 0);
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
                        InvalidateRect(h, null(), 0);
                        return 0;
                    }
                    0x08 => {
                        STUDIO.with_borrow_mut(|s| match s.active_input {
                            ActiveInput::GlobalSearch => { s.search_query.pop(); }
                            ActiveInput::TraySearch => { s.tray_search.pop(); }
                            ActiveInput::ShortcutSearch => { s.shortcut_search.pop(); }
                            ActiveInput::None => {}
                        });
                        InvalidateRect(h, null(), 0);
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
                    InvalidateRect(h, null(), 0);
                }
                0x28 | 0x27 => {
                    step_and_reveal(true);
                    InvalidateRect(h, null(), 0);
                }
                0x26 | 0x25 => {
                    step_and_reveal(false);
                    InvalidateRect(h, null(), 0);
                }
                0x20 | 0x0D => {
                    let hit = STUDIO.with_borrow(|s| {
                        let id = s.focus.focused_id()?;
                        Some((id, s.actions.get(&id).cloned()?))
                    });
                    if let Some((id, a)) = hit {
                        STUDIO.with(|studio| actions::dispatch_action(studio, h, id, a));
                        InvalidateRect(h, null(), 0);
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
                InvalidateRect(h, null(), 0);
                return 0;
            }
        }
        WM_DESTROY => {
            D2dCanvas::release_cached_target();
            KillTimer(h, ANIM_TIMER);
            KillTimer(h, LIVE_TIMER);
            KillTimer(h, LOGIN_TASK_TIMER);
            STUDIO.with_borrow_mut(|s| {
                s.hwnd = null_mut();
                s.recording_action = None;
                s.armed_confirm = None;
            });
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

unsafe fn handle_shortcut_key(h: HWND, act: shortcuts::Action, vk: u32) {
    if shortcuts::is_modifier_vk(vk) {
        return;
    }
    if vk == VK_ESCAPE as u32 {
        STUDIO.with_borrow_mut(|s| s.recording_action = None);
        InvalidateRect(h, null(), 0);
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
        InvalidateRect(h, null(), 0);
        return;
    }
    let prev = shortcuts::cached_table()[act as usize];
    STUDIO.with(|s| save::start(s, h, save::Request::Bind(act, next, prev), false));
    InvalidateRect(h, null(), 0);
}
