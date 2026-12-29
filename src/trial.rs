//! Pure helpers and unit tests for the 15-minute zero-registry sandbox trial (`[[test]] trial-sandbox`).
//! Live payload/process orchestration lives in `src/trial_live.rs`.

pub(crate) const DEFAULT_TRIAL_MINS: u64 = 15;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrialCmd {
    Start(u64),
    Stop,
}

/// Clamps trial durations to `1..=60` minutes.
pub(crate) fn clamp_trial_mins(mins: u64) -> u64 {
    mins.clamp(1, 60)
}

/// Parses `try`, `try <minutes>`, or `try --stop`. Returns `None` when the command is not `try`.
pub(crate) fn parse_try_args(words: &[&str]) -> Option<Result<TrialCmd, &'static str>> {
    match words {
        ["try"] => Some(Ok(TrialCmd::Start(DEFAULT_TRIAL_MINS))),
        ["try", "--stop"] => Some(Ok(TrialCmd::Stop)),
        ["try", arg] => match arg.parse::<u64>() {
            Ok(m) => Some(Ok(TrialCmd::Start(clamp_trial_mins(m)))),
            Err(_) => Some(Err("usage: plugin-launcher try [1..60 | --stop]")),
        },
        ["try", ..] => Some(Err("usage: plugin-launcher try [1..60 | --stop]")),
        _ => None,
    }
}

/// Formats remaining sandbox seconds as `MM:SS`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn format_countdown(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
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
    fn parses_try_subcommands_and_clamps_duration() {
        assert_eq!(parse_try_args(&["list"]), None);
        assert_eq!(parse_try_args(&["try"]), Some(Ok(TrialCmd::Start(DEFAULT_TRIAL_MINS))));
        assert_eq!(parse_try_args(&["try", "--stop"]), Some(Ok(TrialCmd::Stop)));
        assert_eq!(parse_try_args(&["try", "25"]), Some(Ok(TrialCmd::Start(25))));
        assert_eq!(parse_try_args(&["try", "0"]), Some(Ok(TrialCmd::Start(1))));
        assert_eq!(parse_try_args(&["try", "999"]), Some(Ok(TrialCmd::Start(60))));
        assert!(matches!(parse_try_args(&["try", "abc"]), Some(Err(_))));
        assert!(matches!(parse_try_args(&["try", "10", "extra"]), Some(Err(_))));
    }

    #[test]
    fn formats_countdown_as_mm_ss() {
        assert_eq!(format_countdown(900), "15:00");
        assert_eq!(format_countdown(59), "00:59");
        assert_eq!(format_countdown(0), "00:00");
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
