//! One background writer for Studio and the clock menu. The bar owns the
//! completion timer so a save also works when no Studio window exists.
use super::*;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use shortcuts::Shortcut;

pub(crate) const TIMER: usize = 0x53A;
pub(crate) const READY: u32 = WM_APP + 163;

pub(super) enum Request {
    Language(i18n::Lang),
    SavePreset(String, String, Box<ProfileSnapshot>),
    DeletePreset(String),
    Bind(ScAction, Shortcut, Shortcut),
    Reset(usize),
    Resolve(ScAction, Shortcut),
    Profile(ConfigPatch),
    Edit(ConfigPatch),
    Undo(ConfigPatch),
}

impl Request {
    fn commit(&self) -> Result<Applied, String> {
        match self {
            Self::Language(lang) => ConfigPatch::default().language(*lang).commit(),
            Self::SavePreset(name, subtitle, snap) => i18n::profile::save_custom_preset(name, subtitle, (**snap).clone()).map(|_| Applied::default()),
            Self::DeletePreset(id) => i18n::profile::delete_custom_preset(id).map(|_| Applied::default()),
            Self::Bind(a, next, _) | Self::Resolve(a, next) => ConfigPatch::default().shortcut(*a, *next).commit(),
            Self::Reset(tab) => reset::patch(*tab).commit(),
            Self::Profile(p) | Self::Edit(p) | Self::Undo(p) => p.commit(),
        }.map_err(|e| e.to_string())
    }
}

type Outcome = Result<(Request, Applied), String>;

pub(super) struct Pending {
    result: Receiver<Outcome>,
    close: bool,
    stop_trial: bool,
}

pub(super) unsafe fn edit(studio: &RefCell<StudioState>, patch: ConfigPatch) {
    start(studio, Request::Edit(patch));
}

pub(super) unsafe fn start(studio: &RefCell<StudioState>, job: Request) {
    let mut state = studio.borrow_mut();
    if state.pending_save.is_some() { return; }
    state.recording_action = None;
    // A drag or shortcut capture may have begun before a policy update.
    if !matches!(job, Request::Language(_)) && bar_settings_locked() {
        state.locked = true;
        state.set_status(t!("Параметры панели заблокированы политикой Windows", "Taskbar settings are locked by Windows Group Policy", zh: "任务栏设置已被 Windows 组策略锁定"), false);
        drop(state);
        restore_preview();
        return;
    }
    let (tx, result) = mpsc::channel();
    if let Some(root) = ipc::sandbox_config_root()
        && let Err(e) = std::fs::File::create_new(root.join("saving")) {
        state.set_status(tf!("Ошибка сохранения: {e}", "Save failed: {e}", zh: "保存失败：{e}"), false);
        drop(state);
        restore_preview();
        return;
    }
    let bar = BAR.load(Relaxed);
    let owner = if bar != 0 { bar } else { state.hwnd as isize }; // standalone Studio preview
    if owner == 0 || SetTimer(owner as HWND, TIMER, 150, None) == 0 || !crate::shared::spawn(move || {
        let outcome = job.commit().map(|applied| (job, applied));
        if tx.send(outcome).is_ok() { PostMessageW(owner as HWND, READY, 0, 0); }
    }) {
        if owner != 0 { KillTimer(owner as HWND, TIMER); }
        finish_marker(false);
        state.set_status(t!("Ошибка запуска сохранения", "Could not start saving", zh: "无法启动保存任务"), false);
        drop(state);
        restore_preview();
        return;
    }
    state.pending_save = Some(Pending { result, close: false, stop_trial: false });
    state.set_status(t!("Сохранение…", "Saving…", zh: "正在保存…"), true);
}

unsafe fn restore_preview() {
    i18n::style::reload();
    repaint_bar_opacity();
}

fn finish_marker(ok: bool) {
    if let Some(root) = ipc::sandbox_config_root() {
        finish_trial_write(&root, ok);
    }
}

fn finish_trial_write(root: &std::path::Path, ok: bool) {
    let saving = root.join("saving");
    if ok {
        // A later, unrelated edit cannot acknowledge the user's earlier failure.
        let _ = std::fs::remove_file(saving);
    } else {
        // If renaming fails, leave "saving" in place so Setup still blocks promotion.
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
    let (pending, result, h) = {
        let mut state = studio.borrow_mut();
        let Some(job) = &state.pending_save else { KillTimer(owner, TIMER); return };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(t!("Нет ответа", "No response", zh: "保存任务未响应").into()),
        };
        (state.pending_save.take().unwrap(), result, state.hwnd)
    };
    KillTimer(owner, TIMER);
    let bar = BAR.load(Relaxed) as HWND;
    let ok = result.is_ok();
    let done = account(&mut studio.borrow_mut(), result);
    if let Some((job, applied)) = done {
        // Do not hold a Studio borrow while calling Win32. It can send synchronous messages.
        if matches!(job, Request::Reset(3 | 8)) { crate::pomodoro::reset(); }
        apply(bar, &applied);
        if !h.is_null() { actions::apply_window_frame(h); }
    } else {
        restore_preview();
    }
    finish_marker(ok);
    if pending.stop_trial && ok && !bar.is_null() {
        crate::autodark_rt::stop_sandbox(bar);
    } else if !h.is_null() {
        if pending.close && ok { DestroyWindow(h); }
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
        Request::SavePreset(ref name, ..) => {
            state.set_status(tf!("Сохранён пресет: {name}", "Saved preset: {name}", zh: "我的方案已保存：{name}"), true);
        }
        Request::DeletePreset(_) => {
            state.set_status(t!("Пресет удалён", "Custom preset deleted", zh: "已删除自定义方案"), true);
        }
        Request::Bind(act, next, prev) => {
            state.last_overwritten_shortcut = Some((act, prev));
            if let Some(other) = shortcuts::conflict_for(act, next, &shortcuts::cached_table(), false) {
                state.set_status(tf!("Конфликт с «{}»", "Conflicts with {}", zh: "警告：与「{}」冲突", other.label()), false);
            } else {
                state.set_status(tf!("Сохранено: {}", "Saved: {}", zh: "已保存快捷键：{}", next.display()), true);
            }
        }
        Request::Reset(7) | Request::Resolve(..) => {
            state.last_overwritten_shortcut = None;
            state.set_status(t!("Клавиши сохранены", "Shortcuts saved", zh: "快捷键已保存"), true);
        }
        Request::Reset(8) => {
            state.last_overwritten_shortcut = None;
            state.set_status(t!("Все настройки сброшены", "All settings reset to defaults", zh: "全部设置已恢复出厂默认"), true);
        }
        Request::Profile(_) => {
            state.last_overwritten_shortcut = None;
            state.pending_import = None;
            state.share_drawer_open = false;
            state.share_error = None;
            state.set_status(t!("Профиль применён", "Profile applied", zh: "配置已应用"), true);
        }
        Request::Undo(_) => {
            state.last_overwritten_shortcut = None;
            state.set_status(t!("Изменение отменено", "Change undone", zh: "已撤销更改"), true);
        }
        Request::Language(_) | Request::Edit(_) | Request::Reset(_) => state.set_status(t!("Сохранено", "Saved", zh: "已保存"), true),
    }
    Some((job, applied))
}

pub(crate) unsafe fn apply(bar: HWND, applied: &Applied) {
    let user = |file| applied.user_files.contains(&file);
    let shared = |file| applied.shared_files.contains(&file);
    let changed = |o| applied.options.iter().any(|&(key, _)| o == key);
    for &(o, v) in &applied.options {
        if o == Opt::StartGrid { fly::start_preferences_changed(); }
        else { crate::options::set_opt_memory(o, v); }
    }
    if bar.is_null() { clock_format::reload(); preferences::invalidate(); return; }
    if changed(Opt::NoStartPins) { fly::pinned_page_option_changed(); }
    if changed(Opt::NoStartSearch) || changed(Opt::NoStartPins) || changed(Opt::HideStartPower) { fly::preview_start_settings(); }
    if changed(Opt::StartAll) { crate::shared::spawn(fly::load_apps); }
    if changed(Opt::NoIconContrast) { crate::icon_contrast::clear_cache(); }
    if changed(Opt::AppIconPx) { reload_icons_if_needed(); }
    if changed(Opt::CpuWidget) || changed(Opt::MemWidget) || changed(Opt::GpuWidget) || changed(Opt::NetWidget)
        || changed(Opt::CompactStats) || shared("side.txt") { crate::widgets::poll(); }
    if user("topbar-lock.txt") { crate::reset_locked(); }
    if user("topbar-block-f1.txt") || user("topbar-drag-previews.txt") {
        preferences::invalidate();
        crate::run::sync_help();
    }
    let order = user("topbar-tray.txt") || user("topbar-overflow-order.txt");
    if order { crate::tray::reload_shown(); }
    let tray = order || shared("tray-all.txt") || user(r"WinRust\tray-rules.txt") || user(r"WinRust\tray-privacy.txt")
        || user("topbar-hide-tray-icons.txt") || changed(Opt::PrivacyMode);
    if tray { fly_refresh(); }
    let clock = user(clock_format::FILE) && clock_format::reload();
    if clock { clear_clock_prefs(); }
    let moved = user("topbar-bar-monitor.txt") && crate::barmon::apply();
    let monitors = user("topbar-primary-only.txt") && second::follow_settings();
    if moved { crate::apply_main_scale(crate::main_bar_scale()); }
    let regroup = moved || monitors;
    if !regroup && (changed(Opt::NeverCombine) || changed(Opt::SideTitles) || changed(Opt::JoinCopies)
        || changed(Opt::OwnMonitor) || shared("side.txt")) { refresh_buttons(); }
    if shared("autodark.txt") || shared("style.txt") {
        crate::autodark_rt::sync_windows_global_theme(i18n::style::bar_style().light());
    }
    let layout = moved || monitors || applied.options.iter().any(|&(o, _)| actions::opt_needs_relayout(o))
        || (crate::fit_mode() && (tray || clock || shared("align-left.txt") || shared("start-left.txt")));
    if layout { second::invalidate(); relook(true); }
    if regroup {
        // place() creates/removes the secondary HWNDs that OwnMonitor uses for grouping.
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
        state.undo_stack.push(ConfigPatch::default().opt(Opt::PrivacyMode, 1));
        let (tx, result) = mpsc::channel();
        state.pending_save = Some(Pending { result, close: false, stop_trial: false });
        assert!(defer_close(&mut state));
        assert!(defer_trial_stop(&mut state));
        tx.send(Err("test write error".into())).unwrap();
        let pending = state.pending_save.take().unwrap();
        assert!(account(&mut state, pending.result.try_recv().unwrap()).is_none());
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
