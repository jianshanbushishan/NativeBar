use super::catalog::url_starts_app;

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
