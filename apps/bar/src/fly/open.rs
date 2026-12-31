//! topbar flyouts: panel window creation and initial state setup.

use super::*;

pub(super) fn open_panel(k: Kind, catalog: Option<std::thread::JoinHandle<()>>) {
    show_panel(k, catalog, true, null_mut());
}

pub(super) fn open_panel_replacing(k: Kind, old: HWND) {
    show_panel(k, None, true, old);
}

struct ReplaceGuard(HWND);
impl Drop for ReplaceGuard {
    fn drop(&mut self) {
        let h = self.0;
        if !h.is_null() {
            if REPLACING.get() == h { REPLACING.set(null_mut()); }
            unsafe {
                if IsWindow(h) != 0 { DestroyWindow(h); }
            }
        }
    }
}

pub(crate) fn preview_start_settings() {
    if crate::BAR.load(Relaxed) == 0 { return; }
    close_now();
    show_panel(Kind::Start, None, false, null_mut());
    let hwnd = FH.get();
    if !hwnd.is_null() {
        unsafe { SetTimer(hwnd, START_PREVIEW_TIMER, 2400, None); }
    }
}

pub(super) const START_PREVIEW_TIMER: usize = 0x538;

fn show_panel(k: Kind, catalog: Option<std::thread::JoinHandle<()>>, activate: bool, old: HWND) {
    let _old = ReplaceGuard(old);
    // The panel counts as open only while its window is alive: Alt+F4 (or anything else destroying the window behind our
    // back) leaves the state saying "open", and then every Win press would only "close" a dead window and never open a new
    // one — the button looks dead until the bar restarts.
    if FLY.get() == Some(k) && unsafe { IsWindow(FH.get()) } != 0 {
        return close();
    }
    // Close any previous flyout immediately when another replaces it so two panels never overlap.
    close_now();
    DEACT.set((None, 0));
    unsafe {
        HV.with_borrow_mut(|m| m.retain(|k, _| *k < 1_000_000)); // flyout keys are >= 1_000_000: no stale glow from the last panel
        CTX.set(None);
        reset_start_wheel();
        PASS.set(None);
        NOTE.set(String::new());
        CONFIRM.set(-1);
        OVER.set(None);
        if k == Kind::Cal {
            let t = display_now();
            CAL.set((t.wYear as i32, t.wMonth as i32));
            cal_wheel::glide::rest(); // and the weeks stand: they glide only when the month is turned
        }
        SELDAY.set((0, 0, 0)); // each opening starts on today
        match k {
            Kind::Wifi => {
                // Until the first reply, do not offer an adapter/network from a previous opening.
                NETS.set(Vec::new());
                NO_ACCESS.set(false);
                NET_READY.set(false);
                // drop any stale radio refusal from before this panel opened
                crate::quick::take_radio_denied();
                crate::quick::refresh_radios();
            }
            Kind::Bt => {
                crate::quick::refresh_radios();
                BT_DEVS.set(Vec::new());
                BT_READY.set(false);
                BT_BUSY.set(None);
                BT_ON.set(crate::quick::bluetooth());
                if let Ok(mut n) = BT_NOTE.lock() {
                    *n = None;
                }
            }
            Kind::Quick => {
                read_volume();
                // a refusal that came back after the last panel closed is old news: do not open Settings for it now
                crate::quick::take_radio_denied();
                crate::quick::refresh();
            }
            Kind::Cal => {
                reset_notes();
                cal_cd_input::reset_on_open();
            }
            Kind::Notes => {
                notes_panel::reset_on_open();
            }
            Kind::Start => {
                start_bento::reset_on_open();
                cal_todo_input::reset_on_open();
                crate::todo::load_once();
                if crate::start_prefs::current().show_weather { crate::weather::trigger_refresh_if_stale(); }
                if crate::start_prefs::current().show_media {
                    crate::quick::refresh_media();
                }
                close_pin_group(null_mut(), false);
                cancel_pin_drag(false);
                let empty = lock_apps().is_empty();
                let stale = now_ms().saturating_sub(LAST_APPS_LOAD.load(Relaxed)) >= 60_000;
                if catalog.is_none() && (empty || stale) {
                    // refresh at most once a minute, never blocking Start open and not while it slides in
                    crate::shared::spawn(move || {
                        if !empty {
                            std::thread::sleep(std::time::Duration::from_millis(400));
                        }
                        load_apps();
                    });
                }
            }
            _ => {}
        }
        let (sys_bx, sys_bw) = crate::bar_x_w();
        // screen y of the Start button on a side bar, at the bar's own scale
        let sys_start_y = if vert() && k == Kind::Start { crate::barmon::top() + crate::bar_layout(crate::BAR.load(Relaxed) as HWND).btn_pos(0) }
            else if vert() && k == Kind::Notes {
                let bar_hw = crate::BAR.load(Relaxed) as HWND;
                let fallback_y = crate::barmon::top() + crate::barmon::height() / 2;
                if bar_hw.is_null() { fallback_y } else {
                    crate::bar_layout(bar_hw).notes.map_or(fallback_y, |(a, b)| crate::barmon::top() + (a + b) / 2)
                }
            } else { 0 };
        let sys_notes_x = if !vert() && k == Kind::Notes {
            let bar_hw = crate::BAR.load(Relaxed) as HWND;
            let fallback_x = sys_bx + sys_bw / 2;
            Some(if bar_hw.is_null() { fallback_x } else {
                crate::bar_layout(bar_hw).notes.map_or(fallback_x, |(a, b)| sys_bx + (a + b) / 2)
            })
        } else { None };
        let class = wide("NativeBar_fly");
        // with Windows' animation effects off the flyout is there opaque at its place at once
        let animate = nativebar_common::motion::enabled();
        // Compute geometry and create the flyout in PER_MONITOR_AWARE_V2 at the main bar monitor's live DPI:
        // topbar is system-DPI-aware, so after a live display-scale change barmon::rect() is virtualized while
        // the flyout window itself runs in physical pixels at the new DPI.
        let hw = at_main_bar(|mon, sys_mon| {
            let [ml, mt, mr, mb] = mon;
            let (sw, sh) = (mr - ml, mb - mt);
            let bh = bar_h();
            let bar_top_y = if at_top() { mt } else { mb - bh - dock_gap() };
            let room = if vert() { sh - sc(16) } else if at_top() { sh - bh - sc(16) } else { bar_top_y - mt - sc(16) };
            BAR_ROOM.set(room.max(1));
            if k == Kind::Start { start_bento::set_width(sw - sc(16) - if vert() { bh } else { 0 }); }
            let (w, h) = size(k);
            let (w, h) = (sc(w), sc(h));
            let x = if vert() {
                if i18n::style::side() == i18n::style::Side::Left { ml + bh + sc(8) } else { mr - bh - sc(8) - w }
            } else {
                let bx = map_coord(sys_bx, sys_mon[0], sys_mon[2], ml, mr);
                let br = map_coord(sys_bx + sys_bw, sys_mon[0], sys_mon[2], ml, mr);
                let bw = (br - bx).max(1);
                let menu_x = map_coord(sys_notes_x.unwrap_or(MENU_X.get()), sys_mon[0], sys_mon[2], ml, mr) - w / 2;
                ml + flyout_x(k, w, sw, bx - ml, bw, opens_at_left(k), menu_x - ml, sc(8))
            };
            // min/max, not clamp: a page taller than the screen (the bar page at 150 %) made clamp panic and the menu never
            // showed on a side bar (#271)
            let fy = if vert() && k == Kind::Menu {
                let menu_y = map_coord(MENU_X.get(), sys_mon[1], sys_mon[3], mt, mb);
                (menu_y - h / 2).min(mb - h - sc(8)).max(mt + sc(8))
            } else if vert() && matches!(k, Kind::Start | Kind::Notes) {
                side_start_y(map_coord(sys_start_y, sys_mon[1], sys_mon[3], mt, mb), h, mt, mb, sc(8)) // beside its button (#1641)
            } else if vert() {
                (mb - sc(8) - h).max(mt + sc(8))
            } else if at_top() {
                mt + bh + sc(8)
            } else {
                (bar_top_y - sc(8) - h).max(mt + sc(8))
            };
            let hw = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, x, if animate { fy + sc(14) } else { fy }, w, h, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            if hw.is_null() { return null_mut(); }
            // The calendar uses UpdateLayeredWindow, which cannot follow SetLayeredWindowAttributes.
            if k != Kind::Cal {
                SetLayeredWindowAttributes(hw, 0, if animate { 0 } else { flyout_target_alpha(Some(k)) }, LWA_ALPHA);
            }
            if k == Kind::Start {
                // accept file drops (an app dragged onto the panel is added to Start); the bar may be elevated, so lift UIPI for them
                DragAcceptFiles(hw, 1);
                for m in [WM_DROPFILES, 0x49 /* WM_COPYGLOBALDATA */, WM_COPYDATA] {
                    ChangeWindowMessageFilterEx(hw, m, MSGFLT_ALLOW, null_mut());
                }
                START_HW.store(hw as isize, Release);
                prefetch_pins();
                enqueue_missing_icons();
            }
            FIN.set((x, fy));
            FIN_TOP.set(at_top());
            T0.set(now_ms());
            ICON_WAIT.set(false);
            apply_flyout_corners(hw, k, w, h, 1);
            FH.set(hw);
            FLY.set(Some(k));
            FLY_HW.store(hw as isize, Release);
            if k == Kind::Cal { begin_calendar(hw); }
            if k == Kind::Start {
                start_changed();
            }
            begin_state_reads(hw, k);
            hw
        });
        if hw.is_null() { return; }
        ShowWindow(hw, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
        if FH.get() != hw || IsWindow(hw) == 0 { return; }
        if k == Kind::Cal { hover_calendar(hw); }
        // Standalone Start also uses the loader's WM_APP_APPS completion notification.
        drop(catalog);
        if matches!(k, Kind::Start | Kind::Cal | Kind::Notes) {
            // The fade changes only opacity and position. Draw the panel before it begins.
            RedrawWindow(hw, null(), null_mut(), RDW_INVALIDATE | RDW_UPDATENOW);
            if FH.get() != hw || IsWindow(hw) == 0 { return; }
        }
        if activate {
            force_fg(hw);
        }
        drop(_old);
        if FH.get() != hw || IsWindow(hw) == 0 { return; }
        if activate && GetForegroundWindow() != hw {
            unfocused_watch();
        }
        if matches!(k, Kind::Quick | Kind::Wifi | Kind::Bt | Kind::Cal | Kind::Start) {
            SetTimer(hw, 1, 1000, None);
        }
        if animate {
            nativebar_common::frames::next(hw, 3);
        }
    }
}
