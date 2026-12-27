//! Bar settings rows: windows/notifications, language, bar menu, and reset.

use super::*;

pub(super) unsafe fn windows_rows() -> Vec<Row> {
    use i18n::style as st;
    let group_clicks = [
        (0u32, t!("Обычно", "Default", ar: "افتراضي", ja: "既定", pt: "Padrão", zh: "默认", es: "Por defecto", de: "Standard", fr: "Par défaut", tr: "Varsayılan", tw: "預設", ko: "기본값", uk: "Типово", pl: "Domyślnie").to_string()),
        (1, t!("Свернуть", "Minimize", ar: "تصغير", ja: "最小化", pt: "Minimizar", zh: "最小化", es: "Minimizar", de: "Minimieren", fr: "Réduire", tr: "Küçült", tw: "最小化", ko: "최소화", uk: "Згорнути", pl: "Minimalizuj").to_string()),
        (2, t!("Цикл", "Cycle", ar: "دوري", ja: "切替", pt: "Alternar", zh: "切换", es: "Alternar", de: "Wechseln", fr: "Alterner", tr: "Döngü", tw: "切換", ko: "전환", uk: "Цикл", pl: "Przełączaj kolejno").to_string()),
    ];
    let [normal, short, long] = delay_names();
    // the monitor of the main bar: the primary one, whichever that is (no choice stored), then one chip per monitor
    let mut devs = vec![String::new()];
    let mut mons = vec![(0u32, t!("Основной монитор", "Main monitor", ar: "الشاشة الرئيسية", ja: "メイン モニター", pt: "Monitor principal", zh: "主显示器", cs: "Hlavní monitor", es: "Monitor principal", de: "Hauptmonitor", fr: "Écran principal", tr: "Ana ekran", tw: "主要顯示器", ko: "주 모니터", uk: "Основний монітор", pl: "Główny monitor").to_string())];
    for (i, (dev, r, _)) in unsafe { crate::barmon::all() }.into_iter().enumerate() {
        devs.push(dev);
        mons.push((i as u32 + 1, format!("{} — {} × {}", i + 1, r[2] - r[0], r[3] - r[1]))); // short: four chips fit the row
    }
    let cur = crate::barmon::chosen().and_then(|c| devs.iter().position(|d| *d == c)).unwrap_or(0) as u32;
    let dev_row = devs.clone();
    let bar_mon = choice(t!("Монитор панели", "Bar's monitor", ar: "شاشة الشريط", ja: "バーのモニター", pt: "Monitor da barra", zh: "任务栏所在的显示器", es: "Monitor de la barra", de: "Monitor der Leiste", fr: "Écran de la barre", tr: "Çubuğun ekranı", tw: "工作列所在顯示器", ko: "작업 표시줄 모니터", uk: "Монітор панелі", pl: "Monitor paska"), &mons, cur, move |v| {
        let dev = dev_row.get(v as usize).cloned().unwrap_or_default();
        crate::barmon::set_chosen(&dev);
        crate::refresh_windows();
        relook(true);
    });
    let mut v = vec![
    head(t!("Окна", "Windows", ar: "النوافذ", ja: "ウィンドウ", pt: "Janelas", zh: "窗口", es: "Ventanas", de: "Fenster", fr: "Fenêtres", tr: "Pencereler", tw: "視窗", ko: "창", uk: "Вікна", pl: "Windows")),
    preferences::switch("BlockF1", t!("Блокировать одиночную F1", "Block F1 pressed alone", es: "Bloquear F1 pulsada sola", ar: "حظر الضغط على F1 وحده", tw: "封鎖單獨按下的 F1", fr: "Bloquer F1 seule", de: "F1 allein blockieren", tr: "Tek başına F1'i engelle", pl: "Blokuj samo naciśnięcie F1"), false),
    Row::new(t!("Проводник, Блокнот, 7-Zip, WinRAR и HelpPane. Сочетания с F1 остаются доступны.", "Explorer, Notepad, 7-Zip, WinRAR and HelpPane. Modified F1 shortcuts stay available.", es: "Explorador, Bloc de notas, 7-Zip, WinRAR y HelpPane. Los atajos de F1 con otra tecla siguen disponibles.", ar: "Explorer وNotepad و7-Zip وWinRAR وHelpPane. تبقى اختصارات F1 المعدّلة متاحة.", tw: "適用於檔案總管、記事本、7-Zip、WinRAR 和 HelpPane。仍可使用含 F1 的組合鍵。", fr: "Explorateur, Bloc-notes, 7-Zip, WinRAR et HelpPane. Les raccourcis avec F1 et une autre touche restent disponibles.", de: "Datei-Explorer, Editor, 7-Zip, WinRAR und HelpPane. Tastenkürzel mit F1 und einer weiteren Taste bleiben verfügbar.", tr: "Gezgin, Not Defteri, 7-Zip, WinRAR ve HelpPane. F1'in başka tuşlarla kısayolları çalışmaya devam eder.", pl: "Eksplorator, Notatnik, 7-Zip, WinRAR i HelpPane. Skróty F1 z modyfikatorami pozostają dostępne."), Kind::Note, |_| {}),
    toggle(t!("Клавиши громкости обрабатывает панель", "The bar handles the volume keys", ja: "音量キーをバーで処理", pt: "A barra controla as teclas de volume", zh: "由任务栏处理音量键", es: "La barra gestiona las teclas de volumen", de: "Leiste verarbeitet die Lautstärketasten", fr: "La barre gère les touches de volume", tr: "Ses tuşlarını çubuk yönetir", tw: "由工作列處理音量鍵", ko: "작업 표시줄에서 볼륨 키 처리", uk: "Клавіші гучності обробляє панель", ar: "يتولى الشريط مفاتيح مستوى الصوت", pl: "Pasek obsługuje klawisze głośności"), crate::opt(Opt::NoVolKeys) == 0, || flip(Opt::NoVolKeys)),
    toggle(t!("Win+1…9 открывают приложения панели", "Win+1…9 open the bar's apps", ja: "Win+1…9 でバーのアプリを開く", pt: "Win+1…9 abrem os aplicativos da barra", zh: "Win+1…9 打开任务栏上的应用", es: "Win+1…9 abren las aplicaciones de la barra", de: "Win+1…9 öffnen die Apps der Leiste", fr: "Win+1…9 ouvrent les applications de la barre", tr: "Win+1…9 çubuktaki uygulamaları açar", tw: "Win+1…9 開啟工作列上的應用程式", ko: "Win+1…9로 작업 표시줄의 앱 열기", uk: "Win+1…9 відкривають програми панелі", ar: "تفتح Win+1…9 تطبيقات الشريط", pl: "Win+1…9 otwierają aplikacje z paska"), crate::opt(Opt::NoWinNum) == 0, || flip(Opt::NoWinNum)),
    Row::new(t!("Горячие клавиши…", "Keyboard shortcuts…", ar: "اختصارات لوحة المفاتيح…", ja: "キーボード ショートカット…", pt: "Atalhos de teclado…", zh: "快捷键设置…", es: "Atajos de teclado…", tw: "鍵盤快速鍵…", uk: "Сполучення клавіш…", fr: "Raccourcis clavier…", de: "Tastenkürzel…", tr: "Klavye kısayolları…", pl: "Skróty klawiszowe…"), Kind::Action, |_| {
        i18n::shortcuts::open_file_in_notepad();
    })
    .hint("›"),
    head(t!("Несколько мониторов", "Several monitors", ar: "عدة شاشات", ja: "複数のモニター", pt: "Vários monitores", zh: "多显示器", es: "Varios monitores", de: "Mehrere Monitore", fr: "Plusieurs écrans", tr: "Birden çok ekran", tw: "多顯示器", ko: "다중 모니터", uk: "Кілька моніторів", pl: "Kilka monitorów")),
    bar_mon,
    toggle(t!("Панель на каждом мониторе", "A bar on every monitor", ar: "شريط على كل شاشة", ja: "すべてのモニターにバー", pt: "Uma barra em cada monitor", zh: "每个显示器都有任务栏", es: "Una barra en cada monitor", de: "Eine Leiste auf jedem Monitor", fr: "Une barre sur chaque écran", tr: "Her ekranda bir çubuk", tw: "每個顯示器都顯示工作列", ko: "모든 모니터에 작업 표시줄 표시", uk: "Панель на кожному моніторі", pl: "Pasek na każdym monitorze"), second::enabled(), || {
        second::set_enabled(!second::enabled());
        relook(true);
    }),
    toggle(t!("Панель каждого монитора: только его окна", "Each bar shows only its monitor's windows", ar: "يُظهر كل شريط نوافذ شاشته فقط", ja: "各モニターのバーはそのモニターのウィンドウだけ", pt: "Cada barra mostra só as janelas do seu monitor", zh: "每个任务栏只显示本显示器的窗口", es: "Cada barra muestra solo las ventanas de su monitor", de: "Jede Leiste zeigt nur die Fenster ihres Monitors", fr: "Chaque barre affiche uniquement les fenêtres de son écran", tr: "Her çubuk yalnızca kendi ekranının pencerelerini gösterir", tw: "每個工作列僅顯示該顯示器的視窗", ko: "각 모니터의 작업 표시줄에 해당 모니터의 창만 표시", uk: "Панель кожного монітора: лише його вікна", pl: "Każdy pasek pokazuje tylko okna swojego monitora"), crate::opt(Opt::OwnMonitor) != 0, || flip(Opt::OwnMonitor)),
    ];
    // what the other monitors' bars leave out: only while there are such bars
    if second::enabled() {
        v.extend([
            toggle(t!("Кнопка «Пуск» на других мониторах", "Start button on other monitors", ar: "زر ابدأ على الشاشات الأخرى", ja: "他のモニターのスタート ボタン", pt: "Botão Iniciar nos outros monitores", zh: "其他显示器上的“开始”按钮", cs: "Tlačítko Start na ostatních monitorech", es: "Botón Inicio en los demás monitores", de: "Start-Schaltfläche auf den anderen Monitoren", fr: "Bouton Démarrer sur les autres écrans", tr: "Diğer ekranlarda Başlat düğmesi", tw: "其他顯示器上的「開始」按鈕", ko: "다른 모니터의 시작 단추", uk: "Кнопка «Пуск» на інших моніторах", pl: "Przycisk Start na innych monitorach"), crate::opt(Opt::SecondNoStart) == 0, || {
                flip(Opt::SecondNoStart);
                second::invalidate();
            }),
            toggle(t!("Кнопка поиска на других мониторах", "Search button on other monitors", ar: "زر البحث على الشاشات الأخرى", ja: "他のモニターの検索ボタン", pt: "Botão Pesquisar nos outros monitores", zh: "其他显示器上的搜索按钮", cs: "Tlačítko Hledat na ostatních monitorech", es: "Botón Buscar en los demás monitores", de: "Suchschaltfläche auf den anderen Monitoren", fr: "Bouton Rechercher sur les autres écrans", tr: "Diğer ekranlarda Ara düğmesi", tw: "其他顯示器上的搜尋按鈕", ko: "다른 모니터의 검색 단추", uk: "Кнопка пошуку на інших моніторах", pl: "Przycisk wyszukiwania na innych monitorach"), crate::opt(Opt::SecondNoSearch) == 0, || {
                flip(Opt::SecondNoSearch);
                second::invalidate();
            }),
            toggle(t!("Незапущенные закреплённые приложения на других мониторах", "Unopened pinned apps on other monitors", ar: "التطبيقات المثبّتة غير المفتوحة على الشاشات الأخرى", ja: "他のモニターの開いていないピン留めアプリ", pt: "Apps fixados não abertos nos outros monitores", zh: "其他显示器上未打开的固定应用", cs: "Neotevřené připnuté aplikace na ostatních monitorech", es: "Aplicaciones ancladas sin abrir en los demás monitores", de: "Nicht geöffnete angeheftete Apps auf den anderen Monitoren", fr: "Applications épinglées non ouvertes sur les autres écrans", tr: "Diğer ekranlarda açık olmayan sabitlenmiş uygulamalar", tw: "其他顯示器上未開啟的釘選應用程式", ko: "다른 모니터의 실행되지 않은 고정 앱", uk: "Незапущені закріплені програми на інших моніторах", pl: "Nieotwarte przypięte aplikacje na innych monitorach"), crate::opt(Opt::SecondNoPins) == 0, || {
                flip(Opt::SecondNoPins);
                second::invalidate();
            }),
            toggle(t!("Значки в трее и скрытые значки на других мониторах", "Tray icons and overflow on other monitors", ar: "أيقونات علبة النظام والفائض على الشاشات الأخرى", ja: "他のモニターのトレイ アイコンとオーバーフロー", pt: "Ícones da bandeja e excedentes nos outros monitores", zh: "其他显示器上的托盘图标和溢出区", cs: "Ikony v oznamovací oblasti a přetečení na ostatních monitorech", es: "Iconos de la bandeja y desbordamiento en los demás monitores", de: "Infobereich-Symbole und Überlauf auf den anderen Monitoren", fr: "Icônes de la zone de notification et dépassement sur les autres écrans", tr: "Diğer ekranlarda tepsi simgeleri ve taşma alanı", tw: "其他顯示器上的系統匣圖示與溢位區", ko: "다른 모니터의 트레이 아이콘 및 오버플로", uk: "Значки в треї та приховані значки на інших моніторах", pl: "Ikony zasobnika i ukryte ikony na innych monitorach"), crate::opt(Opt::SecondNoTray) == 0, || {
                flip(Opt::SecondNoTray);
                second::invalidate();
            }),
            toggle(t!("Часы на других мониторах", "Clock on other monitors", ar: "الساعة على الشاشات الأخرى", ja: "他のモニターの時計", pt: "Relógio nos outros monitores", zh: "其他显示器上的时钟", cs: "Hodiny na ostatních monitorech", es: "Reloj en los demás monitores", de: "Uhr auf den anderen Monitoren", fr: "Horloge sur les autres écrans", tr: "Diğer ekranlarda saat", tw: "其他顯示器上的時鐘", ko: "다른 모니터의 시계", uk: "Годинник на інших моніторах", pl: "Zegar na innych monitorach"), crate::opt(Opt::SecondNoClock) == 0, || {
                flip(Opt::SecondNoClock);
                second::invalidate();
            }),
            toggle(t!("Виджеты на других мониторах", "Widgets on other monitors", ar: "الأدوات المصغّرة على الشاشات الأخرى", ja: "他のモニターのウィジェット", pt: "Widgets nos outros monitores", zh: "其他显示器上的小组件", cs: "Widgety na ostatních monitorech", es: "Widgets en los demás monitores", de: "Widgets auf den anderen Monitoren", fr: "Widgets sur les autres écrans", tr: "Diğer ekranlarda araçlar", tw: "其他顯示器上的小工具", ko: "다른 모니터의 위젯", uk: "Віджети на інших моніторах", pl: "Widżety na innych monitorach"), crate::opt(Opt::SecondNoWidgets) == 0, || {
                flip(Opt::SecondNoWidgets);
                second::invalidate();
            }),
        ]);
    }
    v.push(choice(t!("Приложение на панели", "Clicking an app on a monitor's bar", ar: "النقر على تطبيق", ja: "バーのアプリをクリック", pt: "Clicar num app da barra", zh: "点击某显示器任务栏上的应用", cs: "Kliknutí na aplikaci na liště", es: "Clic en una app de la barra", de: "Klick auf eine App der Leiste", fr: "Clic sur une app d'une barre", tr: "Çubukta uygulamaya tıklama", tw: "按一下某顯示器工作列上的應用程式", ko: "표시줄에서 앱 클릭", uk: "Клік по програмі на панелі", pl: "Kliknięcie aplikacji na pasku monitora"), &[
        (0u32, t!("Обычно", "As usual", ar: "كالمعتاد", ja: "通常どおり", pt: "Como sempre", zh: "照常", cs: "Obvykle", es: "Como siempre", de: "Wie üblich", fr: "Habituel", tr: "Normal", tw: "照常", ko: "평소대로", uk: "Звичайно", pl: "Jak zwykle").to_string()),
        (1, t!("Открыть здесь", "Open it here", ar: "فتحه هنا", ja: "ここで開く", pt: "Abrir aqui", zh: "在此打开", cs: "Otevřít zde", es: "Abrirla aquí", de: "Hier öffnen", fr: "L'ouvrir ici", tr: "Burada aç", tw: "在此開啟", ko: "여기에서 열기", uk: "Відкрити тут", pl: "Otwórz tutaj").to_string()),
        (2, t!("Открыть/перенести", "Open or bring it here", ar: "فتحه أو نقله إلى هنا", ja: "開く/ここへ移動", pt: "Abrir ou trazer para cá", zh: "在此打开或移到此处", cs: "Otevřít/přesunout sem", es: "Abrirla o traerla aquí", de: "Öffnen oder herholen", fr: "L'ouvrir ou l'amener ici", tr: "Aç veya buraya getir", tw: "在此開啟或移至此處", ko: "열기/여기로 이동", uk: "Відкрити/перенести", pl: "Otwórz lub przenieś tutaj").to_string()),
    ], crate::opt(Opt::OpenHere), |v| crate::set_opt(Opt::OpenHere, v)));
    v.push(toggle(t!("Alt+Tab показывает окна только своего монитора", "Alt+Tab shows only the windows of its monitor", ar: "يعرض Alt+Tab نوافذ شاشته فقط", ja: "Alt+Tab はそのモニターのウィンドウだけを表示", pt: "Alt+Tab mostra só as janelas do próprio monitor", zh: "Alt+Tab 只显示本显示器上的窗口", es: "Alt+Tab muestra solo las ventanas de su monitor", de: "Alt+Tab zeigt nur die Fenster des eigenen Monitors", fr: "Alt+Tab affiche uniquement les fenêtres de l’écran concerné", tr: "Alt+Tab yalnızca bulunduğu ekranın pencerelerini gösterir", tw: "Alt+Tab 僅顯示目前顯示器的視窗", ko: "Alt+Tab에 현재 모니터의 창만 표시", uk: "Alt+Tab показує вікна лише свого монітора", pl: "Alt+Tab pokazuje tylko okna swojego monitora"), st::alttab_per_monitor(), || st::set_alttab_per_monitor(!st::alttab_per_monitor())));
    // which monitor that is: only while Alt+Tab keeps to one
    if st::alttab_per_monitor() {
        v.push(toggle(t!("Alt+Tab: монитор, на котором указатель мыши", "Alt+Tab uses the mouse pointer's monitor", ar: "يستخدم Alt+Tab شاشة مؤشر الماوس", ja: "Alt+Tab はマウス ポインターのあるモニターを使う", pt: "Alt+Tab usa o monitor onde está o ponteiro do mouse", zh: "Alt+Tab 使用鼠标指针所在的显示器", cs: "Alt+Tab používá monitor s ukazatelem myši", es: "Alt+Tab usa el monitor donde está el puntero del ratón", de: "Alt+Tab nutzt den Monitor mit dem Mauszeiger", fr: "Alt+Tab utilise l’écran où se trouve le pointeur de la souris", tr: "Alt+Tab fare işaretçisinin bulunduğu ekranı kullanır", tw: "Alt+Tab 使用滑鼠指標所在的顯示器", ko: "Alt+Tab에 마우스 포인터가 있는 모니터 사용", uk: "Alt+Tab: монітор, на якому вказівник миші", pl: "Alt+Tab używa monitora ze wskaźnikiem myszy"), crate::opt(Opt::AltTabPointer) != 0, || flip(Opt::AltTabPointer)));
    }
    v.extend([
    head(t!("Клики и мышь", "Clicks & mouse", ar: "النقرات والفأرة", zh: "点击与鼠标", tw: "按一下與滑鼠", es: "Clics y ratón", ja: "クリックとマウス", pt: "Cliques e mouse", uk: "Кліки та миша", fr: "Clics et souris", de: "Klicks und Maus", tr: "Tıklama ve fare", pl: "Kliknięcia i mysz")),
    toggle(t!("Клик по кнопке с несколькими окнами показывает превью", "Clicking a button with several windows shows previews", ar: "النقر على زر بعدة نوافذ يعرض معاينات", ja: "複数ウィンドウのボタンをクリックするとプレビュー", pt: "Clicar num botão com várias janelas mostra miniaturas", zh: "点击多窗口按钮时显示预览", es: "Hacer clic en un botón con varias ventanas muestra vistas previas", de: "Ein Klick auf eine Schaltfläche mit mehreren Fenstern zeigt Vorschauen", fr: "Cliquer sur un bouton associé à plusieurs fenêtres affiche leurs aperçus", tr: "Birden çok penceresi olan düğmeye tıklayınca önizlemeleri göster", tw: "按一下包含多個視窗的按鈕時顯示預覽", ko: "여러 창이 있는 단추를 클릭하면 미리 보기 표시", uk: "Клацання по кнопці з кількома вікнами показує мініатюри", pl: "Kliknięcie przycisku z kilkoma oknami pokazuje podglądy"), crate::opt(Opt::MenuClick) == 0, || flip(Opt::MenuClick)).hint(if crate::opt(Opt::GroupClick) != 0 { t!("только в обычном режиме", "Default mode only", ar: "الوضع الافتراضي فقط", ja: "既定モードのみ", pt: "apenas no modo Padrão", zh: "仅默认模式生效", es: "solo en modo Por defecto", de: "nur im Standardmodus", fr: "mode Par défaut uniquement", tr: "yalnızca Varsayılan modda", tw: "僅預設模式生效", ko: "기본값 모드에서만", uk: "лише в типовому режимі", pl: "Tylko w trybie domyślnym") } else { "" }),
    choice(t!("Задержка перед превью и подсказками", "Delay before previews and tips", ar: "التأخير قبل المعاينات والتلميحات", ja: "プレビューとヒントの表示待ち時間", pt: "Atraso antes das miniaturas e dicas", zh: "预览和提示的显示延迟", cs: "Prodleva před náhledy a popisky", es: "Retraso antes de las vistas previas y sugerencias", de: "Verzögerung vor Vorschauen und Tipps", fr: "Délai avant les aperçus et info-bulles", tr: "Önizleme ve ipuçlarından önceki gecikme", tw: "預覽和提示的顯示延遲", ko: "미리 보기 및 도움말 표시 지연 시간", uk: "Затримка перед мініатюрами й підказками", pl: "Opóźnienie podglądów i podpowiedzi"), &[short, normal, long], crate::opt(Opt::PreviewDelay), |v| crate::set_opt(Opt::PreviewDelay, v)),
    preferences::switch("DragPreviews", t!("Перетаскивать миниатюры окон в группе", "Drag to reorder window previews", es: "Arrastrar para reordenar las vistas previas de ventanas", ar: "اسحب لإعادة ترتيب معاينات النوافذ", tw: "拖曳以重新排列視窗預覽", fr: "Réorganiser les aperçus de fenêtres en les faisant glisser", de: "Fenstervorschauen durch Ziehen anordnen", tr: "Pencere önizlemelerini sürükleyerek sırala", pl: "Zmieniaj kolejność podglądów okien przeciąganiem"), false),
    choice(t!("Клик по группе окон", "Grouped icon click", ar: "النقر على الأيقونة المجمّعة", ja: "グループアイコンのクリック", pt: "Clique em ícone agrupado", zh: "点击分组图标", es: "Clic en icono agrupado", de: "Klick auf Gruppensymbol", fr: "Clic sur icône groupée", tr: "Gruplanmış simge tıklaması", tw: "按一下群組圖示", ko: "그룹 아이콘 클릭", uk: "Клацання по групі вікон", pl: "Kliknięcie zgrupowanej ikony"), &group_clicks, crate::opt(Opt::GroupClick), |v| crate::set_opt(Opt::GroupClick, v)),
    choice(t!("Средний клик по кнопке", "Middle click on a button", ar: "النقر الأوسط على زر", ja: "ボタンの中クリック", pt: "Clique do meio num botão", zh: "鼠标中键点击按钮", es: "Clic central en un botón", de: "Mittelklick auf eine Schaltfläche", fr: "Clic du milieu sur un bouton", tr: "Düğmeye orta tıklama", tw: "在按鈕上按中鍵", ko: "단추에서 마우스 가운데 클릭", uk: "Середній клік по кнопці", cs: "Kliknutí prostředním tlačítkem na tlačítko aplikace", pl: "Środkowy przycisk na ikonie"), &[
        (0u32, t!("Закрыть окно", "Close window", ar: "إغلاق النافذة", ja: "ウィンドウを閉じる", pt: "Fechar janela", zh: "关闭窗口", es: "Cerrar ventana", de: "Fenster schließen", fr: "Fermer la fenêtre", tr: "Pencereyi kapat", tw: "關閉視窗", ko: "창 닫기", uk: "Закрити вікно", cs: "Zavřít okno", pl: "Zamknij okno").to_string()),
        (1, t!("Новое окно приложения", "Open new instance", ar: "فتح نسخة جديدة", ja: "アプリの新しいウィンドウを開く", pt: "Abrir nova instância", zh: "打开新实例", es: "Abrir nueva instancia", de: "Neue Instanz öffnen", fr: "Ouvrir une nouvelle instance", tr: "Yeni örnek aç", tw: "開啟新應用程式視窗", ko: "새 인스턴스 열기", uk: "Нове вікно програми", cs: "Otevřít novou instanci", pl: "Otwórz nowe okno aplikacji").to_string()),
        (2, t!("Без действия", "Do nothing", ar: "لا تفعل شيئًا", zh: "无动作", tw: "不執行動作", ja: "何もしない", pt: "Não fazer nada", cs: "Nedělat nic", es: "No hacer nada", de: "Keine Aktion", fr: "Ne rien faire", tr: "İşlem yapma", ko: "동작 없음", uk: "Без дії", pl: "Nic nie rób").to_string()),
    ], crate::opt(Opt::MidNew), |v| crate::set_opt(Opt::MidNew, v)),
    toggle(t!("Колесо над кнопкой сворачивает и разворачивает окно", "Wheel over an app's button minimizes and maximizes its window", ar: "عجلة التمرير فوق زر تطبيق تصغّر نافذته وتكبّرها", ja: "アプリのボタン上のホイールでウィンドウを最小化・最大化", pt: "Roda do mouse sobre o botão de um app minimiza e maximiza a janela", zh: "在应用按钮上滚动滚轮可最小化或最大化其窗口", cs: "Kolečko nad tlačítkem aplikace minimalizuje a maximalizuje její okno", es: "La rueda sobre el botón de una app minimiza y maximiza su ventana", de: "Mausrad über einer App-Schaltfläche minimiert und maximiert das Fenster", fr: "La molette sur le bouton d’une application réduit et agrandit sa fenêtre", tr: "Uygulama düğmesi üzerinde tekerlek pencereyi küçültür ve büyütür", tw: "在應用程式按鈕上捲動滾輪可最小化或最大化其視窗", ko: "앱 단추 위에서 휠을 돌려 창 최소화 및 최대화", uk: "Коліщатко над кнопкою програми згортає та розгортає вікно", pl: "Kółko nad przyciskiem aplikacji minimalizuje i maksymalizuje jej okno"), crate::opt(Opt::WheelWindow) != 0, || flip(Opt::WheelWindow)),
    toggle(t!("Колесо меняет громкость только над значком звука", "Wheel changes the volume only over the sound icon", ja: "音量アイコンの上でだけホイールで音量を変更", pt: "A roda muda o volume só sobre o ícone de som", zh: "仅在声音图标上滚动滚轮时调节音量", es: "La rueda cambia el volumen solo sobre el icono de sonido", de: "Mausrad ändert die Lautstärke nur über dem Soundsymbol", fr: "La molette règle le volume uniquement sur l’icône du son", tr: "Tekerlek sesi yalnızca ses simgesinin üzerinde değiştirir", tw: "僅在音效圖示上捲動滾輪時調整音量", ko: "소리 아이콘 위에서만 휠로 볼륨 조절", uk: "Коліщатко змінює гучність лише над значком звуку", ar: "تغيّر عجلة التمرير مستوى الصوت فوق أيقونة الصوت فقط", pl: "Kółko zmienia głośność tylko nad ikoną dźwięku"), crate::opt(Opt::WheelVolIcon) != 0, || flip(Opt::WheelVolIcon)),
    toggle(t!("Колесо на левой половине панели меняет яркость", "Wheel on the left half of the bar changes brightness", ar: "عجلة التمرير على النصف الأيسر من الشريط تغيّر السطوع", ja: "バーの左半分でホイールを回して明るさを変更", pt: "Roda na metade esquerda da barra ajusta o brilho", zh: "在任务栏左半部分滚动滚轮可调节亮度", cs: "Kolečko na levé polovině lišty mění jas", es: "La rueda en la mitad izquierda de la barra cambia el brillo", de: "Mausrad auf der linken Hälfte der Leiste ändert die Helligkeit", fr: "La molette sur la moitié gauche de la barre règle la luminosité", tr: "Çubuğun sol yarısında tekerlek parlaklığı değiştirir", tw: "在工作列左半部捲動滾輪可調整亮度", ko: "작업 표시줄 왼쪽 절반에서 휠로 밝기 조절", uk: "Коліщатко на лівій половині панелі змінює яскравість"), crate::opt(Opt::WheelBright) != 0, || flip(Opt::WheelBright)).hint(t!("правая половина — громкость; на боковой панели — верхняя и нижняя", "right half adjusts volume; on a side bar, top and bottom halves", ar: "النصف الأيمن يضبط الصوت؛ وفي الشريط الجانبي العلوي والسفلي", ja: "右半分は音量、縦バーでは上半分と下半分", pt: "metade direita ajusta o volume; na barra lateral, superior e inferior", zh: "右半部分调节音量；侧边栏时为上半和下半", cs: "pravá polovina mění hlasitost; na boční liště horní a dolní", es: "la mitad derecha ajusta el volumen; en barra lateral, superior e inferior", de: "rechte Hälfte regelt die Lautstärke; bei seitlicher Leiste obere und untere", fr: "moitié droite pour le volume\u{00A0}; sur une barre latérale, haut et bas", tr: "sağ yarı sesi ayarlar; yan çubukta üst ve alt yarı", tw: "右半部調整音量；側邊欄時為上半與下半", ko: "오른쪽 절반은 볼륨, 세로 표시줄에서는 위쪽과 아래쪽", uk: "права половина — гучність; на бічній панелі — верхня й нижня")),
    choice(t!("Отмена перетаскивания", "Cancel a drag", ar: "إلغاء السحب", ja: "ドラッグの取り消し", pt: "Cancelar um arrasto", zh: "取消拖拽", es: "Cancelar un arrastre", fr: "Annuler un glissement", tr: "Sürüklemeyi iptal et", tw: "取消拖曳", ko: "드래그 취소", de: "Ziehen abbrechen", uk: "Скасування перетягування", pl: "Anulowanie przeciągania"), &[
        (0, t!("Правой кнопкой", "Right button", ar: "الزر الأيمن", ja: "右ボタン", pt: "Botão direito", zh: "右键", es: "Botón derecho", fr: "Bouton droit", tr: "Sağ tuş", tw: "滑鼠右鍵", ko: "오른쪽 버튼", de: "Rechte Maustaste", uk: "Правою кнопкою", pl: "Prawy przycisk").to_string()),
        (1, t!("Средней кнопкой", "Middle button", ar: "الزر الأوسط", ja: "中ボタン", pt: "Botão do meio", zh: "中键", es: "Botón central", fr: "Bouton du milieu", tr: "Orta tuş", tw: "滑鼠中鍵", ko: "가운데 버튼", de: "Mittlere Maustaste", uk: "Середньою кнопкою", pl: "Środkowy przycisk").to_string()),
        (2, t!("Выключено", "Off", ar: "إيقاف", ja: "オフ", pt: "Desligado", zh: "关", es: "Apagado", fr: "Désactivé", tr: "Kapalı", tw: "關閉", ko: "끄기", de: "Aus", uk: "Вимкнено", pl: "Wył.").to_string()),
    ], crate::opt(Opt::DragCancel), |v| crate::set_opt(Opt::DragCancel, v)).hint(t!("когда перетаскивание висит над панелью", "while something is dragged over the bar", ar: "أثناء سحب شيء فوق الشريط", ja: "バーの上に何かをドラッグしている間", pt: "enquanto algo é arrastado sobre a barra", zh: "当有东西拖到任务栏上时", es: "mientras se arrastra algo sobre la barra", de: "wenn etwas über die Leiste gezogen wird", tr: "bir şey çubuğun üzerine sürüklenirken", tw: "有項目拖曳至工作列上方時", ko: "항목이 작업 표시줄 위로 드래그되는 동안", uk: "коли щось перетягується над панеллю", fr: "pendant qu’un élément glisse sur la barre", de: "während etwas über die Leiste gezogen wird", tr: "çubuğun üzerinde bir şey sürüklenirken", pl: "gdy coś jest przeciągane nad paskiem")),
    toggle(t!("«Завершить процесс» в меню значка", "End process in the app menu", ar: "إنهاء العملية في قائمة التطبيق", ja: "アプリのメニューに「プロセスを終了」", pt: "Finalizar processo no menu do app", zh: "应用菜单中显示“结束进程”", es: "Finalizar proceso en el menú de la app", fr: "Terminer le processus dans le menu de l’application", ko: "앱 메뉴에 '프로세스 종료' 표시", tw: "在應用程式功能表中顯示「結束處理程序」", uk: "«Завершити процес» у меню значка", de: "Prozess beenden im App-Menü", pl: "Zakończ proces w menu aplikacji"), crate::opt(Opt::NoKill) == 0, || flip(Opt::NoKill)),
    head("Alt+Tab"),
    toggle(t!("Крупные карточки Alt+Tab", "Large Alt+Tab cards", ar: "بطاقات Alt+Tab كبيرة", ja: "Alt+Tab のカードを大きく", pt: "Cartões grandes no Alt+Tab", zh: "Alt+Tab 大卡片", es: "Tarjetas de Alt+Tab grandes", de: "Große Alt+Tab-Karten", fr: "Grandes vignettes Alt+Tab", tr: "Büyük Alt+Tab kartları", tw: "大型 Alt+Tab 卡片", ko: "Alt+Tab 미리 보기 크게 표시", uk: "Великі картки Alt+Tab", pl: "Duże karty Alt+Tab"), crate::opt(Opt::BigAltTab) != 0, || flip(Opt::BigAltTab)),
    toggle(t!("Alt+Tab: выбор окна мышью при наведении", "Alt+Tab: hovering picks a window", ar: "Alt+Tab: التمرير يختار نافذة", ja: "Alt+Tab: ポインターを重ねて選択", pt: "Alt+Tab: passar o mouse seleciona", zh: "Alt+Tab：鼠标悬停即选中", es: "Alt+Tab: pasar el ratón elige una ventana", de: "Alt+Tab: Zeigen wählt ein Fenster aus", fr: "Alt+Tab : survolez pour sélectionner une fenêtre", tr: "Alt+Tab: üzerine gelince pencereyi seç", tw: "Alt+Tab：滑鼠停留在視窗上即可選取", ko: "Alt+Tab에서 마우스를 올려 창 선택", uk: "Alt+Tab: вибір вікна наведенням миші", pl: "Alt+Tab: najechanie wybiera okno"), crate::opt(Opt::NoAltHover) == 0, || flip(Opt::NoAltHover)),
    head(t!("Уведомления", "Notifications", ar: "الإشعارات", ja: "通知", pt: "Notificações", zh: "通知", es: "Notificaciones", de: "Benachrichtigungen", tr: "Bildirimler", tw: "通知", ko: "알림", uk: "Сповіщення", fr: "Notifications", de: "Benachrichtigungen", tr: "Bildirimler", pl: "Powiadomienia")),
    toggle(t!("Всплывают у часов (без Проводника)", "Pop up by the clock (without Explorer)", ar: "يظهر بجانب الساعة (دون Explorer)", ja: "時計のそばに表示 (エクスプローラーなし)", pt: "Aparecem perto do relógio (sem o Explorer)", zh: "在时钟旁弹出（无资源管理器时）", es: "Aparecen junto al reloj (sin el Explorador)", de: "Erscheinen an der Uhr (ohne Explorer)", fr: "Afficher près de l’horloge (sans l’Explorateur)", tr: "Saatin yanında bildirim aç (Explorer olmadan)", tw: "在時鐘旁彈出（無檔案總管時）", ko: "Explorer 없이 시계 옆에 알림 표시", uk: "Спливають біля годинника (без Провідника)", pl: "Dymki przy zegarze (bez Eksploratora)"), crate::opt(Opt::NoToasts) == 0, || flip(Opt::NoToasts)),
    ]);
    if crate::opt(Opt::NoToasts) == 0 && crate::BAT.get().0 >= 0 {
        v.push(toggle(t!("Предупреждать о низком заряде батареи", "Warn when the battery is low", ar: "التحذير عند انخفاض البطارية", ja: "バッテリー残量が少ないときに警告", pt: "Avisar quando a bateria estiver fraca", zh: "电池电量不足时提醒", cs: "Upozornit na slabou baterii", es: "Avisar cuando la batería esté baja", de: "Bei niedrigem Akkustand warnen", fr: "Avertir lorsque la batterie est faible", tr: "Pil düşükken uyar", tw: "電池電量不足時提醒", ko: "배터리가 부족하면 알림", uk: "Попереджати про низький заряд батареї", pl: "Ostrzegaj o niskim poziomie baterii"), crate::opt(Opt::NoLowBattery) == 0, || flip(Opt::NoLowBattery)).hint(t!("при 15 % и 10 %, без Проводника", "at 15% and 10%, without Explorer", ar: "عند 15% و10%، دون Explorer", ja: "15% と 10% で (エクスプローラーなし)", pt: "em 15% e 10%, sem o Explorer", zh: "15% 和 10% 时（无资源管理器时）", cs: "při 15 % a 10 %, bez Průzkumníka", es: "al 15 % y al 10 %, sin el Explorador", de: "bei 15 % und 10 %, ohne Explorer", fr: "à 15 % et 10 %, sans l’Explorateur", tr: "%15 ve %10’da, Explorer olmadan", tw: "15% 和 10% 時（無檔案總管時）", ko: "15% 및 10%에서, Explorer 없이", uk: "за 15 % і 10 %, без Провідника", pl: "przy 15% i 10%, bez Eksploratora")));
    }
    v
}

/// The choices of a delay: 0 normal, 1 short, 2 long.
fn delay_names() -> [(u32, String); 3] {
    [(0u32, t!("Обычная", "Normal", ar: "عادي", ja: "標準", pt: "Normal", zh: "正常", cs: "Normální", es: "Normal", de: "Normal", fr: "Normal", tr: "Normal", tw: "正常", ko: "보통", uk: "Звичайна", pl: "Normalna").to_string()), (1, t!("Короткая", "Short", ar: "قصير", ja: "短い", pt: "Curto", zh: "短", cs: "Krátká", es: "Corto", de: "Kurz", fr: "Court", tr: "Kısa", tw: "短", ko: "짧게", uk: "Коротка", pl: "Krótkie").to_string()), (2, t!("Длинная", "Long", ar: "طويل", ja: "長い", pt: "Longo", zh: "长", cs: "Dlouhá", es: "Largo", de: "Lang", fr: "Long", tr: "Uzun", tw: "長", ko: "길게", uk: "Довга", pl: "Długie").to_string())]
}

pub(super) unsafe fn language_rows() -> Vec<Row> {
    use i18n::Lang::*;
    let mut v = vec![head(t!("Язык всех программ WinRust", "The language of every WinRust program", ar: "لغة كل برامج WinRust", ja: "すべての WinRust プログラムの言語", pt: "O idioma de todos os programas da WinRust", zh: "所有 WinRust 程序的语言", es: "El idioma de todos los programas de WinRust", de: "Die Sprache aller WinRust-Programme", fr: "Langue de tous les programmes WinRust", tr: "Tüm WinRust programlarının dili", tw: "所有 WinRust 程式的語言", ko: "모든 WinRust 프로그램의 언어", uk: "Мова всіх програм WinRust", pl: "Język wszystkich programów WinRust"))];
    v.extend([En, Ru, Ja, Pt, Zh, Cs, Es, De, Fr, Tr, ZhTw, Ko, Uk, Ar, Pl].into_iter().map(|l| {
        radio(l.name(), l == lang!(), move || {
            i18n::set_lang(l);
            InvalidateRect(BAR.load(Relaxed) as HWND, null(), 0);
        })
    }));
    v
}

pub(super) unsafe fn barmenu_rows() -> Vec<Row> {
    let op = i18n::style::bar_opacity();
    let entries = crate::barmenu::order();
    // the menu's own picture, edited where it stands: the chips sit on the rows of the menu itself
    let mut v = vec![head(t!("Меню при правом клике", "The menu as a right click shows it", ar: "القائمة كما يعرضها النقر الأيمن", ja: "右クリックで表示されるメニュー", pt: "O menu como um clique direito o mostra", zh: "右键看到的菜单", es: "El menú tal como lo muestra un clic derecho", de: "Menü bei Rechtsklick", fr: "Le menu tel qu'un clic droit l'affiche", tr: "Sağ tıklamanın gösterdiği menü", tw: "右鍵顯示的選單", ko: "오른쪽 클릭으로 보이는 메뉴", uk: "Меню під час правого клацання", pl: "Menu takie, jakie pokazuje prawy przycisk")).hint(t!("✕ — убрать · ↑↓ — передвинуть · ─ — разделитель над строкой", "✕ — remove · ↑↓ — move · ─ — a divider over the row", ar: "✕ — إزالة · ↑↓ — نقل · ─ — فاصل فوق الصف", ja: "✕ — 削除 · ↑↓ — 移動 · ─ — 行の上に区切り線", pt: "✕ — tira · ↑↓ — move · ─ — um separador sobre a linha", zh: "✕ — 移除 · ↑↓ — 移动 · ─ — 在该行上方加分隔线", es: "✕ — quita · ↑↓ — mueve · ─ — un separador sobre la fila", de: "✕ — entfernen · ↑↓ — verschieben · ─ — Trennlinie über der Zeile", fr: "✕ — retire · ↑↓ — déplace · ─ — un séparateur au-dessus de la ligne", tr: "✕ — kaldır · ↑↓ — taşı · ─ — satırın üstüne ayraç", tw: "✕ — 移除 · ↑↓ — 移動 · ─ — 在該列上方加分隔線", ko: "✕ — 제거 · ↑↓ — 이동 · ─ — 행 위에 구분선", uk: "✕ — прибрати · ↑↓ — пересунути · ─ — роздільник над рядком", pl: "✕ — usuń · ↑↓ — przenieś · ─ — separator nad wierszem"))];
    v.push(Row::new(String::new(), Kind::MenuList, move |code| {
        // a chip of the picture: its row and its action packed together (the row × 4 + the action)
        let (e, a) = (code / 4, code % 4);
        let preview = crate::barmenu::shown(&crate::barmenu::order(), |_| true);
        let Some(&(item, _)) = preview.get(e) else { return };
        let mut entries = crate::barmenu::order();
        match a {
            0 => entries.retain(|en| !matches!(en, crate::barmenu::Entry::Item(x) if *x == item)),
            1 => _ = crate::barmenu::shifted(&mut entries, item, true),
            2 => _ = crate::barmenu::shifted(&mut entries, item, false),
            _ => _ = crate::barmenu::divided(&mut entries, item),
        }
        crate::barmenu::save(&entries);
    }));
    let hidden: Vec<crate::barmenu::Item> = crate::barmenu::CATALOG.iter().copied().filter(|i| !entries.iter().any(|e| matches!(e, crate::barmenu::Entry::Item(x) if x == i))).collect();
    if !hidden.is_empty() {
        v.push(head(t!("Вне меню", "Not in the menu", ar: "ليس في القائمة", ja: "メニューにない項目", pt: "Fora do menu", zh: "不在菜单中", es: "Fuera del menú", de: "Nicht im Menü", fr: "Hors du menu", tr: "Menüde yok", tw: "不在選單中", ko: "메뉴에 없음", uk: "Поза меню", pl: "Poza menu")));
        for i in hidden {
            v.push(Row::new(crate::fly::menus::bar_menu_label(i, op), Kind::Action, move |_| {
                let mut entries = crate::barmenu::order();
                entries.push(crate::barmenu::Entry::Item(i));
                crate::barmenu::save(&entries);
            }).hint(t!("Нажмите, чтобы вернуть", "Click to put it back", ja: "クリックで戻す", pt: "Clique para devolver", zh: "点击以放回", es: "Haz clic para devolverlo", de: "Klicken, um es zurückzuholen", fr: "Cliquez pour le remettre", tr: "Geri almak için tıklayın", tw: "按一下即可放回", ko: "클릭하여 되돌리기", uk: "Натисніть, щоб повернути", ar: "انقر لإعادته", pl: "Kliknij, aby przywrócić")));
        }
    }
    v.push(Row::new(t!("Порядок как в Windows 10", "The order as in Windows 10", ar: "الترتيب كما في Windows 10", ja: "Windows 10 と同じ順序", pt: "A ordem como no Windows 10", zh: "与 Windows 10 相同的顺序", es: "El orden como en Windows 10", de: "Reihenfolge wie in Windows 10", fr: "L'ordre comme dans Windows 10", tr: "Windows 10'daki gibi sıra", tw: "與 Windows 10 相同的順序", ko: "Windows 10과 같은 순서", uk: "Порядок як у Windows 10", pl: "Kolejność jak w Windows 10"), Kind::Action, |_| {
        crate::barmenu::save(&crate::barmenu::default_order());
    }));
    v.push(toggle(t!("Сочетания клавиш в меню", "Keyboard shortcuts in the menu", ar: "اختصارات لوحة المفاتيح في القائمة", ja: "メニューのショートカット キー", pt: "Atalhos de teclado no menu", zh: "菜单中的快捷键", es: "Atajos de teclado en el menú", de: "Tastenkürzel im Menü", fr: "Raccourcis clavier dans le menu", tr: "Menüde kısayol tuşları", tw: "選單中的鍵盤快速鍵", ko: "메뉴의 키보드 단축키", uk: "Сполучення клавіш у меню", pl: "Skróty klawiszowe w menu"), crate::opt(Opt::NoMenuHints) == 0, || flip(Opt::NoMenuHints)).hint(t!("Win+D у «Показать рабочий стол» и другие", "Win+D by 'Show the desktop' and the others", ar: "Win+D بواسطة 'إظهار سطح المكتب' والبقية", ja: "「デスクトップの表示」の Win+D など", pt: "Win+D em 'Mostrar a área de trabalho' e outros", zh: "“显示桌面”旁的 Win+D 等", es: "Win+D en 'Mostrar el escritorio' y otros", de: "Win+D bei „Desktop anzeigen“ und andere", fr: "Win+D à côté de « Afficher le Bureau », entre autres", tr: "'Masaüstünü göster' yanındaki Win+D ve diğerleri", tw: "「顯示桌面」旁的 Win+D 等", ko: "'바탕 화면 보이기'의 Win+D 등", uk: "Win+D біля «Показати робочий стіл» та інші", pl: "Win+D przy „Pokaż pulpit” i inne")));
    v
}

pub(super) unsafe fn reset_rows() -> Vec<Row> {
    vec![
    head(t!("По умолчанию", "Defaults", ar: "الافتراضيات", ja: "既定値", pt: "Padrões", zh: "默认值", es: "Valores predeterminados", de: "Standardwerte", fr: "Valeurs par défaut", tr: "Varsayılanlar", tw: "預設值", ko: "기본값", uk: "За замовчуванням", pl: "Domyślne")),
    Row {
        confirm: true,
        ..Row::new(t!("Сбросить всё по умолчанию", "Reset everything to defaults", ar: "إعادة تعيين كل شيء إلى الإعدادات الافتراضية", ja: "すべて初期設定に戻す", pt: "Restaurar tudo ao padrão", zh: "将所有设置恢复默认", es: "Restablecer todo a los valores predeterminados", de: "Alles auf Standard zurücksetzen", fr: "Tout réinitialiser aux valeurs par défaut", tr: "Her şeyi varsayılana sıfırla", tw: "將所有設定重設為預設值", ko: "모든 설정을 기본값으로 초기화", uk: "Скинути все до типових", pl: "Przywróć wszystkie wartości domyślne"), Kind::Danger, |_| {
            super::reset::reset_everything();
        })
    },
]
}
