//! Background Start menu shortcut and UWP app discovery.

use super::*;
use super::catalog::{Shown, catalog, group_of, shown_like_windows, url_starts_app};
use winrust_common::apps::{is_gone, program_path};

pub(super) struct Apartment(bool);
impl Apartment {
    pub(super) fn new() -> Self { Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() }) }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 { unsafe { windows::Win32::System::Com::CoUninitialize() }; }
    }
}

fn read_links(entries: &[AppEntry], next: &std::sync::atomic::AtomicUsize) -> Vec<(String, String)> {
    let _com = Apartment::new();
    // Reuse only the apartment-local factory. Each file gets a fresh shell link.
    use windows::Win32::System::Com::{CoGetClassObject, IClassFactory};
    let factory = unsafe { CoGetClassObject::<IClassFactory>(&ShellLink, CLSCTX_INPROC_SERVER, None) }.ok();
    let mut links = Vec::new();
    // A single slow shell extension must not hold up the other shortcuts behind it.
    while let Some(app) = entries.get(next.fetch_add(1, Relaxed)) {
        let target = unsafe { read_link(&wide(&app.path_str), factory.as_ref()) }.to_lowercase();
        links.push((app.path_str.clone(), target));
    }
    links
}

/// Background: collects the Start menu shortcuts and precomputes search keys.
pub fn load_apps() {
    if APPS_LOADING.swap(true, Acquire) {
        return;
    }
    fn walk(dir: &std::path::Path, depth: u8, out: &mut Vec<AppEntry>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if depth < 4 && e.file_type().is_ok_and(|t| t.is_dir() || (t.is_symlink() && p.is_dir())) {
                walk(&p, depth + 1, out);
                continue;
            }
            let is = |ext: &str| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext));
            // .appref-ms: a ClickOnce app's Start entry (it has no .lnk, and the Apps folder ids below skip it)
            // .url: a game of Steam or Epic has no other shortcut
            if is("lnk") || is("appref-ms") || (is("url") && std::fs::read(&p).is_ok_and(|b| url_starts_app(&String::from_utf8_lossy(&b)))) {
                let name = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
                let mut entry = AppEntry::new(name, p.to_string_lossy().into_owned());
                if !winrust_common::apps::is_uninstall_entry(&entry.lower) {
                    // Windows DirEntry already carries both fields. Replacing a
                    // shortcut in place must invalidate its cached Start image.
                    use std::os::windows::fs::MetadataExt;
                    entry.shortcut_version = e.metadata().ok().map(|m| (m.last_write_time(), m.len()));
                    out.push(entry);
                }
            }
        }
    }
    let folder_worker = std::thread::Builder::new().spawn(catalog);
    let mut v = Vec::new();
    for (var, sub) in [("ProgramData", r"Microsoft\Windows\Start Menu\Programs"), ("APPDATA", r"Microsoft\Windows\Start Menu\Programs")] {
        if let Some(b) = std::env::var_os(var) {
            walk(&PathBuf::from(b).join(sub), 0, &mut v);
        }
    }
    let like = true;
    // like Windows' Start: a shortcut the Apps folder also lists (by its target) is one entry, under the Apps folder's name
    // ("Magnify.lnk" is "Magnifier"). Only a target that one shortcut alone has: several command prompts all point at cmd.exe
    let mut by_target = HashMap::<&str, Option<usize>>::new();
    // Only the Windows-style list deduplicates and filters by shortcut target.
    let mut links = HashMap::new();
    let paths = if like { v.as_slice() } else { &[] };
    let next = std::sync::atomic::AtomicUsize::new(0);
    let folder = std::thread::scope(|scope| {
        let workers = std::thread::available_parallelism().map_or(1, usize::from).min(4).min(paths.len().div_ceil(8));
        let mut jobs = Vec::new();
        for _ in 1..workers {
            match std::thread::Builder::new().spawn_scoped(scope, || read_links(paths, &next)) {
                Ok(job) => jobs.push(job),
                Err(_) => break,
            }
        }
        if !paths.is_empty() { links.extend(read_links(paths, &next)); }
        let folder = folder_worker.map_or_else(|_| catalog(), |job| job.join().unwrap());
        for job in jobs { links.extend(job.join().unwrap()); }
        folder
    });
    if like {
        // the shortcut of an uninstalled program (#2092). `links` has the targets in lower case, which is not always the same name
        // for the disk ("İ"): ask again with the name as written
        let _com = Apartment::new();
        v.retain(|a| !is_gone(&links[&a.path_str]) || !is_gone(&unsafe { crate::lnk_path(&wide(&a.path_str)) }));
        for (i, app) in v.iter().enumerate() {
            let target = &links[&app.path_str];
            if !target.is_empty() {
                by_target.entry(target.as_str()).and_modify(|e| *e = None).or_insert(Some(i));
            }
        }
    }
    let ids = folder.iter().map(|(name, id, _)| (id.to_lowercase(), name.clone())).collect();
    *APP_NAMES.lock().unwrap() = Some(ids);
    // Store apps (Settings, Calculator, Terminal, Photos...) have no .lnk: the shell's Apps folder lists them
    let have: HashSet<String> = v.iter().map(|a| a.lower.clone()).collect();
    for (name, id, target) in folder {
        let ok = id.contains('!') || has_exe_suffix(&id) || id.starts_with("Microsoft.Windows."); // apps, not docs / web links
        if let Some(i) = target.and_then(|t| by_target.get(t.as_str()).copied().flatten()) {
            if v[i].name != name {
                v[i].lower = name.to_lowercase();
                v[i].name = name;
            }
            continue;
        }
        if like && program_path(&id).is_some_and(|p| is_gone(&p)) {
            continue;
        }
        if ok && !uninstall::gone(&id) {
            let entry = AppEntry::new(name, format!(r"shell:AppsFolder\{id}"));
            if !have.contains(&entry.lower) && !winrust_common::apps::is_uninstall_entry(&entry.lower) {
                v.push(entry);
            }
        }
    }
    // the classic panels Windows' own search finds and neither list above has (#307)
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    for (name, file) in [
        (t!("Программы и компоненты", "Programs and Features", ar: "البرامج والميزات", ja: "プログラムと機能", pt: "Programas e Recursos", zh: "程序和功能", es: "Programas y características", de: "Programme und Features", fr: "Programmes et fonctionnalités", tr: "Programlar ve Özellikler", tw: "程式和功能", uk: "Програми та засоби", pl: "Programy i funkcje"), "appwiz.cpl"),
        (t!("Диспетчер устройств", "Device Manager", ar: "إدارة الأجهزة", ja: "デバイス マネージャー", pt: "Gerenciador de Dispositivos", zh: "设备管理器", es: "Administrador de dispositivos", de: "Geräte-Manager", fr: "Gestionnaire de périphériques", tr: "Aygıt Yöneticisi", tw: "裝置管理員", uk: "Диспетчер пристроїв", pl: "Menedżer urządzeń"), "devmgmt.msc"),
        (t!("Управление дисками", "Disk Management", ar: "إدارة الأقراص", ja: "ディスクの管理", pt: "Gerenciamento de Disco", zh: "磁盘管理", es: "Administración de discos", de: "Datenträgerverwaltung", fr: "Gestion des disques", tr: "Disk Yönetimi", tw: "磁碟管理", uk: "Керування дисками", pl: "Zarządzanie dyskami"), "diskmgmt.msc"),
        (t!("Сетевые подключения", "Network Connections", ar: "اتصالات الشبكة", ja: "ネットワーク接続", pt: "Conexões de Rede", zh: "网络连接", es: "Conexiones de red", de: "Netzwerkverbindungen", fr: "Connexions réseau", tr: "Ağ Bağlantıları", tw: "網路連線", uk: "Мережеві підключення", pl: "Połączenia sieciowe"), "ncpa.cpl"),
        (t!("Свойства системы", "System Properties", ar: "خصائص النظام", ja: "システムのプロパティ", pt: "Propriedades do Sistema", zh: "系统属性", es: "Propiedades del sistema", de: "Systemeigenschaften", fr: "Propriétés système", tr: "Sistem Özellikleri", tw: "系統內容", uk: "Властивості системи", pl: "Właściwości systemu"), "sysdm.cpl"),
    ] {
        v.push(AppEntry::new(name.to_string(), format!(r"{sys}\System32\{file}")));
    }
    // what Windows' own Start lists: no manuals, web links, installers or uninstallers; its own tools in one Windows Tools folder
    if like {
        let windir = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
        v.retain_mut(|a| {
            // a .url was looked into when it was found: only one that starts a program is here
            let shortcut = [".lnk", ".url"].iter().any(|ext| a.path_str.to_lowercase().ends_with(ext));
            let target = if let Some(id) = a.path_str.strip_prefix(r"shell:AppsFolder\") {
                id.to_lowercase()
            } else if shortcut {
                links.get(&a.path_str).cloned().unwrap_or_default()
            } else {
                a.path_str.to_lowercase()
            };
            shown_like_windows(group_of(&a.path_str), &a.name, &target, &windir, shortcut) != Shown::No
        });
    }
    // A name is not an app identity. Keep same-name shortcuts to different paths.
    let mut seen = HashSet::new();
    v.retain(|a| seen.insert(a.path_str.to_lowercase()));
    v.sort_by(|a, b| a.lower.cmp(&b.lower).then_with(|| a.name.cmp(&b.name)).then_with(|| a.path_str.cmp(&b.path_str)));
    for app in &mut v {
        app.shortcut_target = links.remove(&app.path_str).filter(|s| !s.is_empty());
    }
    v.shrink_to_fit(); // Drop space for filtered rows before publishing the immutable catalog.
    uninstall::refresh(&v);
    let mut apps = APPS.lock().unwrap();
    let same = apps.as_slice() == v.as_slice();
    if !same {
        *apps = std::sync::Arc::new(v);
        APPS_GEN.fetch_add(1, Release);
    }
    drop(apps);
    LAST_APPS_LOAD.store(unsafe { now_ms() }, Relaxed);
    APPS_LOADING.store(false, Release);
    crate::residency::after_burst();
    if !same { pin_index::request(""); }
    // A completed scan also ends the loading state for an unchanged (even empty) catalog.
    let hw = START_HW.load(Relaxed);
    if hw != 0 {
        unsafe { PostMessageW(hw as HWND, WM_APP_APPS, 0, 0) };
    }
}
