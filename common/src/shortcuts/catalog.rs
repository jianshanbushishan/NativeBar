//! Tool and action catalog, default bindings, table parsing/formatting, and conflict checks.
use super::{MOD_ALT, MOD_CONTROL, MOD_WIN, Shortcut, sc};
use crate::t;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Topbar,
}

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
    fn is_installed(self) -> bool {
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
    BarNotes, "topbar.notes", Topbar, true, (W | A, 0x4E), ("Заметки на панели", "Taskbar Sticky Notes", "タスクバー付箋", "Notas na barra", "任务栏便笺", "工作列便籤", "Нотатки на панелі", "Notas en la barra", "Pense-bête de la barre", "Haftnotizen der Taskleiste", "Görev çubuğu notları", "ملاحظات شريط المهام", "Notatki na pasku zadań");
    Desktop1, "shell.desktop_1", Topbar, true, (W | C, 0x31), ("Рабочий стол 1", "Switch to desktop 1", "デスクトップ 1 に切り替え", "Ir para área de trabalho 1", "切换到桌面 1", "切換至桌面 1", "Робочий стіл 1", "Cambiar al escritorio 1", "Aller au bureau 1", "Zu Desktop 1 wechseln", "Masaüstü 1'e geç", "التبديل إلى سطح المكتب 1", "Przełącz na pulpit 1");
    Desktop2, "shell.desktop_2", Topbar, true, (W | C, 0x32), ("Рабочий стол 2", "Switch to desktop 2", "デスクトップ 2 に切り替え", "Ir para área de trabalho 2", "切换到桌面 2", "切換至桌面 2", "Робочий стіл 2", "Cambiar al escritorio 2", "Aller au bureau 2", "Zu Desktop 2 wechseln", "Masaüstü 2'ye geç", "التبديل إلى سطح المكتب 2", "Przełącz na pulpit 2");
    Desktop3, "shell.desktop_3", Topbar, true, (W | C, 0x33), ("Рабочий стол 3", "Switch to desktop 3", "デスクトップ 3 に切り替え", "Ir para área de trabalho 3", "切换到桌面 3", "切換至桌面 3", "Робочий стіл 3", "Cambiar al escritorio 3", "Aller au bureau 3", "Zu Desktop 3 wechseln", "Masaüstü 3'e geç", "التبديل إلى سطح المكتب 3", "Przełącz na pulpit 3");
    DesktopPrev, "shell.desktop_prev", Topbar, true, (W, 0xC0), ("Предыдущий рабочий стол", "Previous desktop", "前のデスクトップ", "Área de trabalho anterior", "上一个桌面", "上一個桌面", "Попередній робочий стіл", "Escritorio anterior", "Bureau précédent", "Vorheriger Desktop", "Önceki masaüstü", "سطح المكتب السابق", "Poprzedni pulpit");
    DesktopNew, "shell.desktop_new", Topbar, true, (W | C, 0x44), ("Создать рабочий стол", "New desktop", "新しいデスクトップ", "Nova área de trabalho", "新建桌面", "新增桌面", "Новий робочий стіл", "Nuevo escritorio", "Nouveau bureau", "Neuer Desktop", "Yeni masaüstü", "سطح مكتب جديد", "Nowy pulpit");
    DesktopClose, "shell.desktop_close", Topbar, true, (W | C, 0x73), ("Закрыть текущий рабочий стол", "Close current desktop", "現在のデスクトップを閉じる", "Fechar área de trabalho atual", "关闭当前桌面", "關閉目前桌面", "Закрити поточний робочий стіл", "Cerrar escritorio actual", "Fermer le bureau actuel", "Aktuellen Desktop schließen", "Geçerli masaüstünü kapat", "إغلاق سطح المكتب الحالي", "Zamknij bieżący pulpit");
    DesktopLeft, "shell.desktop_left", Topbar, true, (W | C, 0x25), ("Перейти на рабочий стол слева", "Switch to desktop on the left", "左のデスクトップに切り替え", "Alternar para a área de trabalho à esquerda", "切换到左侧桌面", "切換至左側桌面", "Перейти на робочий стіл ліворуч", "Cambiar al escritorio de la izquierda", "Basculer vers le bureau de gauche", "Zum linken Desktop wechseln", "Soldaki masaüstüne geç", "التبديل إلى سطح المكتب الأيسر", "Przełącz na pulpit po lewej");
    DesktopRight, "shell.desktop_right", Topbar, true, (W | C, 0x27), ("Перейти на рабочий стол справа", "Switch to desktop on the right", "右のデスクトップに切り替え", "Alternar para a área de trabalho à direita", "切换到右侧桌面", "切換至右側桌面", "Перейти на робочий стіл праворуч", "Cambiar al escritorio de la derecha", "Basculer vers le bureau de droite", "Zum rechten Desktop wechseln", "Sağdaki masaüstüne geç", "التبديل إلى سطح المكتب الأيمن", "Przełącz na pulpit po prawej");
    ShellSearch, "shell.search", Topbar, true, (W, 0x53), ("Поиск приложений в меню «Пуск»", "Search apps in Start", "スタートでアプリを検索", "Pesquisar aplicativos no Iniciar", "在开始菜单搜索应用", "在開始功能表搜尋應用程式", "Пошук програм у меню «Пуск»", "Buscar aplicaciones en Inicio", "Rechercher des applications dans Démarrer", "Apps im Startmenü suchen", "Başlat'ta uygulama ara", "البحث عن التطبيقات في قائمة ابدأ", "Wyszukaj aplikacje w menu Start");
    ShellAbout, "shell.about", Topbar, true, (W, 0x13), ("Сведения о системе", "About this PC", "この PC の詳細情報", "Sobre este computador", "系统信息", "系統資訊", "Відомості про цей ПК", "Acerca de este equipo", "À propos de ce PC", "Informationen zu diesem PC", "Bu bilgisayar hakkında", "حول هذا الكمبيوتر", "Informacje o tym komputerze");
    ShellAccessibility, "shell.accessibility", Topbar, true, (W, 0x55), ("Специальные возможности экрана", "Accessibility display settings", "アクセシビリティの表示設定", "Configurações de tela de acessibilidade", "辅助功能显示设置", "協助工具顯示設定", "Спеціальні можливості екрана", "Pantalla de accesibilidad", "Affichage d’accessibilité", "Anzeige für Barrierefreiheit", "Erişilebilirlik ekran ayarları", "إعدادات عرض إمكانية الوصول", "Ustawienia dostępności ekranu");
    ShellQuick, "shell.quick", Topbar, true, (W, 0x41), ("Быстрые настройки", "Quick settings", "クイック設定", "Configurações rápidas", "快捷设置", "快速設定", "Швидкі налаштування", "Configuración rápida", "Paramètres rapides", "Schnelleinstellungen", "Hızlı ayarlar", "الإعدادات السريعة", "Szybkie ustawienia");
    ShellNotifications, "shell.notifications", Topbar, true, (W, 0x4E), ("Календарь и уведомления", "Calendar and notifications", "カレンダーと通知", "Calendário e notificações", "日历和通知", "行事曆與通知", "Календар і сповіщення", "Calendario y notificaciones", "Calendrier et notifications", "Kalender und Benachrichtigungen", "Takvim ve bildirimler", "التقويم والإشعارات", "Kalendarz i powiadomienia");
    ShellProject, "shell.project", Topbar, true, (W, 0x50), ("Режим проецирования", "Projection mode", "投影モード", "Modo de projeção", "投影模式", "投影模式", "Режим проєктування", "Modo de proyección", "Mode de projection", "Projektionsmodus", "Yansıtma modu", "وضع العرض", "Tryb projekcji");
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
