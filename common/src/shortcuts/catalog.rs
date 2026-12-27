//! Tool and action catalog, default bindings, table parsing/formatting, and conflict checks.
use super::{MOD_ALT, MOD_CONTROL, MOD_WIN, Shortcut, sc};
use crate::t;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Topbar,
}

pub const TOOLS: [Tool; 1] = [Tool::Topbar];

pub(crate) fn program_file(rel: &str) -> PathBuf {
    PathBuf::from(crate::launch::program_files_dir()).join(rel)
}

pub(crate) fn pf(rel: &str) -> bool {
    program_file(rel).is_file()
}

fn user_bin(exe: &str) -> bool {
    std::env::var_os("LOCALAPPDATA").is_some_and(|p| PathBuf::from(p).join(r"plugin-launcher\bin").join(exe).is_file())
}

impl Tool {
    pub fn id(self) -> &'static str {
        match self {
            Tool::Topbar => "topbar",
        }
    }
    pub fn from_id(s: &str) -> Option<Tool> {
        TOOLS.into_iter().find(|t| t.id().eq_ignore_ascii_case(s.trim()))
    }
    pub fn name(self) -> &'static str {
        match self {
            Tool::Topbar => t!("Панель и рабочий стол (topbar)", "Bar and desktop (topbar)", ar: "الشريط وسطح المكتب (topbar)", ja: "バーとデスクトップ (topbar)", pt: "Barra e área de trabalho (topbar)", zh: "任务栏与桌面 (topbar)", es: "Barra y escritorio (topbar)", tw: "工作列與桌面 (topbar)", uk: "Панель і робочий стіл (topbar)", fr: "Barre et bureau (topbar)", de: "Leiste und Desktop (topbar)", tr: "Çubuk ve masaüstü (topbar)", pl: "Pasek i pulpit (topbar)"),
        }
    }
    pub fn glyph(self) -> &'static str {
        match self {
            Tool::Topbar => "\u{E700}",
        }
    }
    /// COLORREF, the same as the installer's tiles.
    pub fn color(self) -> u32 {
        let c = |r: u32, g: u32, b: u32| r | g << 8 | b << 16;
        match self {
            Tool::Topbar => c(94, 92, 230),
        }
    }
    pub fn is_installed(self) -> bool {
        match self {
            Tool::Topbar => pf(r"topbar\topbar.exe") || user_bin("topbar.exe") || !crate::proc::pids("topbar.exe").is_empty(),
        }
    }
}

macro_rules! actions {
    ($( $v:ident, $id:literal, $tool:ident, $global:literal, ($m:expr, $k:expr), ($ru:literal, $en:literal, $ja:literal, $pt:literal, $zh:literal, $tw:literal, $uk:literal, $es:literal, $fr:literal, $de:literal, $tr:literal, $ar:literal, $pl:literal); )*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(usize)]
        pub enum Action { $($v),* }
        pub const ALL: [Action; [$(Action::$v),*].len()] = [$(Action::$v),*];
        impl Action {
            pub fn id(self) -> &'static str { match self { $(Action::$v => $id),* } }
            pub fn tool(self) -> Tool { match self { $(Action::$v => Tool::$tool),* } }
            /// A system-wide hotkey (else it works in the program's window only).
            pub fn global(self) -> bool { match self { $(Action::$v => $global),* } }
            pub fn default(self) -> Shortcut { match self { $(Action::$v => sc($m, $k)),* } }
            pub fn label(self) -> &'static str { match self { $(Action::$v => t!($ru, $en, ja: $ja, pt: $pt, zh: $zh, es: $es, tw: $tw, uk: $uk, fr: $fr, de: $de, tr: $tr, ar: $ar, pl: $pl)),* } }
        }
    };
}

use {MOD_ALT as A, MOD_CONTROL as C, MOD_WIN as W};

actions! {
    BarRun, "topbar.run", Topbar, true, (W, 0x52), ("Окно «Выполнить»", "Open Run", "「ファイル名を指定して実行」を開く", "Abrir Executar", "打开运行框", "開啟「執行」視窗", "Вікно «Виконати»", "Abrir Ejecutar", "Ouvrir Exécuter", "Ausführen öffnen", "Çalıştır'ı aç", "فتح «تشغيل»", "Otwórz okno Uruchamianie");
    ShellOpenFiles, "shell.open_files", Topbar, true, (W, 0x45), ("Открыть файловый менеджер", "Open the file manager", "ファイルマネージャーを開く", "Abrir gerenciador de arquivos", "打开文件管理器", "開啟檔案管理員", "Відкрити файловий менеджер", "Abrir el administrador de archivos", "Ouvrir le gestionnaire de fichiers", "Dateimanager öffnen", "Dosya yöneticisini aç", "فتح مدير الملفات", "Otwórz menedżera plików");
    ShellShowDesktop, "shell.show_desktop", Topbar, true, (W, 0x44), ("Показать рабочий стол", "Show the desktop", "デスクトップを表示", "Mostrar área de trabalho", "显示桌面", "顯示桌面", "Показати робочий стіл", "Mostrar el escritorio", "Afficher le bureau", "Desktop anzeigen", "Masaüstünü göster", "إظهار سطح المكتب", "Pokaż pulpit");
    ShellOpenSettings, "shell.open_settings", Topbar, true, (W, 0x49), ("Открыть параметры", "Open settings", "設定を開く", "Abrir configurações", "打开设置", "開啟設定", "Відкрити параметри", "Abrir configuración", "Ouvrir les paramètres", "Einstellungen öffnen", "Ayarları aç", "فتح الإعدادات", "Otwórz ustawienia");
    ShellOpenTerminal, "shell.open_terminal", Topbar, true, (W, 0x54), ("Открыть терминал", "Open terminal", "ターミナルを開く", "Abrir terminal", "打开终端", "開啟終端機", "Відкрити термінал", "Abrir terminal", "Ouvrir le terminal", "Terminal öffnen", "Terminali aç", "فتح الوحدة الطرفية", "Otwórz terminal");
    BarPowerMenu, "topbar.power_menu", Topbar, true, (W, 0x58), ("Меню опытного пользователя", "Power-user menu", "パワーユーザーメニュー", "Menu avançado", "高级用户菜单", "進階使用者選單", "Меню досвідченого користувача", "Menú de usuario avanzado", "Menu Win+X", "Win+X-Menü", "Win+X menüsü", "قائمة المستخدم المتقدم", "Menu użytkownika zaawansowanego");
    BarToggle, "topbar.toggle", Topbar, true, (0, 0), ("Показать или скрыть панель задач", "Show or hide the taskbar", "タスクバーの表示 / 非表示", "Mostrar ou ocultar a barra de tarefas", "显示或隐藏任务栏", "顯示或隱藏工作列", "Показати або приховати панель завдань", "Mostrar u ocultar la barra de tareas", "Afficher ou masquer la barre des tâches", "Taskleiste ein- oder ausblenden", "Görev çubuğunu göster veya gizle", "إظهار شريط المهام أو إخفاؤه", "Pokaż lub ukryj pasek zadań");
    BarHdr, "topbar.hdr", Topbar, true, (W | A, 0x42), ("Включить или выключить HDR", "Turn HDR on or off", "HDR のオン/オフ", "Ativar ou desativar o HDR", "打开或关闭 HDR", "開啟或關閉 HDR", "Увімкнути або вимкнути HDR", "Activar o desactivar HDR", "Activer ou désactiver le HDR", "HDR ein- oder ausschalten", "HDR'yi aç veya kapat", "تشغيل HDR أو إيقافه", "Włącz lub wyłącz HDR");
    Desktop1, "shell.desktop_1", Topbar, true, (W | C, 0x31), ("Рабочий стол 1", "Switch to desktop 1", "デスクトップ 1 に切り替え", "Ir para área de trabalho 1", "切换到桌面 1", "切換至桌面 1", "Робочий стіл 1", "Cambiar al escritorio 1", "Aller au bureau 1", "Zu Desktop 1 wechseln", "Masaüstü 1'e geç", "التبديل إلى سطح المكتب 1", "Przełącz na pulpit 1");
    Desktop2, "shell.desktop_2", Topbar, true, (W | C, 0x32), ("Рабочий стол 2", "Switch to desktop 2", "デスクトップ 2 に切り替え", "Ir para área de trabalho 2", "切换到桌面 2", "切換至桌面 2", "Робочий стіл 2", "Cambiar al escritorio 2", "Aller au bureau 2", "Zu Desktop 2 wechseln", "Masaüstü 2'ye geç", "التبديل إلى سطح المكتب 2", "Przełącz na pulpit 2");
    Desktop3, "shell.desktop_3", Topbar, true, (W | C, 0x33), ("Рабочий стол 3", "Switch to desktop 3", "デスクトップ 3 に切り替え", "Ir para área de trabalho 3", "切换到桌面 3", "切換至桌面 3", "Робочий стіл 3", "Cambiar al escritorio 3", "Aller au bureau 3", "Zu Desktop 3 wechseln", "Masaüstü 3'e geç", "التبديل إلى سطح المكتب 3", "Przełącz na pulpit 3");
    DesktopPrev, "shell.desktop_prev", Topbar, true, (W, 0xC0), ("Предыдущий рабочий стол", "Previous desktop", "前のデスクトップ", "Área de trabalho anterior", "上一个桌面", "上一個桌面", "Попередній робочий стіл", "Escritorio anterior", "Bureau précédent", "Vorheriger Desktop", "Önceki masaüstü", "سطح المكتب السابق", "Poprzedni pulpit");
}

pub type Table = [Shortcut; ALL.len()];

pub fn defaults() -> Table {
    ALL.map(Action::default)
}

/// The defaults with the lines of `text` laid over them. Junk lines and impossible combinations are skipped.
pub fn parse_table(text: &str) -> Table {
    let mut t = defaults();
    for l in text.lines() {
        let l = l.trim().trim_start_matches('\u{FEFF}');
        if l.starts_with('#') {
            continue;
        }
        let Some((id, v)) = l.split_once('=') else { continue };
        if let Some(a) = ALL.into_iter().find(|a| a.id() == id.trim()) {
            if let Some(s) = Shortcut::parse(v, a.global()) {
                t[a as usize] = s;
            }
        }
    }
    t
}

/// Commented reference of every shortcut, used when opening `shortcuts.txt` directly in an editor.
pub fn template_text(t: &Table) -> String {
    let mut out = String::from(
        "# WinRust keyboard shortcuts\n\
         # Remove the leading '#' on a line to set a shortcut, or set it to 'none' to disable.\n\
         # Example: topbar.toggle = Ctrl+Shift+T\n",
    );
    for tool in TOOLS {
        out.push_str(&format!("\n# [{}]\n", tool.id()));
        for &act in &ALL {
            if act.tool() == tool {
                out.push_str(&format!("# {} = {}\n", act.id(), t[act as usize].format()));
            }
        }
    }
    out
}

/// Only what differs from the defaults.
pub fn format_table(t: &Table) -> String {
    ALL.into_iter().filter(|a| t[*a as usize] != a.default()).map(|a| format!("{} = {}\n", a.id(), t[a as usize].format())).collect()
}

/// The shortcut that `sc` for `act` would collide with: another one on the same key that can fire at the same time.
pub fn conflict_for(act: Action, s: Shortcut, t: &Table, only_installed: bool) -> Option<Action> {
    if s.is_none() {
        return None;
    }
    ALL.into_iter().find(|&o| o != act && t[o as usize] == s && (act.global() || o.global() || act.tool() == o.tool()) && (!only_installed || o.tool().is_installed()))
}
