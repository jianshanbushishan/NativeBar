//! Hit testing, clicks and the window procedure.
use super::*;

pub(crate) unsafe fn hit(hwnd: HWND, lp: isize) -> Option<usize> {
    let (x, y) = ((lp & 0xFFFF) as i16 as f32, ((lp >> 16) & 0xFFFF) as i16 as f32);
    let mut rc: RECT = zeroed();
    let s = scale();
    GetClientRect(hwnd, &mut rc);
    let w = rc.right as f32 / s;
    let inside = |b: Box4| x >= b[0] * s && x <= b[2] * s && y >= b[1] * s && y <= b[3] * s;
    if DIALOG.with_borrow(|d| d.is_some()) {
        let (_, cancel, ok) = dialog_boxes(w);
        return if inside(ok) { Some(ID_OK) } else if inside(cancel) { Some(ID_CANCEL) } else { None };
    }
    if BUSY.load(Relaxed) {
        return None;
    }
    if inside(lang_box()) {
        return Some(ID_LANG);
    }
    let n_inst = rows().any(|i| INSTALLED[i].load(Relaxed));
    match PAGE.get() {
        0 => {
            let upd = UPD_ONLY.get();
            if let Some(i) = desk::part_at(inside) {
                return (!upd || STALE[i].load(Relaxed)).then_some(ID_CHECK + i);
            }
            if !upd && n_inst && inside(rollback_box()) {
                return Some(ID_ROLLBACK);
            }
            if inside(back_box()) {
                return desk::secondary().map(|(id, _)| id);
            }
            (inside(primary_box()) && desk::primary().1 != 3).then_some(ID_MAIN)
        }
        3 => {
            if let Some(i) = desk::part_at(inside) {
                return RESULTS.lock().unwrap().iter().any(|r| r.0 == i && r.2.is_some()).then_some(ID_CHECK + i);
            }
            if inside(back_box()) {
                return Some(ID_BACK);
            }
            inside(primary_box()).then_some(ID_MAIN)
        }
        _ => None,
    }
}

pub(crate) unsafe fn click(hwnd: HWND, id: usize) {
    if id == ID_OK || id == ID_CANCEL {
        return close_dialog(hwnd, id == ID_OK);
    }
    if BUSY.load(Relaxed) {
        return;
    }
    let repaint = || InvalidateRect(hwnd, null(), 0);
    match (PAGE.get(), id) {
        (_, ID_LANG) => {
            open_lang_list(hwnd);
            HOVER.set(None);
            repaint();
        }
        (0, ID_UPD_PAGE) => {
            open_update_page();
            repaint();
        }
        (0, ID_MAIN) if !UPD_ONLY.get() && diff() == (vec![], vec![]) && any_stale() => {
            open_update_page();
            repaint();
        }
        (0, ID_ROLLBACK) => ask(hwnd, Dialog {
            title: t!("Удалить WinRust?", "Remove WinRust?", ar: "هل تريد إزالة WinRust؟", ja: "WinRust を削除しますか?", pt: "Remover a WinRust?", zh: "移除 WinRust？", es: "¿Quitar WinRust?", de: "WinRust entfernen?", fr: "Désinstaller WinRust ?", tr: "WinRust kaldırılsın mı?", tw: "要移除 WinRust 嗎？", uk: "Видалити WinRust?", pl: "Usunąć WinRust?").into(),
            text: t!("Панель задач WinRust будет удалена. Вернётся стандартная панель задач Windows.", "The WinRust taskbar will be removed. The stock Windows taskbar comes back.", zh: "WinRust 任务栏将被移除，系统自带的 Windows 任务栏将会恢复。", tw: "WinRust 工作列將會移除，標準的 Windows 工作列將會還原。", ja: "WinRust タスクバーが削除され、標準の Windows タスクバーが戻ります。", de: "Die WinRust-Taskleiste wird entfernt. Die Standard-Taskleiste von Windows kehrt zurück.", fr: "La barre des tâches WinRust sera supprimée. La barre des tâches Windows d’origine sera restaurée.", es: "Se quitará la barra de tareas de WinRust. Volverá la barra de tareas original de Windows.", pt: "A barra de tarefas WinRust será removida. A barra de tarefas padrão do Windows volta.", tr: "WinRust görev çubuğu kaldırılacak. Standart Windows görev çubuğu geri gelecek.", uk: "Панель завдань WinRust буде видалено. Повернеться стандартна панель завдань Windows.", ar: "سيُزال شريط مهام WinRust ويعود شريط مهام Windows الأصلي.", pl: "Pasek zadań WinRust zostanie usunięty. Wróci oryginalny pasek zadań Windows.").into(),
            ok: t!("Удалить всё", "Remove all", ar: "إزالة الكل", ja: "すべて削除", pt: "Remover tudo", zh: "全部移除", es: "Quitar todo", de: "Alles entfernen", fr: "Tout supprimer", tr: "Hepsini kaldır", tw: "全部移除", uk: "Видалити все", pl: "Usuń wszystko").into(),
            danger: true,
            act: Act::Rollback,
        }),
        (0, ID_BACK) => {
            UPD_ONLY.set(false);
            HOVER.set(None);
            repaint();
        }
        (0, i) if i >= ID_CHECK && UPD_ONLY.get() => {
            let i = i - ID_CHECK;
            if STALE[i].load(Relaxed) {
                PICK[i].fetch_xor(true, Relaxed);
            }
            repaint();
        }
        (0, ID_MAIN) if UPD_ONLY.get() => {
            ask(hwnd, Dialog {
                title: t!("Обновить выбранные?", "Update the selected?", ar: "هل تريد تحديث المحددة؟", ja: "選択したものを更新しますか?", pt: "Atualizar os selecionados?", zh: "更新所选项目？", es: "¿Actualizar lo seleccionado?", tw: "要更新所選項目嗎？", uk: "Оновити вибрані?", de: "Ausgewählte aktualisieren?", pl: "Zaktualizować wybrane?").into(),
                text: tf!("Будут обновлены из этой версии установщика: {}. Настройки сохраняются.", "Updated from this installer: {}. Settings are kept.", zh: "将用此安装程序更新：{}。设置会保留。", tw: "將由此安裝程式更新：{}。設定將會保留。", ja: "このインストーラーから更新: {}。設定は保持されます。", de: "Werden aus diesem Installer aktualisiert: {}. Einstellungen bleiben erhalten.", fr: "Mis à jour depuis cet installeur : {}. Les réglages sont conservés.", es: "Actualizado desde este instalador: {}. La configuración se conserva.", pt: "Atualizados a partir deste instalador: {}. As configurações são mantidas.", uk: "Буде оновлено з цієї версії інсталятора: {}. Налаштування збережуться.", ar: "تُحدّث من هذا المثبّت: {}. وتبقى الإعدادات.", pl: "Z tego instalatora zostaną zaktualizowane: {}. Ustawienia zostaną zachowane.", names(&picked())),
                ok: t!("Обновить", "Update", ar: "التحديث", ja: "更新", pt: "Atualizar", zh: "更新", es: "Actualizar", tw: "更新", uk: "Оновити", de: "Aktualisieren", pl: "Aktualizuj").into(),
                danger: false,
                act: Act::UpdatePicked,
            })
        }
        (0, i) if (ID_CHECK..ID_CHECK + PLUGINS.len()).contains(&i) => {
            MSG.lock().unwrap().0.clear();
            SELECTED[i - ID_CHECK].fetch_xor(true, Relaxed);
            repaint();
        }
        (0, ID_MAIN) => {
            let (rm, add) = diff();
            let mut text = String::new();
            if !add.is_empty() {
                text.push_str(&tf!("Будет установлено: {}.", "To be installed: {}.", ar: "ستُثبّت: {}.", ja: "インストールされるもの: {}。", pt: "Serão instalados: {}.", zh: "将安装：{}。", es: "Se instalará: {}.", de: "Wird installiert: {}.", fr: "À installer : {}.", tr: "Yüklenecek: {}.", tw: "將安裝：{}。", uk: "Буде встановлено: {}.", pl: "Do zainstalowania: {}.", names(&add)));
            }
            if !rm.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&tf!("Будет удалено: {} (вернутся стандартные части Windows).", "To be removed: {} (the stock Windows parts come back).", ar: "ستُزال: {} (وتعود أجزاء Windows الأصلية).", ja: "削除されるもの: {} (Windows 標準の部品が元に戻ります)。", pt: "Serão removidos: {} (as partes originais do Windows voltam).", zh: "将移除：{}（系统自带的 Windows 部件会恢复）。", es: "Se quitará: {} (vuelven las partes originales de Windows).", de: "Wird entfernt: {} (die Standardteile von Windows kommen zurück).", fr: "À supprimer : {} (les composants Windows d’origine seront restaurés).", tr: "Kaldırılacak: {} (Windows'un kendi bileşenleri geri gelir).", tw: "將移除：{}（Windows 原廠元件將會還原）。", uk: "Буде видалено: {} (повернуться стандартні компоненти Windows).", pl: "Do usunięcia: {} (wrócą oryginalne elementy Windows).", names(&rm)));
            }
            if !add.is_empty() {
                text.push_str(t!("\n\nТочка восстановления создаётся, если включена защита системы.", "\n\nA restore point is made if System Protection is on.", ar: "\n\nتُنشأ نقطة استعادة إذا كانت حماية النظام مفعّلة.", ja: "\n\nシステムの保護が有効なら復元ポイントを作成します。", pt: "\n\nUm ponto de restauração é criado se a Proteção do Sistema estiver ativa.", zh: "\n\n如果已开启系统保护，安装前会创建还原点。", es: "\n\nSe crea un punto de restauración si la Protección del sistema está activada.", de: "\n\nEin Wiederherstellungspunkt wird erstellt, wenn der Systemschutz aktiviert ist.", fr: "\n\nUn point de restauration est créé si la protection du système est activée.", tr: "\n\nSistem Koruması açıksa geri yükleme noktası oluşturulur.", tw: "\n\n如果已開啟系統保護，將會建立還原點。", uk: "\n\nТочка відновлення створюється, якщо увімкнено захист системи.", pl: "\n\nPunkt przywracania zostanie utworzony, jeśli Ochrona systemu jest włączona."));
            }
            let (title, ok, danger) = if add.is_empty() {
                (t!("Удалить выбранное?", "Remove the selected?", ar: "هل تريد إزالة المحددة؟", ja: "選択したものを削除しますか?", pt: "Remover os selecionados?", zh: "移除所选项目？", es: "¿Quitar lo seleccionado?", de: "Auswahl entfernen?", fr: "Supprimer les éléments sélectionnés ?", tr: "Seçilenler kaldırılsın mı?", tw: "要移除選取的項目嗎？", uk: "Видалити вибране?", pl: "Usunąć wybrane?"), t!("Удалить", "Remove", ar: "إزالة", ja: "削除", pt: "Remover", zh: "移除", es: "Quitar", de: "Entfernen", fr: "Supprimer", tr: "Kaldır", tw: "移除", uk: "Видалити", pl: "Usuń"), true)
            } else if rm.is_empty() {
                (t!("Установить выбранное?", "Install the selected?", ar: "هل تريد تثبيت المحددة؟", ja: "選択したものをインストールしますか?", pt: "Instalar os selecionados?", zh: "安装所选项目？", es: "¿Instalar lo seleccionado?", de: "Auswahl installieren?", fr: "Installer les éléments sélectionnés ?", tr: "Seçilenler yüklensin mi?", tw: "要安裝選取的項目嗎？", uk: "Установити вибране?", pl: "Zainstalować wybrane?"), t!("Установить", "Install", ar: "تثبيت", ja: "インストール", pt: "Instalar", zh: "安装", es: "Instalar", de: "Installieren", fr: "Installer", tr: "Yükle", tw: "安裝", ko: "설치", uk: "Установити", pl: "Zainstaluj"), false)
            } else {
                (t!("Применить изменения?", "Apply the changes?", ar: "هل تريد تطبيق التغييرات؟", ja: "変更を適用しますか?", pt: "Aplicar as alterações?", zh: "应用更改？", es: "¿Aplicar los cambios?", de: "Änderungen anwenden?", fr: "Appliquer les modifications ?", tr: "Değişiklikler uygulansın mı?", tw: "要套用變更嗎？", uk: "Застосувати зміни?", pl: "Zastosować zmiany?"), t!("Применить", "Apply", ar: "تطبيق", ja: "適用", pt: "Aplicar", zh: "应用", es: "Aplicar", de: "Anwenden", fr: "Appliquer", tr: "Uygula", tw: "套用", uk: "Застосувати", pl: "Zastosuj"), false)
            };
            ask(hwnd, Dialog { title: title.into(), text, ok: ok.into(), danger, act: Act::InstallAll });
        }
        (3, ID_BACK) => {
            reset_selection();
            MSG.lock().unwrap().0.clear();
            PAGE.set(0);
            HOVER.set(None);
            repaint();
        }
        (3, ID_MAIN) => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

pub(crate) unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => paint(hwnd),
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => {
            let h = hit(hwnd, lp);
            if h != HOVER.get() {
                HOVER.set(h);
                InvalidateRect(hwnd, null(), 0);
            }
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT => {
            SetCursor(LoadCursorW(null_mut(), if HOVER.get().is_some() { IDC_HAND } else { IDC_ARROW }));
            return 1;
        }
        WM_MOUSELEAVE => {
            HOVER.set(None);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONUP => {
            if let Some(i) = hit(hwnd, lp) {
                click(hwnd, i);
            }
        }
        WM_KEYDOWN if DIALOG.with_borrow(|d| d.is_some()) => match wp as u16 {
            VK_ESCAPE => close_dialog(hwnd, false),
            VK_RETURN if DIALOG.with_borrow(|d| d.as_ref().is_some_and(|d| !d.danger)) => close_dialog(hwnd, true),
            _ => {}
        },
        WM_LANG_DONE => lang_changed(hwnd, wp != 0),
        WM_DONE => finished(hwnd),
        WM_TIMER if wp == 1 => {
            InvalidateRect(hwnd, null(), 0);
        }
        WM_CLOSE if BUSY.load(Relaxed) => {}
        WM_DESTROY => {
            LANG_OPEN.with(|o| {
                if let Some(h) = o.take() {
                    DestroyWindow(h);
                }
            });
            PostQuitMessage(0)
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
