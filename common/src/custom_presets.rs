//! User-saved custom workspace presets (`custom-presets.txt`) and per-app tray privacy overrides
//! (`tray-privacy.txt`) used by Presentation / Recording Privacy Mode in WinRust Studio.

use crate::{
    profile::{ProfileSnapshot, normalize_tray_key},
    style,
};
use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomPreset {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub snapshot: ProfileSnapshot,
}

fn user_winrust_dir() -> PathBuf {
    if let Some(root) = crate::ipc::sandbox_config_root() { return root.join(r"user\WinRust"); }
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(crate::launch::program_data_dir()))
        .join("WinRust")
}

pub fn custom_presets_path() -> PathBuf {
    user_winrust_dir().join("custom-presets.txt")
}

pub fn tray_privacy_path() -> PathBuf {
    user_winrust_dir().join("tray-privacy.txt")
}

fn sanitize_field(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ").trim().to_string()
}

pub fn encode_custom_presets(list: &[CustomPreset]) -> String {
    let mut out = String::new();
    for p in list {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            sanitize_field(&p.id),
            sanitize_field(&p.name),
            sanitize_field(&p.subtitle),
            p.snapshot.to_share_code(),
        ));
    }
    out
}

pub fn decode_custom_presets(text: &str) -> Vec<CustomPreset> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_start_matches('\u{FEFF}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(4, '\t');
        let (Some(id), Some(name), Some(sub), Some(code)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if id.trim().is_empty() || name.trim().is_empty() {
            continue;
        }
        if let Ok(snapshot) = ProfileSnapshot::from_share_code(code) {
            out.push(CustomPreset {
                id: id.trim().to_string(),
                name: name.trim().to_string(),
                subtitle: sub.trim().to_string(),
                snapshot,
            });
        }
    }
    out
}

pub fn list_custom_presets() -> Vec<CustomPreset> {
    std::fs::read_to_string(custom_presets_path())
        .map(|s| decode_custom_presets(&s))
        .unwrap_or_default()
}

/// A display list can skip malformed rows. Never use that lossy view as
/// the source of a rewrite, even when a read fails or just one seal is bad.
fn edit_presets<T>(path: &Path, edit: impl FnOnce(&mut Vec<CustomPreset>) -> T) -> io::Result<T> {
    let text = style::read_or_missing(path)?;
    let mut list = decode_custom_presets(&text);
    let rows = text.lines().filter(|line| {
        let s = line.trim_start_matches('\u{FEFF}').trim();
        !s.is_empty() && !s.starts_with('#')
    }).count();
    if rows != list.len() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "custom-presets.txt"));
    }
    let before = list.clone();
    let result = edit(&mut list);
    if list != before {
        style::write_atomic_bytes(path, encode_custom_presets(&list).as_bytes())?;
    }
    Ok(result)
}

pub fn save_custom_preset(name: &str, subtitle: &str, snapshot: ProfileSnapshot) -> io::Result<CustomPreset> {
    let name = sanitize_field(name);
    if name.is_empty() { return Err(io::ErrorKind::InvalidInput.into()); }
    let _guard = crate::shortcuts::lock_save().map_err(io::Error::other)?;
    edit_presets(&custom_presets_path(), |list| {
        let mut seq = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        while list.iter().any(|p| p.id == format!("custom-{seq}")) { seq += 1; }
        let item = CustomPreset {
            id: format!("custom-{seq}"),
            name,
            subtitle: sanitize_field(subtitle),
            snapshot,
        };
        list.push(item.clone());
        item
    })
}

pub fn delete_custom_preset(id: &str) -> io::Result<bool> {
    let _guard = crate::shortcuts::lock_save().map_err(io::Error::other)?;
    edit_presets(&custom_presets_path(), |list| {
        let before = list.len();
        list.retain(|p| p.id != id);
        list.len() != before
    })
}

/// Built-in privacy-sensitive tray icon heuristics (messaging, VPN/proxy, password managers).
pub fn is_default_sensitive_tray_key(key: &str) -> bool {
    let k = normalize_tray_key(key);
    const SENSITIVE: &[&str] = &[
        "wechat", "weixin", "qq", "telegram", "discord", "slack", "lark", "feishu",
        "dingtalk", "teams", "clash", "v2ray", "mihomo", "bitwarden", "1password",
    ];
    SENSITIVE.iter().any(|needle| k.contains(needle))
}

pub(crate) fn parse_tray_privacy(text: &str) -> HashMap<String, bool> {
    let mut map = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let nk = normalize_tray_key(k);
            if !nk.is_empty() {
                match v.trim() {
                    "1" | "true" | "yes" => { map.insert(nk, true); }
                    "0" | "false" | "no" => { map.insert(nk, false); }
                    _ => {}
                }
            }
        }
    }
    map
}

pub(crate) fn format_tray_privacy(map: &HashMap<String, bool>) -> String {
    let mut pairs: Vec<(&String, &bool)> = map.iter().collect();
    pairs.sort_by(|a, b| a.0.cmp(b.0));
    let mut out = String::new();
    for (k, &v) in pairs {
        out.push_str(&format!("{k}={}\n", u8::from(v)));
    }
    out
}

static PRIVACY_CACHE: LazyLock<Mutex<Option<HashMap<String, bool>>>> =
    LazyLock::new(|| Mutex::new(None));

fn load_privacy_from_disk() -> HashMap<String, bool> {
    std::fs::read_to_string(tray_privacy_path())
        .map(|s| parse_tray_privacy(&s))
        .unwrap_or_default()
}

pub fn reload_tray_privacy() {
    *PRIVACY_CACHE.lock().unwrap() = Some(load_privacy_from_disk());
}

pub fn is_tray_key_sensitive(key: &str) -> bool {
    let nk = normalize_tray_key(key);
    if nk.is_empty() {
        return false;
    }
    let mut g = PRIVACY_CACHE.lock().unwrap();
    let map = g.get_or_insert_with(load_privacy_from_disk);
    map.get(&nk).copied().unwrap_or_else(|| is_default_sensitive_tray_key(&nk))
}

pub fn toggle_tray_key_sensitive(key: &str) -> io::Result<bool> {
    let nk = normalize_tray_key(key);
    if nk.is_empty() {
        return Ok(false);
    }
    crate::profile::ConfigPatch::default().toggle_sensitive(&nk).commit()?;
    Ok(is_tray_key_sensitive(&nk))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::WorkspacePreset;

    #[test]
    fn custom_presets_round_trip_cleanly() {
        let p = CustomPreset {
            id: "custom-1".into(),
            name: "My\tSetup".into(),
            subtitle: "Bottom · 88%".into(),
            snapshot: ProfileSnapshot::for_preset(WorkspacePreset::FloatingDock),
        };
        let encoded = encode_custom_presets(&[p]);
        let decoded = decode_custom_presets(&encoded);
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].id, "custom-1");
        assert_eq!(decoded[0].name, "My Setup");
        assert_eq!(decoded[0].subtitle, "Bottom · 88%");
        assert_eq!(decoded[0].snapshot, ProfileSnapshot::for_preset(WorkspacePreset::FloatingDock));
    }

    #[test]
    fn editing_invalid_or_unreadable_presets_never_replaces_the_library() {
        let dir = std::env::temp_dir().join(format!("wr-presets-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("custom-presets.txt");
        for data in [&[0xff][..], b"custom-1\tBad\tTest\ttruncated"] {
            std::fs::write(&path, data).unwrap();
            assert!(edit_presets(&path, |_| panic!("invalid library")).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), data);
        }
        assert!(edit_presets(&dir, |_| panic!("unreadable library")).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn tray_privacy_defaults_and_overrides_work() {
        assert!(is_default_sensitive_tray_key("WeChat.exe"));
        assert!(is_default_sensitive_tray_key("clash-verge.exe"));
        assert!(is_default_sensitive_tray_key("1Password.exe"));
        assert!(!is_default_sensitive_tray_key("NVIDIA.exe"));
        let parsed = parse_tray_privacy("nvidia.exe=1\nwechat.exe=0\n");
        assert_eq!(parsed.get("nvidia.exe"), Some(&true));
        assert_eq!(parsed.get("wechat.exe"), Some(&false));
        assert_eq!(parse_tray_privacy(&format_tray_privacy(&parsed)), parsed);
    }
}
