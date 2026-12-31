//! Command line: list / install / update / uninstall / rollback / try.
use crate::*;

mod list;
mod preview;

fn preview_usage() -> &'static str {
    t!("Usage: NativeBar-Admin install <plugin>...|all --dry-run --json", "用法：NativeBar-Admin install <plugin>...|all --dry-run --json")
}

fn plugin_index(name: &str) -> Option<usize> {
    PLUGINS.iter().position(|p| p.name == name)
}

fn install_indices<'a>(names: &[&'a str]) -> Result<Vec<usize>, &'a str> {
    install_order(names, ready, plugin_index)
}

fn unknown_plugin(n: &str) -> String {
    tf!("unknown plugin: {n}", "未知插件：{n}")
}

fn install_preview(args: Result<preview::PreviewArgs<'_>, preview::PreviewError>) -> i32 {
    let req = match args {
        Ok(req) => req,
        Err(preview::PreviewError::Usage) => {
            eprintln!("{}", preview_usage());
            return 2;
        }
    };
    let indices = match install_indices(&req.names) {
        Ok(indices) => indices,
        Err(name) => {
            eprintln!("{}", unknown_plugin(name));
            return 2;
        }
    };
    let rows: Vec<(&str, &str)> = indices.into_iter().map(|i| {
        let plugin = &PLUGINS[i];
        let warning = if plugin.actions.is_some() { plugin.warn.get() } else { plugin.desc.get() };
        (plugin.name, warning)
    }).collect();
    let document = preview::json(rows);
    let mut stdout = std::io::stdout().lock();
    match writeln!(stdout, "{document}").and_then(|_| stdout.flush()) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{}", nativebar_common::tf!("Could not write the install preview: {error}", "无法输出安装预览：{error}"));
            1
        }
    }
}

pub(crate) fn cli(args: &[String]) -> i32 {
    // Explorer handles UAC and returns immediately to update-plugin.ps1. Keep
    // the machine-readable verdict independent of the localized human log.
    if let [verb, name, arg] = args && verb == "update" && name == "nativebar"
        && let Some(id) = arg.strip_prefix("--operation-id=")
    {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return 2;
        }
        let code = run_cli(&args[..2]);
        log(&format!("NATIVEBAR_UPDATE_RESULT id={id} plugin=nativebar code={code}"));
        return code;
    }
    run_cli(args)
}

fn run_cli(args: &[String]) -> i32 {
    let stdout_available = || {
        let output = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
        !output.is_null() && output != INVALID_HANDLE_VALUE
    };
    let redirected = stdout_available();
    if let Some(args) = preview::install_args(args) {
        if !redirected {
            unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
            if !stdout_available() {
                return 1;
            }
        }
        return install_preview(args);
    }
    let mut out: Box<dyn Write> = if redirected {
        Box::new(std::io::stdout())
    } else {
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
        nativebar_common::utf8_console();
        fs::OpenOptions::new().write(true).open("CONOUT$").map_or_else(|_| Box::new(std::io::sink()) as Box<dyn Write>, |f| Box::new(f))
    };
    let mut say = |s: &str| {
        let _ = writeln!(out, "{s}");
    };
    let yes = args.iter().any(|a| a == "--yes");
    let lang_arg = args.iter().enumerate().find_map(|(i, a)| match a.strip_prefix("--lang=") {
        Some(v) => Some(v.to_string()),
        None if a == "--lang" => args.get(i + 1).cloned(),
        None => None,
    });
    let mut words: Vec<&str> = Vec::new();
    let mut skip = false;
    for a in args {
        if skip {
            skip = false;
        } else if a == "--yes" || a.starts_with("--lang=") {
            continue;
        } else if a == "--lang" {
            skip = true;
        } else {
            words.push(a.as_str());
        }
    }
    if let Some(code) = &lang_arg && words.as_slice() != ["recover"] {
        let _operation = match begin_operation() {
            Ok(guard) => guard,
            Err(e) => { say(&e); return 1; }
        };
        let l = i18n::Lang::parse(code);
        i18n::set_lang(l);
        say(&tf!("Language: {}", "语言：{}", l.name()));
    }
    let usage = t!("usage: NativeBar-Admin list | try [minutes|--stop|--resume] | recover | install <plugin>...|all --yes | update <plugin>|all | uninstall <plugin> | rollback --yes [--settings] [--lang en|zh]", "用法：NativeBar-Admin list | try [分钟|--stop|--resume] | recover | install <插件>...|all --yes | update <插件>|all | uninstall <插件> | rollback --yes [--settings] [--lang en|zh]");
    if let Some(parsed) = crate::trial::parse_try_args(words.as_slice()) {
        return match parsed {
            Ok(crate::trial::TrialCmd::Start(mins)) => match crate::trial_live::start_trial(mins) {
                Ok(m) => { say(&m); 0 }
                Err(e) => { say(&tf!("error: {e}", "错误：{e}")); 1 }
            },
            Ok(crate::trial::TrialCmd::Stop) => match crate::trial_live::stop_trial() {
                Ok(m) => { say(&m); 0 }
                Err(e) => { say(&tf!("error: {e}", "错误：{e}")); 1 }
            },
            Ok(crate::trial::TrialCmd::Resume) => match crate::trial_live::resume_trial() {
                Ok(m) => { say(&m); 0 }
                Err(e) => { say(&tf!("error: {e}", "错误：{e}")); 1 }
            },
            Err(u) => { say(u); 2 }
        };
    }
    if matches!(words.first(), Some(&("install" | "update" | "uninstall" | "rollback")))
        && let Err(e) = require_clean() {
        say(&e);
        return 1;
    }
    let result = match words.as_slice() {
        ["recover"] => recover_install(),
        ["list"] => {
            let rows: Vec<(&str, &str)> = PLUGINS.iter().map(|p| {
                let status = if p.actions.is_none() {
                    t!("stub", "占位")
                } else if (p.installed)() {
                    t!("installed", "已安装")
                } else {
                    t!("not installed", "未安装")
                };
                (p.name, status)
            }).collect();
            for line in list::format_rows(&rows) {
                say(&line);
            }
            return 0;
        }
        ["install", names @ ..] if !names.is_empty() => {
            let idx = match install_indices(names) {
                Ok(indices) => indices,
                Err(name) => return { say(&unknown_plugin(name)); 2 },
            };
            if !yes {
                for &i in &idx {
                    say(&format!("{}: {}", PLUGINS[i].name, PLUGINS[i].warn.get()));
                }
                return { say(t!("Nothing changed. Repeat with --yes to install.", "没有任何更改。请加上 --yes 重新执行以安装。")); 2 };
            }
            let mut failed = false;
            for i in idx {
                if (PLUGINS[i].installed)() {
                    say(&tf!("{} is already installed", "{} 已经安装", PLUGINS[i].name));
                    continue;
                }
                match install_plugin(i) {
                    Ok(m) => say(&m),
                    Err(e) => {
                        failed = true;
                        say(&tf!("error: {0}: {1}", "错误：{0}：{1}", PLUGINS[i].name, e));
                    }
                }
            }
            return if failed { 1 } else { 0 };
        }
        ["update", "all"] => {
            let mut failed = false;
            for i in updatable_all((0..PLUGINS.len()).map(|i| (i, PLUGINS[i].actions.is_some(), (PLUGINS[i].installed)()))) {
                match update_plugin(i, None) {
                    Ok(m) => say(&m),
                    Err(e) => {
                        failed = true;
                        say(&tf!("error: {0}: {1}", "错误：{0}：{1}", PLUGINS[i].name, e));
                    }
                }
            }
            return if failed { 1 } else { 0 };
        }
        ["update", n] => match plugin_index(n) {
            None => return { say(&unknown_plugin(n)); 2 },
            Some(i) if !(PLUGINS[i].installed)() => return { say(&tf!("{n} is not installed (use install)", "{n} 未安装（请使用 install）")); 2 },
            Some(i) => update_plugin(i, None),
        },
        ["uninstall", n] => match plugin_index(n) {
            None => return { say(&unknown_plugin(n)); 2 },
            Some(i) if !(PLUGINS[i].installed)() && !leftovers(n) => return { say(&tf!("{n} is not installed", "{n} 未安装")); 0 },
            Some(i) => uninstall_plugin(i),
        },
        ["rollback"] if yes => rollback(Settings::Keep),
        ["rollback", "--settings"] if yes => rollback(Settings::Delete),
        ["rollback", "--ask"] if yes => rollback(Settings::Ask),
        ["rollback"] => return { say(t!("Removes every installed plugin. Repeat with --yes.", "会移除所有已安装的插件。请加上 --yes 重新执行。")); 2 },
        _ => return { say(usage); say(preview_usage()); 2 },
    };
    match result {
        Ok(m) => { say(&m); 0 }
        Err(e) => { say(&tf!("error: {e}", "错误：{e}")); 1 }
    }
}
