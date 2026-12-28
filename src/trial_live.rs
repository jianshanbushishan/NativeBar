//! Live process/payload orchestration for the 15-minute zero-registry sandbox trial.

use crate::{PAYLOAD, bar_dir, disk_payload, trial::clamp_trial_mins};
use std::{fs, path::PathBuf, thread, time::Duration};
use winrust_common::{ipc, launch, proc, t, tf};

fn trial_exe_path() -> PathBuf {
    ipc::sandbox_trial_dir().join("topbar.exe")
}

pub(crate) fn active_trial_remaining() -> Option<u64> {
    ipc::read_sandbox_lease_remaining_secs().filter(|&s| s > 0)
}

fn write_trial_binary(exe: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let dir = exe.parent().ok_or_else(|| "invalid trial dir".to_string())?;
    let owned = exe.to_path_buf();
    let dir_owned = dir.to_path_buf();
    let res = launch::as_user(|| {
        fs::create_dir_all(&dir_owned).map_err(|e| e.to_string())?;
        fs::write(&owned, bytes).map_err(|e| e.to_string())
    });
    match res {
        Some(Ok(())) => Ok(()),
        Some(Err(e)) => Err(e),
        None => {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            fs::write(exe, bytes).map_err(|e| e.to_string())
        }
    }
}

fn write_lease(secs: u64) -> Result<(), String> {
    let res = launch::as_user(|| ipc::write_sandbox_lease(secs).map_err(|e| e.to_string()));
    match res {
        Some(r) => r,
        None => ipc::write_sandbox_lease(secs).map_err(|e| e.to_string()),
    }
}

fn find_trial_pids(exe: &std::path::Path) -> Vec<u32> {
    let want = exe.to_string_lossy().to_lowercase();
    proc::pids("topbar.exe")
        .into_iter()
        .filter(|&pid| proc::exe_path(pid).is_some_and(|p| p.to_lowercase() == want))
        .collect()
}

/// Starts a strictly zero-registry sandbox session without modifying Program Files, HKCU/HKLM, or tasks.
pub(crate) fn start_trial(mins: u64) -> Result<String, String> {
    if bar_dir().join("topbar.exe").is_file() {
        return Err(t!(
            "topbar уже установлен: песочница доступна только до установки.",
            "topbar is already installed; sandbox trial is only for fresh systems.",
            zh: "topbar 已安装；零注册表沙盒试用仅适用于未安装状态。"
        ).into());
    }
    let clamped = clamp_trial_mins(mins);
    let exe = trial_exe_path();
    let bytes: Vec<u8> = match disk_payload().map(|d| d.join("topbar.exe")).filter(|p| p.is_file()) {
        Some(src) => fs::read(&src).map_err(|e| format!("{}: {e}", src.display()))?,
        None => PAYLOAD
            .iter()
            .find(|(n, _)| *n == "topbar.exe")
            .map(|(_, b)| b.to_vec())
            .ok_or_else(|| t!("нет topbar.exe в сборке", "topbar.exe is missing from the build", zh: "构建中缺少 topbar.exe").to_string())?,
    };
    if !find_trial_pids(&exe).is_empty() {
        let _ = stop_trial();
    }
    write_trial_binary(&exe, &bytes)?;
    write_lease(clamped * 60)?;
    let arg = clamped.to_string();
    if !launch::executable_args(&exe, &["--sandbox", &arg]) {
        ipc::clear_sandbox_lease();
        return Err(t!(
            "Не удалось запустить topbar.exe в режиме песочницы.",
            "Failed to launch topbar.exe in sandbox mode.",
            zh: "无法以沙盒模式启动 topbar.exe。"
        ).into());
    }
    Ok(tf!(
        "Песочница запущена на {} мин (без записи в реестр).",
        "Sandbox trial started for {} min (zero registry writes).",
        zh: "沙盒试用已启动（{} 分钟，零注册表写入）。",
        clamped
    ))
}

/// Gracefully stops any active sandbox `topbar.exe`, waits up to 1.5 s, restores the stock
/// Windows taskbar if the process had to be killed, clears the lease, and removes the trial folder.
pub(crate) fn stop_trial() -> Result<String, String> {
    let exe = trial_exe_path();
    ipc::request_stop_sandbox();
    for _ in 0..15 {
        if ipc::read_sandbox_lease_remaining_secs().is_none() && find_trial_pids(&exe).is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let leftover = find_trial_pids(&exe);
    if !leftover.is_empty() {
        for pid in leftover {
            proc::kill(pid);
        }
        thread::sleep(Duration::from_millis(200));
        if exe.is_file() {
            let _ = launch::executable_args(&exe, &["--restore"]);
        }
    }
    ipc::clear_sandbox_lease();
    let dir = ipc::sandbox_trial_dir();
    if dir.exists() {
        let _ = launch::as_user(|| fs::remove_dir_all(&dir));
        let _ = fs::remove_dir_all(&dir);
    }
    Ok(t!(
        "Песочница остановлена, панель задач Windows восстановлена.",
        "Sandbox trial stopped and Windows taskbar restored.",
        zh: "沙盒试用已停止，Windows 任务栏已恢复。"
    ).into())
}
