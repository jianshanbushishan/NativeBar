//! Trial orchestration. Only the interactive user's token may change trial files.
use crate::{PAYLOAD, bar_dir, disk_payload, install, trial::{self, Recovery, TrialSnapshot}};
use std::{fs, io, path::PathBuf, ptr::{null, null_mut}, thread, time::Duration};
use windows_sys::Win32::{
    System::RemoteDesktop::ProcessIdToSessionId,
    UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, GetWindowThreadProcessId, IsWindowVisible},
};
use winrust_common::{ipc, launch, proc, profile::{self, WorkspacePreset}, t, tf};

fn trial_exe_path() -> PathBuf {
    ipc::sandbox_trial_dir().join("topbar.exe")
}

fn user_files<T>(f: impl FnOnce() -> io::Result<T>) -> Result<T, String> {
    launch::as_user(f).ok_or_else(|| {
        t!("Нет пользователя рабочего стола.", "Cannot access the desktop user's files.", zh: "无法访问当前桌面用户的试用文件。").to_string()
    })?.map_err(|e| e.to_string())
}

/// Serialize trial access across launcher windows, including the interval
/// between capturing settings, creating a restore point and installing.
fn profile_lock() -> Result<(install::Operation, fs::File), String> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT};
    let operation = install::begin_operation()?;
    let path = ipc::sandbox_trial_dir().with_extension("lock");
    let guard = launch::as_user(|| {
        if let Some(dir) = path.parent() { fs::create_dir_all(dir)?; }
        // A power loss can leave a lock file behind. Exclusivity comes from
        // share_mode(0), so an orphan must not make recovery impossible.
        fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT).open(path)
    }).and_then(Result::ok).ok_or_else(|| {
        t!("Не удалось заблокировать настройки. Повторите попытку.", "Cannot lock the profile. Close other setup windows and retry.", zh: "无法锁定配置，请关闭其他安装窗口后重试。").to_string()
    })?;
    Ok((operation, guard))
}

fn session(pid: u32) -> Option<u32> {
    let mut id = 0;
    (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
}

fn trial_pid(pid: u32) -> bool {
    proc::exe_path(pid).is_some_and(|p| p.to_lowercase() == trial_exe_path().to_string_lossy().to_lowercase())
}

fn bar_window_pid() -> Option<u32> {
    let class = crate::wide("topbar");
    let mut pid = 0;
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), null());
        if !hwnd.is_null() {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
    }
    (pid != 0).then_some(pid)
}

/// The countdown verifies the owner of the actual desktop window. Full process
/// enumeration is reserved for start/stop workers, never the live timer.
pub(crate) fn active_trial_remaining() -> Option<u64> {
    let lease = ipc::read_sandbox_lease_remaining_secs();
    let live = bar_window_pid().is_some_and(trial_pid);
    let files = !live && lease.is_none() && (trial_exe_path().is_file() || ipc::sandbox_profile_dir().is_dir());
    trial::trial_countdown(lease, live, files)
}

pub(crate) fn snapshot(running: bool) -> Result<TrialSnapshot, String> {
    user_files(|| TrialSnapshot::read(&ipc::sandbox_profile_dir(), running))
}

fn changed() -> String {
    t!("Состояние изменилось. Вернитесь для проверки.", "Setup state changed. Go back to check it again.", zh: "安装或试用状态已变更，请返回主界面重新检查。").into()
}

fn check_trial(expected: Option<TrialSnapshot>) -> Result<TrialSnapshot, String> {
    if bar_dir().join("topbar.exe").try_exists().map_err(|e| e.to_string())? { return Err(changed()); }
    let current = snapshot(bar_window_pid().is_some_and(trial_pid))?;
    if expected.is_some_and(|seen| seen != current) { return Err(changed()); }
    Ok(current)
}

fn instances() -> (Vec<u32>, bool) {
    let mut ours = Vec::new();
    let mut other = false;
    let mine = session(std::process::id());
    for pid in proc::pids("topbar.exe") {
        if mine.is_none() || session(pid) != mine {
            continue;
        }
        if trial_pid(pid) {
            ours.push(pid);
        } else {
            other = true;
        }
    }
    if let Some(pid) = bar_window_pid() {
        if !ours.contains(&pid) {
            other = true;
        }
    }
    (ours, other || mine.is_none())
}

/// A hidden Explorer taskbar, a missing shell, or WinRust's own Shell_TrayWnd
/// proxy cannot be accepted as evidence of recovery.
pub(crate) fn stock_restored() -> bool {
    let mut primary = false;
    for name in ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"] {
        let class = crate::wide(name);
        let mut hwnd = null_mut();
        loop {
            hwnd = unsafe { FindWindowExW(null_mut(), hwnd, class.as_ptr(), null()) };
            if hwnd.is_null() { break; }
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if proc::exe_name(pid).is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe")) {
                if unsafe { IsWindowVisible(hwnd) } == 0 { return false; }
                primary |= name == "Shell_TrayWnd";
            }
        }
    }
    primary && crate::user_roaming_appdata().is_some_and(|dir| {
        dir.join("topbar-taskbar-state.txt").try_exists().is_ok_and(|exists| !exists)
    })
}

fn recovery_state() -> Recovery {
    let (ours, other) = instances();
    trial::recovery(!ours.is_empty(), other, ours.is_empty() && !other && stock_restored())
}

fn payload_bytes() -> Result<Vec<u8>, String> {
    if let Some(src) = disk_payload().map(|d| d.join("topbar.exe")).filter(|p| p.is_file()) {
        return fs::read(&src).map_err(|e| format!("{}: {e}", src.display()));
    }
    PAYLOAD.iter().find(|(n, _)| *n == "topbar.exe")
        .map(|(_, b)| b.to_vec())
        .ok_or_else(|| t!("нет topbar.exe в сборке", "topbar.exe is missing from the build", zh: "构建中缺少 topbar.exe").to_string())
}

fn write_payload() -> Result<(), String> {
    let bytes = payload_bytes()?;
    let exe = trial_exe_path();
    user_files(|| winrust_common::style::write_atomic_bytes(&exe, &bytes))
}

fn conflict() -> String {
    t!("Запущен другой экземпляр topbar.", "Another topbar instance is active. Stop it before retrying.", zh: "另一个任务栏实例正在运行。请先关闭该实例再重试。").into()
}

fn cleanup() -> Result<(), String> {
    let dir = ipc::sandbox_trial_dir();
    user_files(|| {
        if dir.try_exists()? {
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    })?;
    ipc::set_sandbox_duration_secs(0);
    Ok(())
}

pub(crate) fn start_trial(mins: u64) -> Result<String, String> {
    start_with_preset(mins, WorkspacePreset::Win11Pro)
}

pub(crate) fn start_with_preset(mins: u64, preset: WorkspacePreset) -> Result<String, String> {
    let _lock = profile_lock()?;
    if bar_dir().join("topbar.exe").try_exists().map_err(|e| e.to_string())? {
        return Err(t!(
            "topbar уже установлен: песочница доступна только до установки.",
            "topbar is already installed; sandbox trial is only for fresh systems.",
            zh: "topbar 已安装；零注册表沙盒试用仅适用于未安装状态。"
        ).into());
    }
    let (ours, other) = instances();
    if other { return Err(conflict()); }
    if !ours.is_empty() || active_trial_remaining().is_some() || user_files(|| ipc::sandbox_profile_dir().try_exists())? {
        return Err(t!(
            "Сначала возобновите песочницу (try --resume) или остановите её в установщике.",
            "Trial files already exist. Use try --resume or discard them in Setup.",
            zh: "已有试用配置。请用 try --resume 继续体验，或在安装器中明确丢弃。"
        ).into());
    }
    write_payload()?;
    profile::prepare_trial(preset).map_err(|e| e.to_string())?;
    launch_trial(trial::clamp_trial_mins(mins), false)
}

pub(crate) fn resume_trial() -> Result<String, String> {
    reopen_studio(None)
}

pub(crate) fn reopen_studio(expected: Option<TrialSnapshot>) -> Result<String, String> {
    let _lock = profile_lock()?;
    let seen = check_trial(expected)?;
    if seen.preset.is_none() {
        return Err(t!("Профиль неполный.", "No complete trial profile is available.", zh: "没有可继续使用的完整试用配置。").into());
    }
    let (ours, other) = instances();
    if other { return Err(conflict()); }
    if !ours.is_empty() && active_trial_remaining().is_some_and(|n| n > 0) {
        ipc::request_open_studio(ipc::StudioAnchor::Overview);
        return Ok(t!("Запрошен запуск Studio.", "Requested Studio.", zh: "已请求打开 Studio。").into());
    }
    stop_and_verify()?;
    let stopped = snapshot(false)?;
    if stopped != seen { return Err(changed()); }
    user_files(|| stopped.retain_interrupted(&ipc::sandbox_profile_dir()))?;
    write_payload()?;
    // Never seed the profile again. Both the original baseline and edits matter.
    launch_trial(trial::DEFAULT_TRIAL_MINS, true)
}

fn launch_trial(clamped: u64, open_studio: bool) -> Result<String, String> {
    user_files(|| {
        winrust_common::style::write_atomic_bytes(&ipc::sandbox_profile_dir().join("session"), b"1")?;
        ipc::write_sandbox_lease(clamped * 60)
    })?;
    if launch::executable_args(&trial_exe_path(), &["--sandbox", &clamped.to_string()]) {
        for _ in 0..100 {
            if bar_window_pid().is_some_and(trial_pid) {
                if open_studio { ipc::request_open_studio(ipc::StudioAnchor::Overview); }
                return Ok(tf!(
                    "Песочница запущена на {} мин.",
                    "Sandbox trial started for {} min.",
                    zh: "沙盒试用已启动（{} 分钟）。", clamped
                ));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
    // Never delete the executable or profile while startup might still be in progress.
    Err(t!("Запуск не подтверждён. Повторите остановку.", "Trial startup could not be verified. Go back and retry Stop Trial.", zh: "无法确认试用启动。请返回主界面重试停止试用。").into())
}

/// Verify both process exit and Explorer's taskbar before removing the lease.
/// An expired lease, or even a missing lease after WM_DESTROY, proves neither.
fn stop_and_verify() -> Result<(), String> {
    let exe = trial_exe_path();
    let (pids, other) = instances();
    if other { return Err(conflict()); }
    let evidence = !pids.is_empty() || exe.is_file() || ipc::sandbox_lease_path().is_file() || ipc::sandbox_profile_dir().is_dir();
    if !pids.is_empty() {
        ipc::request_stop_sandbox();
        // Let a pending Studio save finish, including its 10-second lock timeout.
        let saving = ipc::sandbox_profile_dir().join("saving");
        for tick in 0..120 {
            if !pids.iter().copied().any(trial_pid) { break; }
            if tick >= 15 && !saving.try_exists().unwrap_or(true) { break; }
            thread::sleep(Duration::from_millis(100));
        }
        let (left, other) = instances();
        if other { return Err(conflict()); }
        if !left.is_empty() && saving.try_exists().unwrap_or(true) {
            return Err(t!(
                "Сохранение не завершено. Повторите попытку позже.",
                "Studio is still saving changes. Retry after saving finishes.",
                zh: "Studio 仍在保存设置。请等待保存完成后重试。"
            ).into());
        }
        for pid in left {
            if trial_pid(pid) { proc::kill(pid); }
        }
    }
    let mut restoring = false;
    for _ in 0..50 {
        match recovery_state() {
            Recovery::OtherInstance => return Err(conflict()),
            Recovery::WaitForExit => {}
            Recovery::Restore if evidence && !restoring => {
                // Recreate a missing binary from our own payload. Never launch it elevated.
                write_payload()?;
                if !launch::executable_args(&exe, &["--restore", "--sandbox"]) { break; }
                restoring = true;
            }
            Recovery::Restore if !evidence => break,
            Recovery::Restore => {}
            Recovery::Verified => {
                if evidence {
                    user_files(|| match fs::remove_file(ipc::sandbox_lease_path()) {
                        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                        result => result,
                    })?;
                    ipc::set_sandbox_duration_secs(0);
                }
                return Ok(());
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(t!(
        "Не удалось проверить восстановление панели Windows. Повторите остановку.",
        "Could not verify trial exit and Explorer taskbar visibility. Trial files were kept. Retry Stop Trial.",
        zh: "无法确认试用已退出且资源管理器任务栏可见。已保留试用文件，请返回主界面重试停止试用。"
    ).into())
}

pub(crate) fn stop_trial() -> Result<String, String> {
    discard_trial(None)
}

pub(crate) fn discard_trial(expected: Option<TrialSnapshot>) -> Result<String, String> {
    let _lock = profile_lock()?;
    if expected.is_some() { check_trial(expected)?; }
    stop_and_verify()?;
    let stopped = snapshot(false)?;
    if expected.is_some_and(|seen| seen != stopped) { return Err(changed()); }
    if expected.is_none() && stopped.needs_review() {
        return Ok(t!(
            "Панель Windows восстановлена. Проверьте настройки в Studio (try --resume).",
            "Windows taskbar restored. Trial files kept after a save error. Review with try --resume.",
            zh: "已恢复 Windows 任务栏。因保存异常，试用文件已保留，请用 try --resume 重新核对。"
        ).into());
    }
    cleanup()?;
    Ok(t!(
        "Песочница остановлена, панель задач Windows восстановлена.",
        "Sandbox trial stopped and Windows taskbar restored.",
        zh: "沙盒试用已停止，Windows 任务栏已恢复。"
    ).into())
}

/// A countdown tick is not a request to discard edits. Recheck on the worker:
/// the window may have disappeared during promotion in another Setup window.
pub(crate) fn verify_trial_end() -> Result<(), String> {
    let _lock = profile_lock()?;
    if bar_dir().join("topbar.exe").is_file() { return Ok(()); }
    let lease = ipc::read_sandbox_lease_remaining_secs();
    if lease != Some(0) && !instances().0.is_empty() {
        // The normal shutdown removes its lease just before destroying the window.
        for _ in 0..15 {
            thread::sleep(Duration::from_millis(100));
            if instances().0.is_empty() { break; }
        }
        if !instances().0.is_empty() { return Ok(()); }
    }
    stop_and_verify()
}

pub(crate) fn accept_saved(expected: TrialSnapshot) -> Result<(), String> {
    let _lock = profile_lock()?;
    check_trial(Some(expected))?;
    stop_and_verify()?;
    user_files(|| expected.accept_saved(&ipc::sandbox_profile_dir()))
}

pub(crate) fn promote_trial(expected: TrialSnapshot) -> Result<String, String> {
    let (operation, _trial_guard) = profile_lock()?;
    check_trial(Some(expected))?;
    if expected.preset.is_none() || expected.needs_review() { return Err(changed()); }
    ensure_save_succeeded()?;
    stop_and_verify()?;
    ensure_save_succeeded()?;
    if snapshot(false)? != expected { return Err(changed()); }
    let message = install::install_profile(&operation, None)?;
    if let Err(e) = cleanup() {
        return Ok(tf!("{} (очистка: {})", "{} (trial cleanup failed: {})", zh: "{}（清理试用文件失败：{}）", message, e));
    }
    Ok(message)
}

fn ensure_save_succeeded() -> Result<(), String> {
    let root = ipc::sandbox_profile_dir();
    let pending = || root.join("saving").try_exists().unwrap_or(true);
    for _ in 0..120 {
        if !pending() || !bar_window_pid().is_some_and(trial_pid) { break; }
        thread::sleep(Duration::from_millis(100));
    }
    if pending() || root.join("save-failed").try_exists().unwrap_or(true) {
        return Err(t!(
            "Проверьте настройки в Studio и подтвердите их в установщике.",
            "Trial save incomplete. Review changes in Studio and confirm the saved settings in Setup.",
            zh: "试用设置保存未完成。请在 Studio 中核对后，回到安装器确认已保存的设置。"
        ).into());
    }
    Ok(())
}

pub(crate) fn install_fresh(preset: WorkspacePreset) -> Result<String, String> {
    let (operation, _trial_guard) = profile_lock()?;
    if bar_dir().join("topbar.exe").try_exists().map_err(|e| e.to_string())?
        || active_trial_remaining().is_some() || user_files(|| ipc::sandbox_profile_dir().try_exists())? {
        return Err(changed());
    }
    install::install_profile(&operation, Some(preset))
}
