//! Trial state and unit tests for the 15-minute zero-registry sandbox (`[[test]] trial-sandbox`).
//! Live payload/process orchestration lives in `src/trial_live.rs`.
use std::{fs, io, path::Path, time::SystemTime};
use winrust_common::profile::WorkspacePreset;

pub(crate) const DEFAULT_TRIAL_MINS: u64 = 15;

/// Only a display estimate. Expiry, stopping and promotion always recheck
/// the real lease and window owner on a worker.
pub(crate) fn display_remaining(deadline: u64, now: u64) -> u64 {
    deadline.saturating_sub(now)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recovery {
    OtherInstance,
    WaitForExit,
    Restore,
    Verified,
}

/// A lease describes the deadline only. It cannot attest to either process
/// ownership or Explorer visibility, especially after a crash.
pub(crate) fn recovery(trial: bool, other: bool, stock_visible: bool) -> Recovery {
    match (trial, other, stock_visible) {
        (_, true, _) => Recovery::OtherInstance,
        (true, _, _) => Recovery::WaitForExit,
        (_, _, false) => Recovery::Restore,
        _ => Recovery::Verified,
    }
}

/// Zero means a stopped/crashed or expired trial still needs attention.
pub(crate) fn trial_countdown(lease: Option<u64>, trial: bool, has_files: bool) -> Option<u64> {
    if trial {
        Some(lease.unwrap_or(0))
    } else {
        (lease.is_some() || has_files).then_some(0)
    }
}

/// Compare the session and failure observed by this Hub with the files after
/// acquiring both locks. A different Hub may have already resumed the trial.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TrialSnapshot {
    pub(crate) preset: Option<WorkspacePreset>,
    ready: Option<SystemTime>,
    session: Option<SystemTime>,
    failed: Option<SystemTime>,
    interrupted: Option<SystemTime>,
}

fn modified(path: &Path) -> io::Result<Option<SystemTime>> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => meta.modified().map(Some),
        Ok(_) => Err(io::Error::new(io::ErrorKind::InvalidData, path.display().to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

impl TrialSnapshot {
    #[cfg(test)]
    pub(crate) fn sample(preset: WorkspacePreset, review: bool) -> Self {
        Self { preset: Some(preset), failed: review.then_some(SystemTime::UNIX_EPOCH), ..Self::default() }
    }

    pub(crate) fn read(root: &Path, running: bool) -> io::Result<Self> {
        let path = root.join("ready");
        let ready = modified(&path)?;
        let preset = if ready.is_some() && fs::metadata(&path)?.len() <= 64 {
            WorkspacePreset::parse(&fs::read_to_string(path)?)
        } else { None };
        Ok(Self {
            preset, ready,
            session: modified(&root.join("session"))?,
            failed: modified(&root.join("save-failed"))?,
            // A live worker owns this marker until it completes.
            interrupted: if running { None } else { modified(&root.join("saving"))? },
        })
    }

    pub(crate) fn needs_review(self) -> bool {
        self.failed.is_some() || self.interrupted.is_some()
    }

    pub(crate) fn failure_changed(self, root: &Path) -> bool {
        modified(&root.join("save-failed")).is_ok_and(|value| value != self.failed)
    }

    /// Only after verified process exit. Preserve the old failure independently
    /// of the next worker's saving marker, even if that next write succeeds.
    pub(crate) fn retain_interrupted(self, root: &Path) -> io::Result<()> {
        if self.interrupted.is_some() {
            fs::rename(root.join("saving"), root.join("save-failed"))?;
        }
        Ok(())
    }

    /// Explicit Hub action, separate from both resuming and promoting. If
    /// interrupted between removals, the remaining marker still blocks install.
    pub(crate) fn accept_saved(self, root: &Path) -> io::Result<()> {
        if !self.needs_review() || self.preset.is_none() || Self::read(root, false)? != self {
            return Err(io::Error::other(winrust_common::t!(
                "Песочница изменилась. Повторите проверку.", "Trial changed. Review it again.", zh: "试用状态已变更，请重新核对。"
            )));
        }
        if self.interrupted.is_some() { fs::remove_file(root.join("saving"))?; }
        if self.failed.is_some() { fs::remove_file(root.join("save-failed"))?; }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrialCmd {
    Start(u64),
    Resume,
    Stop,
}

/// Clamps trial durations to `1..=60` minutes.
pub(crate) fn clamp_trial_mins(mins: u64) -> u64 {
    mins.clamp(1, 60)
}

/// Returns `None` when the command is not `try`.
pub(crate) fn parse_try_args(words: &[&str]) -> Option<Result<TrialCmd, &'static str>> {
    const USAGE: &str = "usage: plugin-launcher try [1..60 | --resume | --stop]";
    match words {
        ["try"] => Some(Ok(TrialCmd::Start(DEFAULT_TRIAL_MINS))),
        ["try", "--resume"] => Some(Ok(TrialCmd::Resume)),
        ["try", "--stop"] => Some(Ok(TrialCmd::Stop)),
        ["try", arg] => match arg.parse::<u64>() {
            Ok(m) => Some(Ok(TrialCmd::Start(clamp_trial_mins(m)))),
            Err(_) => Some(Err(USAGE)),
        },
        ["try", ..] => Some(Err(USAGE)),
        _ => None,
    }
}

/// Transparent System Touch Audit lines shown in the Hub and CLI docs.
pub(crate) fn touch_audit_lines(program_files: &str, program_data: &str) -> Vec<String> {
    let pf = program_files.trim_end_matches('\\');
    let pd = program_data.trim_end_matches('\\');
    vec![
        format!(r"{pf}\topbar\topbar.exe, reshell.exe"),
        format!(r"{pd}\WinRust\style.txt, lang.txt, shortcuts.txt, autodark.txt"),
        winrust_common::t!("Вход в систему: topbar (обычные права по умолчанию), reshell", "Logon tasks: topbar (standard by default), reshell (watchdog)", zh: "登录任务：topbar（默认普通权限）、reshell（崩溃恢复）", tw: "登入工作：topbar（預設一般權限）、reshell（當機復原）").to_string(),
        "Sandbox Trial (try): 0 registry keys, 0 Program Files, 0 scheduled tasks".to_string(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_uses_wall_time_across_the_final_second_and_sleep() {
        assert_eq!(display_remaining(1000, 999), 1);
        assert_eq!(display_remaining(1000, 1000), 0);
        assert_eq!(display_remaining(1000, 4500), 0);
        assert_eq!(display_remaining(1000, 100), 900);
    }

    #[test]
    fn interrupted_save_survives_reopen_and_requires_explicit_acknowledgement() {
        assert!(TrialSnapshot::sample(WorkspacePreset::DevTopbar, true).needs_review());
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/trial-review-{}", std::process::id()));
        fs::create_dir_all(root.join("user")).unwrap();
        fs::write(root.join("ready"), "dev-topbar").unwrap();
        fs::write(root.join("user/app.txt"), "edited").unwrap();
        fs::write(root.join("saving"), "1").unwrap();
        let read = |live| TrialSnapshot::read(&root, live).unwrap();
        assert!(!read(true).needs_review());
        let interrupted = read(false);
        assert!(interrupted.needs_review());
        interrupted.retain_interrupted(&root).unwrap();
        assert!(interrupted.failure_changed(&root));
        assert!(interrupted.accept_saved(&root).is_err());
        let saved = read(false);
        assert_eq!(saved.preset, Some(WorkspacePreset::DevTopbar));
        assert!(read(true).needs_review());
        fs::write(root.join("session"), "1").unwrap();
        assert!(saved.accept_saved(&root).is_err());
        fs::write(root.join("saving"), "1").unwrap();
        assert!(read(true).accept_saved(&root).is_err());
        read(false).accept_saved(&root).unwrap();
        assert!(!read(false).needs_review());
        assert_eq!(fs::read(root.join("user/app.txt")).unwrap(), b"edited");
        assert!(read(false).accept_saved(&root).is_err());
        fs::remove_file(root.join("ready")).unwrap();
        fs::write(root.join("save-failed"), "1").unwrap();
        assert!(read(false).accept_saved(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_stale_lease_never_proves_the_trial_is_running_or_restored() {
        assert_eq!(trial_countdown(Some(90), true, true), Some(90));
        for lease in [None, Some(0), Some(90)] {
            assert_eq!(trial_countdown(lease, false, true), Some(0));
        }
        assert_eq!(trial_countdown(None, false, false), None);
        assert_eq!(trial_countdown(None, true, true), Some(0));
        assert_eq!(recovery(true, false, true), Recovery::WaitForExit);
        assert_eq!(recovery(false, false, false), Recovery::Restore);
        assert_eq!(recovery(false, false, true), Recovery::Verified);
        for trial in [false, true] {
            for visible in [false, true] {
                assert_eq!(recovery(trial, true, visible), Recovery::OtherInstance);
            }
        }
    }

    #[test]
    fn parses_try_subcommands_and_clamps_duration() {
        assert_eq!(parse_try_args(&["list"]), None);
        assert_eq!(parse_try_args(&["try"]), Some(Ok(TrialCmd::Start(DEFAULT_TRIAL_MINS))));
        assert_eq!(parse_try_args(&["try", "--stop"]), Some(Ok(TrialCmd::Stop)));
        assert_eq!(parse_try_args(&["try", "--resume"]), Some(Ok(TrialCmd::Resume)));
        assert!(matches!(parse_try_args(&["try", "--resume", "15"]), Some(Err(_))));
        assert_eq!(parse_try_args(&["try", "25"]), Some(Ok(TrialCmd::Start(25))));
        assert_eq!(parse_try_args(&["try", "0"]), Some(Ok(TrialCmd::Start(1))));
        assert_eq!(parse_try_args(&["try", "999"]), Some(Ok(TrialCmd::Start(60))));
        assert!(matches!(parse_try_args(&["try", "abc"]), Some(Err(_))));
        assert!(matches!(parse_try_args(&["try", "10", "extra"]), Some(Err(_))));
    }

    #[test]
    fn touch_audit_lists_program_files_program_data_and_tasks() {
        let lines = touch_audit_lines(r"C:\Program Files\", r"C:\ProgramData\");
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains(r"C:\Program Files\topbar\topbar.exe"));
        assert!(lines[1].contains(r"C:\ProgramData\WinRust\"));
        assert!(lines[2].contains("topbar") && lines[2].contains("reshell"));
        assert!(lines[3].contains("0 registry"));
    }
}
