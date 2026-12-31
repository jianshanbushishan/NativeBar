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
mod bar;
mod winreg;
pub(crate) use {session::*, shell::*, sid::*, bar::*, winreg::*};

/// The hint appended when an IFEO (image-hijack) registry write is refused. Shared by `out` (the reg.exe path) and
/// `winreg::reg_err` (the native path that installs take), so the two copies cannot drift (#1285).
pub(crate) fn ifeo_refusal_hint() -> &'static str {
    t!("Windows refused this image-hijack (IFEO) key write. If the error above is 'access denied', security software (Defender tamper protection, Huorong, 360) or a work/school policy is usually blocking it: check its block log, allow NativeBar, and install again. Details: install.log.", "Windows 拒绝写入映像劫持(IFEO)键值。如果上述错误为拒绝访问，通常是安全软件（Defender 篡改防护、火绒、360）或单位/学校策略在阻止：请检查拦截记录，允许 NativeBar 后重新安装。详见 install.log。")
}

pub(crate) fn out(prog: &str, args: &[&str]) -> Result<String, String> {
    // reg.exe: HKCU means the signed-in user's, not the elevated account's (see session.rs)
    let owned: Vec<String> = if prog == "reg" { i18n::reg::user_args(args) } else { args.iter().map(|a| a.to_string()).collect() };
    let resolved = nativebar_common::launch::system_program(prog);
    let o = child_command(&resolved, &owned).output().map_err(|e| format!("{prog}: {e}"))?;
    // a console child pipes its bytes in the OEM code page, not UTF-8: decode before parsing or showing them (#1285)
    let stdout = nativebar_common::oem_to_utf8(&o.stdout);
    let stderr = nativebar_common::oem_to_utf8(&o.stderr);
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
    PathBuf::from(nativebar_common::launch::program_data_dir())
}

pub(crate) fn log(s: &str) {
    let d = program_data().join("NativeBar");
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
        let bytes = PAYLOAD.iter().find(|(m, _)| m == n).ok_or(tf!("{n} is missing from the build", "构建中缺少 {n}"))?.1;
        let disk_file = disk.as_ref().map(|p| p.join(n)).filter(|p| p.is_file());
        match &disk_file {
            Some(src) => {
                log(&tf!("{n}: from {}", "{n}：来自 {}", src.display()));
                fs::copy(src, d.join(n)).map(|_| ())
            }
            None => fs::write(d.join(n), bytes),
        }
        .map_err(|e| tf!("unpacking {n}: {e}", "正在解压 {n}：{e}"))?;
        let packed = disk_file.map(fs::read).transpose().map_err(|e| format!("{n}: {e}"))?;
        let staged = fs::read(d.join(n)).map_err(|e| format!("{n}: {e}"))?;
        if !staged.starts_with(b"MZ") || staged != packed.as_deref().unwrap_or(bytes) {
            return Err(tf!("Could not verify {n}", "无法验证 {n}"));
        }
        Ok(())
    };
    let r = need.iter().try_for_each(unpack).and_then(|_| f(&d));
    soft("payload", owned::discard_stage(&root));
    r
}

pub(crate) fn program_files() -> PathBuf {
    PathBuf::from(nativebar_common::launch::program_files_dir())
}

// shortcut: Windows makes at most one restore point per 24 h and it needs System Protection on; failures are ignored.
pub(crate) fn checkpoint() -> Result<(), String> {
    // a stuck System Restore must not hold the whole install (#331); powershell is left to finish on its own
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(run("powershell", &["-NoProfile", "-Command", "Checkpoint-Computer -Description 'NativeBar Setup' -RestorePointType MODIFY_SETTINGS"])));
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
        InstallPhase::Checkpoint => t!("Creating a restore point…", "正在创建还原点…"),
        InstallPhase::Preparing => t!("Preparing files…", "正在准备安装文件…"),
        InstallPhase::Replacing => t!("Replacing files…", "正在替换程序文件…"),
        InstallPhase::Registering => t!("Registering logon tasks…", "正在配置登录任务…"),
        InstallPhase::Verifying => t!("Starting and verifying NativeBar…", "正在启动并验证 NativeBar…"),
        InstallPhase::Restoring => t!("Restoring the previous installation…", "正在恢复原安装状态…"),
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
    let _legacy = bar::operation_lock()?;
    let p = &PLUGINS[i];
    let (inst, _) = p.actions.ok_or(t!("installation is not available", "安装不可用"))?;
    init().inspect_err(|e| log(&tf!("{}: ERROR {e}", "{}：错误 {e}", p.name)))?; // before anything is written: no user, no install
    let before = plan.validate(p.name)?;
    let was = before[0].is_some();
    WARN.lock().unwrap().clear();
    // one per run is enough: Windows keeps at most one a day, and each try starts PowerShell
    static POINT: AtomicBool = AtomicBool::new(false);
    let _reset = ResetPhase;
    if !POINT.swap(true, Relaxed) {
        set_phase(InstallPhase::Checkpoint);
        soft(t!("restore point was not created", "未创建还原点"), checkpoint());
    }
    set_phase(InstallPhase::Preparing);
    if let Err(e) = inst(plan, before) {
        log(&tf!("{}: ERROR {e}", "{}：错误 {e}", p.name));
        // bar_install owns rollback, including fresh installs. Calling uninstall here would
        // delete the logon entries and files it just restored, even after a preflight error.
        return Err(e);
    }
    let w = WARN.lock().unwrap().clone();
    log(&format!("{}: {} {}", p.name, if was { t!("updated", "已更新") } else { t!("installed", "已安装") }, w.join(" | ")));
    let note = if w.is_empty() { String::new() } else { tf!(" Warnings: {} (see %ProgramData%\\NativeBar\\install.log).", " 警告：{}（见 %ProgramData%\\NativeBar\\install.log）。", w.len()) };
    Ok(format!("{} {}.{note}", p.name, if was { t!("updated", "已更新") } else { t!("installed", "已安装") }))
}

pub(crate) fn uninstall_plugin(i: usize) -> Result<String, String> {
    let _operation = begin_operation()?;
    let _legacy = bar::operation_lock()?;
    let p = &PLUGINS[i];
    let (_, uninst) = p.actions.ok_or(t!("uninstall is not available", "卸载不可用"))?;
    WARN.lock().unwrap().clear();
    init_soft();
    if !(p.installed)() && !leftovers(p.name) { return Err(operation::changed()); }
    uninst().inspect_err(|e| log(&tf!("{}: uninstall ERROR {e}", "{}：卸载错误 {e}", p.name)))?;
    let w = WARN.lock().unwrap().clone();
    log(&format!("{}: {} {}", p.name, t!("removed", "已移除"), w.join(" | ")));
    let note = if w.is_empty() { String::new() } else { tf!(" Warnings: {} (see %ProgramData%\\NativeBar\\install.log).", " 警告：{}（见 %ProgramData%\\NativeBar\\install.log）。", w.len()) };
    Ok(tf!("{} removed.{note}", "{} 已移除。{note}", p.name))
}

fn starts_at_logon(name: &str, exe: &Path, args: &str) -> bool {
    i18n::reg::get_text(RUN_KEY, name).is_some_and(|s| s.eq_ignore_ascii_case(&format!("\"{}\"{args}", exe.display())))
}

/// Something of the plugin is still there although its main exe is gone (an antivirus took it): it must stay removable.
pub(crate) fn leftovers(name: &str) -> bool {
    match name {
        "nativebar" => {
            tool_files(name).is_ok_and(|files| !files.is_empty())
                || ["NativeBar", "NativeBarHost"].iter().any(|n| {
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
    fail(nativebar_common::launch::as_user(|| sweep::delete(&d, &sweep::traces(&d))));
    let ask = || {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let text = t!("Delete your NativeBar settings and reminders too? Unsaved Notepad text and registry backups stay.", "是否同时删除 NativeBar 的设置和提醒？记事本中未保存的文本和注册表备份会保留。");
        unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("NativeBar").as_ptr(), MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION | MB_SETFOREGROUND) == IDYES }
    };
    if what == Settings::Keep || what == Settings::Ask && !ask() {
        return;
    }
    fail(nativebar_common::launch::as_user(|| sweep::delete(&d, &sweep::settings(&d))));
    // Rollback can reach this sweep with no installed binaries and no uninstall
    // preflight. Keep the user's Lite snapshots in that case too.
    let key = r"HKCU\Software\NativeBar";
    soft(key, i18n::lite::native_removal_guard().and_then(|()| reg_del_tree(key)));
    let _ = reg_del_tree(r"HKCU\Software\rs-shell");
    let shared = program_data().join("NativeBar");
    soft(&shared.display().to_string(), sweep::remove(&shared).map_err(|e| e.to_string()));
}

pub(crate) fn rollback(settings: Settings) -> Result<String, String> {
    let _operation = begin_operation()?;
    let _legacy = bar::operation_lock()?;
    WARN.lock().unwrap().clear();
    init_soft();
    if crate::trial_live::active_trial_remaining().is_some() && !PLUGINS.iter().any(|p| (p.installed)()) {
        return Err(operation::changed());
    }
    let errs: Vec<String> = PLUGINS.iter().rev().filter(|p| (p.installed)() || leftovers(p.name)).filter_map(|p| p.actions.and_then(|a| a.1().err().map(|e| format!("{}: {e}", p.name)))).collect();
    // Clean up any legacy online auto-updater task from earlier upstream installs if present.
    let _ = crate::task::delete("NativeBar-update");
    if errs.is_empty() && !PLUGINS.iter().any(|p| (p.installed)()) {
        sweep(settings);
    }
    let warnings = WARN.lock().unwrap().join(" | ");
    let note = if warnings.is_empty() { "" } else {
        log(&format!("rollback: {warnings}"));
        t!(" See warnings in %ProgramData%\\NativeBar\\install.log.", " 警告请见 %ProgramData%\\NativeBar\\install.log。")
    };
    if errs.is_empty() {
        Ok(tf!("All plugins removed.{note}", "所有插件已移除。{note}"))
    } else {
        Err(format!("{}{note}", errs.join("; ")))
    }
}
