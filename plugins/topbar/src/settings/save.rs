//! One settings writer per Studio window. Never take the cross-process shortcut
//! lock on the UI thread. The window retains pending state until the writer exits.
use super::*;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use shortcuts::Shortcut;

pub(super) const TIMER: usize = 4;
pub(super) enum Request {
    Bind(ScAction, Shortcut, Shortcut),
    Reset,
    Factory,
    Resolve(ScAction, Shortcut),
    Profile(Box<ProfileSnapshot>, bool),
}

impl Request {
    fn commit(&self, restoring: bool) -> Result<(), String> {
        match self {
            Self::Bind(action, next, _) | Self::Resolve(action, next) => shortcuts::set(*action, *next),
            Self::Reset | Self::Factory => shortcuts::reset_all(),
            Self::Profile(snap, curated) => {
                let mut written = Vec::new();
                let result = (|| {
                    for (o, v) in profile_opts(&snap.bar_opts) {
                        let old = crate::opt(o);
                        if old == v { continue; }
                        crate::options::persist_opt(o, v)?;
                        written.push((o, old));
                    }
                    if *curated { snap.apply_preset_style() }
                    else if restoring { snap.restore_shared() }
                    else { snap.apply_shared() }
                })();
                if result.is_err() {
                    for (o, old) in written { let _ = crate::options::persist_opt(o, old); }
                }
                result.map_err(|e| e.to_string())
            }
        }
    }
}

pub(super) struct Pending {
    result: Receiver<Result<Request, String>>,
    close: bool,
    stop_trial: bool,
    undo: Option<ProfileSnapshot>,
    restoring: bool,
}

pub(super) unsafe fn start(studio: &RefCell<StudioState>, h: HWND, job: Request, restoring: bool) {
    let mut state = studio.borrow_mut();
    if state.pending_save.is_some() { return; }
    state.recording_action = None;
    let (tx, result) = mpsc::channel();
    if let Some(root) = ipc::sandbox_config_root()
        && let Err(e) = std::fs::write(root.join("saving"), b"1") {
        state.set_status(tf!("Ошибка сохранения: {e}", "Save failed: {e}", zh: "保存失败：{e}"), false);
        return;
    }
    let undo = (!restoring && !matches!(job, Request::Bind(..))).then(|| ProfileSnapshot::capture(capture_bar_opts()));
    if SetTimer(h, TIMER, 40, None) == 0 || !crate::shared::spawn(move || {
        let outcome = job.commit(restoring).map(|()| job);
        let _ = tx.send(outcome);
    }) {
        KillTimer(h, TIMER);
        finish_marker(false);
        state.set_status(t!("Ошибка запуска сохранения", "Could not start saving", zh: "无法启动保存任务"), false);
        return;
    }
    state.pending_save = Some(Pending { result, close: false, stop_trial: false, undo, restoring });
    state.set_status(t!("Сохранение…", "Saving…", zh: "正在保存…"), true);
}

fn finish_marker(ok: bool) {
    if let Some(root) = ipc::sandbox_config_root() {
        if ok {
            let _ = std::fs::remove_file(root.join("save-failed"));
        } else {
            let _ = std::fs::write(root.join("save-failed"), b"1");
        }
        let _ = std::fs::remove_file(root.join("saving"));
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

pub(super) unsafe fn check(studio: &RefCell<StudioState>, h: HWND) {
    let (mut pending, result) = {
        let mut state = studio.borrow_mut();
        let Some(job) = &state.pending_save else { KillTimer(h, TIMER); return };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(t!("Нет ответа", "No response", zh: "保存任务未响应").into()),
        };
        (state.pending_save.take().unwrap(), result)
    };
    KillTimer(h, TIMER);
    let ok = result.is_ok();
    let mut state = studio.borrow_mut();
    account(&mut state, &mut pending, &result);
    match result {
        Err(_) => {}
        Ok(Request::Factory) => {
            state.last_overwritten_shortcut = None;
            drop(state);
            reset::reset_everything();
            actions::apply_window_frame(h);
            state = studio.borrow_mut();
            state.set_status(t!("Все настройки сброшены", "All settings reset to defaults", zh: "全部设置已恢复出厂默认"), true);
        }
        Ok(Request::Bind(act, next, prev)) => {
            state.last_overwritten_shortcut = Some((act, prev));
            if let Some(other) = shortcuts::conflict_for(act, next, &shortcuts::cached_table(), false) {
                state.set_status(tf!("Конфликт с «{}»", "Conflicts with {}", zh: "警告：与「{}」冲突", other.label()), false);
            } else {
                state.set_status(tf!("Сохранено: {}", "Saved: {}", zh: "已保存快捷键：{}", next.display()), true);
            }
        }
        Ok(Request::Reset | Request::Resolve(..)) => {
            state.last_overwritten_shortcut = None;
            state.set_status(t!("Клавиши сохранены", "Shortcuts saved", zh: "快捷键已保存"), true);
        }
        Ok(Request::Profile(snap, _)) => {
            state.pending_import = None;
            state.share_drawer_open = false;
            state.share_error = None;
            state.set_status(t!("Профиль применён", "Profile applied", zh: "配置已应用"), true);
            drop(state);
            apply_bar_opts(&snap.bar_opts);
            actions::apply_window_frame(h);
            second::invalidate();
            relook(true);
            state = studio.borrow_mut();
        }
    }
    drop(state);
    finish_marker(ok);
    if pending.stop_trial && ok {
        let bar = BAR.load(Relaxed) as HWND;
        if !bar.is_null() { crate::autodark_rt::stop_sandbox(bar); }
    } else if pending.close && ok {
        DestroyWindow(h);
    } else {
        InvalidateRect(h, null(), 0);
    }
}

fn account(state: &mut StudioState, pending: &mut Pending, result: &Result<Request, String>) {
    state.modified = None;
    if let Err(e) = result {
        state.set_status(tf!("Ошибка сохранения: {e}", "Save failed: {e}", zh: "保存失败：{e}"), false);
        return;
    }
    if pending.restoring { state.undo_stack.pop(); }
    if let Some(snap) = pending.undo.take() {
        state.undo_stack.push(snap);
        if state.undo_stack.len() > 12 { state.undo_stack.remove(0); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_save_does_not_clear_the_previous_binding_or_pop_undo() {
        let mut state = StudioState::default();
        let previous = (ScAction::BarToggle, shortcuts::NONE);
        state.last_overwritten_shortcut = Some(previous);
        state.undo_stack.push(ProfileSnapshot::default());
        let (tx, result) = mpsc::channel();
        state.pending_save = Some(Pending { result, close: false, stop_trial: false, undo: None, restoring: true });
        assert!(defer_close(&mut state));
        tx.send(Err("test write error".into())).unwrap();
        let mut pending = state.pending_save.take().unwrap();
        let result = pending.result.try_recv().unwrap();
        account(&mut state, &mut pending, &result);
        assert!(matches!(&state.status_msg, Some((msg, false)) if msg.contains("test write error")));
        assert_eq!(state.last_overwritten_shortcut, Some(previous));
        assert_eq!(state.undo_stack.len(), 1);
    }
}
