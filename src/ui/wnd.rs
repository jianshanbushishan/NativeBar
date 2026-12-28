//! Win32 window host for the WinRust 1.0 Installer Hub (`winrust-ui` + double-buffered Direct2D).
//!
//! Guarantees zero idle timers: `ANIM_TIMER` runs only while springs or worker jobs are active,
//! and `TRIAL_TIMER` runs only while `HubMode::TrialRunning` is displayed.

use super::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use winrust_common::{
    ipc::{self, StudioAnchor},
    profile::ProfileSnapshot,
};
use winrust_ui::{D2dCanvas, RectI, Tokens, widgets::UiCtx};

const ANIM_TIMER: usize = 1;
const TRIAL_TIMER: usize = 2;

thread_local! {
    static HUB: std::cell::RefCell<Option<HubState>> = const { std::cell::RefCell::new(None) };
}

fn current_mode() -> HubMode {
    if let Some(rem) = crate::trial_live::active_trial_remaining() {
        return HubMode::TrialRunning { remaining_secs: rem };
    }
    if INSTALLED[0].load(Relaxed) {
        return HubMode::Installed {
            stale: STALE[0].load(Relaxed),
            reshell_alive: ipc::reshell_is_alive(),
        };
    }
    HubMode::Fresh
}

fn initial_state(scale: f32) -> HubState {
    let lines = crate::trial::touch_audit_lines(
        &winrust_common::launch::program_files_dir(),
        &winrust_common::launch::program_data_dir(),
    );
    let mut s = HubState::new(current_mode(), update::current(), i18n::lang().name(), lines);
    s.dpi_scale = scale;
    s
}

unsafe fn sync_timers(h: HWND, any_spring: bool, in_trial: bool) {
    if any_spring || BUSY.load(Relaxed) {
        SetTimer(h, ANIM_TIMER, 16, None);
    } else {
        KillTimer(h, ANIM_TIMER);
    }
    if in_trial {
        SetTimer(h, TRIAL_TIMER, 1000, None);
    } else {
        KillTimer(h, TRIAL_TIMER);
    }
}

unsafe fn apply_frame_theme(h: HWND) {
    let dark = i32::from(!winrust_common::style::bar_style().light());
    let _ = DwmSetWindowAttribute(h, 20, &dark as *const i32 as *const _, 4);
}

unsafe fn paint_hub(h: HWND) {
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
        let (any_spring, in_trial) = HUB.with_borrow_mut(|slot| {
            let Some(state) = slot.as_mut() else {
                return (false, false);
            };
            let tok = Tokens::active(state.dpi_scale, 100);
            let mut cv = D2dCanvas::new(mem, bounds);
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
                render_hub(state, &mut ctx);
            }
            state.focus = focus;
            (state.springs.any_active(), matches!(state.mode, HubMode::TrialRunning { .. }))
        });
        BitBlt(wdc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);
        sync_timers(h, any_spring, in_trial);
    } else {
        if !bmp.is_null() { DeleteObject(bmp as HGDIOBJ); }
        if !mem.is_null() { DeleteDC(mem); }
    }
    EndPaint(h, &ps);
}

fn spawn_job(h: HWND, label: String, job: impl FnOnce() -> Result<String, String> + Send + 'static) {
    if BUSY.swap(true, Relaxed) {
        return;
    }
    HUB.with_borrow_mut(|slot| {
        if let Some(s) = slot.as_mut() {
            s.armed_uninstall = false;
            s.mode = HubMode::Working { label, progress_pct: 35 };
        }
    });
    let hwnd_val = h as isize;
    unsafe {
        SetTimer(h, ANIM_TIMER, 16, None);
        InvalidateRect(h, null(), 0);
    }
    thread::spawn(move || {
        let res = job();
        *MSG.lock().unwrap() = match res {
            Ok(m) => (m, true),
            Err(e) => (e, false),
        };
        refresh();
        BUSY.store(false, Relaxed);
        unsafe { PostMessageW(hwnd_val as HWND, WM_DONE, 0, 0) };
    });
}

unsafe fn dispatch_hub(h: HWND, act: HubAction) {
    if act != HubAction::UninstallArmed {
        HUB.with_borrow_mut(|slot| {
            if let Some(s) = slot.as_mut() {
                s.armed_uninstall = false;
            }
        });
    }
    match act {
        HubAction::SelectPreset(p) => {
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.selected_preset = p;
                }
            });
        }
        HubAction::Install | HubAction::KeepAndInstall => {
            let preset = HUB.with_borrow(|slot| slot.as_ref().map(|s| s.selected_preset));
            let had_trial = crate::trial_live::active_trial_remaining().is_some();
            let lbl = t!("Установка WinRust Bar...", "Installing WinRust Bar...", zh: "正在安装 WinRust Bar...").to_string();
            spawn_job(h, lbl, move || {
                if had_trial {
                    let _ = crate::trial_live::stop_trial();
                }
                if let Some(p) = preset {
                    let _ = ProfileSnapshot::for_preset(p).apply_shared();
                }
                install_plugin(0)
            });
        }
        HubAction::StartTrial => {
            let lbl = t!("Запуск 15-минутной песочницы...", "Starting 15-min sandbox trial...", zh: "正在启动 15 分钟零注册表沙盒...").to_string();
            spawn_job(h, lbl, || crate::trial_live::start_trial(crate::trial::DEFAULT_TRIAL_MINS));
        }
        HubAction::StopTrial => {
            let lbl = t!("Остановка песочницы и возврат панели...", "Stopping sandbox & restoring taskbar...", zh: "正在停止沙盒并恢复原生任务栏...").to_string();
            spawn_job(h, lbl, crate::trial_live::stop_trial);
        }
        HubAction::OpenStudio => {
            ipc::request_open_studio(StudioAnchor::Overview);
        }
        HubAction::HotUpdate => {
            let lbl = t!("Горячее обновление WinRust Bar...", "Hot-updating WinRust Bar...", zh: "正在热更新 WinRust Bar...").to_string();
            spawn_job(h, lbl, || install_plugin(0));
        }
        HubAction::PauseBar => {
            let lbl = t!("Восстановление панели задач Windows...", "Restoring Windows taskbar...", zh: "正在暂停并恢复原生任务栏...").to_string();
            spawn_job(h, lbl, || {
                init_soft();
                let exe = bar_dir().join("topbar.exe");
                let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
                let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
                if exe.is_file() {
                    let _ = run(&exe.to_string_lossy(), &["--restore"]);
                }
                winrust_common::settings::ensure_explorer_shell();
                Ok(t!("Панель приостановлена, задача Windows восстановлена.", "WinRust Bar paused and stock taskbar restored.", zh: "已暂停 WinRust Bar 并恢复原生 Windows 任务栏。").into())
            });
        }
        HubAction::ToggleKeepSettings => {
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.keep_settings = !s.keep_settings;
                }
            });
        }
        HubAction::UninstallArmed => {
            let (armed, keep) = HUB.with_borrow_mut(|slot| {
                let Some(s) = slot.as_mut() else {
                    return (false, true);
                };
                if s.armed_uninstall {
                    s.armed_uninstall = false;
                    (true, s.keep_settings)
                } else {
                    s.armed_uninstall = true;
                    (false, s.keep_settings)
                }
            });
            if armed {
                let lbl = t!("Удаление WinRust Bar...", "Uninstalling WinRust Bar...", zh: "正在卸载 WinRust Bar...").to_string();
                let mode = if keep { Settings::Keep } else { Settings::Delete };
                spawn_job(h, lbl, move || rollback(mode));
            }
        }
        HubAction::ToggleAudit => {
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.audit_expanded = !s.audit_expanded;
                }
            });
        }
        HubAction::OpenLangMenu => {
            let (rect, scale) = HUB.with_borrow(|slot| {
                slot.as_ref().map_or((RectI::default(), 1.0), |s| (s.lang_btn_rect, s.dpi_scale))
            });
            open_lang_list(h, rect, scale);
        }
        HubAction::BackToHub => {
            refresh();
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.mode = current_mode();
                }
            });
        }
        HubAction::CloseApp => {
            DestroyWindow(h);
        }
    }
    InvalidateRect(h, null(), 0);
}

pub(crate) unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xFFFF) as i16 as i32;
    let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
    match msg {
        WM_PAINT => paint_hub(h),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(h, null(), 0);
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            let s = HUB.with_borrow(|slot| slot.as_ref().map_or(1.0, |st| st.dpi_scale));
            mm.ptMinTrackSize = POINT {
                x: (760.0 * s).round() as i32,
                y: (560.0 * s).round() as i32,
            };
        }
        WM_DPICHANGED => {
            let dpi = GetDpiForWindow(h);
            let new_scale = if dpi > 0 { dpi as f32 / 96.0 } else { (wp & 0xFFFF) as f32 / 96.0 };
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.dpi_scale = new_scale.clamp(0.75, 4.0);
                }
            });
            if lp != 0 {
                let r = &*(lp as *const RECT);
                SetWindowPos(h, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            InvalidateRect(h, null(), 0);
        }
        WM_TIMER => {
            if wp == ANIM_TIMER {
                let active = HUB.with_borrow_mut(|slot| {
                    let Some(s) = slot.as_mut() else {
                        return false;
                    };
                    let now_ms = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map_or(0, |d| d.as_millis() as u64);
                    let spring_on = s.springs.tick(now_ms);
                    if let HubMode::Working { progress_pct, .. } = &mut s.mode {
                        *progress_pct = if *progress_pct >= 92 { 35 } else { *progress_pct + 2 };
                    }
                    spring_on || BUSY.load(Relaxed)
                });
                if !active {
                    KillTimer(h, ANIM_TIMER);
                }
                InvalidateRect(h, null(), 0);
            } else if wp == TRIAL_TIMER {
                let keep = HUB.with_borrow_mut(|slot| {
                    let Some(s) = slot.as_mut() else {
                        return false;
                    };
                    if let Some(rem) = crate::trial_live::active_trial_remaining() {
                        s.mode = HubMode::TrialRunning { remaining_secs: rem };
                        true
                    } else {
                        s.mode = current_mode();
                        false
                    }
                });
                if !keep {
                    KillTimer(h, TRIAL_TIMER);
                }
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSEMOVE => {
            let mut te = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut te);
            let changed = HUB.with_borrow_mut(|slot| {
                let Some(s) = slot.as_mut() else {
                    return false;
                };
                let now = s.focus.hit_test(x, y).map(|n| n.id);
                std::mem::replace(&mut s.hover_id, now) != now
            });
            if changed {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            let changed = HUB.with_borrow_mut(|slot| slot.as_mut().is_some_and(|s| s.hover_id.take().is_some()));
            if changed {
                InvalidateRect(h, null(), 0);
            }
        }
        WM_LBUTTONDOWN => {
            SetFocus(h);
            let hit = HUB.with_borrow_mut(|slot| {
                let s = slot.as_mut()?;
                s.focus.set_pointer_mode();
                let id = s.focus.hit_test(x, y)?.id;
                s.pressed_id = Some(id);
                s.actions.get(&id).copied()
            });
            if let Some(act) = hit {
                dispatch_hub(h, act);
            }
        }
        WM_LBUTTONUP => {
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.pressed_id = None;
                }
            });
            InvalidateRect(h, null(), 0);
        }
        WM_KEYDOWN => match wp as u32 {
            0x1B => { DestroyWindow(h); }
            0x09 => {
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                HUB.with_borrow_mut(|slot| {
                    if let Some(s) = slot.as_mut() {
                        s.focus.step_focus(!shift);
                    }
                });
                InvalidateRect(h, null(), 0);
            }
            0x28 | 0x27 => {
                HUB.with_borrow_mut(|slot| {
                    if let Some(s) = slot.as_mut() {
                        s.focus.step_focus(true);
                    }
                });
                InvalidateRect(h, null(), 0);
            }
            0x26 | 0x25 => {
                HUB.with_borrow_mut(|slot| {
                    if let Some(s) = slot.as_mut() {
                        s.focus.step_focus(false);
                    }
                });
                InvalidateRect(h, null(), 0);
            }
            0x20 | 0x0D => {
                let hit = HUB.with_borrow(|slot| {
                    let s = slot.as_ref()?;
                    let id = s.focus.focused_id()?;
                    s.actions.get(&id).copied()
                });
                if let Some(act) = hit {
                    dispatch_hub(h, act);
                }
            }
            _ => return DefWindowProcW(h, msg, wp, lp),
        },
        WM_DONE => {
            let (text, ok) = MSG.lock().unwrap().clone();
            let in_trial = crate::trial_live::active_trial_remaining().is_some();
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    if in_trial && ok {
                        s.mode = current_mode();
                    } else {
                        s.mode = HubMode::Done { ok, message: text };
                    }
                }
            });
            sync_timers(h, false, in_trial);
            InvalidateRect(h, null(), 0);
        }
        WM_LANG_DONE => {
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.lang_name = i18n::lang().name();
                }
            });
            InvalidateRect(h, null(), 0);
        }
        WM_DESTROY => {
            KillTimer(h, ANIM_TIMER);
            KillTimer(h, TRIAL_TIMER);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

pub(crate) unsafe fn run_hub_window() {
    let hi = GetModuleHandleW(null());
    let cls = wide("WinRustHub");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: hi,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: cls.as_ptr(),
        ..zeroed()
    };
    RegisterClassW(&wc);

    let dc = GetDC(null_mut());
    let dpi_scale = (GetDeviceCaps(dc, LOGPIXELSX as i32) as f32 / 96.0).clamp(0.75, 4.0);
    ReleaseDC(null_mut(), dc);

    let style = WS_OVERLAPPEDWINDOW;
    let mut r = RECT {
        left: 0,
        top: 0,
        right: (HUB_W as f32 * dpi_scale).round() as i32,
        bottom: (HUB_H as f32 * dpi_scale).round() as i32,
    };
    AdjustWindowRect(&mut r, style, 0);

    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        wide("WinRust Bar 1.0").as_ptr(),
        style | WS_VISIBLE,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        r.right - r.left,
        r.bottom - r.top,
        null_mut(),
        null_mut(),
        hi,
        null(),
    );
    if hwnd.is_null() {
        return;
    }

    let state = initial_state(dpi_scale);
    let in_trial = matches!(state.mode, HubMode::TrialRunning { .. });
    HUB.with_borrow_mut(|slot| *slot = Some(state));

    winrust_common::icons::apply(hwnd, 1);
    apply_frame_theme(hwnd);
    if in_trial {
        SetTimer(hwnd, TRIAL_TIMER, 1000, None);
    }

    let mut m: MSG = zeroed();
    while winrust_common::msg::next(&mut m) {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
}
