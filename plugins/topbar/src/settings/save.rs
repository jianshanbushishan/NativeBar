//! One background writer for Studio and taskbar menus. The bar owns the
//! completion timer so a save also works when no Studio window exists.
use super::*;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use shortcuts::Shortcut;

pub(crate) const TIMER: usize = 0x53A;
pub(crate) const READY: u32 = WM_APP + 163;

#[derive(Clone)]
pub(super) enum Request {
    Draft(Box<draft::Draft>),
    Language(i18n::Lang),
    Bind(ScAction, Shortcut, Shortcut),
    Reset(usize),
    Resolve(ScAction, Shortcut),
    Edit(ConfigPatch),
    Undo(ConfigPatch),
}

impl Request {
    fn commit(&self) -> Result<Applied, String> {
        match self {
            Self::Draft(draft) => draft.patch().commit(),
            Self::Language(lang) => ConfigPatch::default().language(*lang).commit(),
            Self::Bind(a, next, _) | Self::Resolve(a, next) => ConfigPatch::default().shortcut(*a, *next).commit(),
            Self::Reset(tab) => reset::patch(*tab).commit(),
            Self::Edit(p) | Self::Undo(p) => p.commit(),
        }.map_err(|e| e.to_string())
    }
}

type Outcome = Result<(Request, Applied), String>;

pub(super) struct Pending {
    job: Request,
    next: Option<Box<draft::Draft>>,
    result: Option<Receiver<Outcome>>,
    // While a released slider still owns the live desktop alpha, retain the
    // last committed raw value (including 0, the default) for rollback.
    desktop_baseline: Option<u32>,
    close: bool,
    stop_trial: bool,
}

impl Pending {
    fn new(job: Request) -> Self {
        Self { job, next: None, result: None, desktop_baseline: None, close: false, stop_trial: false }
    }

    fn promote(&mut self) -> bool {
        let Some(next) = self.next.take() else { return false };
        self.job = Request::Draft(next);
        self.result = None;
        true
    }

    fn editable(&self) -> bool {
        self.result.is_some() && matches!(self.job, Request::Draft(_)) && !self.close && !self.stop_trial
    }
}

impl StudioState {
    pub(super) fn can_edit(&self) -> bool {
        !crate::bar_proc::stopping() && self.pending_save.as_ref().is_none_or(Pending::editable)
    }

    pub(super) fn failed_save(&self) -> bool {
        self.pending_save.as_ref().is_some_and(|p| p.result.is_none())
    }

    pub(super) fn keep_desktop_preview(&mut self, baseline: u32) -> bool {
        let Some(p) = self.pending_save.as_mut().filter(|p| p.result.is_some()) else { return false };
        p.desktop_baseline.get_or_insert(baseline);
        true
    }

    fn rollback_desktop_preview(&mut self) -> Option<u32> {
        let committed = self.pending_save.as_mut()?.desktop_baseline.take()?;
        if let Some((Opt::DesktopNotesOpacity, baseline)) = &mut self.flyout_preview {
            *baseline = committed;
        }
        Some(committed)
    }

    /// Once undo has been recorded, only publish the newest visible opacity.
    /// A newer queued release takes precedence over the completed write, and
    /// a drag still under the pointer takes precedence over either of them.
    fn project_opacity(&mut self, applied: &mut Applied) {
        if let Some(p) = &mut self.pending_save && let Some(committed) = p.desktop_baseline {
            let queued = p.next.as_ref().and_then(|d| d.desktop_opacity());
            let mut baseline = committed;
            if let Some((_, value)) = applied.options.iter_mut().find(|(o, _)| *o == Opt::DesktopNotesOpacity) {
                baseline = *value;
                if let Some(next) = queued { *value = next; }
            } else if let Some(next) = queued {
                // The transaction omits unchanged options. A keyboard step
                // may have superseded the released preview in the meantime.
                applied.options.push((Opt::DesktopNotesOpacity, next));
            }
            p.desktop_baseline = queued.map(|_| baseline);
        }
        if let Some((o, baseline)) = &mut self.flyout_preview
            && let Some((_, value)) = applied.options.iter_mut().find(|(key, _)| key == o) {
            *baseline = *value;
            if let Some((_, pct)) = self.drag_slider { *value = crate::encode_flyout_opacity(pct); }
        }
    }

    pub(super) fn project_draft(&mut self) {
        if let (Some(p), Some(v)) = (&self.pending_save, &mut self.model) {
            if let Request::Draft(d) = &p.job { d.show(v); }
            if let Some(d) = &p.next { d.show(v); }
        }
    }

    fn queue(&mut self, action: &StudioAction) -> bool {
        let mut update = |draft: &mut draft::Draft| {
            if let Some(v) = &mut self.model {
                if !draft.update(v, action) { return false; }
                draft.show(v);
            } else if let StudioAction::SetOpt(o, value) = *action {
                // Absolute menu edits need no Studio window or view-model capture.
                draft.opt(o, value);
            } else {
                return false;
            }
            true
        };
        if let Some(p) = &mut self.pending_save {
            let releasing = matches!(action, StudioAction::SetOpacity(..)) && matches!(p.job, Request::Draft(_));
            if !p.editable() && !releasing { return false; }
            if let Some(next) = p.next.as_mut() {
                if !update(next) { return false; }
            } else {
                let mut next = Box::<draft::Draft>::default();
                if !update(&mut next) { return false; }
                p.next = Some(next);
            }
        } else {
            let mut first = Box::<draft::Draft>::default();
            if !update(&mut first) { return false; }
            self.pending_save = Some(Pending::new(Request::Draft(first)));
        }
        self.recording_action = None;
        true
    }

    pub(super) fn busy_message(&mut self) {
        if self.failed_save() { return; }
        self.set_status(t!("Дождитесь сохранения", "Wait for saving to finish", zh: "请等待保存完成后再操作"), false);
    }
}

/// The clock menu shares the writer even if Studio has never been opened.
pub(super) unsafe fn toggle_seconds(studio: &RefCell<StudioState>) {
    let mut state = studio.borrow_mut();
    let current = clock_format::current();
    if let Some(p) = &mut state.pending_save {
        let Request::Draft(first) = &p.job else { return };
        let next = p.next.get_or_insert_with(Default::default);
        let clock = next.clock.or(first.clock).unwrap_or(current);
        next.clock = Some(clock.with_seconds(!clock_format::shows_seconds(clock)));
    } else {
        let mut draft = Box::<draft::Draft>::default();
        draft.clock = Some(current.with_seconds(!clock_format::seconds()));
        state.pending_save = Some(Pending::new(Request::Draft(draft)));
        launch(&mut state, true);
    }
}

pub(super) unsafe fn edit(studio: &RefCell<StudioState>, patch: ConfigPatch) {
    start(studio, Request::Edit(patch));
}

/// A drag begun before a shutdown request is an existing edit. Its release
/// must still be persisted while the bar waits for us.
pub(super) unsafe fn change(studio: &RefCell<StudioState>, action: &StudioAction) -> bool {
    let mut state = studio.borrow_mut();
    let first = state.pending_save.is_none();
    if !state.queue(action) { return false; }
    if first { launch(&mut state, true); }
    true
}

pub(super) unsafe fn start(studio: &RefCell<StudioState>, job: Request) {
    let mut state = studio.borrow_mut();
    if state.pending_save.is_some() || crate::bar_proc::stopping() {
        state.busy_message();
        return;
    }
    state.recording_action = None;
    state.pending_save = Some(Pending::new(job));
    launch(&mut state, true);
}

pub(super) unsafe fn retry(studio: &RefCell<StudioState>) {
    let mut state = studio.borrow_mut();
    if state.failed_save() { launch(&mut state, true); }
}

pub(super) unsafe fn discard(studio: &RefCell<StudioState>) {
    if !studio.borrow().failed_save() { return; }
    rollback_desktop(studio);
    {
        let mut state = studio.borrow_mut();
        state.pending_save = None;
        state.status_msg = None;
    }
    restore_preview();
    wnd::invalidate();
}

fn rollback_desktop(studio: &RefCell<StudioState>) {
    let restore = studio.borrow_mut().rollback_desktop_preview();
    if let Some(value) = restore { crate::options::set_opt_memory(Opt::DesktopNotesOpacity, value); }
}

unsafe fn launch(state: &mut StudioState, first: bool) {
    let job = state.pending_save.as_ref().unwrap().job.clone();
    if !matches!(job, Request::Language(_)) && bar_settings_locked() {
        if !first { finish_marker(false); }
        state.locked = true;
        state.set_status(t!("Параметры панели заблокированы политикой Windows", "Taskbar settings are locked by Windows Group Policy", zh: "任务栏设置已被 Windows 组策略锁定"), false);
        return;
    }
    let (tx, result) = mpsc::channel();
    if first && let Some(root) = ipc::sandbox_config_root()
        && let Err(e) = std::fs::File::create_new(root.join("saving")) {
        state.set_status(tf!("Ошибка сохранения: {e}", "Save failed: {e}", zh: "保存失败：{e}"), false);
        return;
    }
    let bar = BAR.load(Relaxed);
    let owner = if bar != 0 { bar } else { state.hwnd as isize };
    if owner == 0 || SetTimer(owner as HWND, TIMER, 150, None) == 0 || !crate::shared::spawn(move || {
        let outcome = job.commit().map(|applied| (job, applied));
        if tx.send(outcome).is_ok() { PostMessageW(owner as HWND, READY, 0, 0); }
    }) {
        if owner != 0 { KillTimer(owner as HWND, TIMER); }
        finish_marker(false);
        state.set_status(t!("Ошибка запуска сохранения", "Could not start saving", zh: "无法启动保存任务"), false);
        return;
    }
    state.pending_save.as_mut().unwrap().result = Some(result);
    state.status_msg = None;
}

unsafe fn restore_preview() {
    i18n::style::reload();
    repaint_bar_opacity();
    crate::fly::refresh_open_opacity();
    crate::notes::refresh_opacity();
}

fn finish_marker(ok: bool) {
    if let Some(root) = ipc::sandbox_config_root() {
        finish_trial_write(&root, ok);
    }
}

fn finish_trial_write(root: &std::path::Path, ok: bool) {
    let saving = root.join("saving");
    if ok {
        let _ = std::fs::remove_file(saving);
    } else {
        let _ = std::fs::rename(saving, root.join("save-failed"));
    }
}

pub(super) fn defer_trial_stop(state: &mut StudioState) -> bool {
    if let Some(pending) = state.pending_save.as_mut() {
        pending.stop_trial = true;
        return true;
    }
    false
}

pub(super) fn defer_close(state: &mut StudioState) -> bool {
    if let Some(pending) = state.pending_save.as_mut() {
        pending.close = true;
        return true;
    }
    false
}

pub(super) unsafe fn check(studio: &RefCell<StudioState>, owner: HWND) {
    let (done, h) = {
        let mut state = studio.borrow_mut();
        let Some(rx) = state.pending_save.as_ref().and_then(|p| p.result.as_ref()) else {
            KillTimer(owner, TIMER);
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(t!("Нет ответа", "No response", zh: "保存任务未响应").into()),
        };
        KillTimer(owner, TIMER);
        (account(&mut state, result), state.hwnd)
    };
    let bar = BAR.load(Relaxed) as HWND;
    let Some((_job, mut applied)) = done else {
        studio.borrow_mut().pending_save.as_mut().unwrap().result = None;
        finish_marker(false);
        rollback_desktop(studio);
        restore_preview();
        if !h.is_null() { wnd::invalidate(); }
        return;
    };
    studio.borrow_mut().project_opacity(&mut applied);
    apply(bar, &applied);
    if !h.is_null() { actions::apply_window_frame(h); }
    let pending = {
        let mut state = studio.borrow_mut();
        if state.pending_save.as_mut().unwrap().promote() {
            // Keep the sandbox marker and both deferred-close flags across the batch.
            launch(&mut state, false);
            let failed = state.failed_save();
            drop(state);
            if failed { rollback_desktop(studio); }
            if !h.is_null() { wnd::invalidate(); }
            return;
        }
        state.pending_save.take().unwrap()
    };
    finish_marker(true);
    if pending.stop_trial && !bar.is_null() {
        crate::autodark_rt::stop_sandbox(bar);
    } else if !h.is_null() {
        if pending.close { DestroyWindow(h); }
        else { wnd::invalidate(); }
    }
}

fn account(state: &mut StudioState, result: Outcome) -> Option<(Request, Applied)> {
    let (job, mut applied) = match result {
        Ok(done) => done,
        Err(e) => {
            state.set_status(tf!("Ошибка сохранения: {e}", "Save failed: {e}", zh: "保存失败：{e}"), false);
            return None;
        }
    };
    if matches!(job, Request::Undo(_)) { state.undo_stack.pop(); }
    else { state.push_undo(std::mem::take(&mut applied.undo)); }
    match job {
        Request::Bind(act, next, prev) => {
            state.last_overwritten_shortcut = Some((act, prev));
            if let Some(other) = shortcuts::conflict_for(act, next, &shortcuts::cached_table(), false) {
                state.set_status(tf!("Конфликт с «{}»", "Conflicts with {}", zh: "警告：与「{}」冲突", other.label()), false);
            } else {
                state.status_msg = None;
            }
        }
        Request::Reset(4) | Request::Resolve(..) => {
            state.last_overwritten_shortcut = None;
            state.status_msg = None;
        }
        Request::Reset(6) => {
            state.last_overwritten_shortcut = None;
            state.status_msg = None;
        }
        Request::Undo(_) => {
            state.last_overwritten_shortcut = None;
            state.status_msg = None;
        }
        Request::Draft(_) | Request::Language(_) | Request::Edit(_) | Request::Reset(_) => {
            state.status_msg = None;
        }
    }
    Some((job, applied))
}

pub(crate) unsafe fn apply(bar: HWND, applied: &Applied) {
    let user = |file| applied.user_files.contains(&file);
    let shared = |file| applied.shared_files.contains(&file);
    let changed = |o| applied.options.iter().any(|&(key, _)| o == key);
    for &(o, v) in &applied.options {
        crate::options::set_opt_memory(o, v);
    }
    if user(r"WinRust\start-menu.txt") {
        let prev_loc = crate::weather::current_location();
        crate::start_prefs::reload();
        let next_loc = crate::weather::current_location();
        if next_loc != prev_loc {
            crate::weather::on_location_changed();
        }
    }
    if bar.is_null() { clock_format::reload(); return; }
    if user(r"WinRust\start-menu.txt") || changed(Opt::HideStartPower) {
        fly::preview_start_settings();
    }
    if user("topbar-lock.txt") { crate::reset_locked(); }
    let order = user("topbar-tray.txt") || user("topbar-overflow-order.txt");
    if order { crate::tray::reload_shown(); }
    let tray = order || shared("tray-all.txt") || user(r"WinRust\tray-rules.txt")
        || user("topbar-hide-tray-icons.txt");
    if tray { fly_refresh(); }
    let clock = user(clock_format::FILE) && clock_format::reload();
    if clock { clear_clock_prefs(); }
    let moved = user("topbar-bar-monitor.txt") && crate::barmon::apply();
    let monitors = user("topbar-primary-only.txt") && second::follow_settings();
    if moved { crate::apply_main_scale(crate::main_bar_scale()); }
    let regroup = moved || monitors;
    if !regroup && (changed(Opt::NeverCombine) || changed(Opt::SideTitles)
        || changed(Opt::OwnMonitor) || shared("side.txt")) { refresh_buttons(); }
    if shared("autodark.txt") || shared("style.txt") || shared("colors.txt") {
        crate::autodark_rt::sync_windows_global_theme(i18n::style::bar_style().light());
    }
    let layout = moved || monitors || applied.options.iter().any(|&(o, _)| actions::opt_needs_relayout(o))
        || (crate::fit_mode() && (tray || clock || shared("align-left.txt") || shared("start-left.txt")));
    if layout { second::invalidate(); relook(true); }
    if regroup {
        crate::refresh_windows();
        if crate::fit_mode() { keep_in_place(bar); }
    }
    if !applied.shared_files.is_empty() { bar_timer::apply_style_change(bar); }
    else if !layout && (tray || clock || !applied.options.is_empty()) { repaint_live_bar(); }
    bar_timer::wake();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desktop_save(baseline: u32, first: u8) -> StudioState {
        let mut state = StudioState::default();
        assert!(state.queue(&StudioAction::SetOpacity(SLIDER_DESKTOP_NOTES, first)));
        // A synchronous launch failure must not keep the released preview.
        assert!(!state.keep_desktop_preview(baseline));
        state.pending_save.as_mut().unwrap().result = Some(mpsc::channel().1);
        assert!(state.keep_desktop_preview(baseline));
        state
    }

    fn publish_desktop(state: &mut StudioState, committed: u32) -> u32 {
        let mut applied = Applied { options: vec![(Opt::DesktopNotesOpacity, committed)], ..Default::default() };
        state.project_opacity(&mut applied);
        applied.options[0].1
    }

    #[test]
    fn desktop_releases_keep_the_latest_preview_until_its_own_commit() {
        let mut s = desktop_save(0, 85);
        for (old, pct) in [(85, 70), (70, 55)] {
            assert!(s.queue(&StudioAction::SetOpacity(SLIDER_DESKTOP_NOTES, pct)));
            assert!(s.keep_desktop_preview(old));
        }
        assert_eq!(publish_desktop(&mut s, 85), 55);
        assert!(s.pending_save.as_mut().unwrap().promote());
        assert_eq!(publish_desktop(&mut s, 55), 55);
        assert_eq!(s.rollback_desktop_preview(), None);
    }

    #[test]
    fn a_keyboard_step_can_replace_a_queued_preview_even_when_both_writes_are_no_ops() {
        let mut s = desktop_save(85, 85);
        assert!(s.queue(&StudioAction::SetOpacity(SLIDER_DESKTOP_NOTES, 80)));
        assert!(s.keep_desktop_preview(85));
        assert!(s.queue(&StudioAction::StepFlyoutOpacity(Opt::DesktopNotesOpacity, 5)));
        let mut applied = Applied::default();
        s.project_opacity(&mut applied);
        assert_eq!(applied.options, [(Opt::DesktopNotesOpacity, 85)]);
        assert!(s.pending_save.as_mut().unwrap().promote());
        s.project_opacity(&mut Applied::default());
        assert_eq!(s.rollback_desktop_preview(), None);
    }

    #[test]
    fn desktop_failure_and_discard_restore_only_the_last_committed_value() {
        let mut s = desktop_save(0, 85);
        assert!(s.queue(&StudioAction::SetOpacity(SLIDER_DESKTOP_NOTES, 70)));
        assert!(s.keep_desktop_preview(85));
        assert_eq!(s.rollback_desktop_preview(), Some(0));
        assert_eq!(s.rollback_desktop_preview(), None);

        let mut s = desktop_save(0, 85);
        assert!(s.queue(&StudioAction::SetOpacity(SLIDER_DESKTOP_NOTES, 70)));
        assert!(s.keep_desktop_preview(85));
        s.flyout_preview = Some((Opt::DesktopNotesOpacity, 70));
        s.drag_slider = Some((SLIDER_DESKTOP_NOTES, 57));
        assert_eq!(publish_desktop(&mut s, 85), 57);
        assert_eq!(s.flyout_preview, Some((Opt::DesktopNotesOpacity, 70)));
        assert!(s.pending_save.as_mut().unwrap().promote());
        assert_eq!(s.rollback_desktop_preview(), Some(85));
        assert_eq!(s.flyout_preview, Some((Opt::DesktopNotesOpacity, 85)));
        assert_eq!(s.rollback_desktop_preview(), None);
    }

    #[test]
    fn commit_during_a_second_drag_advances_the_cancel_baseline_without_moving_the_thumb() {
        let mut s = StudioState::default();
        assert!(s.queue(&StudioAction::StepFlyoutOpacity(Opt::DesktopNotesOpacity, -5)));
        s.flyout_preview = Some((Opt::DesktopNotesOpacity, 0));
        s.drag_slider = Some((SLIDER_DESKTOP_NOTES, 60));
        assert_eq!(publish_desktop(&mut s, 95), 60);
        assert_eq!(s.flyout_preview, Some((Opt::DesktopNotesOpacity, 95)));
    }

    #[test]
    fn hide_pomodoro_without_studio_queues_an_absolute_retryable_edit() {
        let mut state = StudioState::closed();
        let hide = StudioAction::SetOpt(Opt::HideBarPomo, 1);
        assert!(actions::is_mutating(&hide));
        assert!(state.queue(&hide));
        assert!(state.model.is_none());
        let mut model = view::StudioViewModel::capture(1.0);
        model.opts[Opt::HideBarPomo as usize] = 0;
        let Request::Draft(draft) = &state.pending_save.as_ref().unwrap().job else { panic!() };
        draft.show(&mut model);
        assert_eq!(model.opt(Opt::HideBarPomo), 1);
        assert!(!draft.patch().is_empty());
        assert!(account(&mut state, Err("write error".into())).is_none());
        assert!(state.failed_save() && state.undo_stack.is_empty());
        assert!(!state.queue(&hide));
    }

    #[test]
    fn hiding_pomodoro_joins_a_pending_clock_save_without_toggling_back() {
        let mut state = StudioState::closed();
        let mut clock = Box::<draft::Draft>::default();
        clock.clock = Some(clock_format::current().with_seconds(true));
        let (_tx, result) = mpsc::channel();
        state.pending_save = Some(Pending { result: Some(result), ..Pending::new(Request::Draft(clock)) });
        for _ in 0..2 {
            assert!(state.queue(&StudioAction::SetOpt(Opt::HideBarPomo, 1)));
        }
        state.model = Some(view::StudioViewModel::capture(1.0));
        state.project_draft();
        assert!(state.view().seconds);
        assert_eq!(state.view().opt(Opt::HideBarPomo), 1);
        let pending = state.pending_save.as_mut().unwrap();
        assert!(pending.promote());
        assert!(!pending.promote());
    }

    #[test]
    fn delayed_save_keeps_three_steps_and_waits_for_last_commit() {
        let mut state = StudioState::default();
        state.model.as_mut().unwrap().opacity = 50;
        let step = StudioAction::StepOpacity(5);
        assert!(state.queue(&step));
        let (tx, result) = mpsc::channel();
        state.pending_save.as_mut().unwrap().result = Some(result);
        // Keep the completion channel empty throughout the simulated slow write.
        for expected in [60, 65] {
            assert!(state.queue(&step));
            assert_eq!(state.view().opacity, expected);
        }
        assert!(!state.queue(&StudioAction::ResetAll));
        assert!(defer_close(&mut state));
        assert!(defer_trial_stop(&mut state));
        let p = state.pending_save.as_mut().unwrap();
        tx.send(Ok((p.job.clone(), Applied::default()))).unwrap();
        let first = p.result.as_mut().unwrap().recv().unwrap();
        assert!(account(&mut state, first).is_some());
        let p = state.pending_save.as_mut().unwrap();
        assert!(p.promote());
        assert!(p.close && p.stop_trial);
        assert!(!p.promote());
        state.model.as_mut().unwrap().opacity = 55;
        state.project_draft();
        assert_eq!(state.view().opacity, 65);
    }

    #[test]
    fn a_failed_batch_keeps_latest_slider_toggles_schedule_and_undo() {
        let mut s = StudioState::default();
        let v = s.model.as_mut().unwrap();
        v.auto.light_mins = 1410;
        let original = v.start_prefs.show_media;
        assert!(s.queue(&StudioAction::StepLightMins(30)));
        let (tx, rx) = mpsc::channel();
        s.pending_save.as_mut().unwrap().result = Some(rx);
        for pct in [63, 64, 65, 87] {
            assert!(s.queue(&StudioAction::SetOpacity(SLIDER_START, pct)));
        }
        for _ in 0..2 {
            assert!(s.queue(&StudioAction::ToggleStartWidget(4)));
            assert!(s.queue(&StudioAction::StepLightMins(30)));
        }
        assert!(defer_close(&mut s));
        tx.send(Err("failed".into())).unwrap();
        let p = s.pending_save.as_mut().unwrap();
        let outcome = p.result.take().unwrap().recv().unwrap();
        assert!(account(&mut s, outcome).is_none());
        assert!(s.failed_save());
        assert!(s.pending_save.as_ref().unwrap().close);
        s.model = Some(view::StudioViewModel::capture(1.0));
        s.project_draft();
        assert_eq!(s.view().start_opacity, 87);
        assert_eq!(s.view().auto.light_mins, 60);
        assert_eq!(s.view().start_prefs.show_media, original);
        assert!(s.undo_stack.is_empty());
    }

    #[test]
    fn later_success_cannot_erase_a_trial_error() {
        use std::fs;
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../target/trial-writer-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let begin = || fs::File::create_new(root.join("saving")).unwrap();
        drop(begin());
        finish_trial_write(&root, false);
        drop(begin());
        finish_trial_write(&root, true);
        assert!(root.join("save-failed").is_file());
        assert!(!root.join("saving").exists());
        fs::remove_file(root.join("save-failed")).unwrap();
        fs::create_dir(root.join("save-failed")).unwrap();
        drop(begin());
        finish_trial_write(&root, false);
        assert!(root.join("saving").is_file());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_failed_save_does_not_clear_the_previous_binding_or_pop_undo() {
        let mut state = StudioState::default();
        let previous = (ScAction::BarToggle, shortcuts::NONE);
        state.last_overwritten_shortcut = Some(previous);
        state.undo_stack.push(ConfigPatch::default().opt(Opt::ShowLunar, 1));
        let (tx, result) = mpsc::channel();
        state.pending_save = Some(Pending { result: Some(result), ..Pending::new(Request::Reset(4)) });
        assert!(defer_close(&mut state));
        assert!(defer_trial_stop(&mut state));
        tx.send(Err("test write error".into())).unwrap();
        let pending = state.pending_save.take().unwrap();
        assert!(account(&mut state, pending.result.unwrap().try_recv().unwrap()).is_none());
        assert!(matches!(&state.status_msg, Some((msg, false)) if msg.contains("test write error")));
        assert_eq!(state.last_overwritten_shortcut, Some(previous));
        assert_eq!(state.undo_stack.len(), 1);
    }

    #[test]
    fn only_effective_edits_consume_undo_slots_and_restore_does_not_push() {
        let mut state = StudioState::default();
        let edit = || Request::Edit(ConfigPatch::default());
        account(&mut state, Ok((edit(), Applied::default())));
        assert!(state.undo_stack.is_empty());
        for i in 0..15 {
            let undo = ConfigPatch::default().color(0, i);
            account(&mut state, Ok((edit(), Applied { undo, ..Default::default() })));
        }
        assert_eq!(state.undo_stack.len(), 12);
        let undo = state.undo_stack.last().unwrap().clone();
        account(&mut state, Ok((Request::Undo(undo.clone()), Applied { undo, ..Default::default() })));
        assert_eq!(state.undo_stack.len(), 11);
    }
}
