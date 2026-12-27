//! Exercise the production language cache for Ukrainian without writing the user's WinRust settings.
use std::{env, fs, process::Command};
use winrust_common::{Lang, lang, reload_lang, shortcuts::Action, tables};

#[test]
fn language_switch_activates_ukrainian() {
    let root = env::temp_dir().join(format!("winrust-uk-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = root.join("WinRust");
    fs::create_dir(&dir).unwrap();
    let status = Command::new(env::current_exe().unwrap())
        .args(["--ignored", "--exact", "isolated_switch"])
        .env("ProgramData", &root)
        .env("WINRUST_TEST_ROOT", &root)
        .status().unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert!(status.success());
}

#[test]
#[ignore = "run with an isolated ProgramData from the parent test"]
fn isolated_switch() {
    let root = std::path::PathBuf::from(env::var_os("WINRUST_TEST_ROOT").unwrap());
    assert_eq!(Some(root.as_os_str()), env::var_os("ProgramData").as_deref());
    for (tag, want, label) in [
        ("en", Lang::En, "Open Run"),
        ("\u{feff}uk\r\n", Lang::Uk, "Вікно «Виконати»"),
        ("uk-UA", Lang::Uk, "Вікно «Виконати»"),
        ("uk_UA", Lang::Uk, "Вікно «Виконати»"),
        ("invalid", Lang::En, "Open Run"),
    ] {
        fs::write(root.join("WinRust/lang.txt"), tag).unwrap();
        reload_lang();
        assert_eq!(lang(), want);
        assert_eq!(Action::BarRun.label(), label);
        assert_eq!(Action::BarRun.id(), "topbar.run");
        if want == Lang::Uk {
            assert_eq!(tables::extra("Text file", "Text file"), "Текстовий файл");
            assert_eq!(tables::extra("Media file", "Media file"), "Медіафайл");
            assert_eq!(tables::extra("WinRust Notepad", "WinRust Notepad"), "WinRust Блокнот");
            assert_eq!(tables::extra("File search", "File search"), "Пошук файлів");
        }
    }
}
