//! Win32 window host for the WinRust 1.0 Installer Hub (`winrust-ui` + double-buffered Direct2D).
//!
//! The commit worker is owned until completion. Frame ticks run only for active springs.

use super::*;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use winrust_common::ipc;
use winrust_ui::{D2dCanvas, RectI, Tokens, widgets::UiCtx};

const ANIM_TIMER: usize = 1;
const TRIAL_TIMER: usize = 2;
const JOB_TIMER: usize = 3;

thread_local! {
    static HUB: std::cell::RefCell<Option<HubState>> = const { std::cell::RefCell::new(None) };
    static JOB: std::cell::RefCell<Option<thread::JoinHandle<HubMode>>> = const { std::cell::RefCell::new(None) };
    static CLOCK: std::cell::RefCell<Option<TrialClock>> = const { std::cell::RefCell::new(None) };
}

struct TrialClock {
    deadline: u64,
    check_at: u64,
    probe: Option<thread::JoinHandle<Option<(u64, bool)>>>,
}

fn wall_second() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

enum TrialTick { End, Refresh, Display(u64) }

impl TrialClock {
    fn tick(&mut self, snapshot: crate::trial::TrialSnapshot) -> TrialTick {
        let now = wall_second();
        if self.probe.as_ref().is_some_and(thread::JoinHandle::is_finished) {
            match self.probe.take().unwrap().join() {
                Ok(Some((deadline, false))) => self.deadline = deadline,
                Ok(None) => return TrialTick::End,
                _ => return TrialTick::Refresh,
            }
        }
        let left = crate::trial::display_remaining(self.deadline, now);
        if left == 0 { return TrialTick::End; }
        if self.probe.is_none() && (now >= self.check_at || self.check_at > now.saturating_add(5)) {
            self.check_at = now.saturating_add(5);
            self.probe = thread::Builder::new().spawn(move || {
                let remaining = crate::trial_live::active_trial_remaining().filter(|&r| r > 0)?;
                Some((wall_second().saturating_add(remaining), snapshot.failure_changed(&ipc::sandbox_profile_dir())))
            }).ok();
        }
        TrialTick::Display(left)
    }
}

unsafe fn tick_trial(h: HWND) {
    let Some(snapshot) = HUB.with_borrow(|slot| match slot.as_ref()?.mode {
        HubMode::TrialRunning { remaining_secs: 1.., snapshot } => Some(snapshot),
        _ => None,
    }) else { return };
    let tick = CLOCK.with_borrow_mut(|clock| clock.as_mut().map(|c| c.tick(snapshot)));
    match tick {
        Some(TrialTick::Display(left)) => HUB.with_borrow_mut(|slot| {
            let Some(s) = slot.as_mut() else { return };
            let HubMode::TrialRunning { remaining_secs, .. } = &mut s.mode else { return };
            if *remaining_secs == left { return; }
            *remaining_secs = left;
            for r in s.countdown_rects {
                let rect = RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom };
                if !r.is_empty() { InvalidateRect(h, &rect, 0); }
            }
        }),
        Some(TrialTick::End) => {
            let label = t!("Проверка панели Windows…", "Checking Windows taskbar recovery…", zh: "正在检查 Windows 任务栏恢复状态…").to_string();
            spawn_mode_job(h, label, || return_to_hub(crate::trial_live::verify_trial_end()));
        }
        Some(TrialTick::Refresh) => check_installation(h),
        None => {}
    }
}

fn current_mode() -> HubMode {
    if crate::install::recovery_pending() { return HubMode::RecoveryRequired; }
    if INSTALLED[0].load(Relaxed) {
        return HubMode::Installed {
            stale: STALE[0].load(Relaxed),
            runtime: crate::install::installed_runtime(),
        };
    }
    if let Some(rem) = crate::trial_live::active_trial_remaining() {
        return match crate::trial_live::snapshot(rem > 0) {
            Ok(snapshot) => HubMode::TrialRunning { remaining_secs: rem, snapshot },
            Err(message) => HubMode::Done { ok: false, message },
        };
    }
    HubMode::Fresh
}

fn initial_state(scale: f32) -> HubState {
    let lines = crate::trial::touch_audit_lines(
        &winrust_common::launch::program_files_dir(),
        &winrust_common::launch::program_data_dir(),
    );
    let mut s = HubState::new(HubMode::Working { label: check_label(), close_when_done: false }, update::current(), i18n::lang().name(), lines);
    s.dpi_scale = scale;
    s
}

unsafe fn sync_animation(h: HWND, any_spring: bool) {
    if any_spring {
        SetTimer(h, ANIM_TIMER, 16, None);
    } else {
        KillTimer(h, ANIM_TIMER);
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
    let dirty = RectI::new(ps.rcPaint.left, ps.rcPaint.top, ps.rcPaint.right, ps.rcPaint.bottom);

    let mem = CreateCompatibleDC(wdc);
    let bmp = CreateCompatibleBitmap(wdc, cw, ch);
    if !mem.is_null() && !bmp.is_null() {
        let old = SelectObject(mem, bmp as HGDIOBJ);
        let bounds = RectI::from_xywh(0, 0, cw, ch);
        let any_spring = HUB.with_borrow_mut(|slot| {
            let Some(state) = slot.as_mut() else {
                return false;
            };
            let tok = Tokens::active(state.dpi_scale, 100);
            let mut cv = D2dCanvas::new(mem, bounds);
            let mut focus = std::mem::take(&mut state.focus);
            focus.begin_frame();
            cv.with_clip(dirty, |cv| {
                let mut ctx = UiCtx {
                    cv,
                    tok: &tok,
                    focus: &mut focus,
                    hover_id: state.hover_id,
                    pressed_id: state.pressed_id,
                };
                render_hub(state, &mut ctx);
            });
            state.focus = focus;
            state.springs.any_active()
        });
        BitBlt(wdc, dirty.left, dirty.top, dirty.w(), dirty.h(), mem, dirty.left, dirty.top, SRCCOPY);
        SelectObject(mem, old);
        DeleteObject(bmp as HGDIOBJ);
        DeleteDC(mem);
        sync_animation(h, any_spring);
    } else {
        if !bmp.is_null() { DeleteObject(bmp as HGDIOBJ); }
        if !mem.is_null() { DeleteDC(mem); }
    }
    EndPaint(h, &ps);
}

fn spawn_job(h: HWND, label: String, job: impl FnOnce() -> Result<String, String> + Send + 'static) {
    spawn_mode_job(h, label, move || {
        let res = job();
        refresh();
        match res {
            Ok(_) if !INSTALLED[0].load(Relaxed) && crate::trial_live::active_trial_remaining().is_some_and(|n| n > 0) => current_mode(),
            Ok(message) => HubMode::Done { ok: true, message },
            Err(message) => HubMode::Done { ok: false, message },
        }
    });
}

fn check_label() -> String {
    t!("Проверка установленных файлов…", "Checking installed files…", zh: "正在检查已安装文件…").into()
}

fn check_installation(h: HWND) {
    spawn_mode_job(h, check_label(), || {
        refresh();
        reset_selection();
        current_mode()
    });
}

fn return_to_hub(result: Result<(), String>) -> HubMode {
    refresh();
    match result {
        Ok(()) => current_mode(),
        Err(message) => HubMode::Done { ok: false, message },
    }
}

fn phase_label() -> Option<&'static str> {
    Some(match install_phase() {
        InstallPhase::Idle => return None,
        InstallPhase::Checkpoint => t!("Создание точки восстановления…", "Creating a restore point…", zh: "正在创建还原点…"),
        InstallPhase::Preparing => t!("Подготовка файлов…", "Preparing files…", zh: "正在准备安装文件…"),
        InstallPhase::Replacing => t!("Замена файлов…", "Replacing files…", zh: "正在替换程序文件…"),
        InstallPhase::Registering => t!("Настройка автозапуска…", "Registering logon tasks…", zh: "正在配置登录任务…"),
        InstallPhase::Verifying => t!("Запуск и проверка…", "Starting and verifying WinRust…", zh: "正在启动并验证 WinRust…"),
        InstallPhase::Restoring => t!("Восстановление предыдущего состояния…", "Restoring the previous installation…", zh: "正在恢复原安装状态…"),
    })
}

fn spawn_mode_job(h: HWND, label: String, job: impl FnOnce() -> HubMode + Send + 'static) {
    if JOB.with_borrow(Option::is_some) {
        return;
    }
    HUB.with_borrow_mut(|slot| {
        if let Some(s) = slot.as_mut() {
            s.armed = None;
            s.actions.clear();
            s.mode = HubMode::Working { label, close_when_done: false };
        }
    });
    let hwnd_val = h as isize;
    CLOCK.with_borrow_mut(|clock| *clock = None);
    unsafe {
        KillTimer(h, TRIAL_TIMER);
        SetTimer(h, JOB_TIMER, 250, None);
        InvalidateRect(h, null(), 0);
    }
    let handle = thread::Builder::new().spawn(move || {
        let mode = job();
        unsafe { PostMessageW(hwnd_val as HWND, WM_DONE, 0, 0) };
        mode
    });
    match handle {
        Ok(worker) => JOB.with_borrow_mut(|slot| *slot = Some(worker)),
        Err(e) => unsafe { finish_job(h, HubMode::Done { ok: false, message: e.to_string() }) },
    }
}

unsafe fn finish_job(h: HWND, mode: HubMode) {
    KillTimer(h, JOB_TIMER);
    // Arming this on every paint used to postpone expiry during mouse movements.
    if let HubMode::TrialRunning { remaining_secs: left @ 1.., .. } = mode {
        let now = wall_second();
        CLOCK.with_borrow_mut(|clock| *clock = Some(TrialClock {
            deadline: now.saturating_add(left), check_at: now.saturating_add(5), probe: None,
        }));
        SetTimer(h, TRIAL_TIMER, 1000, None);
    }
    if HUB.with_borrow_mut(|slot| slot.as_mut().is_some_and(|s| s.finish_job(mode))) {
        DestroyWindow(h);
    } else {
        InvalidateRect(h, null(), 0);
    }
}

unsafe fn request_close(h: HWND) {
    if HUB.with_borrow_mut(|slot| slot.as_mut().is_none_or(HubState::request_close)) {
        DestroyWindow(h);
    } else {
        InvalidateRect(h, null(), 0);
    }
}

unsafe fn cancel_confirmation(h: HWND) {
    if HUB.with_borrow_mut(|slot| slot.as_mut().is_some_and(|s| s.armed.take().is_some())) {
        InvalidateRect(h, null(), 0);
    }
}

unsafe fn dispatch_hub(h: HWND, act: HubAction) {
    if matches!(act, HubAction::UninstallArmed | HubAction::StopTrial | HubAction::AcceptSaved) {
        if !HUB.with_borrow_mut(|slot| slot.as_mut().is_some_and(|s| s.confirm(act))) {
            InvalidateRect(h, null(), 0);
            return;
        }
    } else {
        cancel_confirmation(h);
    }
    let trial = || HUB.with_borrow(|slot| match slot.as_ref()?.mode {
        HubMode::TrialRunning { snapshot, .. } => Some(snapshot),
        _ => None,
    });
    match act {
        HubAction::SelectPreset(p) => {
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.selected_preset = p;
                }
            });
        }
        HubAction::Install | HubAction::KeepAndInstall => {
            let Some(preset) = HUB.with_borrow(|slot| slot.as_ref().map(|s| s.selected_preset)) else { return };
            let lbl = t!("Установка WinRust Bar...", "Installing WinRust Bar...", zh: "正在安装 WinRust Bar...").to_string();
            if act == HubAction::KeepAndInstall {
                let Some(seen) = trial() else { return };
                spawn_job(h, lbl, move || crate::trial_live::promote_trial(seen));
            } else {
                spawn_job(h, lbl, move || crate::trial_live::install_fresh(preset));
            }
        }
        HubAction::StartTrial => {
            let lbl = t!("Запуск 15-минутной песочницы...", "Starting 15-min sandbox trial...", zh: "正在启动 15 分钟零注册表沙盒...").to_string();
            let Some(preset) = HUB.with_borrow(|slot| slot.as_ref().map(|s| s.selected_preset)) else { return };
            spawn_job(h, lbl, move || crate::trial_live::start_with_preset(crate::trial::DEFAULT_TRIAL_MINS, preset));
        }
        HubAction::StopTrial => {
            let Some(seen) = trial() else { return };
            let lbl = t!("Остановка песочницы и возврат панели...", "Stopping sandbox & restoring taskbar...", zh: "正在停止沙盒并恢复原生任务栏...").to_string();
            spawn_job(h, lbl, move || crate::trial_live::discard_trial(Some(seen)));
        }
        HubAction::ResumeTrial => {
            let Some(seen) = trial() else { return };
            let lbl = t!("Открытие Studio…", "Opening trial in Studio…", zh: "正在用原试用配置打开 Studio…").to_string();
            spawn_job(h, lbl, move || crate::trial_live::reopen_studio(Some(seen)));
        }
        HubAction::AcceptSaved => {
            let Some(seen) = trial() else { return };
            let lbl = t!("Проверка настроек…", "Checking saved settings…", zh: "正在检查已保存的设置…").to_string();
            spawn_mode_job(h, lbl, move || return_to_hub(crate::trial_live::accept_saved(seen)));
        }
        HubAction::RecoverInstall => {
            let lbl = t!("Восстановление…", "Recovering setup…", zh: "正在恢复上次操作…").to_string();
            spawn_mode_job(h, lbl, || return_to_hub(crate::install::recover_install().map(|_| ())));
        }
        HubAction::OpenStudio => {
            let lbl = t!("Открытие Studio…", "Opening Studio…", zh: "正在打开 Studio…").to_string();
            spawn_mode_job(h, lbl, || return_to_hub(crate::install::open_installed_studio()));
        }
        HubAction::ResumeBar => {
            let lbl = t!("Запуск WinRust Bar…", "Resuming WinRust Bar…", zh: "正在恢复 WinRust Bar…").to_string();
            spawn_mode_job(h, lbl, || return_to_hub(crate::install::resume_bar()));
        }
        HubAction::HotUpdate => {
            let stale = STALE[0].load(Relaxed);
            let lbl = t!("Горячее обновление WinRust Bar...", "Hot-updating WinRust Bar...", zh: "正在热更新 WinRust Bar...").to_string();
            spawn_job(h, lbl, move || crate::install::update_plugin(0, Some(stale)));
        }
        HubAction::PauseBar => {
            let lbl = t!("Восстановление панели задач Windows...", "Restoring Windows taskbar...", zh: "正在暂停并恢复原生任务栏...").to_string();
            spawn_job(h, lbl, || {
                crate::pause_bar()?;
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
            let Some(keep) = HUB.with_borrow(|slot| slot.as_ref().map(|s| s.keep_settings)) else { return };
            let lbl = t!("Удаление WinRust Bar...", "Uninstalling WinRust Bar...", zh: "正在卸载 WinRust Bar...").to_string();
            let mode = if keep { Settings::Keep } else { Settings::Delete };
            spawn_job(h, lbl, move || rollback(mode));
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
        HubAction::BackToHub => check_installation(h),
        HubAction::CloseApp => {
            request_close(h);
            return;
        }
    }
    InvalidateRect(h, null(), 0);
}

pub(crate) unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xFFFF) as i16 as i32;
    let y = ((lp >> 16) & 0xFFFF) as i16 as i32;
    match msg {
        WM_CLOSE => request_close(h),
        WM_KILLFOCUS => cancel_confirmation(h),
        WM_PAINT => paint_hub(h),
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(h, null(), 0);
        }
        WM_GETMINMAXINFO => {
            let mm = &mut *(lp as *mut MINMAXINFO);
            let dpi = GetDpiForWindow(h).max(96);
            let r = outer_rect(MIN_W, MIN_H, dpi);
            mm.ptMinTrackSize = POINT { x: r.right - r.left, y: r.bottom - r.top };
        }
        WM_DPICHANGED => {
            let dpi = (wp & 0xFFFF) as u32;
            let new_scale = if dpi > 0 { dpi } else { GetDpiForWindow(h) } as f32 / 96.0;
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    let scale = new_scale.clamp(0.75, 4.0);
                    s.scroll.rescale(s.dpi_scale, scale);
                    s.dpi_scale = scale;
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
                    s.springs.tick(now_ms)
                });
                if !active {
                    KillTimer(h, ANIM_TIMER);
                }
                InvalidateRect(h, null(), 0);
            } else if wp == JOB_TIMER {
                if JOB.with_borrow(|slot| slot.as_ref().is_some_and(thread::JoinHandle::is_finished)) {
                    PostMessageW(h, WM_DONE, 0, 0);
                } else if let Some(phase) = phase_label() {
                    let changed = HUB.with_borrow_mut(|slot| slot.as_mut().is_some_and(|s| s.set_phase(phase)));
                    if changed { InvalidateRect(h, null(), 0); }
                }
            } else if wp == TRIAL_TIMER {
                tick_trial(h);
            }
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as i16 as i32;
            let moved = HUB.with_borrow_mut(|slot| slot.as_mut().is_some_and(|s| {
                let prev = s.scroll.offset;
                s.scroll.scroll_by((-delta as f32 * s.dpi_scale / 2.0).round() as i32);
                s.scroll.offset != prev
            }));
            if moved { InvalidateRect(h, null(), 0); }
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
            } else {
                cancel_confirmation(h);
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
            0x1B => request_close(h),
            0x09 => {
                cancel_confirmation(h);
                let shift = GetKeyState(VK_SHIFT as i32) < 0;
                HUB.with_borrow_mut(|slot| {
                    if let Some(s) = slot.as_mut() {
                        s.focus.step_and_reveal(!shift, &mut s.scroll);
                    }
                });
                InvalidateRect(h, null(), 0);
            }
            0x28 | 0x27 => {
                cancel_confirmation(h);
                HUB.with_borrow_mut(|slot| {
                    if let Some(s) = slot.as_mut() {
                        s.focus.step_and_reveal(true, &mut s.scroll);
                    }
                });
                InvalidateRect(h, null(), 0);
            }
            0x26 | 0x25 => {
                cancel_confirmation(h);
                HUB.with_borrow_mut(|slot| {
                    if let Some(s) = slot.as_mut() {
                        s.focus.step_and_reveal(false, &mut s.scroll);
                    }
                });
                InvalidateRect(h, null(), 0);
            }
            0x20 | 0x0D if winrust_ui::focus::first_key_press(lp) => {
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
            if let Some(worker) = JOB.with_borrow_mut(Option::take) {
                let result = worker.join().unwrap_or_else(|_| HubMode::Done {
                    ok: false,
                    message: t!("Задача прервана.", "The operation stopped unexpectedly.", zh: "操作意外中断。").into(),
                });
                finish_job(h, result);
            }
        }
        WM_LANG_DONE => {
            HUB.with_borrow_mut(|slot| {
                if let Some(s) = slot.as_mut() {
                    s.lang_name = i18n::lang().name();
                }
            });
            InvalidateRect(h, null(), 0);
            if wp == 0 {
                let message = t!("Не удалось сохранить язык. Завершите установку или восстановление и повторите попытку.",
                    "Could not save the language. Finish any pending setup or recovery and try again.",
                    zh: "无法保存语言设置。请先完成正在进行的安装或恢复，再重试。");
                MessageBoxW(h, wide(message).as_ptr(), wide("WinRust").as_ptr(), MB_OK | MB_ICONWARNING);
            }
        }
        WM_DESTROY => {
            KillTimer(h, ANIM_TIMER);
            KillTimer(h, TRIAL_TIMER);
            KillTimer(h, JOB_TIMER);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}

unsafe fn outer_rect(w: i32, h: i32, dpi: u32) -> RECT {
    let mut r = RECT { left: 0, top: 0, right: w * dpi as i32 / 96, bottom: h * dpi as i32 / 96 };
    AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, 0, 0, dpi);
    r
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
    let r = outer_rect(HUB_W, HUB_H, (dpi_scale * 96.0).round() as u32);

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
    HUB.with_borrow_mut(|slot| *slot = Some(state));

    winrust_common::icons::apply(hwnd, 1);
    apply_frame_theme(hwnd);
    InvalidateRect(hwnd, null(), 0);
    UpdateWindow(hwnd);
    check_installation(hwnd);

    let mut m: MSG = zeroed();
    while winrust_common::msg::next(&mut m) {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    // Even an external WM_QUIT or a failed GetMessage cannot interrupt a commit.
    if let Some(worker) = JOB.with_borrow_mut(Option::take) {
        let _ = worker.join();
    }
}
