//! Running component staleness detection and restart helpers.
use super::{component_label, installed_components};
use crate::tf;
use std::{fs, path::{Path, PathBuf}};

/// Runtime status of an installed WinRust component relative to running processes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompState {
    UpToDate,
    RestartNeeded,
}

/// Returns the executable paths belonging to a component id under `%ProgramFiles%`.
pub fn component_exe_paths(id: &str) -> Vec<PathBuf> {
    let pf = PathBuf::from(crate::launch::program_files_dir());
    match id {
        "topbar" => vec![pf.join(r"topbar\topbar.exe"), pf.join(r"topbar\reshell.exe")],
        _ => vec![],
    }
}

pub fn matches_exe_or_old(proc_path_lower: &str, target_lower: &str) -> bool {
    proc_path_lower == target_lower || proc_path_lower.starts_with(&format!("{target_lower}.old"))
}

pub fn is_running_stale(proc_path_lower: &str, target_lower: &str, created_100ns: Option<u64>, file_mtime_100ns: Option<u64>) -> bool {
    if proc_path_lower.starts_with(&format!("{target_lower}.old")) {
        return true;
    }
    if proc_path_lower == target_lower {
        if let (Some(c), Some(m)) = (created_100ns, file_mtime_100ns) {
            return c.saturating_add(10_000_000) < m;
        }
    }
    false
}

fn file_mtime_100ns(path: &Path) -> Option<u64> {
    use std::os::windows::fs::MetadataExt;
    fs::metadata(path).ok().map(|m| m.last_write_time())
}

fn process_created_100ns(pid: u32) -> Option<u64> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let (mut created, mut exit, mut kern, mut user): (FILETIME, FILETIME, FILETIME, FILETIME) = std::mem::zeroed();
        let ok = GetProcessTimes(h, &mut created, &mut exit, &mut kern, &mut user) != 0;
        CloseHandle(h);
        ok.then_some(((created.dwHighDateTime as u64) << 32) | (created.dwLowDateTime as u64))
    }
}

/// Snapshot of running processes `(pid, lowercase_exe_path, created_100ns)`.
pub fn running_exe_snapshot() -> Vec<(u32, String, Option<u64>)> {
    crate::proc::list()
        .into_iter()
        .filter_map(|(pid, _)| {
            let p = crate::proc::exe_path(pid)?.to_lowercase();
            Some((pid, p, process_created_100ns(pid)))
        })
        .collect()
}

/// Returns the ids of installed components currently running an older (`.old*` or pre-update) binary.
pub fn stale_components(comps: &[(&'static str, &'static str)]) -> std::collections::HashSet<&'static str> {
    let procs = running_exe_snapshot();
    let mut out = std::collections::HashSet::new();
    for &(id, _) in comps {
        for path in component_exe_paths(id) {
            let target = path.to_string_lossy().to_lowercase();
            let mtime = file_mtime_100ns(&path);
            if procs.iter().any(|(_, p, created)| is_running_stale(p, &target, *created, mtime)) {
                out.insert(id);
                break;
            }
        }
    }
    out
}

/// Returns `(id, label, state)` for every installed component.
pub fn component_statuses() -> Vec<(&'static str, &'static str, CompState)> {
    let comps = installed_components();
    let stale = stale_components(&comps);
    comps
        .into_iter()
        .map(|(id, label)| {
            let st = if stale.contains(id) { CompState::RestartNeeded } else { CompState::UpToDate };
            (id, label, st)
        })
        .collect()
}

/// Restarts every stale running process belonging to `id` (skipping the current PID).
pub fn restart_stale_component(id: &str, run_task: impl Fn(&str) -> bool) -> Result<(), String> {
    let paths = component_exe_paths(id);
    if paths.is_empty() {
        return Ok(());
    }
    let my_pid = std::process::id();
    let procs = running_exe_snapshot();
    let mut killed_any = false;
    let mut relaunch: Vec<(PathBuf, Option<&'static str>)> = vec![];

    for path in &paths {
        let target = path.to_string_lossy().to_lowercase();
        let mtime = file_mtime_100ns(path);
        let stale_pids: Vec<u32> = procs
            .iter()
            .filter(|(pid, p, created)| *pid != my_pid && is_running_stale(p, &target, *created, mtime))
            .map(|(pid, _, _)| *pid)
            .collect();
        if stale_pids.is_empty() {
            continue;
        }
        for (pid, p, _) in &procs {
            if stale_pids.contains(pid) && matches_exe_or_old(p, &target) {
                crate::proc::kill(*pid);
                killed_any = true;
            }
        }
        if path.is_file() {
            let file_name = path.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let task = match file_name.as_str() {
                "topbar.exe" => Some("topbar"),
                "reshell.exe" => Some("reshell"),
                _ => None,
            };
            relaunch.push((path.clone(), task));
        }
    }

    if !killed_any {
        return Ok(());
    }
    std::thread::sleep(std::time::Duration::from_millis(250));

    for (exe, task) in relaunch {
        let started = task.is_some_and(&run_task);
        if !started {
            if matches!(task, Some("topbar")) {
                let _ = std::process::Command::new(&exe).spawn();
            } else {
                let _ = crate::launch::program(&exe.to_string_lossy());
            }
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    let still_procs = running_exe_snapshot();
    for path in &paths {
        let target = path.to_string_lossy().to_lowercase();
        let mtime = file_mtime_100ns(path);
        if still_procs.iter().any(|(pid, p, created)| *pid != my_pid && is_running_stale(p, &target, *created, mtime)) {
            return Err(tf!(
                "{} всё ещё запущен в старой версии",
                "{} is still running the old version", ar: "{} لا يزال يعمل بالإصدار القديم",
                ja: "{} は古いバージョンのまま実行中です",
                pt: "{} ainda está executando a versão antiga",
                zh: "{} 仍在运行旧版本",
                es: "{} sigue ejecutando la versión anterior",
                de: "{} läuft noch in der alten Version",
                fr: "{} exécute toujours l’ancienne version",
                tr: "{} hâlâ eski sürümü çalıştırıyor",
                tw: "{} 仍在執行舊版本",
                ko: "{}이(가) 아직 이전 버전으로 실행 중입니다", uk: "{} усе ще працює у старій версії", pl: "{} nadal działa w starej wersji",
                component_label(id)
            ));
        }
    }
    Ok(())
}

/// Restarts all stale installed components.
pub fn restart_all_stale_components(run_task: impl Fn(&str) -> bool) -> Result<usize, String> {
    let comps = installed_components();
    let stale = stale_components(&comps);
    let mut restarted = 0;
    let mut errs = vec![];
    for (id, _) in comps {
        if stale.contains(id) {
            match restart_stale_component(id, &run_task) {
                Ok(()) => restarted += 1,
                Err(e) => errs.push(e),
            }
        }
    }
    if errs.is_empty() { Ok(restarted) } else { Err(errs.join("; ")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topbar_component_tracks_topbar_and_reshell() {
        let pf = PathBuf::from(crate::launch::program_files_dir());
        assert_eq!(
            component_exe_paths("topbar"),
            vec![pf.join(r"topbar\topbar.exe"), pf.join(r"topbar\reshell.exe")]
        );
    }
}
