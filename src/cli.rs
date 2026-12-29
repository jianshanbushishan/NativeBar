//! Command line: list / install / update / uninstall / rollback / try.
use crate::*;

mod list;
mod preview;

fn preview_usage() -> &'static str {
    t!("Usage: plugin-launcher install <plugin>...|all --dry-run --json", "Usage: plugin-launcher install <plugin>...|all --dry-run --json", tw: "用法：plugin-launcher install <外掛程式>...|all --dry-run --json", uk: "Використання: plugin-launcher install <plugin>...|all --dry-run --json", es: "Uso: plugin-launcher install <plugin>...|all --dry-run --json", de: "Verwendung: plugin-launcher install <plugin>...|all --dry-run --json", pl: "Użycie: plugin-launcher install <plugin>...|all --dry-run --json")
}

fn plugin_index(name: &str) -> Option<usize> {
    PLUGINS.iter().position(|p| p.name == name)
}

fn install_indices<'a>(names: &[&'a str]) -> Result<Vec<usize>, &'a str> {
    install_order(names, ready, plugin_index)
}

fn unknown_plugin(n: &str) -> String {
    tf!("неизвестный плагин: {n}", "unknown plugin: {n}", ar: "مكوّن إضافي غير معروف: {n}", ja: "不明なプラグイン: {n}", pt: "plugin desconhecido: {n}", zh: "未知插件：{n}", es: "plugin desconocido: {n}", de: "unbekanntes Plugin: {n}", fr: "composant inconnu : {n}", tr: "bilinmeyen plugin(sanırım): {n}", tw: "未知的外掛程式：{n}", uk: "невідомий плагін: {n}", pl: "nieznana wtyczka: {n}")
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
            eprintln!("{}", winrust_common::tf!("Could not write the install preview: {error}", "Could not write the install preview: {error}", ar: "تعذر كتابة معاينة التثبيت: {error}", tw: "無法輸出安裝預覽：{error}", uk: "Не вдалося записати попередній перегляд установлення: {error}", es: "No se pudo escribir la vista previa de instalación: {error}", de: "Installationsvorschau konnte nicht geschrieben werden: {error}", pl: "Nie udało się zapisać podglądu instalacji: {error}"));
            1
        }
    }
}

pub(crate) fn cli(args: &[String]) -> i32 {
    // Explorer handles UAC and returns immediately to update-plugin.ps1. Keep
    // the machine-readable verdict independent of the localized human log.
    if let [verb, name, arg] = args && verb == "update" && name == "topbar"
        && let Some(id) = arg.strip_prefix("--operation-id=")
    {
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return 2;
        }
        let code = run_cli(&args[..2]);
        log(&format!("WINRUST_UPDATE_RESULT id={id} plugin=topbar code={code}"));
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
        winrust_common::utf8_console();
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
        say(&tf!("Язык: {}", "Language: {}", ar: "اللغة: {}", ja: "言語: {}", pt: "Idioma: {}", zh: "语言：{}", es: "Idioma: {}", de: "Sprache: {}", fr: "Langue\u{00a0}: {}", tr: "Dil: {}", tw: "語言：{}", ko: "언어: {}", uk: "Мова: {}", pl: "Język: {}", l.name()));
    }
    let usage = t!("использование: plugin-launcher list | try [минуты|--stop|--resume] | recover | install <плагин>...|all --yes | update <плагин>|all | uninstall <плагин> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", "usage: plugin-launcher list | try [minutes|--stop|--resume] | recover | install <plugin>...|all --yes | update <plugin>|all | uninstall <plugin> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", ar: "الاستخدام: plugin-launcher list | try [minutes|--stop|--resume] | recover | install <plugin>...|all --yes | update <plugin>|all | uninstall <plugin> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", ja: "使い方: plugin-launcher list | try [minutes|--stop|--resume] | recover | install <プラグイン>...|all --yes | update <プラグイン>|all | uninstall <プラグイン> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", pt: "uso: plugin-launcher list | try [minutes|--stop|--resume] | recover | install <plugin>...|all --yes | update <plugin>|all | uninstall <plugin> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", zh: "用法：plugin-launcher list | try [分钟|--stop|--resume] | recover | install <插件>...|all --yes | update <插件>|all | uninstall <插件> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", es: "uso: plugin-launcher list | try [minutes|--stop|--resume] | recover | install <plugin>...|all --yes | update <plugin>|all | uninstall <plugin> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", de: "Verwendung: plugin-launcher list | try [minutes|--stop|--resume] | recover | install <Plugin>...|all --yes | update <Plugin>|all | uninstall <Plugin> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", tw: "用法：plugin-launcher list | try [分鐘|--stop|--resume] | recover | install <外掛程式>...|all --yes | update <外掛程式>|all | uninstall <外掛程式> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", uk: "використання: plugin-launcher list | try [minutes|--stop|--resume] | recover | install <плагін>...|all --yes | update <плагін>|all | uninstall <плагін> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]", pl: "użycie: plugin-launcher list | try [minutes|--stop|--resume] | recover | install <plugin>...|all --yes | update <plugin>|all | uninstall <plugin> | rollback --yes [--settings] [--lang en|ru|ja|pt|zh|cs|es|de|fr|tr|zh-TW|ko|uk|ar|pl]");
    if let Some(parsed) = crate::trial::parse_try_args(words.as_slice()) {
        return match parsed {
            Ok(crate::trial::TrialCmd::Start(mins)) => match crate::trial_live::start_trial(mins) {
                Ok(m) => { say(&m); 0 }
                Err(e) => { say(&tf!("ошибка: {e}", "error: {e}", zh: "错误：{e}")); 1 }
            },
            Ok(crate::trial::TrialCmd::Stop) => match crate::trial_live::stop_trial() {
                Ok(m) => { say(&m); 0 }
                Err(e) => { say(&tf!("ошибка: {e}", "error: {e}", zh: "错误：{e}")); 1 }
            },
            Ok(crate::trial::TrialCmd::Resume) => match crate::trial_live::resume_trial() {
                Ok(m) => { say(&m); 0 }
                Err(e) => { say(&tf!("ошибка: {e}", "error: {e}", zh: "错误：{e}")); 1 }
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
                    t!("заглушка", "stub", ar: "بديل مؤقت", ja: "未実装", pt: "esboço", zh: "占位", es: "provisional", de: "Platzhalter", fr: "non implémenté", tw: "預留位置", uk: "заглушка", pl: "atrapa")
                } else if (p.installed)() {
                    t!("установлен", "installed", ar: "مثبّت", ja: "インストール済み", pt: "instalado", zh: "已安装", es: "instalado", de: "installiert", fr: "installé", tr: "yüklendi", tw: "已安裝", uk: "установлено", pl: "zainstalowano")
                } else {
                    t!("не установлен", "not installed", ar: "غير مثبّت", ja: "未インストール", pt: "não instalado", zh: "未安装", es: "no instalado", de: "nicht installiert", fr: "non installé", tr: "yüklenmedi", tw: "未安裝", uk: "не встановлено", pl: "nie zainstalowano")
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
                return { say(t!("Ничего не изменено. Повторите с --yes, чтобы установить.", "Nothing changed. Repeat with --yes to install.", ar: "لم يتغير شيء. كرر الأمر مع --yes للتثبيت.", ja: "何も変更していません。--yes を付けてやり直してください。", pt: "Nada foi alterado. Repita com --yes para instalar.", zh: "没有任何更改。请加上 --yes 重新执行以安装。", es: "No se cambió nada. Repite con --yes para instalar.", de: "Nichts geändert. Zum Installieren mit --yes wiederholen.", fr: "Aucune modification. Relancez avec --yes pour installer.", tr: "Hiçbirşey değişikliğe uğramadı Lütfen indirmeyi --yes yazarak tekrar deneyin.", tw: "沒有任何變更。請加上 --yes 重新執行以安裝。", uk: "Нічого не змінено. Повторіть із --yes, щоб встановити.", pl: "Nic nie zmieniono. Powtórz z --yes, aby zainstalować.")); 2 };
            }
            let mut failed = false;
            for i in idx {
                if (PLUGINS[i].installed)() {
                    say(&tf!("{} уже установлен", "{} is already installed", ar: "{} مثبّت بالفعل", ja: "{} はインストール済みです", pt: "{} já está instalado", zh: "{} 已经安装", es: "{} ya está instalado", de: "{} ist bereits installiert", fr: "{} est déjà installé", tr: "{} zaten inik aslanım", tw: "{} 已經安裝", uk: "{} уже встановлено", pl: "{} jest już zainstalowany", PLUGINS[i].name));
                    continue;
                }
                match install_plugin(i) {
                    Ok(m) => say(&m),
                    Err(e) => {
                        failed = true;
                        say(&tf!("ошибка: {0}: {1}", "error: {0}: {1}", ar: "خطأ: {0}: {1}", ja: "エラー: {0}: {1}", pt: "erro: {0}: {1}", zh: "错误：{0}：{1}", es: "error: {0}: {1}", de: "Fehler: {0}: {1}", fr: "erreur : {0} : {1}", tr: "hata: {0}: {1}", tw: "錯誤：{0}：{1}", uk: "помилка: {0}: {1}", pl: "błąd: {0}: {1}", PLUGINS[i].name, e));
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
                        say(&tf!("ошибка: {0}: {1}", "error: {0}: {1}", ar: "خطأ: {0}: {1}", ja: "エラー: {0}: {1}", pt: "erro: {0}: {1}", zh: "错误：{0}：{1}", es: "error: {0}: {1}", de: "Fehler: {0}: {1}", fr: "erreur : {0} : {1}", tr: "hata: {0}: {1}", tw: "錯誤：{0}：{1}", uk: "помилка: {0}: {1}", pl: "błąd: {0}: {1}", PLUGINS[i].name, e));
                    }
                }
            }
            return if failed { 1 } else { 0 };
        }
        ["update", n] => match plugin_index(n) {
            None => return { say(&unknown_plugin(n)); 2 },
            Some(i) if !(PLUGINS[i].installed)() => return { say(&tf!("{n} не установлен (используйте install)", "{n} is not installed (use install)", ar: "{n} غير مثبّت (استخدم install)", ja: "{n} はインストールされていません (install を使用してください)", pt: "{n} não está instalado (use install)", zh: "{n} 未安装（请使用 install）", es: "{n} no está instalado (usa install)", de: "{n} ist nicht installiert (install verwenden)", fr: "{n} n’est pas installé (utilisez install)", tr: "{n} inik değil (indirmeyi kullansana :( )", tw: "{n} 尚未安裝（請使用 install）", uk: "{n} не встановлено (використовуйте install)", pl: "{n} nie jest zainstalowany (użyj install)")); 2 },
            Some(i) => update_plugin(i, None),
        },
        ["uninstall", n] => match plugin_index(n) {
            None => return { say(&unknown_plugin(n)); 2 },
            Some(i) if !(PLUGINS[i].installed)() && !leftovers(n) => return { say(&tf!("{n} не установлен", "{n} is not installed", ar: "{n} غير مثبّت", ja: "{n} はインストールされていません", pt: "{n} não está instalado", zh: "{n} 未安装", es: "{n} no está instalado", de: "{n} ist nicht installiert", fr: "{n} n’est pas installé", tr: "{n} inik değil", tw: "{n} 尚未安裝", uk: "{n} не встановлено", pl: "{n} nie jest zainstalowany")); 0 },
            Some(i) => uninstall_plugin(i),
        },
        ["rollback"] if yes => rollback(Settings::Keep),
        ["rollback", "--settings"] if yes => rollback(Settings::Delete),
        ["rollback", "--ask"] if yes => rollback(Settings::Ask),
        ["rollback"] => return { say(t!("Удаляет все установленные плагины. Повторите с --yes.", "Removes every installed plugin. Repeat with --yes.", ja: "インストール済みのプラグインをすべて削除します。--yes を付けてやり直してください。", pt: "Remove todos os plugins instalados. Repita com --yes.", zh: "会移除所有已安装的插件。请加上 --yes 重新执行。", es: "Quita todos los plugins instalados. Repite con --yes para instalar.", de: "Entfernt jedes installierte Plugin. Mit --yes wiederholen.", fr: "Supprime tous les composants installés. Relancez avec --yes.", tr: "Bütün pluginler yok olacak, emin misiniz? Eminseniz --yes yazın", tw: "將移除所有已安裝的外掛程式。請加上 --yes 重新執行。", uk: "Видаляє всі встановлені плагіни. Повторіть із --yes.", ar: "يزيل كل المكونات الإضافية المثبّتة. كرر الأمر مع --yes.", pl: "Usuwa wszystkie zainstalowane wtyczki. Powtórz z --yes.")); 2 },
        _ => return { say(usage); say(preview_usage()); 2 },
    };
    match result {
        Ok(m) => { say(&m); 0 }
        Err(e) => { say(&tf!("ошибка: {e}", "error: {e}", ar: "خطأ: {e}", ja: "エラー: {e}", pt: "erro: {e}", zh: "错误：{e}", es: "error: {e}", de: "Fehler: {e}", fr: "erreur : {e}", tr: "hata: {e}", tw: "錯誤：{e}", uk: "помилка: {e}", pl: "błąd: {e}")); 1 }
    }
}
