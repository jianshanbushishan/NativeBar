//! Pure model for the taskbar right-click menu (`%APPDATA%\topbar-barmenu.txt`).

use crate::{t, tf};

/// One item of the bar's right-click menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    ShowDesktop,
    TaskMgr,
    Lock,
    BarSettings,
    QuickSettings,
    WinSettings,
    Personalization,
    Hardware,
    Opacity,
    CloseBar,
}

/// One line of the saved order: a menu item, or a divider between two rows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entry {
    Item(Item),
    Divider,
}

use Item::*;

/// The catalog in its default order: Windows 10 items first, then bar items.
pub const CATALOG: [Item; 10] = [
    ShowDesktop, TaskMgr, Lock, BarSettings, QuickSettings,
    WinSettings, Personalization, Hardware, Opacity, CloseBar,
];

/// Not on the menu until the user adds them in "Bar menu".
pub const OFF: [Item; 4] = [ShowDesktop, Lock, Opacity, CloseBar];

/// Stable key stored in `topbar-barmenu.txt`.
pub fn key(i: Item) -> &'static str {
    match i {
        ShowDesktop => "showdesk",
        TaskMgr => "taskmgr",
        Lock => "lock",
        BarSettings => "bars",
        QuickSettings => "quicksettings",
        WinSettings => "winset",
        Personalization => "person",
        Hardware => "hardware",
        Opacity => "opacity",
        CloseBar => "close",
    }
}

fn from_key(s: &str) -> Option<Item> {
    CATALOG.iter().copied().find(|&i| key(i) == s)
}

/// Localized label shown in the right-click menu and settings editor.
pub fn label(i: Item, op: u8) -> String {
    match i {
        ShowDesktop => t!("Показать рабочий стол", "Show the desktop", ar: "إظهار سطح المكتب", ja: "デスクトップの表示", pt: "Mostrar a área de trabalho", zh: "显示桌面", es: "Mostrar el escritorio", de: "Desktop anzeigen", fr: "Afficher le Bureau", tr: "Masaüstünü göster", tw: "顯示桌面", ko: "바탕 화면 보이기", uk: "Показати робочий стіл", pl: "Pokaż pulpit").to_string(),
        TaskMgr => t!("Диспетчер задач", "Task Manager", ar: "إدارة المهام", ja: "タスク マネージャー", pt: "Gerenciador de Tarefas", zh: "任务管理器", es: "Administrador de tareas", de: "Task-Manager", fr: "Gestionnaire des tâches", tr: "Görev Yöneticisi", tw: "工作管理員", uk: "Диспетчер завдань", pl: "Menedżer zadań").to_string(),
        Lock => t!("Заблокировать панель", "Lock the taskbar", ar: "قفل شريط المهام", ja: "タスク バーをロック", pt: "Bloquear a barra de tarefas", zh: "锁定任务栏", es: "Bloquear la barra de tareas", de: "Leiste fixieren", fr: "Verrouiller la barre des tâches", tr: "Görev çubuğunu kilitle", tw: "鎖定工作列", ko: "작업 표시줄 잠금", uk: "Заблокувати панель", pl: "Zablokuj pasek zadań").to_string(),
        BarSettings => t!("Настройки панели", "Bar settings", ar: "إعدادات الشريط", ja: "バーの設定", pt: "Configurações da barra", zh: "任务栏设置", es: "Configuración de la barra", de: "Leisteneinstellungen", fr: "Paramètres de la barre", tr: "Çubuk ayarları", tw: "工作列設定", ko: "작업 표시줄 설정", uk: "Налаштування панелі", pl: "Ustawienia paska").to_string(),
        QuickSettings => t!("Быстрые параметры", "Quick settings", ar: "الإعدادات السريعة", zh: "快速设置", tw: "快速設定", es: "Configuración rápida", ja: "クイック設定", pt: "Configurações rápidas", uk: "Швидкі параметри", fr: "Paramètres rapides", de: "Schnelleinstellungen", tr: "Hızlı ayarlar", pl: "Szybkie ustawienia").to_string(),
        WinSettings => t!("Параметры Windows", "Windows Settings", ar: "إعدادات Windows", ja: "Windows の設定", pt: "Configurações do Windows", zh: "Windows 设置", es: "Configuración de Windows", de: "Windows-Einstellungen", fr: "Paramètres Windows", tr: "Windows Ayarları", tw: "Windows 設定", uk: "Параметри Windows", pl: "Ustawienia systemu Windows").to_string(),
        Personalization => t!("Персонализация", "Personalization", ar: "التخصيص", ja: "個人用設定", pt: "Personalização", zh: "个性化", es: "Personalización", de: "Personalisierung", fr: "Personnalisation", tr: "Kişiselleştirme", tw: "個人化", ko: "개인 설정", uk: "Персоналізація", pl: "Personalizacja").to_string(),
        Hardware => t!("Безопасное извлечение устройств", "Safely remove hardware", ar: "إزالة الأجهزة بأمان", ja: "ハードウェアの安全な取り外し", pt: "Remover hardware com segurança", zh: "安全删除硬件", es: "Quitar hardware de forma segura", de: "Hardware sicher entfernen", fr: "Retirer le périphérique en toute sécurité", tr: "Donanımı güvenle kaldır", tw: "安全地移除硬體", uk: "Безпечне виймання пристроїв", pl: "Bezpieczne usuwanie sprzętu").to_string(),
        Opacity => tf!("Прозрачность панели: {} % (сменить)", "Bar opacity: {} % (next)", ar: "شفافية الشريط: {} % (التالي)", ja: "バーの不透明度: {} % (次へ)", pt: "Opacidade da barra: {} % (próxima)", zh: "任务栏不透明度：{} %（切换）", es: "Opacidad de la barra: {} % (siguiente)", tw: "工作列不透明度：{} %（切換）", uk: "Прозорість панелі: {} % (змінити)", fr: "Opacité de la barre : {} % (suivante)", de: "Deckkraft der Leiste: {} % (nächste)", tr: "Çubuk opaklığı: %{} (sonraki)", pl: "Krycie paska: {} % (następne)", op),
        CloseBar => t!("Закрыть панель", "Close the bar", ar: "إغلاق الشريط", ja: "バーを閉じる", pt: "Fechar a barra", zh: "关闭任务栏", es: "Cerrar la barra", de: "Leiste schließen", fr: "Fermer la barre", tr: "Çubuğu kapat", tw: "關閉工作列", uk: "Закрити панель", pl: "Zamknij pasek").to_string(),
    }
}

/// Default Windows 10-like menu order with section breaks.
pub fn default_order() -> Vec<Entry> {
    let mut v = Vec::new();
    for i in CATALOG {
        if OFF.contains(&i) { continue; }
        if i == BarSettings { v.push(Entry::Divider); }
        v.push(Entry::Item(i));
    }
    v
}

fn is_divider(l: &str) -> bool {
    l.len() >= 2 && l.chars().all(|c| c == '-')
}

/// Parses `topbar-barmenu.txt`; empty text yields `default_order()`.
pub fn parse(text: &str) -> Vec<Entry> {
    if text.trim().is_empty() { return default_order(); }
    let mut named: Vec<(bool, &str)> = Vec::new();
    let mut divs: Vec<usize> = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if is_divider(l) { divs.push(named.len()); continue; }
        let (on, k) = l.strip_prefix('-').map_or((true, l), |k| (false, k.trim()));
        if from_key(k).is_some() { named.push((on, k)); }
    }
    let (mut seen, mut on_last) = (Vec::new(), Vec::new());
    for (on, k) in &named {
        let it = from_key(k).unwrap();
        match seen.iter().position(|&x| x == it) {
            Some(p) => on_last[p] = *on,
            None => { seen.push(it); on_last.push(*on); }
        }
    }
    let (mut v, mut emitted, mut next_div) = (Vec::new(), Vec::new(), 0);
    for (p, &(_, k)) in named.iter().enumerate() {
        while next_div < divs.len() && divs[next_div] == p { v.push(Entry::Divider); next_div += 1; }
        let it = from_key(k).unwrap();
        let sp = seen.iter().position(|&x| x == it).unwrap();
        if on_last[sp] && !emitted.contains(&it) { v.push(Entry::Item(it)); emitted.push(it); }
    }
    while next_div < divs.len() && divs[next_div] == named.len() { v.push(Entry::Divider); next_div += 1; }
    for i in CATALOG {
        if !seen.contains(&i) && !OFF.contains(&i) { v.push(Entry::Item(i)); }
    }
    v
}

/// Serializes entries back to `topbar-barmenu.txt`, dropping redundant dividers and appending `-key` for hidden items.
pub fn serialize(entries: &[Entry]) -> String {
    let (mut s, mut pending) = (String::new(), false);
    for e in entries {
        match *e {
            Entry::Divider => pending = true,
            Entry::Item(i) => {
                if pending && !s.is_empty() { s.push_str("---\n"); }
                pending = false;
                s.push_str(key(i));
                s.push('\n');
            }
        }
    }
    for i in CATALOG {
        if !entries.iter().any(|e| matches!(e, Entry::Item(x) if *x == i)) {
            s.push('-');
            s.push_str(key(i));
            s.push('\n');
        }
    }
    s
}

/// Shown items paired with whether a divider stands above them.
pub fn shown(entries: &[Entry], available: impl Fn(Item) -> bool) -> Vec<(Item, bool)> {
    let (mut v, mut pending) = (Vec::new(), false);
    for e in entries {
        match *e {
            Entry::Divider => if !v.is_empty() { pending = true; },
            Entry::Item(i) => {
                if available(i) { v.push((i, pending)); }
                pending = false;
            }
        }
    }
    v
}

/// Moves `i` one item up or down (wrapping at ends) while keeping dividers in place.
pub fn shifted(entries: &mut [Entry], i: Item, up: bool) -> bool {
    let Some(p) = entries.iter().position(|e| matches!(e, Entry::Item(x) if *x == i)) else { return false };
    let places: Vec<usize> = entries.iter().enumerate().filter(|(_, e)| matches!(e, Entry::Item(_))).map(|(p, _)| p).collect();
    let Some(k) = places.iter().position(|&x| x == p) else { return false };
    let n = places.len();
    if n < 2 { return true; }
    let other = places[if up { if k == 0 { n - 1 } else { k - 1 } } else { (k + 1) % n }];
    entries.swap(p, other);
    true
}

/// Toggles a divider directly above `i` (ignored on row 0).
pub fn divided(entries: &mut Vec<Entry>, i: Item) -> bool {
    let Some(p) = entries.iter().position(|e| matches!(e, Entry::Item(x) if *x == i)) else { return false };
    if p == 0 { return false; }
    if matches!(entries[p - 1], Entry::Divider) { entries.remove(p - 1); return false; }
    entries.insert(p, Entry::Divider);
    true
}

/// Whether a divider stands directly above `i` in `entries`.
pub fn has_divider_above(entries: &[Entry], i: Item) -> bool {
    match entries.iter().position(|e| matches!(e, Entry::Item(x) if *x == i)) {
        Some(0) | None => false,
        Some(p) => matches!(entries[p - 1], Entry::Divider),
    }
}
