//! Read-only install preview arguments and JSON output.
use std::fmt::Write;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PreviewArgs<'a> {
    pub(crate) names: Vec<&'a str>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PreviewError {
    Usage,
}

/// None means this is an ordinary command. Either preview flag claims the command,
/// so an invalid preview cannot fall through to an install or a settings write.
pub(crate) fn install_args(args: &[String]) -> Option<Result<PreviewArgs<'_>, PreviewError>> {
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let dry_run = has("--dry-run");
    let json = has("--json");
    if !dry_run && !json {
        return None;
    }

    let [command, rest @ ..] = args else { return Some(Err(PreviewError::Usage)) };
    if command != "install" || !dry_run || !json {
        return Some(Err(PreviewError::Usage));
    }

    let mut names = Vec::new();
    for arg in rest {
        let arg = arg.as_str();
        if matches!(arg, "--dry-run" | "--json") {
            continue;
        }
        if arg.starts_with('-') {
            return Some(Err(PreviewError::Usage));
        }
        names.push(arg);
    }

    Some(if names.is_empty() {
        Err(PreviewError::Usage)
    } else {
        Ok(PreviewArgs { names })
    })
}

pub(crate) fn json<'a>(components: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut out = String::from("{\"components\":[");
    for (index, (name, warning)) in components.into_iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        write!(out, "{{\"order\":{},\"name\":", index + 1).unwrap();
        json_string(&mut out, name);
        out.push_str(",\"warning\":");
        json_string(&mut out, warning);
        out.push('}');
    }
    out.push_str("]}");
    out
}

fn json_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0}'..='\u{1f}' => write!(out, "\\u{:04x}", u32::from(ch)).unwrap(),
            _ => out.push(ch),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_flags_never_fall_through_to_normal_commands() {
        let args = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        assert!(install_args(&args(&["install", "all", "--yes"])).is_none());
        assert_eq!(
            install_args(&args(&["install", "--dry-run", "nativebar", "--json"])),
            Some(Ok(PreviewArgs { names: vec!["nativebar"] })),
        );
        for words in [
            &["install", "all", "--json", "--yes"][..],
            &["install", "all", "--dry-run", "--yes"],
            &["install", "all", "--dry-run", "--json", "--yes"],
            &["install", "all", "--dry-run", "--json", "--lang", "ja"],
            &["install", "--dry-run", "--json"],
            &["rollback", "--dry-run", "--json", "--yes"],
        ] {
            assert_eq!(install_args(&args(words)), Some(Err(PreviewError::Usage)));
        }
    }

    #[test]
    fn json_keeps_component_order_and_escapes_warnings() {
        assert_eq!(
            json([("nativebar", "Hide the taskbar."), ("other", "\"変更\"\tC:\\Temp\n\u{000b}")]),
            r#"{"components":[{"order":1,"name":"nativebar","warning":"Hide the taskbar."},{"order":2,"name":"other","warning":"\"変更\"\u0009C:\\Temp\u000a\u000b"}]}"#,
        );
    }
}
