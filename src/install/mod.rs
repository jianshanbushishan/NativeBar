//! Install logic, shared by the window and the command line so both do exactly the same thing:
//! process/registry helpers, the embedded payload, and one file per plugin with its install/uninstall pair.
use crate::*;
mod desktop;
mod operation;
pub(crate) use operation::*;
mod owned;
mod put;
mod session;
mod shell;
mod sid;
mod sweep;
mod topbar;
mod winreg;
pub(crate) use {session::*, shell::*, sid::*, topbar::*, winreg::*};

/// The hint appended when an IFEO (image-hijack) registry write is refused. Shared by `out` (the reg.exe path) and
/// `winreg::reg_err` (the native path that installs take), so the two copies cannot drift (#1285).
pub(crate) fn ifeo_refusal_hint() -> &'static str {
    t!("Windows отказал в записи ключа подмены изображений (IFEO). Если ошибка выше — «Отказано в доступе», её обычно блокирует антивирус (защита от подделки Defender, Huorong, 360) или политика рабочей/учебной сети: проверьте журнал блокировок, разрешите WinRust и установите снова. Подробности: install.log.", "Windows refused this image-hijack (IFEO) key write. If the error above is 'access denied', security software (Defender tamper protection, Huorong, 360) or a work/school policy is usually blocking it: check its block log, allow WinRust, and install again. Details: install.log.", ar: "رفضت Windows كتابة مفتاح اختطاف الصور (IFEO). إذا كان الخطأ أعلاه «تم رفض الوصول»، فعادةً يمنع ذلك برنامج الأمان (حماية Defender من التلاعب، Huorong، 360) أو سياسة المؤسسة/المدرسة: افحص سجل المنع واسمح لـ WinRust ثم أعد التثبيت. التفاصيل في install.log.", ja: "Windows がイメージハイジャック(IFEO)キーの書き込みを拒否しました。上のエラーが「アクセスが拒否されました」の場合、セキュリティソフト（Defender の改ざん防止、Huorong、360）または組織のポリシーが書き込みをブロックしている可能性が高いです。ブロックログを確認して WinRust を許可し、再インストールしてください。詳細は install.log。", pt: "O Windows recusou esta gravação da chave de sequestro de imagem (IFEO). Se o erro acima for 'acesso negado', geralmente o software de segurança (proteção contra adulteração do Defender, Huorong, 360) ou uma política corporativa/escolar está bloqueando: verifique o registro de bloqueios, permita o WinRust e instale novamente. Detalhes: install.log.", zh: "Windows 拒绝写入映像劫持(IFEO)键值。如果上述错误为拒绝访问，通常是安全软件（Defender 篡改防护、火绒、360）或单位/学校策略在阻止：请检查拦截记录，允许 WinRust 后重新安装。详见 install.log。", es: "Windows rechazó esta escritura de la clave de secuestro de imágenes (IFEO). Si el error anterior es 'acceso denegado', normalmente el software de seguridad (protección contra manipulación de Defender, Huorong, 360) o una política corporativa/escolar lo está bloqueando: consulta su registro de bloqueos, permite WinRust e instala de nuevo. Detalles: install.log.", de: "Windows hat diesen IFEO-Schreibvorgang (Image-Hijack-Schlüssel) abgelehnt. Wenn der Fehler oben 'Zugriff verweigert' lautet, blockiert ihn meist Sicherheitssoftware (Defender-Manipulationsschutz, Huorong, 360) oder eine Firmen-/Schulrichtlinie: Prüfen Sie das Blockierungsprotokoll, erlauben Sie WinRust und installieren Sie erneut. Details: install.log.", fr: "Windows a refusé cette écriture de clé d'étournement d'image (IFEO). Si l'erreur ci-dessus est « accès refusé », un logiciel de sécurité (protection anti-altération de Defender, Huorong, 360) ou une stratégie d'entreprise/école la bloque généralement : consultez son journal de blocages, autorisez WinRust puis réinstallez. Détails : install.log.", tr: "Windows, görüntü ele geçirme (IFEO) anahtarının bu yazılmasını reddetti. Yukarıdaki hata 'erişim reddedildi' ise, yazmayı genellikle güvenlik yazılımı (Defender kurcalama koruması, Huorong, 360) veya iş/okul politikası bloke ediyor: engelleme günlüğünü kontrol edip WinRust'a izin verin ve yeniden kurun. Ayrıntılar: install.log.", tw: "Windows 拒絕寫入映像劫持(IFEO)機碼。如果上述錯誤為存取拒絕，通常是安全性軟體（Defender 篡改防護、火絨、360）或公司/學校原則在封鎖：請檢查封鎖記錄，允許 WinRust 後重新安裝。詳見 install.log。", uk: "Windows відмовив у записі ключа підміни зображень (IFEO). Якщо помилка вище — «Відмовлено в доступі», її зазвичай блокують антивірус (захист від підробки Defender, Huorong, 360) або політика робочої/навчальної мережі: перевірте журнал блокувань, дайте дозвіл WinRust і встановіть повторно. Деталі: install.log.", pl: "Windows odmówił zapisu tego klucza przechwytywania programów (IFEO). Jeśli powyższy błąd to 'odmowa dostępu', blokuje go zwykle program zabezpieczający (ochrona przed naruszeniami w Defenderze, Huorong, 360) albo zasady w pracy lub szkole: sprawdź jego dziennik blokad, zezwól na WinRust i zainstaluj ponownie. Szczegóły: install.log.", cs: "Windows odmítl zápis klíče IFEO (smerování spouštění programů). Pokud je výše uvedená chyba „Přístup odepřen“, blokuje ji obvykle bezpečnostní software (ochrana Defenderu před manipulací, Huorong, 360) nebo firemní/školní zásady: zkontrolujte jeho protokol blokování, povolte WinRust a nainstalujte znovu. Podrobnosti: install.log.", ko: "Windows가 이미지 파일 실행 옵션(IFEO) 키 쓰기를 거부했습니다. 위 오류가 '액세스 거부됨'이라면 일반적으로 보안 소프트웨어(Defender 변조 방지, Huorong, 360) 또는 회사/학교 정책이 쓰기를 차단하는 것입니다: 차단 로그를 확인하여 WinRust를 허용하고 다시 설치하십시오. 세부 정보: install.log.")
}

pub(crate) fn out(prog: &str, args: &[&str]) -> Result<String, String> {
    // reg.exe: HKCU means the signed-in user's, not the elevated account's (see session.rs)
    let owned: Vec<String> = if prog == "reg" { i18n::reg::user_args(args) } else { args.iter().map(|a| a.to_string()).collect() };
    let resolved = winrust_common::launch::system_program(prog);
    let o = child_command(&resolved, &owned).output().map_err(|e| format!("{prog}: {e}"))?;
    // a console child pipes its bytes in the OEM code page, not UTF-8: decode before parsing or showing them (#1285)
    let stdout = winrust_common::oem_to_utf8(&o.stdout);
    let stderr = winrust_common::oem_to_utf8(&o.stderr);
    if o.status.success() {
        Ok(stdout)
    } else {
        let mut e = format!("{prog} {}: {}{}", owned.join(" "), stdout.trim(), stderr.trim());
        if prog == "reg" && owned.first().is_some_and(|a| a == "add") && owned.iter().any(|a| a.contains("Image File Execution Options")) {
            e.push('\n');
            e.push_str(ifeo_refusal_hint());
        }
        Err(e)
    }
}

pub(crate) fn run(prog: &str, args: &[&str]) -> Result<(), String> {
    out(prog, args).map(|_| ())
}

// Non-fatal failures of one install: shown as a count in the status line, spelled out in install.log.
pub(crate) static WARN: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(crate) fn soft(what: &str, r: Result<(), String>) {
    if let Err(e) = r {
        WARN.lock().unwrap().push(format!("{what}: {e}"));
    }
}

pub(crate) fn program_data() -> PathBuf {
    PathBuf::from(winrust_common::launch::program_data_dir())
}

pub(crate) fn log(s: &str) {
    let d = program_data().join("plugin-launcher");
    // SYSTEM and admins append here: a folder another user made first must not stay theirs (a link in place of the log
    // would send the lines anywhere). A junction is removed, not followed: its target is somebody else's folder.
    if fs::symlink_metadata(&d).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_dir(&d);
    }
    let _ = fs::create_dir_all(&d);
    static LOCK: std::sync::Once = std::sync::Once::new();
    LOCK.call_once(|| {
        let dir = d.display().to_string();
        let _ = run("icacls", &[&dir, "/setowner", "*S-1-5-32-544", "/Q"]);
        let _ = run("icacls", &[&dir, "/inheritance:r", "/grant:r", "*S-1-5-32-544:(OI)(CI)F", "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-545:(OI)(CI)RX", "/Q"]);
    });
    let file = d.join("install.log");
    if fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink()) {
        let _ = fs::remove_file(&file);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(file) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = f.write_all(format!("[{t}] {s}\n").as_bytes());
    }
}

include!(concat!(env!("OUT_DIR"), "/payload.rs")); // PAYLOAD: the exes listed in payload.txt, embedded by build.rs

/// Update without rebuilding the launcher: from a cargo `target\release` build an exe in the repository's `payload\`
/// wins over the embedded copy (two levels up). Only that layout is trusted: a `payload\` next to the launcher could
/// be a user's Downloads folder, and an installer started from there must never unpack the user's exes into Program
/// Files and scheduled tasks.
pub(crate) fn disk_payload() -> Option<PathBuf> {
    let exe = env::current_exe().ok()?;
    let d = exe.parent()?;
    d.ends_with(r"target\release").then(|| d.join(r"..\..\payload")).filter(|p| p.is_dir())
}

/// Unpacks the `need`ed bundled plugins, runs `f` on them, deletes them. The folder is under Program Files (admin-only writable),
/// not %TEMP%: a user-level process must not be able to swap an exe that is about to be installed.
pub(crate) fn with_payload<T>(need: &[&str], f: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    let root = program_files();
    let d = owned::create_stage(&root)?;
    let disk = disk_payload();
    let unpack = |n: &&str| -> Result<(), String> {
        let bytes = PAYLOAD.iter().find(|(m, _)| m == n).ok_or(tf!("нет {n} в сборке", "{n} is missing from the build", ar: "{n} مفقود من الإصدار", ja: "{n} がビルドに含まれていません", pt: "{n} não está na compilação", zh: "构建中缺少 {n}", es: "falta {n} en la compilación", de: "{n} fehlt im Build", fr: "{n} est absent de la compilation", tr: "Derlemede {n} eksik", tw: "組建中缺少 {n}", uk: "{n} відсутній у збірці", pl: "w kompilacji brakuje {n}"))?.1;
        let disk_file = disk.as_ref().map(|p| p.join(n)).filter(|p| p.is_file());
        match &disk_file {
            Some(src) => {
                log(&tf!("{n}: из {}", "{n}: from {}", ar: "{n}: من {}", ja: "{n}: {} から", pt: "{n}: de {}", zh: "{n}：来自 {}", es: "{n}: desde {}", de: "{n}: aus {}", fr: "{n} : depuis {}", tr: "{n}: buradan {}", tw: "{n}：來自 {}", uk: "{n}: з {}", pl: "{n}: z {}", src.display()));
                fs::copy(src, d.join(n)).map(|_| ())
            }
            None => fs::write(d.join(n), bytes),
        }
        .map_err(|e| tf!("распаковка {n}: {e}", "unpacking {n}: {e}", ar: "فك ضغط {n}: {e}", ja: "{n} を展開中: {e}", pt: "descompactando {n}: {e}", zh: "正在解压 {n}：{e}", es: "desempaquetando {n}: {e}", de: "Entpacken von {n}: {e}", fr: "décompression de {n} : {e}", tr: "çıkarılıyor {n}: {e}", tw: "正在解壓縮 {n}：{e}", uk: "розпакування {n}: {e}", pl: "rozpakowywanie {n}: {e}"))?;
        let packed = disk_file.map(fs::read).transpose().map_err(|e| format!("{n}: {e}"))?;
        let staged = fs::read(d.join(n)).map_err(|e| format!("{n}: {e}"))?;
        if !staged.starts_with(b"MZ") || staged != packed.as_deref().unwrap_or(bytes) {
            return Err(tf!("Проверка {n} не удалась", "Could not verify {n}", zh: "无法验证 {n}"));
        }
        Ok(())
    };
    let r = need.iter().try_for_each(unpack).and_then(|_| f(&d));
    soft("payload", owned::discard_stage(&root));
    r
}

pub(crate) fn program_files() -> PathBuf {
    PathBuf::from(winrust_common::launch::program_files_dir())
}

// shortcut: Windows makes at most one restore point per 24 h and it needs System Protection on; failures are ignored.
pub(crate) fn checkpoint() -> Result<(), String> {
    // a stuck System Restore must not hold the whole install (#331); powershell is left to finish on its own
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(run("powershell", &["-NoProfile", "-Command", "Checkpoint-Computer -Description 'Plugin Launcher' -RestorePointType MODIFY_SETTINGS"])));
    rx.recv_timeout(std::time::Duration::from_secs(120)).unwrap_or_else(|_| Err("Checkpoint-Computer: > 120 s".into()))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InstallPhase {
    Idle,
    Checkpoint,
    Preparing,
    Replacing,
    Registering,
    Verifying,
    Restoring,
}

pub(crate) fn audit_lines() -> Vec<String> {
    crate::trial::touch_audit_lines(&i18n::launch::program_files_dir(), &i18n::launch::program_data_dir())
}

pub(crate) fn uninstall_from_hub(keep: bool) -> Result<String, String> {
    rollback(if keep { Settings::Keep } else { Settings::Delete })
}

pub(crate) fn phase_label() -> Option<&'static str> {
    Some(match install_phase() {
        InstallPhase::Idle => return None,
        InstallPhase::Checkpoint => t!("Создание точки восстановления…", "Creating a restore point…", zh: "正在创建还原点…"),
        InstallPhase::Preparing => t!("Подготовка файлов…", "Preparing files…", zh: "正在准备安装文件…"),
        InstallPhase::Replacing => t!("Замена файлов…", "Replacing files…", zh: "正在替换程序文件…"),
        InstallPhase::Registering => t!("Настройка автозапуска…", "Registering logon tasks…", zh: "正在配置登录任务…"),
        InstallPhase::Verifying => t!("Запуск и проверка…", "Starting and verifying WinRust…", zh: "正在启动并验证 WinRust…"),
        InstallPhase::Restoring => t!("Восстановление предыдущего состояния…", "Restoring the previous installation…", zh: "正在恢复原安装状态…"),
    })
}

static PHASE: Mutex<InstallPhase> = Mutex::new(InstallPhase::Idle);

pub(crate) fn install_phase() -> InstallPhase { *PHASE.lock().unwrap() }

fn set_phase(phase: InstallPhase) { *PHASE.lock().unwrap() = phase; }

struct ResetPhase;
impl Drop for ResetPhase {
    fn drop(&mut self) { set_phase(InstallPhase::Idle); }
}

// Shared by the window and the command line, so both do exactly the same thing.
fn install_locked(_operation: &Operation, i: usize, plan: InstallPlan) -> Result<String, String> {
    let _legacy = topbar::operation_lock()?;
    let p = &PLUGINS[i];
    let (inst, _) = p.actions.ok_or(t!("установка недоступна", "installation is not available", ar: "التثبيت غير متوفر", ja: "インストールは利用できません", pt: "a instalação não está disponível", zh: "安装不可用", es: "la instalación no está disponible", de: "Installation nicht verfügbar", fr: "l’installation n’est pas disponible", tr: "yükleme maalesef mevcut değil", tw: "安裝功能無法使用", uk: "установлення недоступне", pl: "instalacja jest niedostępna"))?;
    init().inspect_err(|e| log(&tf!("{}: ОШИБКА {e}", "{}: ERROR {e}", ar: "{}: خطأ {e}", ja: "{}: エラー {e}", pt: "{}: ERRO {e}", zh: "{}：错误 {e}", es: "{}: ERROR {e}", de: "{}: FEHLER {e}", fr: "{} : ERREUR {e}", tr: "{}: HATA {e}", tw: "{}：錯誤 {e}", uk: "{}: ПОМИЛКА {e}", pl: "{}: BŁĄD {e}", p.name)))?; // before anything is written: no user, no install
    let before = plan.validate(p.name)?;
    let was = before[0].is_some();
    WARN.lock().unwrap().clear();
    // one per run is enough: Windows keeps at most one a day, and each try starts PowerShell
    static POINT: AtomicBool = AtomicBool::new(false);
    let _reset = ResetPhase;
    if !POINT.swap(true, Relaxed) {
        set_phase(InstallPhase::Checkpoint);
        soft(t!("точка восстановления не создана", "restore point was not created", ar: "لم تُنشأ نقطة استعادة", ja: "復元ポイントを作成できませんでした", pt: "o ponto de restauração não foi criado", zh: "未创建还原点", es: "no se creó el punto de restauración", de: "Wiederherstellungspunkt wurde nicht erstellt", fr: "le point de restauration n’a pas été créé", tr: "geri yükleme noktası oluşturulmadı", tw: "未建立還原點", uk: "точку відновлення не створено", pl: "nie utworzono punktu przywracania"), checkpoint());
    }
    set_phase(InstallPhase::Preparing);
    if let Err(e) = inst(plan, before) {
        log(&tf!("{}: ОШИБКА {e}", "{}: ERROR {e}", ar: "{}: خطأ {e}", ja: "{}: エラー {e}", pt: "{}: ERRO {e}", zh: "{}：错误 {e}", es: "{}: ERROR {e}", de: "{}: FEHLER {e}", fr: "{} : ERREUR {e}", tr: "{}: HATA {e}", tw: "{}：錯誤 {e}", uk: "{}: ПОМИЛКА {e}", pl: "{}: BŁĄD {e}", p.name));
        // bar_install owns rollback, including fresh installs. Calling uninstall here would
        // delete the logon entries and files it just restored, even after a preflight error.
        return Err(e);
    }
    let w = WARN.lock().unwrap().clone();
    log(&format!("{}: {} {}", p.name, if was { t!("обновлён", "updated", ar: "محدّث", ja: "更新済み", pt: "atualizado", zh: "已更新", es: "actualizado", de: "aktualisiert", fr: "mis à jour", tr: "güncellendi", tw: "已更新", uk: "оновлено", pl: "zaktualizowano") } else { t!("установлен", "installed", ar: "مثبّت", ja: "インストール済み", pt: "instalado", zh: "已安装", es: "instalado", de: "installiert", fr: "installé", tr: "yüklendi", tw: "已安裝", uk: "установлено", pl: "zainstalowano") }, w.join(" | ")));
    let note = if w.is_empty() { String::new() } else { tf!(" Предупреждений: {} (см. %ProgramData%\\plugin-launcher\\install.log).", " Warnings: {} (see %ProgramData%\\plugin-launcher\\install.log).", ar: " التحذيرات: {} (راجع %ProgramData%\\plugin-launcher\\install.log).", ja: " 警告: {} 件 (%ProgramData%\\plugin-launcher\\install.log を参照)。", pt: " Avisos: {} (veja %ProgramData%\\plugin-launcher\\install.log).", zh: " 警告：{}（见 %ProgramData%\\plugin-launcher\\install.log）。", es: " Advertencias: {} (consulta %ProgramData%\\plugin-launcher\\install.log).", de: " Warnungen: {} (siehe %ProgramData%\\plugin-launcher\\install.log).", fr: " Avertissements : {} (voir %ProgramData%\\plugin-launcher\\install.log).", tr: " Uyarılar: {} (bkz. %ProgramData%\\plugin-launcher\\install.log).", tw: " 警告：{}（請參閱 %ProgramData%\\plugin-launcher\\install.log）。", uk: " Попереджень: {} (див. %ProgramData%\\plugin-launcher\\install.log).", pl: " Ostrzeżenia: {} (zobacz %ProgramData%\\plugin-launcher\\install.log).", w.len()) };
    Ok(format!("{} {}.{note}", p.name, if was { t!("обновлён", "updated", ar: "محدّث", ja: "更新済み", pt: "atualizado", zh: "已更新", es: "actualizado", de: "aktualisiert", fr: "mis à jour", tr: "güncellendi", tw: "已更新", uk: "оновлено", pl: "zaktualizowano") } else { t!("установлен", "installed", ar: "مثبّت", ja: "インストール済み", pt: "instalado", zh: "已安装", es: "instalado", de: "installiert", fr: "installé", tr: "yüklendi", tw: "已安裝", uk: "установлено", pl: "zainstalowano") }))
}

pub(crate) fn uninstall_plugin(i: usize) -> Result<String, String> {
    let _operation = begin_operation()?;
    let _legacy = topbar::operation_lock()?;
    let p = &PLUGINS[i];
    let (_, uninst) = p.actions.ok_or(t!("удаление недоступно", "uninstall is not available", ar: "إلغاء التثبيت غير متوفر", ja: "アンインストールは利用できません", pt: "a desinstalação não está disponível", zh: "卸载不可用", es: "la desinstalación no está disponible", de: "Deinstallation nicht verfügbar", fr: "la désinstallation n’est pas disponible", tr: "gerikaldırma'n mümkün değil", tw: "解除安裝功能無法使用", uk: "видалення недоступне", pl: "odinstalowanie jest niedostępne"))?;
    WARN.lock().unwrap().clear();
    init_soft();
    if !(p.installed)() && !leftovers(p.name) { return Err(operation::changed()); }
    uninst().inspect_err(|e| log(&tf!("{}: ОШИБКА удаления {e}", "{}: uninstall ERROR {e}", ar: "{}: خطأ في إلغاء التثبيت {e}", ja: "{}: アンインストール エラー {e}", pt: "{}: ERRO ao desinstalar {e}", zh: "{}：卸载错误 {e}", es: "{}: ERROR al desinstalar {e}", de: "{}: FEHLER bei der Deinstallation {e}", fr: "{} : ERREUR de désinstallation {e}", tr: "{}: kaldırma HATASI {e}", tw: "{}：解除安裝錯誤 {e}", uk: "{}: ПОМИЛКА видалення {e}", pl: "{}: BŁĄD odinstalowywania {e}", p.name)))?;
    let w = WARN.lock().unwrap().clone();
    log(&format!("{}: {} {}", p.name, t!("удалён", "removed", ar: "أُزيل", ja: "削除済み", pt: "removido", zh: "已移除", es: "quitado", de: "entfernt", fr: "supprimé", tr: "kaldırıldı", tw: "已移除", uk: "видалено", pl: "usunięto"), w.join(" | ")));
    let note = if w.is_empty() { String::new() } else { tf!(" Предупреждений: {} (см. %ProgramData%\\plugin-launcher\\install.log).", " Warnings: {} (see %ProgramData%\\plugin-launcher\\install.log).", ar: " التحذيرات: {} (راجع %ProgramData%\\plugin-launcher\\install.log).", ja: " 警告: {} 件 (%ProgramData%\\plugin-launcher\\install.log を参照)。", pt: " Avisos: {} (veja %ProgramData%\\plugin-launcher\\install.log).", zh: " 警告：{}（见 %ProgramData%\\plugin-launcher\\install.log）。", es: " Advertencias: {} (consulta %ProgramData%\\plugin-launcher\\install.log).", de: " Warnungen: {} (siehe %ProgramData%\\plugin-launcher\\install.log).", fr: " Avertissements : {} (voir %ProgramData%\\plugin-launcher\\install.log).", tr: " Uyarılar: {} (bkz. %ProgramData%\\plugin-launcher\\install.log).", tw: " 警告：{}（請參閱 %ProgramData%\\plugin-launcher\\install.log）。", uk: " Попереджень: {} (див. %ProgramData%\\plugin-launcher\\install.log).", pl: " Ostrzeżenia: {} (zobacz %ProgramData%\\plugin-launcher\\install.log).", w.len()) };
    Ok(tf!("{} удалён.{note}", "{} removed.{note}", ar: "أُزيل {}.{note}", ja: "{} を削除しました。{note}", pt: "{} removido.{note}", zh: "{} 已移除。{note}", es: "{} quitado.{note}", de: "{} entfernt.{note}", fr: "{} supprimé.{note}", tr: "{} kaldırıldı.{note}", tw: "{} 已移除。{note}", uk: "{} видалено.{note}", pl: "Usunięto {}.{note}", p.name))
}

fn starts_at_logon(name: &str, exe: &Path, args: &str) -> bool {
    i18n::reg::get_text(RUN_KEY, name).is_some_and(|s| s.eq_ignore_ascii_case(&format!("\"{}\"{args}", exe.display())))
}

/// Something of the plugin is still there although its main exe is gone (an antivirus took it): it must stay removable.
pub(crate) fn leftovers(name: &str) -> bool {
    match name {
        "topbar" => {
            tool_files(name).is_ok_and(|files| !files.is_empty())
                || ["topbar", "reshell"].iter().any(|n| {
                    let exe = bar_dir().join(format!("{n}.exe"));
                    starts_at_logon(n, &exe, "") || crate::task::launches(n, &exe)
                })
        }
        _ => false,
    }
}

/// What happens to the settings of the user when everything is removed.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Settings {
    Keep,
    Delete,
    Ask,
}

/// After the last plugin: its files in the user's folders. Done as the user, who could have put a link there. Undo data
/// (debloat, purge) is not touched: it may still be needed.
fn sweep(what: Settings) {
    let (Some(roaming), Some(local)) = (user_roaming_appdata(), user_local_appdata()) else { return };
    let d = sweep::Folders { roaming, temp: local.join("Temp"), local };
    let fail = |f: Option<Vec<String>>| f.into_iter().flatten().for_each(|e| WARN.lock().unwrap().push(e));
    fail(winrust_common::launch::as_user(|| sweep::delete(&d, &sweep::traces(&d))));
    let ask = || {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let text = t!("Удалить и ваши настройки WinRust и напоминания? Несохранённый текст Блокнота и копии реестра останутся.", "Delete your WinRust settings and reminders too? Unsaved Notepad text and registry backups stay.", ar: "هل تريد أيضًا حذف إعدادات WinRust والتذكيرات؟ ستبقى نصوص المفكرة غير المحفوظة ونسخ السجل الاحتياطية.", ja: "WinRust の設定やリマインダーも削除しますか? メモ帳の未保存テキストとレジストリのバックアップは残ります。", pt: "Excluir também as configurações e os lembretes do WinRust? Texto não salvo do Bloco de Notas e backups do registro permanecem.", zh: "是否同时删除 WinRust 的设置和提醒？记事本中未保存的文本和注册表备份会保留。", es: "¿Eliminar también los ajustes y recordatorios de WinRust? El texto sin guardar del Bloc de notas y las copias del registro se conservan.", de: "Auch Ihre WinRust-Einstellungen und Erinnerungen löschen? Nicht gespeicherter Editor-Text und Registrierungssicherungen bleiben.", fr: "Supprimer aussi vos réglages WinRust et vos rappels ? Le texte non enregistré du Bloc-notes et les sauvegardes du registre restent.", tr: "WinRust ayarlarınız ve anımsatıcılarınız da silinsin mi? Kaydedilmemiş Not Defteri metni ve kayıt defteri yedekleri kalır.", tw: "是否一併刪除 WinRust 的設定與提醒？記事本中未儲存的文字與登錄備份會保留。", uk: "Видалити також ваші налаштування WinRust та нагадування? Незбережений текст Блокнота й копії реєстру залишаться.", pl: "Usunąć też Twoje ustawienia WinRust i przypomnienia? Niezapisany tekst w Notatniku i kopie rejestru zostaną.");
        unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("WinRust").as_ptr(), MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION | MB_SETFOREGROUND) == IDYES }
    };
    if what == Settings::Keep || what == Settings::Ask && !ask() {
        return;
    }
    fail(winrust_common::launch::as_user(|| sweep::delete(&d, &sweep::settings(&d))));
    // Rollback can reach this sweep with no installed binaries and no uninstall
    // preflight. Keep the user's Lite snapshots in that case too.
    let key = r"HKCU\Software\WinRust";
    soft(key, i18n::lite::native_removal_guard().and_then(|()| reg_del_tree(key)));
    let _ = reg_del_tree(r"HKCU\Software\rs-shell");
    let shared = program_data().join("WinRust");
    soft(&shared.display().to_string(), sweep::remove(&shared).map_err(|e| e.to_string()));
}

pub(crate) fn rollback(settings: Settings) -> Result<String, String> {
    let _operation = begin_operation()?;
    let _legacy = topbar::operation_lock()?;
    WARN.lock().unwrap().clear();
    init_soft();
    if crate::trial_live::active_trial_remaining().is_some() && !PLUGINS.iter().any(|p| (p.installed)()) {
        return Err(operation::changed());
    }
    let errs: Vec<String> = PLUGINS.iter().rev().filter(|p| (p.installed)() || leftovers(p.name)).filter_map(|p| p.actions.and_then(|a| a.1().err().map(|e| format!("{}: {e}", p.name)))).collect();
    // Clean up any legacy online auto-updater task from earlier upstream installs if present.
    let _ = crate::task::delete("WinRust-update");
    if errs.is_empty() && !PLUGINS.iter().any(|p| (p.installed)()) {
        sweep(settings);
    }
    let warnings = WARN.lock().unwrap().join(" | ");
    let note = if warnings.is_empty() { "" } else {
        log(&format!("rollback: {warnings}"));
        t!(" Есть предупреждения (см. %ProgramData%\\plugin-launcher\\install.log).", " See warnings in %ProgramData%\\plugin-launcher\\install.log.", ar: " راجع التحذيرات في %ProgramData%\\plugin-launcher\\install.log.", ja: " 警告は %ProgramData%\\plugin-launcher\\install.log を参照してください。", pt: " Veja os avisos em %ProgramData%\\plugin-launcher\\install.log.", zh: " 警告请见 %ProgramData%\\plugin-launcher\\install.log。", es: " Consulta las advertencias en %ProgramData%\\plugin-launcher\\install.log.", de: " Warnungen siehe %ProgramData%\\plugin-launcher\\install.log.", fr: " Voir les avertissements dans %ProgramData%\\plugin-launcher\\install.log.", tr: " %ProgramData%\\plugin-launcher\\install.log dosyasındaki uyarıları inceleyin.", tw: " 請參閱 %ProgramData%\\plugin-launcher\\install.log 中的警告。", uk: " Див. попередження у %ProgramData%\\plugin-launcher\\install.log.", pl: " Zobacz ostrzeżenia w %ProgramData%\\plugin-launcher\\install.log.")
    };
    if errs.is_empty() {
        Ok(tf!("Все плагины удалены.{note}", "All plugins removed.{note}", ar: "أُزيلت كل المكونات الإضافية.{note}", ja: "すべてのプラグインを削除しました。{note}", pt: "Todos os plugins foram removidos.{note}", zh: "所有插件已移除。{note}", es: "Se quitaron todos los plugins.{note}", de: "Alle Plugins entfernt.{note}", fr: "Tous les composants ont été supprimés.{note}", tr: "Bütün pluginler yok edildi 💥.{note}", tw: "所有外掛程式已移除。{note}", uk: "Усі плагіни видалено.{note}", pl: "Usunięto wszystkie wtyczki.{note}"))
    } else {
        Err(format!("{}{note}", errs.join("; ")))
    }
}
