//! The launcher persists these changes together with the two binary identities.
//! Resolve destinations from our own catalog, never a path from the recovery record.
use super::*;
use std::io::Read;

pub struct InstallProfile {
    _lock: shortcuts::SaveLock,
    store: SettingsStore,
    changes: Vec<Change>,
    touched: usize,
}

fn target() -> io::Result<SettingsStore> {
    Ok(SettingsStore { shared: shared_dir()?, user: roaming()?, impersonate: true, keys: None })
}

impl InstallProfile {
    /// None promotes the edited trial, without reapplying its initial preset.
    pub fn prepare(preset: Option<WorkspacePreset>) -> Result<Self, String> {
        let lock = shortcuts::lock_save()?;
        let store = target().map_err(|e| e.to_string())?;
        let values = match preset {
            Some(p) => ConfigPatch::preset(p).values,
            None => {
                let root = ipc::sandbox_profile_dir();
                as_user(|| trial_changes(&root)).map_err(|e| e.to_string())?
            }
        };
        Self::prepare_in(lock, store, values)
    }

    pub(super) fn prepare_in(lock: shortcuts::SaveLock, store: SettingsStore, values: Vec<Setting>) -> Result<Self, String> {
        let mut changes = Vec::new();
        for after in values {
            let before = store.get(after.area, after.name).map_err(|e| e.to_string())?;
            if before.value != after.value { changes.push(Change { before, after }); }
        }
        Ok(Self { _lock: lock, store, changes, touched: 0 })
    }

    pub fn from_record(bytes: &[u8]) -> Result<Self, String> {
        Self::recover_in(target().map_err(|e| e.to_string())?, bytes)
    }

    pub(super) fn recover_in(store: SettingsStore, bytes: &[u8]) -> Result<Self, String> {
        let changes = decode(bytes).map_err(|e| e.to_string())?;
        Ok(Self { _lock: shortcuts::lock_save()?, store,
            touched: changes.len(), changes })
    }

    pub fn record(&self) -> Result<Vec<u8>, String> {
        encode(&self.changes).map_err(|e| e.to_string())
    }

    fn put(&self, s: &Setting) -> io::Result<()> {
        if s.area == Area::Shared && let Some(bytes) = &s.value {
            fs::create_dir_all(&self.store.shared)?;
            return style::replace_bytes_in(&self.store.shared, s.name, bytes);
        }
        self.store.put(s)
    }

    pub fn apply(&mut self) -> Result<(), String> {
        for change in &self.changes {
            let s = &change.before;
            if self.store.get(s.area, s.name).map_err(|e| e.to_string())?.value != s.value {
                return Err(conflict(s.name));
            }
            self.touched += 1;
            self.put(&change.after).map_err(|e| format!("{}: {e}", s.name))?;
        }
        Ok(())
    }

    pub fn undo(&self) -> Result<(), String> {
        let mut errors = Vec::new();
        for change in self.changes[..self.touched].iter().rev() {
            let s = &change.before;
            match self.store.get(s.area, s.name) {
                Ok(now) if now.value == s.value => continue,
                Ok(now) if now.value == change.after.value => (),
                Ok(_) => { errors.push(conflict(s.name)); continue; }
                Err(e) => { errors.push(e.to_string()); continue; }
            }
            if let Err(e) = self.put(s) { errors.push(format!("{}: {e}", s.name)); }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.join(" | ")) }
    }
}

fn conflict(name: &str) -> String {
    crate::tf!("Изменены настройки {name}", "Settings changed independently in {name}", zh: "设置文件 {name} 已另行修改")
}

const LIMIT: usize = 16 * 1024 * 1024;
fn invalid() -> io::Error { io::ErrorKind::InvalidData.into() }

fn encode(changes: &[Change]) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    for change in changes {
        let s = &change.before;
        out.push((s.area == Area::User) as u8);
        out.push(u8::try_from(s.name.len()).map_err(|_| invalid())?);
        out.extend(s.name.as_bytes());
        for value in [&s.value, &change.after.value] {
            if let Some(bytes) = value {
                if bytes.len() > LIMIT { return Err(invalid()); }
                out.extend((bytes.len() as u32).to_le_bytes());
                out.extend(bytes);
            } else {
                out.extend(u32::MAX.to_le_bytes());
            }
            if out.len() > LIMIT { return Err(invalid()); }
        }
    }
    Ok(out)
}

fn decode(mut input: &[u8]) -> io::Result<Vec<Change>> {
    if input.len() > LIMIT { return Err(invalid()); }
    let mut result = Vec::new();
    while !input.is_empty() {
        let mut header = [0; 2];
        input.read_exact(&mut header)?;
        let key = input.split_off(..header[1] as usize).ok_or_else(invalid)?;
        let (area, name) = catalog().find(|(a, n)| (*a == Area::User) as u8 == header[0] && n.as_bytes() == key)
            .ok_or_else(invalid)?;
        if result.iter().any(|c: &Change| (c.before.area, c.before.name) == (area, name)) { return Err(invalid()); }
        let mut setting = || -> io::Result<Setting> {
            let mut size = [0; 4];
            input.read_exact(&mut size)?;
            let n = u32::from_le_bytes(size);
            let value = if n == u32::MAX { None } else { Some(input.split_off(..n as usize).ok_or_else(invalid)?.to_vec()) };
            Ok(Setting { area, name, value })
        };
        result.push(Change { before: setting()?, after: setting()? });
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_launch_never_reverts_an_independent_edit() {
        let dir = std::env::temp_dir().join(format!("wr-install-profile-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let store = SettingsStore { shared: dir.join("shared"), user: dir.join("user"), impersonate: false, keys: None };
        let file = store.user.join(KEYS);
        let values = vec![Setting { area: Area::User, name: KEYS, value: Some(b"applied".to_vec()) }];
        let mut profile = InstallProfile::prepare_in(shortcuts::lock_save().unwrap(), store, values).unwrap();
        profile.apply().unwrap();
        fs::write(&file, "independent").unwrap();
        let result = profile.undo();
        let now = read(&file).unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert!(result.is_err());
        assert_eq!(now.unwrap(), b"independent");
    }

    #[test]
    fn all_setup_presets_fit_the_recovery_catalog() {
        for preset in crate::profile::PRESETS {
            let changes: Vec<_> = ConfigPatch::preset(preset).values.into_iter().map(|after| {
                let before = Setting { value: None, ..after.clone() };
                Change { before, after }
            }).collect();
            let data = encode(&changes).unwrap();
            assert_eq!(encode(&decode(&data).unwrap()).unwrap(), data);
        }
    }

    #[test]
    fn absent_empty_and_binary_values_are_distinct_and_keys_are_closed() {
        let s = |value| Setting { area: Area::User, name: KEYS, value };
        for before in [None, Some(vec![]), Some(vec![0, 255])] {
            let c = Change { before: s(before.clone()), after: s(Some(vec![5])) };
            let mut bytes = encode(&[c]).unwrap();
            assert_eq!(decode(&bytes).unwrap()[0].before.value, before);
            assert!(decode(&bytes[..bytes.len()-1]).is_err());
            assert!(decode(&bytes.repeat(2)).is_err());
            bytes[2] = b'.';
            assert!(decode(&bytes).is_err());
        }
    }
}
