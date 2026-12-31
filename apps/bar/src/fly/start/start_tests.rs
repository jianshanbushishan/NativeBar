use super::catalog::url_starts_app;

#[test]
fn catalog_refresh_distinguishes_unicode_paths_and_shortcut_changes() {
    use super::AppEntry;
    let app = |path: &str| AppEntry::new("编辑器".into(), path.into());
    let path = r"C:\工具\编辑器📄.lnk";
    let original = app(path);
    assert_eq!(super::wstr(&super::wide(&original.path_str)), path);
    assert!(original == app(path));
    assert!(original != app(r"C:\工具\编辑器📁.lnk"));
    let mut changed = original.clone();
    changed.shortcut_version = Some((123, 456));
    assert!(original != changed);
    changed.shortcut_version = None;
    changed.shortcut_target = Some(r"c:\app.exe".into());
    assert!(original != changed);
}

#[test]
fn a_game_launchers_url_is_an_app_and_a_web_link_is_not() {
    let file = |url: &str| format!("[{{000214A0-0000-0000-C000-000000000046}}]\r\nProp3=19,0\r\n[InternetShortcut]\r\nIDList=\r\nURL={url}\r\nIconFile=C:\\game.ico\r\n");
    for url in ["steam://rungameid/4080220", "com.epicgames.launcher://apps/Fortnite?action=launch&silent=true", "uplay://launch/1/0"] {
        assert!(url_starts_app(&file(url)), "{url}");
    }
    for url in ["https://help.steampowered.com/", "HTTP://nodejs.org", "file:///C:/doc/index.html", "mailto:a@b.c", r"C:\doc\readme.txt", "readme", ""] {
        assert!(!url_starts_app(&file(url)), "{url}");
    }
    assert!(!url_starts_app("URL=steam://rungameid/1")); // not in the shortcut's own section
    assert!(!url_starts_app("[InternetShortcut]\n[Other]\nURL=steam://rungameid/1"));
}
