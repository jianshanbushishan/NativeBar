//! topbar: the bottom bar instead of the taskbar, plus the reshell watchdog.
use crate::*;

pub(crate) fn bar_dir() -> PathBuf {
    program_files().join("topbar")
}

pub(crate) fn user_local_appdata() -> Option<PathBuf> {
    winrust_common::launch::user_profile().map(|p| p.join(r"AppData\Local"))
}

pub(crate) fn user_roaming_appdata() -> Option<PathBuf> {
    winrust_common::launch::user_profile().map(|p| p.join(r"AppData\Roaming"))
}

pub(crate) const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

pub(crate) fn bar_install() -> Result<(), String> {
    with_payload(&["topbar.exe", "reshell.exe"], |d| {
        fs::create_dir_all(bar_dir()).map_err(|e| e.to_string())?;
        let dst = bar_dir().join("topbar.exe");
        let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
        put(&d.join("topbar.exe"), &dst)?;
        let rsh = bar_dir().join("reshell.exe");
        let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
        put(&d.join("reshell.exe"), &rsh)?;
        if logon_task("reshell", &rsh) {
            let _ = reg_del_val(RUN_KEY, "reshell");
        } else {
            reg_add_str(RUN_KEY, "reshell", &format!("\"{}\"", rsh.display()))?;
        }
        let _ = winrust_common::launch::program(&rsh.to_string_lossy());
        run(dst.to_str().unwrap(), &["--restore"])?;
        // Log on normally unless Studio explicitly opted in. Old releases elevated everyone.
        let registration = crate::task::register_topbar(&dst, &task_sid());
        if registration.is_ok() {
            // A one-off launch failure must not race the task with a second logon entry forever.
            soft("topbar Run", reg_del_val(RUN_KEY, "topbar"));
            if let Err(err) = crate::task::run("topbar") {
                soft(t!("Запуск topbar через планировщик", "Start topbar via Task Scheduler", zh: "通过计划任务启动 topbar"), Err(err));
                let _ = winrust_common::launch::program(&dst.to_string_lossy());
            }
        } else if crate::task::launches("topbar", &dst) {
            // Do not silently claim a downgrade if Windows refused to replace a legacy task.
            soft(t!("Не удалось изменить права topbar при входе", "Could not change topbar logon privileges. The previous task remains", zh: "无法更改 topbar 登录权限，原任务仍然有效"), registration);
            let _ = winrust_common::launch::program(&dst.to_string_lossy());
        } else {
            WARN.lock().unwrap().push(t!("задача topbar не создана: запуск через Run, без прав администратора", "topbar task was not created: it starts via Run, without administrator rights", ar: "لم تُنشأ مهمة topbar: فهي تبدأ عبر Run، دون صلاحيات المسؤول", ja: "topbar タスクを作成できませんでした: 管理者権限なしで Run 経由で起動します", pt: "a tarefa topbar não foi criada: ela inicia pelo Run, sem direitos de administrador", zh: "topbar 计划任务未创建：它将通过 Run 启动，没有管理员权限", es: "no se creó la tarea topbar: se inicia mediante Run, sin permisos de administrador", de: "Aufgabe topbar wurde nicht erstellt: Start über Run, ohne Administratorrechte", fr: "la tâche topbar n’a pas été créée : elle démarre via Run, sans droits d’administrateur", tr: "topbar görevi oluşturulamadı: yönetici izni olmadan Çalıştır üzerinden başlayacak", tw: "未建立 topbar 排程工作：它將透過 Run 機碼啟動，且不具系統管理員權限", uk: "завдання topbar не створено: запуск через Run, без прав адміністратора", pl: "nie utworzono zadania topbar: uruchamia się przez Run, bez uprawnień administratora").into());
            reg_add_str(RUN_KEY, "topbar", &format!("\"{}\"", dst.display()))?;
            let _ = winrust_common::launch::program(&dst.to_string_lossy());
        }
        Ok(())
    })
}

pub(crate) fn tool_files(name: &str) -> Result<Vec<PathBuf>, String> {
    let exes = i18n::install::component_exe_paths(name);
    let Some(dir) = exes.first().and_then(|p| p.parent()) else { return Ok(vec![]) };
    if !super::owned::plain_dir(dir)? { return Ok(vec![]); }
    Ok(exes.iter().flat_map(|exe| crate::update::target_files(exe)).collect())
}

fn tool_remove(name: &str) {
    let files = match tool_files(name) {
        Ok(files) => files,
        Err(e) => return soft(name, Err(e)),
    };
    let Some(dir) = files.first().and_then(|p| p.parent()) else { return };
    for exe in i18n::install::component_exe_paths(name) {
        i18n::proc::kill_exe(&exe);
    }
    soft(name, super::owned::remove(dir, &files));
}

pub(crate) fn bar_uninstall() -> Result<(), String> {
    let _ = reg_del_val(RUN_KEY, "topbar");
    let _ = crate::task::delete("topbar");
    let _ = reg_del_val(RUN_KEY, "reshell");
    let _ = crate::task::delete("reshell");
    let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
    let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
    let exe = bar_dir().join("topbar.exe");
    let r = if exe.is_file() { run(exe.to_str().unwrap(), &["--restore"]) } else { Ok(()) };
    winrust_common::settings::ensure_explorer_shell();
    if r.is_ok() {
        tool_remove("topbar");
    }
    r
}
