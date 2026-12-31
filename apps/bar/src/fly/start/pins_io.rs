//! Start menu pin persistence and drag-drop file pinning.

use super::*;

fn pin_file() -> PathBuf {
    appdata_file("nativebar-start.txt")
}

/// A raw process path includes the package version. Resolve it on the pin worker even if the old
/// executable has disappeared. Keep .lnk files intact as they may carry arguments or a specific ID.
#[derive(Default)]
pub(super) struct StorePins(std::cell::OnceCell<Vec<(String, String)>>);

impl StorePins {
    pub(super) fn resolve(&self, path: &str) -> Option<String> {
        if !has_exe_suffix(path) { return None; }
        let (family, relative) = msix_family(path)?;
        let file = relative.rsplit('\\').next()?;
        let names = [file.to_string(), file.strip_suffix(".exe")?.to_string()];
        // Start may never have opened. Enumerate at most once per batch, outside all UI locks.
        let entries = self.0.get_or_init(|| {
            let apps = apps_arc();
            if apps.is_empty() { return apps_folder(); }
            apps.iter().filter_map(|app| {
                let id = app.path_str.strip_prefix(r"shell:AppsFolder\")?;
                id.contains('!').then(|| (app.name.clone(), id.to_string()))
            }).collect()
        });
        pick_app_id(&family, "", &names, entries).map(|id| format!(r"shell:AppsFolder\{id}"))
    }
}

pub(in crate::fly) fn pinned_load() -> bool {
    let store = StorePins::default();
    pin_index::load_layout(|| match std::fs::read_to_string(pin_file()) {
        Ok(s) => Some(crate::start_pins::PinLayout::parse_resolving(&s, default_group_name(), |p| store.resolve(p))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Default::default()),
        Err(_) => None, // unreadable: never save an empty layout over a good file
    })
}

pub(super) fn write(layout: &crate::start_pins::PinLayout) -> bool {
    let bytes = layout.serialize();
    nativebar_common::launch::as_user(|| nativebar_common::style::write_atomic_bytes(&pin_file(), bytes.as_bytes()))
        .is_some_and(|r| r.is_ok())
}

pub(in crate::fly) fn save_pins(layout: &crate::start_pins::PinLayout) {
    PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
    pin_index::persist(layout);
}

pub(super) fn resolved_pin_target(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.to_ascii_lowercase().ends_with(".lnk") {
        let target = unsafe { crate::lnk_target(&wide(trimmed)) };
        if !target.is_empty() {
            return target.to_lowercase();
        }
    }
    trimmed.to_lowercase()
}

pub(super) fn pin_exe_name(target: &str) -> Option<String> {
    let name = std::path::Path::new(target).file_name()?.to_string_lossy().to_lowercase();
    name.ends_with(".exe").then_some(name)
}

/// Collapsed name of a pinned shortcut or exe, ignoring separators and a trailing "app" ("Simple Live.lnk",
/// "simple_live.lnk" and "simple_live_app.exe" all become "simplelive").
pub(super) fn pin_name_key(path: &str) -> String {
    let stem = std::path::Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    let key: String = stem.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    match key.strip_suffix("app") {
        Some(base) if !base.is_empty() => base.to_string(),
        _ => key,
    }
}

/// Files dropped on the open Start panel are added to it; the panel stays open and the new row pulses.
pub(in crate::fly) unsafe fn on_files(hw: HWND, hd: HDROP) {
    let n = DragQueryFileW(hd, u32::MAX, null_mut(), 0);
    let mut files = vec![];
    for i in 0..n {
        let len = DragQueryFileW(hd, i, null_mut(), 0) as usize;
        let mut b = vec![0u16; len + 1];
        DragQueryFileW(hd, i, b.as_mut_ptr(), b.len() as u32);
        let path = String::from_utf16_lossy(&b[..len]);
        files.push(path);
    }
    DragFinish(hd);
    start_pin_files(files);
    KillTimer(hw, 6);
    force_fg(hw);
}

pub(crate) fn start_pin_files(files: Vec<String>) {
    if !is_open(Kind::Start) { toggle(Kind::Start); }
    pin_index::drop_files(files, START_HW.load(Acquire));
}

struct DropResult {
    hwnd: isize,
    added: Option<Vec<String>>,
}

static RESULT: Mutex<Option<DropResult>> = Mutex::new(None);

pub(super) fn report(hwnd: isize, added: Option<Vec<String>>) {
    if hwnd == 0 || START_HW.load(Acquire) != hwnd { return; }
    *RESULT.lock().unwrap() = Some(DropResult { hwnd, added });
    unsafe { PostMessageW(hwnd as HWND, PIN_READY, 0, 0); }
}

pub(super) unsafe fn show_drop_result(hw: HWND) {
    let Some(result) = RESULT.lock().unwrap().take() else { return };
    if result.hwnd != hw as isize || !is_open(Kind::Start) { return; }
    if let Some(added) = result.added {
        if let Some(path) = added.last() { JUST.set((path.clone(), now_ms())); }
        note(&match added.len() {
            0 => t!("Already in Start", "已在开始菜单中").to_string(),
            1 => nativebar_common::tf!("Added to Start: {}", "已添加到开始菜单：{}", std::path::Path::new(&added[0]).file_stem().unwrap_or_default().to_string_lossy()),
            n => nativebar_common::tf!("Added {n} items to Start", "已将 {n} 项添加到开始菜单"),
        });
    } else {
        note(t!("Could not save Start pins", "无法保存开始菜单固定项"));
    }
    InvalidateRect(hw, null(), 0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = r"c:\program files\windowsapps\openai.codex_26.1218.6710.0_x64__2p2nqsd0c76g0\app\chatgpt.exe";
    const CHATGPT: &str = r"shell:AppsFolder\OpenAI.Codex_2p2nqsd0c76g0!App";

    #[test]
    fn versioned_start_pins_resolve_before_deduplication_in_groups() {
        use crate::start_pins::PinLayout;
        let store = StorePins(std::cell::OnceCell::from(vec![
            ("Skydive".into(), "OpenAI.Codex_2p2nqsd0c76g0!Skydive".into()),
            ("ChatGPT".into(), "OpenAI.Codex_2p2nqsd0c76g0!App".into()),
        ]));
        let current = OLD.replace("6710", "14179").to_uppercase();
        assert_eq!(store.resolve(&current).as_deref(), Some(CHATGPT));
        let text = format!("first.lnk\n[Tools]\n  {OLD}\n  editor.exe\n{current}\n{CHATGPT}");
        let layout = PinLayout::parse_resolving(&text, "Group", |p| store.resolve(p));
        assert_eq!(layout.serialize(), format!("first.lnk\n[Tools]\n  {CHATGPT}\n  editor.exe"));
        assert_eq!(PinLayout::parse(&layout.serialize()), layout);
    }

    #[test]
    fn start_keeps_shortcuts_and_unknown_targets_as_written() {
        let store = StorePins::default();
        for path in [CHATGPT, r"C:\Tools\ChatGPT.exe", r"C:\Desktop\ChatGPT.lnk", &OLD.replace(".exe", ".lnk")] {
            assert!(store.resolve(path).is_none());
        }
        assert!(store.0.get().is_none());
        store.0.set(vec![("ChatGPT".into(), "Unrelated_Family!App".into())]).unwrap();
        assert_eq!(store.resolve(OLD), None);
    }

    #[test]
    fn duplicate_shortcut_names_collapse_to_one_app() {
        let a = r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Simple Live.lnk";
        let b = r"C:\Users\June\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\simple_live.lnk";
        let c = r"C:\softwares\SimpleLive\simple_live_app.exe";
        assert_eq!(pin_name_key(a), "simplelive");
        assert_eq!(pin_name_key(a), pin_name_key(b));
        assert_eq!(pin_name_key(a), pin_name_key(c));
        assert_ne!(pin_name_key(r"C:\x\Chrome.lnk"), pin_name_key(r"C:\x\Chrome Beta.lnk"));
    }
}

