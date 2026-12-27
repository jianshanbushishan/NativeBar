//! The desktop preview and taskbar toggle for the WinRust installer.
use super::*;

pub(crate) const LIT: u32 = rgb(255, 150, 125);
pub(crate) const SOFT: u32 = rgb(222, 232, 242);
pub(crate) const INK: u32 = rgb(52, 59, 66);
pub(crate) const GREY: u32 = rgb(154, 163, 173);

pub(crate) struct Look {
    pub(crate) on: bool,
    pub(crate) word: Option<(&'static str, bool)>,
    pub(crate) faded: bool,
    pub(crate) now: bool,
}

pub(crate) struct State {
    pub(crate) page: u8,
    pub(crate) upd: bool,
    pub(crate) rm: Vec<usize>,
    pub(crate) add: Vec<usize>,
    pub(crate) steps: Vec<(usize, bool)>,
    pub(crate) results: Vec<(usize, bool, Option<String>)>,
    pub(crate) job: usize,
}
impl State {
    pub(crate) fn read() -> State {
        let (rm, add) = diff();
        State { page: PAGE.get(), upd: UPD_ONLY.get(), rm, add, steps: STEPS.lock().unwrap().clone(), results: RESULTS.lock().unwrap().clone(), job: JOB.load(Relaxed) }
    }

    pub(crate) fn look(&self, i: usize) -> Look {
        let installed = INSTALLED[i].load(Relaxed);
        let here = || t!("Установлен", "Installed", ar: "المثبتة", ja: "インストール済み", pt: "Instalado", zh: "已安装", es: "Instalado", de: "Installiert", fr: "Installé", tr: "Yüklü", tw: "已安裝", uk: "Установлено", pl: "Zainstalowano");
        let mut l = Look { on: installed, word: None, faded: false, now: false };
        if self.page != 0 {
            if let Some((_, install, err)) = self.results.iter().find(|r| r.0 == i) {
                l.word = Some(match err {
                    Some(_) => (t!("Ошибка", "Failed", ar: "فشل", ja: "失敗", pt: "Falhou", zh: "失败", es: "Falló", de: "Fehlgeschlagen", fr: "Échec", tr: "Başarısız", tw: "失敗", uk: "Помилка", pl: "Niepowodzenie"), true),
                    None if *install => (here(), false),
                    None => (t!("Удалён", "Removed", ar: "أُزيل", ja: "削除済み", pt: "Removido", zh: "已移除", es: "Quitado", de: "Entfernt", fr: "Supprimé", tr: "Kaldırıldı", tw: "已移除", uk: "Видалено", pl: "Usunięto"), false),
                });
            } else if let Some(&(_, install)) = self.steps.iter().find(|s| s.0 == i) {
                l.now = self.job == i;
                l.word = Some((if !l.now { t!("В очереди", "Queued", ar: "في الانتظار", ja: "待機中", pt: "Na fila", zh: "已排队", es: "En cola", de: "In der Warteschlange", fr: "En attente", tr: "Sırada", tw: "已排入佇列", uk: "У черзі", pl: "W kolejce") } else if install { t!("Установка…", "Installing…", ar: "جارٍ التثبيت…", ja: "インストール中…", pt: "Instalando…", zh: "正在安装…", es: "Instalando…", de: "Installation läuft …", fr: "Installation…", tr: "Yükleniyor…", tw: "正在安裝…", uk: "Установлення…", pl: "Instalowanie…") } else { t!("Удаление…", "Removing…", ar: "جارٍ الإزالة…", ja: "削除中…", pt: "Removendo…", zh: "正在移除…", es: "Quitando…", de: "Wird entfernt …", fr: "Suppression…", tr: "Kaldırılıyor…", tw: "正在移除…", uk: "Видалення…", pl: "Usuwanie…") }, false));
            }
        } else if self.upd {
            let stale = STALE[i].load(Relaxed);
            l.faded = !stale;
            l.on = if stale { PICK[i].load(Relaxed) } else { installed };
            if installed {
                l.word = Some((if !stale { t!("Актуально", "Up to date", ar: "محدّث", ja: "最新です", pt: "Atualizado", zh: "已是最新", es: "Al día", de: "Aktuell", fr: "À jour", tr: "Güncel", tw: "已是最新版本", ko: "최신 상태입니다", uk: "Актуально", pl: "Aktualne") } else if l.on { t!("Будет обновлён", "Will be updated", ar: "سيُحدّث", ja: "更新されます", pt: "Será atualizado", zh: "将被更新", es: "Se actualizarán", tw: "將會更新", uk: "Буде оновлено", de: "Wird aktualisiert", pl: "Zostanie zaktualizowane") } else { t!("Не меняется", "Left as it is", ar: "تُرك كما هو", ja: "変更なし", pt: "Fica como está", zh: "保持不变", es: "Se deja como está", tw: "保持不變", uk: "Не змінюється", de: "Bleibt unverändert", pl: "Bez zmian") }, false));
            }
        } else {
            l.on = SELECTED[i].load(Relaxed);
            l.word = if self.rm.contains(&i) {
                Some((t!("Будет удалён", "Will be removed", ar: "سيُزال", ja: "削除されます", pt: "Será removido", zh: "将被移除", es: "Se quitará", de: "Wird entfernt", fr: "Sera supprimé", tr: "Kaldırılacak", tw: "將會移除", uk: "Буде видалено", pl: "Zostanie usunięte"), true))
            } else if self.add.contains(&i) {
                Some((t!("Будет установлен", "Will be installed", ar: "سيُثبّت", ja: "インストールされます", pt: "Será instalado", zh: "将被安装", es: "Se instalará", de: "Wird installiert", fr: "Sera installé", tr: "Yüklenecek", tw: "將會安裝", uk: "Буде встановлено", pl: "Zostanie zainstalowane"), false))
            } else {
                installed.then(|| (here(), false))
            };
        }
        l
    }
}

pub(super) fn part_at(inside: impl Fn(Box4) -> bool) -> Option<usize> {
    rows().find(|&i| inside(part_box(PLUGINS[i].name)))
}

pub(crate) fn part_box(name: &str) -> Box4 {
    place(name).unwrap_or(if name == "topbar" { [0.0, BAR_T, DESK_W, DESK_H] } else { [0.0; 4] })
}

pub(super) fn primary() -> (String, u8) {
    if PAGE.get() == 3 {
        return (t!("Закрыть", "Close", ar: "إغلاق", ja: "閉じる", pt: "Fechar", zh: "关闭", es: "Cerrar", de: "Schließen", fr: "Fermer", tr: "Kapat", tw: "關閉", uk: "Закрити", pl: "Zamknij").into(), 0);
    }
    if UPD_ONLY.get() {
        let n_pick = picked().len();
        return if n_pick == 0 { (t!("Ничего не выбрано", "Nothing selected", ar: "لم يُحدّد شيء", ja: "未選択", pt: "Nada selecionado", zh: "未选择", es: "No hay nada seleccionado", tw: "未選取任何項目", uk: "Нічого не вибрано", de: "Nichts ausgewählt", pl: "Nic nie wybrano").into(), 3) } else { (tf!("Обновить ({n_pick})", "Update ({n_pick})", ar: "تحديث ({n_pick})", ja: "更新 ({n_pick})", pt: "Atualizar ({n_pick})", zh: "更新（{n_pick}）", es: "Actualizar ({n_pick})", tw: "更新（{n_pick}）", uk: "Оновити ({n_pick})", de: "Aktualisieren ({n_pick})", pl: "Zaktualizuj ({n_pick})"), 0) };
    }
    let (rm, add) = diff();
    match (rm.len(), add.len()) {
        (0, 0) if !rows().any(|i| INSTALLED[i].load(Relaxed)) => (t!("Ничего не выбрано", "Nothing selected", de: "Nichts ausgewählt", ar: "لم يُحدّد شيء", ja: "未選択", pt: "Nada selecionado", zh: "未选择", es: "No hay nada seleccionado", tw: "未選取任何項目", uk: "Нічого не вибрано", pl: "Nic nie wybrano").into(), 3),
        (0, 0) if any_stale() => (t!("Обновить…", "Update…", de: "Aktualisieren…", ar: "تحديث…", ja: "更新…", pt: "Atualizar…", zh: "更新…", es: "Actualizar…", tw: "更新…", uk: "Оновити…", pl: "Zaktualizuj…").into(), 0),
        (0, 0) => (t!("Всё актуально", "Up to date", ar: "محدّث", ja: "最新です", pt: "Atualizado", zh: "已是最新", es: "Al día", de: "Aktuell", fr: "À jour", tr: "Güncel", tw: "已是最新版本", ko: "최신 상태입니다", uk: "Усе актуально", pl: "Aktualne").into(), 3),
        (0, a) => (tf!("Установить ({a})", "Install ({a})", ar: "تثبيت ({a})", ja: "インストール ({a})", pt: "Instalar ({a})", zh: "安装（{a}）", es: "Instalar ({a})", de: "Installieren ({a})", fr: "Installer ({a})", tr: "Yükle ({a})", tw: "安裝（{a}）", uk: "Установити ({a})", pl: "Zainstaluj ({a})"), 0),
        (r, 0) => (tf!("Удалить ({r})", "Remove ({r})", ar: "إزالة ({r})", ja: "削除 ({r})", pt: "Remover ({r})", zh: "移除（{r}）", es: "Quitar ({r})", de: "Entfernen ({r})", fr: "Supprimer ({r})", tr: "Kaldır ({r})", tw: "移除（{r}）", uk: "Видалити ({r})", pl: "Usuń ({r})"), 2),
        (r, a) => (tf!("Применить +{a} −{r}", "Apply +{a} −{r}", ar: "تطبيق +{a} −{r}", ja: "適用 +{a} −{r}", pt: "Aplicar +{a} −{r}", zh: "应用 +{a} −{r}", es: "Aplicar +{a} −{r}", de: "Anwenden +{a} −{r}", fr: "Appliquer +{a} −{r}", tr: "Uygula +{a} -{r}", tw: "套用 +{a} −{r}", uk: "Застосувати +{a} −{r}", pl: "Zastosuj +{a} −{r}"), 0),
    }
}

pub(super) fn secondary() -> Option<(usize, &'static str)> {
    match PAGE.get() {
        3 => Some((ID_BACK, t!("К параметрам", "Options", ar: "الخيارات", ja: "オプション", pt: "Opções", zh: "选项", es: "Opciones", de: "Zu den Optionen", tr: "Seçenekler", tw: "選項", uk: "До параметрів", pl: "Opcje"))),
        0 if UPD_ONLY.get() => Some((ID_BACK, t!("Назад", "Back", ar: "رجوع", ja: "戻る", pt: "Voltar", zh: "上一步", es: "Atrás", de: "Zurück", fr: "Retour", tr: "Geri", tw: "上一步", ko: "뒤로", uk: "Назад", pl: "Wstecz"))),
        0 if any_stale() && diff() != (vec![], vec![]) => Some((ID_UPD_PAGE, t!("Обновить…", "Update…", de: "Aktualisieren…", ar: "تحديث…", ja: "更新…", pt: "Atualizar…", zh: "更新…", es: "Actualizar…", tw: "更新…", uk: "Оновити…", pl: "Zaktualizuj…"))),
        _ => None,
    }
}

pub(super) unsafe fn paint(ui: &Ui, hover: Option<usize>) {
    let s = State::read();
    ui.gradient([0.0, 0.0, DESK_W, DESK_H], rgb(15, 42, 71), rgb(40, 112, 160));
    if let Some(i) = PLUGINS.iter().position(|p| p.name == "topbar") {
        taskbar(ui, i, &s, hover);
    }
    let over = hover.filter(|&h| (ID_CHECK..ID_CHECK + PLUGINS.len()).contains(&h)).map(|h| h - ID_CHECK);
    headline(ui, &s, over);
    footer(ui, &s, hover);
}

pub(crate) fn pulse() -> f32 {
    let t = clock(1200);
    if t < 0.5 { t * 2.0 } else { 2.0 - t * 2.0 }
}

pub(crate) fn clock(ms: u128) -> f32 {
    (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()) % ms) as f32 / ms as f32
}

pub(crate) fn mark(l: &Look) -> &'static str {
    if l.on { "\u{E73E}" } else { "\u{E710}" }
}

pub(crate) fn word_color(on: bool, bad: bool) -> u32 {
    match (on, bad) {
        (true, true) => rgb(255, 138, 128),
        (true, false) => LIT,
        (false, true) => rgb(176, 28, 20),
        (false, false) => INK,
    }
}

pub(crate) unsafe fn taskbar(ui: &Ui, i: usize, s: &State, hover: Option<usize>) {
    let (l, b, icons) = (s.look(i), part_box("topbar"), winrust_common::style::icon_face());
    let hot = hover == Some(ID_CHECK + i);
    let (bg, fg) = if l.on { (rgb(21, 24, 27), LIT) } else { (rgb(227, 232, 238), INK) };
    ui.shape(b, 0.0, argb(if hot { lerp(bg, GREY, 0.25) } else { bg }, 255));
    if l.now {
        ui.shape([b[0], b[1], b[2], b[1] + 3.0], 0.0, argb(rgb(255, 255, 255), 90 + (165.0 * pulse()) as u8));
    }
    ui.text_in(mark(&l), [14.0, b[1], 32.0, b[3]], 12.0, 400, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE, icons);
    let name = format!("{} · {}", PLUGINS[i].title.get(), if l.on { "WinRust" } else { "Windows" });
    ui.text(&name, [40.0, b[1], 390.0, b[3]], 13.0, 600, fg, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    for (k, g) in ["\u{E80A}", "\u{E721}", "\u{E8B7}", "\u{E774}", "\u{E715}"].into_iter().enumerate() {
        let x = DESK_W / 2.0 + (k as f32 - 2.0) * 36.0;
        ui.text_in(g, [x - 14.0, b[1], x + 14.0, b[3]], 17.0, 400, fg, DT_CENTER | DT_VCENTER | DT_SINGLELINE, icons);
    }
    if let Some((word, bad)) = l.word {
        ui.text(word, [600.0, b[1], DESK_W - 16.0, b[3]], 12.0, 600, word_color(l.on, bad), DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }
    if l.faded {
        ui.shape(b, 0.0, argb(rgb(22, 62, 98), 170));
    }
}

pub(crate) unsafe fn headline(ui: &Ui, s: &State, over: Option<usize>) {
    let (msg, ok) = MSG.lock().unwrap().clone();
    let all = REMOVING_ALL.get();
    let red = rgb(255, 176, 168);
    let (head, sub, fg) = match s.page {
        0 => {
            let head = if s.upd { t!("Обновление", "Update", ja: "更新", pt: "Atualização", zh: "更新", es: "Actualizar", tw: "更新", uk: "Оновлення", ar: "التحديث", de: "Update", pl: "Aktualizacja") } else { t!("Панель задач WinRust", "WinRust Taskbar", zh: "WinRust 任务栏", tw: "WinRust 工作列", ja: "WinRust タスクバー", ko: "WinRust 작업 표시줄", de: "WinRust-Taskleiste", fr: "Barre des tâches WinRust", es: "Barra de tareas WinRust", pt: "Barra de tarefas WinRust", tr: "WinRust Görev Çubuğu", uk: "Панель завдань WinRust", ar: "شريط مهام WinRust", pl: "Pasek zadań WinRust") };
            let (sub, fg) = if let Some(i) = over {
                (PLUGINS[i].desc.get().to_string(), SOFT)
            } else if !msg.is_empty() {
                (msg, if ok { SOFT } else { red })
            } else if !winrust_common::proc::elevated() {
                (t!("Нет прав администратора: запустите от имени администратора", "Not an administrator: run the installer as administrator", ar: "لست مسؤولًا: شغّل المثبّت كمسؤول", ja: "管理者ではありません: 管理者として実行してください", pt: "Sem direitos de administrador: execute como administrador", zh: "没有管理员权限：请以管理员身份运行", es: "Sin permisos de administrador: ejecuta el instalador como administrador", de: "Kein Administrator: Starten Sie das Setup als Administrator", fr: "Vous n’êtes pas administrateur : relancez l’installeur en tant qu’administrateur", tr: "Yönetici izni yok: kurucuyu yönetici olarak aç", tw: "沒有系統管理員權限：請以系統管理員身分執行安裝程式", ko: "관리자 권한이 없습니다. 설치 프로그램을 관리자 권한으로 실행하세요.", uk: "Немає прав адміністратора: запустіть від імені адміністратора", pl: "Brak uprawnień administratora: uruchom instalator jako administrator").into(), red)
            } else if s.upd {
                (t!("Отмеченное обновится из этой версии установщика. Настройки сохраняются.", "The ticked components are updated from this installer. Settings are kept.", ar: "تُحدّث المكونات المحددة من هذا المثبّت. وتبقى الإعدادات كما هي.", ja: "チェックしたものをこのインストーラーから更新します。設定は保持されます。", pt: "Os marcados são atualizados a partir deste instalador. As configurações são mantidas.", zh: "勾选的组件将用此安装程序更新，设置会保留。", es: "Los componentes marcados se actualizan desde este instalador. La configuración se conserva.", tw: "已勾選的元件將由此安裝程式進行更新，設定將會保留。", uk: "Позначені компоненти оновляться з цієї версії інсталятора. Параметри зберігаються.", de: "Die angehakten Komponenten werden aus diesem Installer aktualisiert. Einstellungen bleiben erhalten.", pl: "Zaznaczone składniki zostaną zaktualizowane z tego instalatora. Ustawienia zostaną zachowane.").into(), SOFT)
            } else {
                (PLUGINS[0].desc.get().to_string(), SOFT)
            };
            (head, sub, fg)
        }
        2 => {
            let head = if all { t!("Удаление WinRust", "Removing WinRust", ar: "جارٍ إزالة WinRust", ja: "WinRust を削除しています", pt: "Removendo a WinRust", zh: "正在移除 WinRust", es: "Quitando WinRust", de: "WinRust wird entfernt", fr: "Désinstallation de WinRust", tr: "WinRust kaldırılıyor", tw: "正在移除 WinRust", uk: "Видалення WinRust", pl: "Usuwanie WinRust") } else { t!("Установка WinRust", "Installing WinRust", ar: "جارٍ تثبيت WinRust", ja: "WinRust をインストールしています", pt: "Instalando a WinRust", zh: "正在安装 WinRust", es: "Instalando WinRust", de: "WinRust wird installiert", fr: "Installation de WinRust", tr: "WinRust yükleniyor", tw: "正在安裝 WinRust", uk: "Установлення WinRust", pl: "Instalowanie WinRust") };
            let now = match s.steps.iter().position(|&(i, _)| i == s.job) {
                _ if all => t!("Возвращаются стандартные части Windows…", "Bringing the stock Windows parts back…", ar: "جارٍ إعادة أجزاء Windows الأصلية…", ja: "Windows 標準の部品を戻しています…", pt: "Trazendo de volta as partes originais do Windows…", zh: "正在恢复系统自带的 Windows 部件…", es: "Devolviendo las partes originales de Windows…", de: "Die Standardteile von Windows werden wiederhergestellt …", fr: "Restauration des composants Windows d’origine…", tr: "Windows'un kendi bileşenleri geri getiriliyor…", tw: "正在還原 Windows 原廠元件…", uk: "Повертаються стандартні компоненти Windows…", pl: "Przywracanie oryginalnych elementów Windows…").to_string(),
                Some(q) => format!("{}: {}  ({} / {})", if s.steps[q].1 { t!("Устанавливается", "Installing", ar: "جارٍ التثبيت", ja: "インストール中", pt: "Instalando", zh: "正在安装", es: "Instalando", de: "Wird installiert", fr: "Installation en cours", tr: "Yükleniyor", tw: "正在安裝", uk: "Встановлюється", pl: "Instalowanie") } else { t!("Удаляется", "Removing", ar: "جارٍ الإزالة", ja: "削除中", pt: "Removendo", zh: "正在移除", es: "Quitando", de: "Wird entfernt", fr: "Suppression", tr: "Kaldırılıyor", tw: "正在移除", uk: "Видаляється", pl: "Usuwanie") }, PLUGINS[s.job].title.get(), q + 1, s.steps.len()),
                None => t!("Подготовка и точка восстановления…", "Preparing and making a restore point…", ar: "جارٍ التحضير وإنشاء نقطة استعادة…", ja: "準備と復元ポイントの作成中…", pt: "Preparando e criando um ponto de restauração…", zh: "正在准备并创建还原点…", es: "Preparando y creando un punto de restauración…", de: "Vorbereitung und Erstellen eines Wiederherstellungspunkts …", fr: "Préparation et création d’un point de restauration…", tr: "Hazırlanıyor ve geri yükleme noktası oluşturuluyor…", tw: "正在準備並建立還原點…", uk: "Підготовка й створення точки відновлення…", pl: "Przygotowywanie i tworzenie punktu przywracania…").to_string(),
            };
            (head, format!("{now}\n{}", t!("Не закрывайте окно до конца. Экран может мигнуть, пока меняются части Windows.", "Keep the window open until it finishes. The screen may flicker while Windows parts are swapped.", ar: "أبقِ النافذة مفتوحة حتى ينتهي. قد تومض الشاشة أثناء تبديل أجزاء Windows.", ja: "完了するまでウィンドウを閉じないでください。Windows の部品を入れ替える間、画面がちらつくことがあります。", pt: "Mantenha a janela aberta até terminar. A tela pode piscar enquanto partes do Windows são trocadas.", zh: "完成之前请不要关闭窗口。替换 Windows 部件时屏幕可能会闪烁。", es: "Deja la ventana abierta hasta que termine. La pantalla puede parpadear mientras se cambian partes de Windows.", de: "Lassen Sie das Fenster geöffnet, bis der Vorgang abgeschlossen ist. Der Bildschirm kann flackern, während Windows-Teile ausgetauscht werden.", fr: "Gardez cette fenêtre ouverte jusqu’à la fin. L’écran peut clignoter pendant le remplacement des composants Windows.", tr: "İşlem bitene kadar pencereyi açık tut. Windows bileşenleri değişirken ekran titreyebilir.", tw: "完成前請勿關閉此視窗。取代 Windows 元件時，螢幕可能會閃爍。", uk: "Не закривайте вікно до завершення. Екран може блимнути, поки замінюються компоненти Windows.", pl: "Nie zamykaj okna do zakończenia. Ekran może migotać podczas podmiany elementów Windows.")), SOFT)
        }
        _ => {
            let head = match (ok, all) {
                (true, true) => t!("WinRust удалён", "WinRust has been removed", ar: "أُزيل WinRust", ja: "WinRust を削除しました", pt: "A WinRust foi removida", zh: "WinRust 已移除", es: "WinRust se ha quitado", de: "WinRust wurde entfernt", fr: "WinRust a été désinstallé", tr: "WinRust kaldırıldı", tw: "WinRust 已移除", uk: "WinRust видалено", pl: "Usunięto WinRust"),
                (true, false) => t!("Установка WinRust завершена", "WinRust setup has finished", ar: "انتهى إعداد WinRust", ja: "WinRust のセットアップが完了しました", pt: "A instalação da WinRust terminou", zh: "WinRust 安装已完成", es: "La instalación de WinRust ha terminado", de: "Das WinRust-Setup ist abgeschlossen", fr: "L’installation de WinRust est terminée", tr: "WinRust kurulumu tamamlandı", tw: "WinRust 安裝已完成", uk: "Установлення WinRust завершено", pl: "Zakończono instalację WinRust"),
                (false, _) => t!("Готово, но не всё получилось", "Finished, but not everything worked", ar: "انتهى، لكن لم ينجح كل شيء", ja: "完了しましたが、一部失敗しました", pt: "Concluído, mas nem tudo funcionou", zh: "已完成，但有部分失败", es: "Terminó, pero no todo funcionó", de: "Abgeschlossen, aber nicht alles hat funktioniert", fr: "Terminé, mais certaines opérations ont échoué", tr: "Bitti ama bazı şeyler yolunda gitmedi", tw: "已完成，但部分項目發生問題", uk: "Завершено, але не все вдалося", pl: "Zakończono, ale nie wszystko się udało"),
            };
            let sub = if !ok {
                over.and_then(|i| s.results.iter().find(|r| r.0 == i)).and_then(|r| r.2.clone()).unwrap_or(msg)
            } else if all {
                t!("Вернулась стандартная панель задач Windows.", "The stock Windows taskbar is back.", zh: "系统自带的 Windows 任务栏已恢复。", tw: "標準的 Windows 工作列已還原。", ja: "標準の Windows タスクバーが戻りました。", de: "Die Standard-Taskleiste von Windows ist zurück.", fr: "La barre des tâches Windows d’origine est restaurée.", es: "Volvió la barra de tareas original de Windows.", pt: "A barra de tarefas padrão do Windows voltou.", tr: "Standart Windows görev çubuğu geri geldi.", uk: "Повернулася стандартна панель завдань Windows.", ar: "عاد شريط مهام Windows الأصلي.", pl: "Oryginalny pasek zadań Windows wrócił.").to_string()
            } else {
                format!("{}\n{msg}", t!("Компоненты уже работают. Перезагрузка не обязательна.", "The components are already running. No restart is needed.", ar: "المكونات تعمل بالفعل. لا حاجة إلى إعادة التشغيل.", ja: "コンポーネントはすでに動作しています。再起動は不要です。", pt: "Os componentes já estão funcionando. Não é preciso reiniciar.", zh: "组件已在运行，无需重启。", es: "Los componentes ya están en marcha. No hace falta reiniciar.", de: "Die Komponenten laufen bereits. Ein Neustart ist nicht nötig.", fr: "Les composants sont déjà actifs. Aucun redémarrage n’est nécessaire.", tr: "Bileşenler çalışıyor. Yeniden başlatmana gerek yok.", tw: "元件已在執行中，無須重新啟動。", uk: "Компоненти вже працюють. Перезавантаження не обов'язкове.", pl: "Składniki już działają. Ponowne uruchomienie nie jest potrzebne."))
            };
            (head, sub, if ok { SOFT } else { red })
        }
    };
    ui.text(head, [40.0, SAY_T, DESK_W - 40.0, SAY_T + 30.0], 21.0, 600, TEXT, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
    ui.text(&sub, [60.0, SAY_T + 32.0, DESK_W - 60.0, BAR_T - 4.0], 13.0, 400, fg, DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL | DT_END_ELLIPSIS);
}
