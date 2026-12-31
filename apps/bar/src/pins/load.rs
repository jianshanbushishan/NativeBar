use super::*;

pub(super) fn unpinned_file() -> PathBuf {
    appdata_file(r"nativebar-taskband\unpinned.txt")
}

pub(crate) fn key_line(k: &(String, String)) -> String {
    format!("{}|{}", k.0, k.1)
}

/// Where a pin sits in the user's order: by its key first (a shortcut Windows renamed, recreated or duplicated keeps
/// its place after a restart), then by its file name (the format older versions wrote), else after everything listed.
pub(super) fn order_rank(order: &[String], key: &(String, String), file: &str) -> usize {
    // the order file is written in lower case, Cyrillic included
    let at = |name: &str| { let name = name.to_lowercase(); order.iter().position(|l| l.to_lowercase() == name) };
    if !key.0.is_empty() {
        if let Some(i) = at(&key_line(key)) {
            return i;
        }
    }
    at(file).unwrap_or(usize::MAX)
}

/// One entry per app: the pin folder can hold a second shortcut for the same target ("discord (2).lnk" next to
/// "discord.lnk"), and each would otherwise become its own button. The first one (the order decides) stays.
pub(super) fn unique_by_key<T>(v: &mut Vec<T>, key_of: impl Fn(&T) -> (String, String)) {
    let mut seen = std::collections::HashSet::new();
    v.retain(|x| {
        let k = key_of(x);
        k.0.is_empty() || seen.insert(k) // no target and no app id: nothing says two such pins are one app
    });
}

/// The pins in bar order. `files` (the pin folder, most used first) loses a second shortcut of one app, the pins Windows
/// lists without a file in the folder come after, the taskbar's own order goes first and the user's order (`order`) wins.
/// `key_of` resolves once for each file. The sort comparisons never touch the shell.
pub(super) fn arrange_pins(files: Vec<PathBuf>, mut key_of: impl FnMut(&PathBuf) -> (String, String), fav: &[((String, String), PathBuf)], order: &[String]) -> Vec<PathBuf> {
    // (file, key, key for the user's order): one key for a file of the folder, the listed one and the file's own for the rest
    let mut pins: Vec<_> = files.into_iter().map(|f| { let k = key_of(&f); (f, k, None) }).collect();
    // Windows' pin folder can keep two shortcuts of one app ("discord.lnk" and "discord (2).lnk"): one button, not two
    unique_by_key(&mut pins, |p| p.1.clone());
    for (k, f) in fav {
        if !pins.iter().any(|p| &p.1 == k) {
            pins.push((f.clone(), k.clone(), Some(key_of(f))));
        }
    }
    // stable: pins the taskbar does not list keep the most-used order, after the listed ones
    pins.sort_by_cached_key(|p| fav.iter().position(|(fk, _)| *fk == p.1).unwrap_or(usize::MAX));
    pins.sort_by_cached_key(|p| order_rank(order, p.2.as_ref().unwrap_or(&p.1), &p.0.file_name().unwrap_or_default().to_string_lossy()));
    pins.into_iter().map(|p| p.0).collect()
}

/// The bar runs elevated and the folders under %APPDATA% are the user's to change: it deletes there only when no part
/// of the path below %APPDATA% is a junction or a symlink.
pub(super) fn real_dir(dir: &std::path::Path) -> bool {
    let Some(mut p) = std::env::var_os("APPDATA").map(PathBuf::from) else { return false };
    let Ok(rest) = dir.strip_prefix(&p) else { return false };
    rest.components().all(|c| {
        p.push(c);
        std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir())
    })
}

const LINK_SIGNATURE: [u8; 20] = [0x4C, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

fn has_link_header(mut input: impl std::io::Read) -> bool {
    let mut header = [0; 0x4c];
    input.read_exact(&mut header).is_ok() && header.starts_with(&LINK_SIGNATURE)
}

fn copy_pin(source: &std::path::Path, dest: &std::path::Path) {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    // Hold the source against writes and renames from the header check until the copy finishes.
    let Ok(mut file) = std::fs::File::options().read(true).share_mode(FILE_SHARE_READ).open(source) else { return };
    if has_link_header(&mut file) {
        let _ = std::fs::copy(source, dest);
    }
}

/// Scoped to a single discovery pass. Registry links commonly name the very same
/// TaskBar shortcut using lower-case spelling. Keep the original path for the button.
#[derive(Default)]
struct LinkCache(std::collections::HashMap<String, ShortcutInfo>);

impl LinkCache {
    fn get(&mut self, file: &std::path::Path, read: impl FnOnce(&[u16]) -> ShortcutInfo) -> &ShortcutInfo {
        let path = file.to_string_lossy();
        self.0.entry(path.to_lowercase()).or_insert_with(|| read(&wide(&path)))
    }

    unsafe fn read(&mut self, file: &std::path::Path) -> &ShortcutInfo {
        self.get(file, |lnk| ShortcutInfo::read(lnk))
    }
}

/// Windows keeps every taskbar pin, in order, as serialized shortcuts in `Taskband\FavoritesResolve` (also those with no
/// .lnk in the TaskBar folder: Steam, Chrome app shortcuts, #93). Each one is written out as a .lnk of our own, named by
/// target and arguments so the name stays the same between runs. Returns (key = target + args, file) in the taskbar's order.
unsafe fn taskband_links(cache: &mut LinkCache) -> Vec<((String, String), PathBuf)> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
    let mut n = 0u32;
    let (key, val) = (wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband"), wide("FavoritesResolve"));
    if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), RRF_RT_REG_BINARY, null_mut(), null_mut(), &mut n) != 0 || n == 0 {
        return vec![];
    }
    let mut blob = vec![0u8; n as usize];
    if RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), RRF_RT_REG_BINARY, null_mut(), blob.as_mut_ptr().cast(), &mut n) != 0 {
        return vec![];
    }
    // every entry starts with the ShellLink header (size 0x4C + the shell link CLSID)
    let starts: Vec<usize> = (0..blob.len().saturating_sub(LINK_SIGNATURE.len())).filter(|&i| blob[i..i + LINK_SIGNATURE.len()] == LINK_SIGNATURE).collect();
    let dir = appdata_file("nativebar-taskband");
    let _ = std::fs::create_dir_all(&dir);
    // copies from an earlier run: a pin removed in Windows since must not linger
    if !real_dir(&dir) {
        return vec![];
    }
    std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))).for_each(|e| {
        let _ = std::fs::remove_file(e.path());
    });
    let tmp = dir.join("tmp.lnk");
    let gone: Vec<String> = std::fs::read_to_string(unpinned_file()).unwrap_or_default().lines().map(str::to_string).collect();
    let mut out = vec![];
    for (k, &a) in starts.iter().enumerate() {
        let b = starts.get(k + 1).copied().unwrap_or(blob.len());
        if std::fs::write(&tmp, &blob[a..b]).is_err() {
            continue;
        }
        // tmp is rewritten in the loop. Never cache that path.
        let props = ShortcutInfo::read(&wide(&tmp.to_string_lossy()));
        let key = props.key();
        if key.0.is_empty() || gone.contains(&key_line(&key)) {
            continue;
        }
        // most entries point at a .lnk (the pin's own in the TaskBar folder, or one in ImplicitAppShortcuts for a browser
        // profile): that file is the pin; one whose file is gone (File Explorer replaced by rust-explorer) is no pin at all.
        // The unpinned list holds the resolved key (unpin() reads it from that same file), so it is checked after resolving.
        if key.0.ends_with(".lnk") {
            let real = PathBuf::from(&key.0);
            // Windows still lists this pin but its file is gone (deleted by hand or a cleaner): bring back our last copy
            if !real.is_file() {
                if let Some(bk) = real.file_name().map(|n| appdata_file(r"nativebar-taskband\backup").join(n)).filter(|b| b.is_file() && !gone.contains(&key_line(&pin_key(&wide(&b.to_string_lossy()))))) {
                    copy_pin(&bk, &real);
                }
            }
            let rk = cache.read(&real).key();
            if real.is_file() && !rk.0.is_empty() && !gone.contains(&key_line(&rk)) {
                out.push((rk, real));
            }
            continue;
        }
        // a readable, stable file name: the exe's name (or the app id's) plus a hash of the whole key
        let base = key.0.strip_prefix("aumid:").unwrap_or_else(|| std::path::Path::new(&key.0).file_stem().and_then(|s| s.to_str()).unwrap_or(""));
        let stem: String = base.chars().map(|c| if c.is_alphanumeric() || "._-".contains(c) { c } else { '_' }).take(40).collect();
        let h = key_line(&key).bytes().fold(5381u32, |h, c| h.wrapping_mul(33) ^ c as u32);
        let file = dir.join(format!("{stem}-{h:08x}.lnk"));
        if std::fs::copy(&tmp, &file).is_ok() {
            cache.0.insert(file.to_string_lossy().to_lowercase(), props);
            out.push((key, file));
        }
    }
    let _ = std::fs::remove_file(tmp);
    out
}

pub(crate) const STARTUP_READY: u32 = WM_APP + 180;
static STARTUP: Mutex<Option<(isize, Vec<Pin>)>> = Mutex::new(None);

/// Start only after the first frame. All filesystem, registry and shortcut work
/// stays on the STA. Return just owned metadata to the UI thread.
pub(crate) fn discover_startup(hwnd: HWND) {
    crate::file_browser::init();
    static SCAN: crate::shared::StaWorker<isize, ()> = crate::shared::StaWorker::new(
        std::time::Duration::ZERO, || (), |_, owner, _| unsafe {
            let pins = if can_edit_shortcuts() {
                nativebar_common::launch::as_user(|| discover(true)).unwrap_or_else(|| discover(false))
            } else { discover(false) };
            let rows: Vec<_> = pins.iter().map(|p| (p.target.clone(), p.args.clone())).collect();
            *STARTUP.lock().unwrap() = Some((owner, pins));
            PostMessageW(owner as HWND, STARTUP_READY, 0, 0);
            // A disconnected network drive may stall diagnostics. Publish first.
            if can_edit_shortcuts() {
                let _ = nativebar_common::launch::as_user(|| log_targets(rows));
            }
        });
    SCAN.submit(hwnd as isize);
}

/// Preserve any interactive pin added while the directory was being scanned.
fn append_new(pins: &mut Vec<Pin>, newer: Vec<Pin>) {
    for p in newer {
        pins.retain(|old| old.lnk != p.lnk && (p.target.is_empty() || p.target != old.target || p.args != old.args));
        pins.push(p);
    }
}

pub(crate) unsafe fn publish_startup(hwnd: HWND) {
    let Some((owner, mut pins)) = STARTUP.lock().unwrap().take() else { return };
    if owner != hwnd as isize || BAR.load(Relaxed) != owner { return; }
    append_new(&mut pins, PINS.take());
    // First-frame windows already have keys. Seed the saved pin order ahead
    // of them, retaining the relative order of the running applications.
    BUTTON_ORDER.with_borrow_mut(|order| {
        order.retain(|key| matches!(key, DragButton::Window(_)));
        order.splice(..0, pins.iter().map(|p| DragButton::Pin(p.lnk.clone())));
    });
    PINS.set(pins);
    note_icons_loaded();
    refresh_buttons();
    InvalidateRect(hwnd, null(), 0);
    second::invalidate();
}

#[cfg(test)]
pub(crate) unsafe fn load_pins() {
    PINS.set(discover(can_edit_shortcuts()));
    note_icons_loaded();
}

unsafe fn discover(writable: bool) -> Vec<Pin> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return Vec::new() };
    let dir = PathBuf::from(appdata).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))).collect();
    files.sort();
    if writable {
        // keep a copy of every pin shortcut, for taskband_links() to restore from (copies of pins removed in Windows are harmless: only a pin Windows still lists is restored)
        let bk = appdata_file(r"nativebar-taskband\backup");
        let _ = std::fs::create_dir_all(&bk);
        for f in &files {
            if let Some(n) = f.file_name() {
                copy_pin(f, &bk.join(n));
            }
        }
    }
    files.sort_by_cached_key(|f| std::cmp::Reverse(lnk_uses(f))); // most used first (stable: ties stay alphabetical)
    // the Windows taskbar's own order (#90) and the pins that have no file in the folder (#93)
    let mut cache = LinkCache::default();
    // Reading FavoritesResolve requires unpacking links and may restore a real
    // missing shortcut. A trial only enumerates existing files in TaskBar.
    let fav = if writable { taskband_links(&mut cache) } else { Vec::new() };
    // an order the user set (Move left / right) wins; pins not in it keep the order above, after the listed ones
    let order: Vec<String> = std::fs::read_to_string(pin_order_file()).unwrap_or_default().lines().map(|l| l.to_lowercase()).collect();
    let files = arrange_pins(files, |f| cache.read(f).key(), &fav, &order);
    materialize(files, &mut cache, writable)
}

fn log_targets(rows: Vec<(String, String)>) {
    use std::fmt::Write;
    let mut log = String::new();
    for (target, args) in rows {
        let status = if !target.is_empty() && !std::path::Path::new(&target).exists() { "MISSING-TARGET" } else { "ok" };
        let _ = writeln!(log, "{status} | {target} {args}");
    }
    let _ = std::fs::write(appdata_file(r"nativebar-taskband\pins.log"), log);
}

#[cfg(test)]
pub(crate) unsafe fn load_pin_files(files: Vec<PathBuf>) -> Vec<Pin> {
    materialize(files, &mut LinkCache::default(), false)
}

unsafe fn materialize(files: Vec<PathBuf>, cache: &mut LinkCache, writable: bool) -> Vec<Pin> {
    let mut pins = Vec::new();
    for f in files {
        let lnk = wide(&f.to_string_lossy());
        let ShortcutInfo { target, args, aumid } = cache.read(&f).clone();
        // Only an actual package repair reopens the link for writing.
        let target = if writable { fix_msix_pin(&lnk, &target).unwrap_or(target) } else { target };
        let aumid = aumid.to_lowercase();
        pins.push(Pin { lnk, target, args, aumid, revision: icon_service::next_pin() });
    }
    pins
}

#[test]
fn backup_requires_a_complete_shell_link_header() {
    let mut header = [0; 0x4c];
    assert!(!has_link_header(&header[..]));
    header[..LINK_SIGNATURE.len()].copy_from_slice(&LINK_SIGNATURE);
    assert!(!has_link_header(&header[..header.len() - 1]));
    assert!(has_link_header(&header[..]));
}

#[test]
fn one_link_read_serves_taskband_order_and_button_with_original_arguments() {
    let mut reads = 0;
    let mut read = |_: &[u16]| {
        reads += 1;
        ShortcutInfo { target: r"c:\app.exe".into(), args: "--Profile=Foo".into(), aumid: "Vendor.App".into() }
    };
    let file = PathBuf::from(r"C:\TaskBar\Mixed.LNK");
    let mut cache = LinkCache::default();
    let key = cache.get(std::path::Path::new(r"c:\taskbar\mixed.lnk"), &mut read).key();
    let fav = [(key, file.clone())];
    let files = arrange_pins(vec![file], |f| cache.get(f, &mut read).key(), &fav, &[]);
    assert_eq!(files.len(), 1);
    let link = cache.get(&files[0], &mut read);
    assert_eq!(link.key(), (r"c:\app.exe".into(), "--profile=foo".into()));
    assert_eq!(link.args, "--Profile=Foo");
    assert_eq!(link.aumid, "Vendor.App");
    assert_eq!(reads, 1);
    let store = ShortcutInfo { aumid: "Vendor.App!Foo".into(), ..Default::default() };
    assert_eq!(store.key(), ("aumid:vendor.app!foo".into(), String::new()));
    assert_eq!(ShortcutInfo::default().key(), (String::new(), String::new()));
}

#[test]
fn startup_link_reads_scale_with_distinct_files_only() {
    for n in [0, 20, 100] {
        let mut cache = LinkCache::default();
        let mut reads = 0;
        let mut read = |link: &[u16]| {
            reads += 1;
            ShortcutInfo { target: wstr_of(link).to_lowercase().replace(".lnk", ".exe"), ..Default::default() }
        };
        let files: Vec<_> = (0..n).map(|i| PathBuf::from(format!(r"C:\TaskBar\{i}.lnk"))).collect();
        let fav: Vec<_> = files.iter().rev().map(|f| (cache.get(f, &mut read).key(), f.clone())).collect();
        let sorted = arrange_pins(files, |f| cache.get(f, &mut read).key(), &fav, &[]);
        assert_eq!(sorted.len(), n);
        for (file, (key, _)) in sorted.into_iter().zip(fav) {
            assert_eq!(cache.get(&file, &mut read).key(), key);
        }
        assert_eq!(reads, n);
    }
}

#[test]
fn pin_added_during_startup_wins_and_other_profiles_survive() {
    let pin = |i: u64, args: &str| Pin { lnk: wide(&i.to_string()), target: "a.exe".into(), args: args.into(), aumid: String::new(), revision: i };
    let mut initial = vec![pin(1, "old"), pin(2, "profile")];
    append_new(&mut initial, vec![pin(3, "old")]);
    assert_eq!(initial.iter().map(|p| p.revision).collect::<Vec<_>>(), [2, 3]);
}
