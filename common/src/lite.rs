//! Machine-wide Lite Mode, optional user preferences and ShellAppRuntime settings.
//! Each group commits its backup and values in the same registry transaction.
//! An absent backup means we own nothing, even if Windows already has these settings.
use crate::{install::Operation, registry_transaction};
use sha2::{Digest, Sha256};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{
        ERROR_ACCESS_DENIED, ERROR_BUSY, ERROR_FILE_NOT_FOUND, ERROR_INVALID_DATA, ERROR_MORE_DATA,
        ERROR_NOT_SUPPORTED, ERROR_PATH_NOT_FOUND, ERROR_RETRY, HANDLE,
    },
    System::Registry::*,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Off,
    On,
    /// A valid three-policy record on Windows 11. Restore or opt in to the extra two.
    Upgrade,
    /// We have an original snapshot but another tool changed one or more values.
    /// Restore what we still own before starting a new snapshot.
    Recovery,
    /// The backup is valid, but at least one live setting could not be read.
    Unverified(u32),
}

#[derive(Clone, Copy)]
struct Entry {
    path: &'static str,
    name: &'static str,
}

// Fixed order in the existing NBL1 snapshot. The elevated helper always uses HKLM.
const BACKUP: Entry = Entry { path: r"SOFTWARE\NativeBar\LiteMode", name: "Original" };
const LEGACY: usize = 3;
const POLICIES: [Entry; 5] = [
    Entry { path: r"SOFTWARE\Policies\Microsoft\Windows\Windows Search", name: "DisableSearch" },
    Entry { path: r"SOFTWARE\Policies\Microsoft\Windows\Explorer", name: "DisableFileExplorerPrelaunch" },
    Entry { path: r"SOFTWARE\Policies\Microsoft\Dsh", name: "AllowNewsAndInterests" },
    // NBL2 appends two Windows 11 shell preferences. Windows may ignore them.
    Entry { path: r"SOFTWARE\Microsoft\Windows\CurrentVersion\ImmersiveShell\Launcher", name: "AllowAutoAppRestartOnCrash" },
    Entry { path: r"SOFTWARE\Microsoft\Windows\CurrentVersion\StartMenu", name: "PrelaunchOverride" },
];
const TARGET: [Value; 5] = [Value::Dword(1), Value::Dword(1), Value::Dword(0), Value::Dword(0), Value::Dword(0)];

// Undocumented, machine-wide and read by new ShellAppRuntime processes.
// Keep it independent of Lite mode and the per-user Start preferences.
const RUNTIME_BACKUP: Entry = Entry { path: BACKUP.path, name: "RuntimeStart" };
const RUNTIME: Entry = Entry {
    path: r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon\ShellPrograms\ShellAppRuntime.exe",
    name: "SuppressStartMenu",
};

// The recent section toggle is honored by newer Start layouts. Leave Start_TrackDocs
// and Start_TrackProgs alone: those change activity tracking outside the Start UI.
const START: &str = r"Software\Microsoft\Windows\CurrentVersion\Start";
const START_PREFS: [Entry; 3] = [
    Entry { path: START, name: "ShowRecentSection" },
    Entry { path: START, name: "ShowRecentList" },
    Entry { path: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", name: "Start_IrisRecommendations" },
];
const START_BACKUP: Entry = Entry { path: BACKUP.path, name: "NativeStart" };

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";
const EXPLORER_BACKUP: Entry = Entry { path: BACKUP.path, name: "NativeExplorer" };
// Fixed order in NBE1. File Explorer's Home preferences are separate from
// Start_TrackDocs. Do not clear history or change Jump Lists or thumbnails.
const EXPLORER_PREFS: [Entry; 7] = [
    Entry { path: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", name: "LaunchTo" },
    Entry { path: EXPLORER, name: "ShowRecent" },
    Entry { path: EXPLORER, name: "ShowFrequent" },
    Entry { path: EXPLORER, name: "ShowCloudFilesInQuickAccess" },
    Entry { path: EXPLORER, name: "ShowRecommendations" },
    Entry {
        path: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Modules\GlobalSettings\DetailsContainer",
        name: "DetailsContainer",
    },
    Entry {
        path: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Modules\GlobalSettings\Sizer",
        name: "DetailsContainerSizer",
    },
];
const PANES: usize = 5;
const SIZER: usize = 6;
const HIDDEN: Value = Value::Panes([2, 0, 0, 0, 2, 0, 0, 0]);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group { Machine, Runtime, NativeStart, NativeExplorer }

impl Group {
    fn machine(self) -> bool {
        matches!(self, Self::Machine | Self::Runtime)
    }
    fn entries(self) -> &'static [Entry] {
        match self {
            Self::Machine => &POLICIES,
            Self::Runtime => &[RUNTIME],
            Self::NativeStart => &START_PREFS,
            Self::NativeExplorer => &EXPLORER_PREFS,
        }
    }
    fn backup(self) -> Entry {
        match self {
            Self::Machine => BACKUP,
            Self::Runtime => RUNTIME_BACKUP,
            Self::NativeStart => START_BACKUP,
            Self::NativeExplorer => EXPLORER_BACKUP,
        }
    }
    fn magic(self) -> &'static [u8; 4] {
        match self {
            Self::Machine => b"NBL1",
            Self::Runtime => b"NBR1",
            Self::NativeStart => b"NBS1",
            Self::NativeExplorer => b"NBE1",
        }
    }

    fn target(self, original: &[Value]) -> Snapshot {
        match self {
            Self::Machine => TARGET[..original.len()].to_vec(),
            Self::Runtime => vec![Value::Dword(1)],
            Self::NativeStart => vec![Value::Dword(0); 3],
            Self::NativeExplorer => {
                // The second DWORD in the sizer is visibility. Never fabricate
                // dimensions on a profile where Explorer has not saved them.
                let mut sizer = original[SIZER];
                if let Value::Sizer(ref mut bytes) = sizer { bytes[4..8].fill(0); }
                vec![Value::Dword(1), Value::Dword(0), Value::Dword(0), Value::Dword(0),
                     Value::Dword(0), HIDDEN, sizer]
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    Missing,
    MissingKey,
    Dword(u32),
    Panes([u8; 8]),
    Sizer([u8; 16]),
    Other,
}

impl Entry {
    fn tracks_key(self) -> bool {
        matches!(self.name, "AllowAutoAppRestartOnCrash" | "PrelaunchOverride")
    }

    fn can_remove(self, children: u32, values: u32) -> bool {
        self.tracks_key() && children == 0 && values == 0
    }

    fn size(self) -> usize {
        match self.name { "DetailsContainer" => 8, "DetailsContainerSizer" => 16, _ => 4 }
    }

    fn parse(self, ty: u32, data: &[u8]) -> Value {
        if data.len() != self.size() { return Value::Other; }
        match (ty, data.len()) {
            (REG_DWORD, 4) => Value::Dword(u32::from_le_bytes(data.try_into().unwrap())),
            (REG_BINARY, 8) => Value::Panes(data.try_into().unwrap()),
            (REG_BINARY, 16) => Value::Sizer(data.try_into().unwrap()),
            _ => Value::Other,
        }
    }
}

type Snapshot = Vec<Value>;
const MAX_SIZE: usize = 4 + 5 * 5 + 9 + 17 + 32;

// Keep the original NBL1 / NBS1 layout exactly. Each field has a presence byte
// and a fixed width, including when missing. Reject foreign types before writing.
fn encode(group: Group, values: &[Value]) -> Result<Vec<u8>, u32> {
    let legacy = group == Group::Machine && values.len() == LEGACY;
    if !legacy && values.len() != group.entries().len() { return Err(ERROR_INVALID_DATA); }
    let magic = if group == Group::Machine && !legacy { b"NBL2" } else { group.magic() };
    let mut bytes = magic.to_vec();
    for (entry, value) in group.entries().iter().zip(values) {
        bytes.push(match value {
            Value::Missing => 0,
            Value::MissingKey if entry.tracks_key() => 2,
            Value::MissingKey => return Err(ERROR_INVALID_DATA),
            _ => 1,
        });
        match (value, entry.size()) {
            (Value::Missing | Value::MissingKey, n) => bytes.resize(bytes.len() + n, 0),
            (Value::Dword(n), 4) => bytes.extend(n.to_le_bytes()),
            (Value::Panes(b), 8) => bytes.extend(b),
            (Value::Sizer(b), 16) => bytes.extend(b),
            _ => return Err(ERROR_INVALID_DATA),
        }
    }
    bytes.extend(Sha256::digest(&bytes));
    Ok(bytes)
}

fn decode(group: Group, bytes: &[u8]) -> Result<Snapshot, u32> {
    let extended = group == Group::Machine && bytes.starts_with(b"NBL2");
    let entries = if group == Group::Machine && !extended { &POLICIES[..LEGACY] } else { group.entries() };
    let body = 4 + entries.iter().map(|e| 1 + e.size()).sum::<usize>();
    if bytes.len() != body + 32 || (!extended && &bytes[..4] != group.magic()) || Sha256::digest(&bytes[..body])[..] != bytes[body..] {
        return Err(ERROR_INVALID_DATA);
    }
    let mut fields = &bytes[4..body];
    let mut values = Vec::with_capacity(entries.len());
    for entry in entries {
        let (field, rest) = fields.split_at(1 + entry.size());
        fields = rest;
        values.push(match field[0] {
            0 if field[1..].iter().all(|&b| b == 0) => Value::Missing,
            2 if entry.tracks_key() && field[1..].iter().all(|&b| b == 0) => Value::MissingKey,
            1 => entry.parse(if entry.size() == 4 { REG_DWORD } else { REG_BINARY }, &field[1..]),
            _ => return Err(ERROR_INVALID_DATA),
        });
    }
    Ok(values)
}

trait Store {
    fn group(&self) -> Group;
    fn backup(&self) -> Result<Option<Snapshot>, u32>;
    fn value(&self, index: usize) -> Result<Value, u32>;
    fn count(&self) -> usize;
    fn values(&self, count: usize) -> Result<Snapshot, u32> {
        (0..count).map(|i| self.value(i)).collect()
    }
    fn save(&mut self, expected: Option<&[Value]>, next: Option<&[Value]>) -> Result<(), u32>;
    fn replace(&mut self, index: usize, expected: Value, new: Value) -> Result<(), u32>;
}

// Explorer also stores pixel dimensions in this value. A DPI or window size
// change must neither disarm Restore nor cause it to write an obsolete width.
fn retain_dimensions(group: Group, original: &mut [Value], current: &[Value]) {
    if group != Group::NativeExplorer { return; }
    if let Value::Sizer(mut now) = current[SIZER] {
        match original[SIZER] {
            Value::Sizer(was) => now[4..8].copy_from_slice(&was[4..8]),
            // A newly created sizer belongs to Explorer. Leave it in place.
            Value::Missing if now[4..8] == [0; 4] => {}
            _ => return,
        }
        original[SIZER] = Value::Sizer(now);
    }
}

fn status(store: &impl Store) -> Result<State, u32> {
    let Some(mut original) = store.backup()? else { return Ok(State::Off) };
    let current = match store.values(original.len()) {
        Ok(values) => values,
        Err(rc) => return Ok(State::Unverified(rc)),
    };
    retain_dimensions(store.group(), &mut original, &current);
    if current != store.group().target(&original) { return Ok(State::Recovery); }
    Ok(if original.len() < store.count() { State::Upgrade } else { State::On })
}

fn stage(store: &mut impl Store, enabled: bool) -> Result<(), u32> {
    let group = store.group();
    let backup = store.backup()?;
    if enabled {
        // Extending NBL1 must preserve the first three originals verbatim.
        // A downgrade must never shrink a snapshot or lose the restore path.
        let mut original = backup.clone().unwrap_or_default();
        let start = original.len();
        let current = store.values(store.count().max(start))?;
        if backup.is_some() {
            retain_dimensions(group, &mut original, &current);
            if current[..start] != group.target(&original) { return Err(ERROR_RETRY); }
            if start == current.len() { return Ok(()); }
        }
        original.extend_from_slice(&current[start..]);
        let target = group.target(&original);
        store.save(backup.as_deref(), Some(&original))?;
        for (i, &value) in current.iter().enumerate().skip(start) {
            if value != target[i] { store.replace(i, value, target[i])?; }
        }
    } else if let Some(original) = backup {
        let target = group.target(&original);
        let single = if group == Group::NativeExplorer { PANES } else { original.len() };
        // Do not require read access to values we never changed.
        for i in 0..single {
            if original[i] != target[i] && store.value(i)? == target[i] {
                store.replace(i, target[i], original[i])?;
            }
        }
        // Both pane records represent a single preference. Check both before
        // restoring either, preserving dimensions and later user choices.
        if original[single..] != target[single..] {
            let mut current = target;
            current[PANES] = store.value(PANES)?;
            current[SIZER] = store.value(SIZER)?;
            let mut prior = original.clone();
            retain_dimensions(group, &mut prior, &current);
            if current == group.target(&prior) {
                for i in PANES..=SIZER {
                    if prior[i] != current[i] { store.replace(i, current[i], prior[i])?; }
                }
            }
        }
        store.save(Some(&original), None)?;
    }
    Ok(())
}

pub fn state() -> Result<State, u32> {
    status(&Registry::machine(Group::Machine, None))
}

/// Only gate enablement. A Windows update may remove the runtime while we
/// still have an original value to restore. Windows can ignore this setting.
pub fn runtime_supported() -> bool {
    crate::win11() && std::path::Path::new(&crate::launch::system_program("ShellAppRuntime.exe")).is_file()
}

pub fn runtime_state() -> Result<State, u32> {
    status(&Registry::machine(Group::Runtime, None))
}

// Predefined HKCU can be cached under the process identity. Resolve it once
// inside the desktop user's context for both Studio probes and transactions.
fn with_desktop_user<T>(f: impl FnOnce(HKEY) -> Result<T, u32>) -> Result<T, u32> {
    if std::env::var_os(crate::reg::SID_ENV).is_some() { return Err(ERROR_ACCESS_DENIED); }
    let run = || {
        let mut root = null_mut();
        let rc = unsafe { RegOpenCurrentUser(KEY_QUERY_VALUE | KEY_WOW64_64KEY, &mut root) };
        if rc != 0 { return Err(rc); }
        let key = Key(root);
        f(key.0)
    };
    if crate::proc::elevated() { crate::launch::as_user(run).ok_or(ERROR_ACCESS_DENIED)? } else { run() }
}

pub fn native_states() -> (Result<State, u32>, Result<State, u32>) {
    with_desktop_user(|root| {
        let read = |group| status(&Registry { group, root, tx: None });
        Ok((read(Group::NativeStart), read(Group::NativeExplorer)))
    }).unwrap_or_else(|rc| (Err(rc), Err(rc)))
}

pub fn change_native_start(enabled: bool) -> Result<(), u32> {
    change_user(Group::NativeStart, enabled)
}

pub fn change_native_explorer(enabled: bool) -> Result<(), u32> {
    change_user(Group::NativeExplorer, enabled)
}

/// Neither a trial nor a preview may change Windows settings.
pub fn eligible() -> bool {
    !crate::launch::args().skip(1).any(|a| matches!(a.as_str(), "--preview" | "--sandbox"))
        && crate::ipc::sandbox_config_root().is_none()
}

/// Always allow a restore after Lite is off. Check the desktop account's
/// policy using the same root as the preference writes, even under elevation.
fn change_user(group: Group, enabled: bool) -> Result<(), u32> {
    if !eligible() { return Err(ERROR_ACCESS_DENIED); }
    let _operation = Operation::acquire().map_err(|_| ERROR_BUSY)?;
    if enabled && crate::install::recovery_pending() { return Err(ERROR_BUSY); }
    if enabled && (!crate::win11() || !matches!(state()?, State::On | State::Upgrade)) { return Err(ERROR_ACCESS_DENIED); }
    with_desktop_user(|root| registry_transaction::run(|tx| {
        let mut reg = Registry { group, root, tx: Some(tx) };
        if enabled {
            let (path, name) = crate::policy::TASKBAR_POLICY;
            let policy = Entry { path: path.strip_prefix(r"HKCU\").ok_or(ERROR_INVALID_DATA)?, name };
            if !matches!(reg.read(policy)?, Value::Missing | Value::Dword(0)) { return Err(ERROR_ACCESS_DENIED); }
        }
        stage(&mut reg, enabled)
    }))
}

// Uninstall only needs to know if a backup exists, even if it is malformed.
// The installer-aware reader resolves the desktop SID for cross-account UAC.
fn check_backup(group: Group, exists: impl FnOnce(&str, &str) -> Result<bool, u32>) -> Result<(), String> {
    let hive = if group.machine() { "HKLM" } else { "HKCU" };
    let entry = group.backup();
    match exists(&format!(r"{hive}\{}", entry.path), entry.name) {
        Ok(false) => Ok(()),
        Ok(true) => {
            let row = match group {
                Group::Machine => crate::t!("Lite mode", "精简模式"),
                Group::Runtime => crate::t!("Suppress Windows Start and Search", "抑制原生开始菜单和搜索"),
                Group::NativeStart => crate::t!("Native Start menu", "原生开始菜单减负"),
                Group::NativeExplorer => crate::t!("Native File Explorer", "原生资源管理器减负"),
            };
            Err(crate::tf!("Check “{}” in NativeBar Studio before uninstalling. Select Restore if available.",
                "卸载前请在 NativeBar Studio 检查“{}”，如可还原请先还原。", row))
        }
        Err(rc) => Err(crate::tf!("Cannot check the {} backup ({}). Uninstall stopped.",
            "无法检查 {} 备份（{}），卸载已停止。", entry.name, rc)),
    }
}

pub fn native_removal_guard() -> Result<(), String> {
    check_backup(Group::NativeStart, crate::reg::value_exists)?;
    check_backup(Group::NativeExplorer, crate::reg::value_exists)
}

pub fn removal_guard() -> Result<(), String> {
    native_removal_guard()?;
    check_backup(Group::Runtime, crate::reg::value_exists)?;
    check_backup(Group::Machine, crate::reg::value_exists)
}

/// Called by the elevated helper. The operation mutex also excludes installation,
/// uninstall and sandbox sessions. Never fall back to untransacted writes.
pub fn change(enabled: bool) -> Result<(), u32> {
    change_machine(Group::Machine, enabled)
}

pub fn change_runtime(enabled: bool) -> Result<(), u32> {
    change_machine(Group::Runtime, enabled)
}

fn change_machine(group: Group, enabled: bool) -> Result<(), u32> {
    if !eligible() || !crate::proc::elevated() { return Err(ERROR_ACCESS_DENIED); }
    let _operation = Operation::acquire().map_err(|_| ERROR_BUSY)?;
    if enabled && group == Group::Runtime && !runtime_supported() { return Err(ERROR_NOT_SUPPORTED); }
    registry_transaction::run(|tx| stage(&mut Registry::machine(group, Some(tx)), enabled))
}

struct Registry { group: Group, root: HKEY, tx: Option<HANDLE> }
struct Key(HKEY);

// Reserve application exit codes for access failures so the UAC caller can
// identify the blocked value without passing arbitrary registry paths via IPC.
const DENIED: u32 = 0x2000_0100;
const MACHINE_ENTRIES: [Entry; 8] = [
    BACKUP, POLICIES[0], POLICIES[1], POLICIES[2], RUNTIME_BACKUP, RUNTIME, POLICIES[3], POLICIES[4],
];

pub fn denied_value(code: u32) -> Option<&'static str> {
    MACHINE_ENTRIES.get(code.checked_sub(DENIED)? as usize).map(|e| e.name)
}

fn entry_error(entry: Entry, code: u32) -> u32 {
    if code == ERROR_ACCESS_DENIED
        && let Some(i) = MACHINE_ENTRIES.iter().position(|e| e.name == entry.name) {
        return DENIED + i as u32;
    }
    code
}

impl Drop for Key {
    fn drop(&mut self) { unsafe { RegCloseKey(self.0); } }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// Existing keys only require value access. Only a missing path warrants
// requesting creation rights, and then only on its immediate parent.
fn open_or_create<K>(
    path: &str, access: u32,
    open: &impl Fn(&str, u32) -> Result<K, u32>,
    create: &impl Fn(&K, &str, u32) -> Result<K, u32>,
) -> Result<K, u32> {
    match open(path, access) {
        Err(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => {
            let (parent, name) = path.rsplit_once('\\').ok_or(ERROR_PATH_NOT_FOUND)?;
            let parent = open_or_create(parent, KEY_CREATE_SUB_KEY, open, create)?;
            create(&parent, name, access)
        }
        result => result,
    }
}

impl Registry {
    fn machine(group: Group, tx: Option<HANDLE>) -> Self {
        debug_assert!(group.machine());
        Self { group, root: HKEY_LOCAL_MACHINE, tx }
    }

    fn open_key(&self, path: &str, rights: u32) -> Result<Key, u32> {
        let path = wide(path);
        let mut key = null_mut();
        let access = KEY_WOW64_64KEY | rights;
        let rc = unsafe {
            match self.tx {
                None => RegOpenKeyExW(self.root, path.as_ptr(), 0, access, &mut key),
                Some(tx) => RegOpenKeyTransactedW(self.root, path.as_ptr(), 0, access, &mut key, tx, null()),
            }
        };
        if rc == 0 { Ok(Key(key)) } else { Err(rc) }
    }

    fn open(&self, entry: Entry) -> Result<Option<Key>, u32> {
        match self.open_key(entry.path, KEY_QUERY_VALUE) {
            Ok(key) => Ok(Some(key)),
            Err(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => Ok(None),
            Err(rc) if self.tx.is_some() => Err(entry_error(entry, rc)),
            Err(rc) => Err(rc),
        }
    }

    fn read(&self, entry: Entry) -> Result<Value, u32> {
        match self.open(entry)? {
            Some(key) => key.value(entry),
            None if entry.tracks_key() => Ok(Value::MissingKey),
            None => Ok(Value::Missing),
        }
    }

    fn writer(&self, entry: Entry, expected: Value) -> Result<Key, u32> {
        let tx = self.tx.ok_or(ERROR_ACCESS_DENIED)?;
        let open = |path: &str, rights| self.open_key(path, rights);
        let create = |parent: &Key, name: &str, rights| {
            let mut key = null_mut();
            let mut disposition = 0;
            let rc = unsafe { RegCreateKeyTransactedW(parent.0, wide(name).as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE,
                KEY_WOW64_64KEY | rights, null(), &mut key, &mut disposition, tx, null()) };
            if rc != 0 { return Err(rc); }
            let key = Key(key);
            if expected == Value::MissingKey && disposition != REG_CREATED_NEW_KEY { return Err(ERROR_RETRY); }
            Ok(key)
        };
        let rights = KEY_QUERY_VALUE | KEY_SET_VALUE;
        if !entry.tracks_key() {
            open_or_create(entry.path, rights, &open, &create)
        } else if expected == Value::MissingKey {
            // We track only the leaf. Never create or take ownership of its ancestors.
            let (parent, name) = entry.path.rsplit_once('\\').ok_or(ERROR_PATH_NOT_FOUND)?;
            open(parent, KEY_CREATE_SUB_KEY).and_then(|parent| create(&parent, name, rights))
        } else {
            open(entry.path, rights)
        }.map_err(|rc| entry_error(entry, rc))
    }

    fn remove_if_empty(&self, entry: Entry, key: Key) -> Result<(), u32> {
        let tx = self.tx.ok_or(ERROR_ACCESS_DENIED)?;
        let (mut children, mut values) = (0, 0);
        let rc = unsafe { RegQueryInfoKeyW(key.0, null_mut(), null_mut(), null(), &mut children, null_mut(),
            null_mut(), &mut values, null_mut(), null_mut(), null_mut(), null_mut()) };
        if rc != 0 { return Err(rc); }
        if !entry.can_remove(children, values) { return Ok(()); }
        drop(key);
        let rc = unsafe { RegDeleteKeyTransactedW(self.root, wide(entry.path).as_ptr(), KEY_WOW64_64KEY, 0, tx, null()) };
        if rc == 0 { Ok(()) } else { Err(rc) }
    }
}

impl Key {
    fn read(&self, name: &str) -> Result<Option<(u32, Vec<u8>)>, u32> {
        let mut bytes = vec![0; MAX_SIZE];
        let (mut ty, mut len) = (0, MAX_SIZE as u32);
        let rc = unsafe { RegQueryValueExW(self.0, wide(name).as_ptr(), null(), &mut ty, bytes.as_mut_ptr(), &mut len) };
        match rc {
            0 => {
                bytes.truncate(len as usize);
                Ok(Some((ty, bytes)))
            }
            ERROR_FILE_NOT_FOUND => Ok(None),
            ERROR_MORE_DATA => Ok(Some((REG_NONE, Vec::new()))), // foreign value, never overwrite it
            error => Err(error),
        }
    }

    fn value(&self, entry: Entry) -> Result<Value, u32> {
        Ok(match self.read(entry.name)? {
            None => Value::Missing,
            Some((ty, b)) => entry.parse(ty, &b),
        })
    }

    fn write(&self, name: &str, ty: u32, data: Option<&[u8]>) -> Result<(), u32> {
        let name = wide(name);
        let rc = unsafe {
            match data {
                Some(bytes) => RegSetValueExW(self.0, name.as_ptr(), 0, ty, bytes.as_ptr(), bytes.len() as u32),
                None => RegDeleteValueW(self.0, name.as_ptr()),
            }
        };
        if rc == 0 { Ok(()) } else { Err(rc) }
    }
}

impl Store for Registry {
    fn group(&self) -> Group { self.group }
    fn count(&self) -> usize {
        if self.group == Group::Machine && !crate::win11() { LEGACY } else { self.group.entries().len() }
    }

    fn backup(&self) -> Result<Option<Snapshot>, u32> {
        let backup = self.group.backup();
        let Some(key) = self.open(backup)? else { return Ok(None) };
        match key.read(backup.name)? {
            None => Ok(None),
            Some((REG_BINARY, bytes)) => decode(self.group, &bytes).map(Some),
            Some(_) => Err(ERROR_INVALID_DATA),
        }
    }

    fn value(&self, index: usize) -> Result<Value, u32> {
        self.read(self.group.entries()[index])
    }

    fn save(&mut self, expected: Option<&[Value]>, next: Option<&[Value]>) -> Result<(), u32> {
        let prior = expected.map(|v| encode(self.group, v)).transpose()?;
        let bytes = next.map(|v| encode(self.group, v)).transpose()?;
        let entry = self.group.backup();
        let key = self.writer(entry, Value::Missing)?;
        // Compare on the writable handle, just as we do for individual settings.
        let expected = prior.as_deref().map(|b| (REG_BINARY, b));
        let actual = key.read(entry.name)?;
        if actual.as_ref().map(|(ty, b)| (*ty, b.as_slice())) != expected { return Err(ERROR_RETRY); }
        key.write(entry.name, REG_BINARY, bytes.as_deref()).map_err(|rc| entry_error(entry, rc))
    }

    fn replace(&mut self, index: usize, expected: Value, new: Value) -> Result<(), u32> {
        let entry = self.group.entries()[index];
        let key = self.writer(entry, expected)?;
        let expected = if expected == Value::MissingKey { Value::Missing } else { expected };
        if key.value(entry)? != expected { return Err(ERROR_RETRY); }
        match new {
            Value::MissingKey => key.write(entry.name, REG_DWORD, None).and_then(|_| self.remove_if_empty(entry, key)),
            Value::Missing => key.write(entry.name, REG_DWORD, None),
            Value::Dword(n) => key.write(entry.name, REG_DWORD, Some(&n.to_le_bytes())),
            Value::Panes(b) => key.write(entry.name, REG_BINARY, Some(&b)),
            Value::Sizer(b) => key.write(entry.name, REG_BINARY, Some(&b)),
            Value::Other => Err(ERROR_INVALID_DATA),
        }.map_err(|rc| entry_error(entry, rc))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Value::*;

    #[test]
    fn existing_policy_needs_no_parent_access_and_denial_is_final() {
        let entry = POLICIES[1];
        let rights = KEY_QUERY_VALUE | KEY_SET_VALUE;
        for result in [Ok(()), Err(ERROR_ACCESS_DENIED)] {
            let actual = open_or_create(entry.path, rights, &|path, requested| {
                assert_eq!((path, requested), (entry.path, rights));
                result
            }, &|_, _, _| panic!("must not create an existing or protected key"));
            assert_eq!(actual, result);
        }
        for entry in MACHINE_ENTRIES {
            assert_eq!(denied_value(entry_error(entry, ERROR_ACCESS_DENIED)), Some(entry.name));
            assert_eq!(entry_error(entry, ERROR_RETRY), ERROR_RETRY);
        }
        assert_eq!(entry_error(START_BACKUP, ERROR_ACCESS_DENIED), ERROR_ACCESS_DENIED);
        assert_eq!(denied_value(ERROR_ACCESS_DENIED), None);
        assert_eq!(denied_value(u32::MAX), None);
    }

    #[test]
    fn fresh_install_creates_only_missing_components_with_separate_rights() {
        let rights = KEY_QUERY_VALUE | KEY_SET_VALUE;
        let result = open_or_create(BACKUP.path, rights, &|path, requested| {
            match path {
                "SOFTWARE" => {
                    assert_eq!(requested, KEY_CREATE_SUB_KEY);
                    Ok(path.to_owned())
                }
                r"SOFTWARE\NativeBar" => Err(ERROR_FILE_NOT_FOUND),
                _ => Err(ERROR_PATH_NOT_FOUND),
            }
        }, &|parent, name, requested| {
            assert_eq!(requested, if name == "LiteMode" { rights } else { KEY_CREATE_SUB_KEY });
            assert!(!name.contains('\\'));
            Ok(format!(r"{parent}\{name}"))
        });
        assert_eq!(result.as_deref(), Ok(BACKUP.path));
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Sim {
        group: Group,
        original: Option<Snapshot>,
        live: Snapshot,
        remaining: usize,
        denied: Option<usize>,
    }

    impl Sim {
        fn new(live: impl Into<Snapshot>) -> Self {
            Self { group: Group::Machine, original: None, live: live.into(), remaining: usize::MAX, denied: None }
        }

        fn tick(&mut self) -> Result<(), u32> {
            self.remaining = self.remaining.checked_sub(1).ok_or(ERROR_ACCESS_DENIED)?;
            Ok(())
        }

        fn transaction(&mut self, enabled: bool, allowed: usize) -> Result<(), u32> {
            let mut pending = Self { remaining: allowed, ..self.clone() };
            stage(&mut pending, enabled)?;
            pending.tick()?; // commit may fail as well
            *self = Self { remaining: self.remaining, ..pending };
            Ok(())
        }
    }

    impl Store for Sim {
        fn group(&self) -> Group { self.group }
        fn count(&self) -> usize { self.live.len() }
        fn backup(&self) -> Result<Option<Snapshot>, u32> { Ok(self.original.clone()) }
        fn value(&self, index: usize) -> Result<Value, u32> {
            if self.denied == Some(index) { Err(ERROR_ACCESS_DENIED) } else { Ok(self.live[index]) }
        }
        fn save(&mut self, expected: Option<&[Value]>, next: Option<&[Value]>) -> Result<(), u32> {
            self.tick()?;
            assert_eq!(self.original.as_deref(), expected);
            self.original = next.map(|v| decode(self.group, &encode(self.group, v)?)).transpose()?;
            Ok(())
        }
        fn replace(&mut self, index: usize, expected: Value, new: Value) -> Result<(), u32> {
            assert!(self.original.is_some());
            assert_eq!(self.live[index], expected);
            self.tick()?;
            self.live[index] = new;
            Ok(())
        }
    }

    #[test]
    fn only_remove_an_owned_empty_shell_key() {
        for entry in &POLICIES[LEGACY..] {
            assert!(entry.can_remove(0, 0));
            assert!(!entry.can_remove(0, 1));
            assert!(!entry.can_remove(1, 0));
        }
        for entry in &POLICIES[..LEGACY] { assert!(!entry.can_remove(0, 0)); }
        assert!(!RUNTIME.can_remove(0, 0));
        assert!(!BACKUP.can_remove(0, 0));
    }

    #[test]
    fn legacy_can_restore_without_reading_new_entries_or_extend_atomically() {
        let mut s = Sim::new([Missing, Dword(7), Missing]);
        s.transaction(true, 5).unwrap();
        s.live.extend([Dword(8), MissingKey]);
        assert_eq!(status(&s), Ok(State::Upgrade));
        let mut old = s.clone();
        old.denied = Some(3);
        assert_eq!(old.transaction(true, 4), Err(ERROR_ACCESS_DENIED));
        old.transaction(false, 5).unwrap();
        assert_eq!(old.live, [Missing, Dword(7), Missing, Dword(8), MissingKey]);
        let prior = s.clone();
        for n in 0..4 {
            assert_eq!(s.transaction(true, n), Err(ERROR_ACCESS_DENIED));
            assert_eq!(s, prior);
        }
        s.transaction(true, 4).unwrap();
        assert_eq!(s.live, TARGET);
        assert_eq!(status(&s), Ok(State::On));
        s.transaction(true, 1).unwrap();
        s.transaction(false, 7).unwrap();
        assert_eq!(s.live, old.live);
        let mut changed = prior;
        changed.live[0] = Dword(0);
        assert_eq!(status(&changed), Ok(State::Recovery));
        assert_eq!(changed.transaction(true, 7), Err(ERROR_RETRY));
    }

    #[test]
    fn extended_snapshot_validates_presence_tags_and_recovers_at_every_write() {
        let original = [Missing, Missing, Missing, MissingKey, Missing];
        let bytes = encode(Group::Machine, &original).unwrap();
        assert_eq!(&bytes[..4], b"NBL2");
        assert_eq!(bytes.len(), 61);
        assert_eq!(decode(Group::Machine, &bytes).unwrap(), original);
        for i in 0..bytes.len() {
            let mut bad = bytes.clone();
            bad[i] ^= 1;
            assert_eq!(decode(Group::Machine, &bad), Err(ERROR_INVALID_DATA));
        }
        for (index, tag) in [(4, 2), (19, 3), (20, 1)] {
            let mut bad = bytes[..29].to_vec();
            bad[index] = tag;
            bad.extend(Sha256::digest(&bad));
            assert_eq!(decode(Group::Machine, &bad), Err(ERROR_INVALID_DATA));
        }
        let mut s = Sim::new(original);
        for enabled in [true, false] {
            let prior = s.clone();
            for n in 0..7 {
                assert_eq!(s.transaction(enabled, n), Err(ERROR_ACCESS_DENIED));
                assert_eq!(s, prior);
            }
            s.transaction(enabled, 7).unwrap();
        }
        assert_eq!(s, Sim::new(original));
        s.live[4] = Other;
        assert_eq!(s.transaction(true, 7), Err(ERROR_INVALID_DATA));
        assert!(s.original.is_none());
        s.live[4] = Dword(0);
        s.transaction(true, 7).unwrap();
        s.live[3] = Dword(1);
        s.transaction(false, 7).unwrap();
        assert_eq!(s.live, [Missing, Missing, Missing, Dword(1), Dword(0)]);
    }

    #[test]
    fn restore_only_requires_access_to_owned_values_and_their_pane_partner() {
        let mut s = Sim::new([Dword(1), Missing, Missing]);
        s.transaction(true, 5).unwrap();
        s.denied = Some(0);
        assert_eq!(status(&s), Ok(State::Unverified(ERROR_ACCESS_DENIED)));
        s.transaction(false, 5).unwrap();
        assert_eq!(s.live, [Dword(1), Missing, Missing]);
        assert_eq!(status(&s), Ok(State::Off));

        let mut s = Sim { group: Group::NativeExplorer, ..Sim::new([Missing; 7]) };
        s.transaction(true, 9).unwrap();
        s.denied = Some(SIZER);
        let prior = s.clone();
        assert_eq!(s.transaction(false, 9), Err(ERROR_ACCESS_DENIED));
        assert_eq!(s, prior);
        s.denied = None;
        s.transaction(false, 9).unwrap();
        assert_eq!(s.live, [Missing; 7]);
    }

    #[test]
    fn removal_checks_only_the_correct_backup_and_fails_closed() {
        for (group, hive, name) in [
            (Group::Machine, "HKLM", "Original"), (Group::Runtime, "HKLM", "RuntimeStart"),
            (Group::NativeStart, "HKCU", "NativeStart"), (Group::NativeExplorer, "HKCU", "NativeExplorer"),
        ] {
            let check = |result| check_backup(group, |path, value| {
                assert_eq!(path, format!(r"{hive}\SOFTWARE\NativeBar\LiteMode"));
                assert_eq!(value, name);
                result
            });
            assert!(check(Ok(false)).is_ok());
            assert!(check(Ok(true)).unwrap_err().contains("Restore"));
            assert!(check(Err(ERROR_ACCESS_DENIED)).unwrap_err().contains(name));
        }
    }

    #[test]
    fn snapshot_has_no_sentinel_and_rejects_corruption() {
        let values = [Missing, Dword(u32::MAX), Dword(0)];
        let bytes = encode(Group::Machine, &values).unwrap();
        assert_eq!(decode(Group::Machine, &bytes), Ok(values.to_vec()));
        assert_eq!(decode(Group::NativeStart, &bytes), Err(ERROR_INVALID_DATA));
        assert_eq!(bytes.len(), 51);
        for i in 0..bytes.len() {
            let mut bad = bytes.clone();
            bad[i] ^= 1;
            assert_eq!(decode(Group::Machine, &bad), Err(ERROR_INVALID_DATA));
            assert_eq!(decode(Group::Machine, &bytes[..i]), Err(ERROR_INVALID_DATA));
        }
    }

    #[test]
    fn runtime_uses_one_independent_machine_value_and_recovers_after_each_failure() {
        let group = Group::Runtime;
        assert!(group.machine());
        assert_eq!(group.backup().path, BACKUP.path);
        assert_eq!(group.backup().name, "RuntimeStart");
        let [entry] = group.entries() else { panic!("one fixed runtime setting") };
        assert_eq!(entry.path, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon\ShellPrograms\ShellAppRuntime.exe");
        assert_eq!(entry.name, "SuppressStartMenu");
        let bytes = encode(group, &[Missing]).unwrap();
        assert_eq!(&bytes[..4], b"NBR1");
        assert_eq!(decode(Group::Machine, &bytes), Err(ERROR_INVALID_DATA));
        assert_eq!(decode(group, &encode(Group::Machine, &TARGET).unwrap()), Err(ERROR_INVALID_DATA));
        for original in [Missing, Dword(0), Dword(1), Dword(u32::MAX)] {
            let mut s = Sim { group, ..Sim::new([original]) };
            let before = s.clone();
            assert_eq!(status(&s), Ok(State::Off));
            let writes = if original == Dword(1) { 2 } else { 3 };
            for enabled in [true, false] {
                let prior = s.clone();
                for n in 0..writes {
                    assert_eq!(s.transaction(enabled, n), Err(ERROR_ACCESS_DENIED));
                    assert_eq!(s, prior);
                }
                s.transaction(enabled, writes).unwrap();
                s.transaction(enabled, 1).unwrap();
                if enabled {
                    assert_eq!(s.live, [Dword(1)]);
                    assert_eq!(s.original, Some(vec![original]));
                    assert_eq!(status(&s), Ok(State::On));
                }
            }
            assert_eq!(s, before);
        }
    }

    #[test]
    fn runtime_rejects_foreign_types_and_preserves_later_external_edits() {
        let mut s = Sim { group: Group::Runtime, ..Sim::new([Other]) };
        assert_eq!(s.transaction(true, 3), Err(ERROR_INVALID_DATA));
        assert_eq!(s.original, None);
        for external in [Missing, Dword(0), Other] {
            s.live[0] = Dword(42);
            s.transaction(true, 3).unwrap();
            s.live[0] = external;
            assert_eq!(status(&s), Ok(State::Recovery));
            assert_eq!(s.transaction(true, 3), Err(ERROR_RETRY));
            s.transaction(false, 2).unwrap();
            assert_eq!(s.live, [external]);
            assert_eq!(status(&s), Ok(State::Off));
        }
    }

    #[test]
    fn explorer_has_its_own_record_and_rolls_back_every_interrupted_write() {
        let group = Group::NativeExplorer;
        assert!(!group.machine());
        assert_eq!(group.backup().name, "NativeExplorer");
        assert_eq!(EXPLORER_PREFS.map(|e| e.name), [
            "LaunchTo", "ShowRecent", "ShowFrequent", "ShowCloudFilesInQuickAccess",
            "ShowRecommendations", "DetailsContainer", "DetailsContainerSizer",
        ]);
        let preview = Panes([2, 0, 0, 0, 1, 0, 0, 0]);
        let dimensions = [82, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 13, 6, 0, 0];
        let original = [Dword(3), Missing, Dword(1), Missing, Dword(1), preview, Sizer(dimensions)];
        let mut s = Sim { group, ..Sim::new(original) };
        let mut hidden = dimensions;
        hidden[4] = 0;
        let bytes = encode(group, &original).unwrap();
        assert_eq!(bytes.len(), MAX_SIZE);
        assert_eq!(decode(group, &bytes).unwrap(), original);
        assert_eq!(decode(Group::NativeStart, &bytes), Err(ERROR_INVALID_DATA));
        for i in 0..bytes.len() {
            let mut bad = bytes.clone();
            bad[i] ^= 1;
            assert_eq!(decode(group, &bad), Err(ERROR_INVALID_DATA));
        }
        assert_eq!(status(&s), Ok(State::Off));
        for enabled in [true, false] {
            let prior = s.clone();
            for writes in 0..9 {
                assert_eq!(s.transaction(enabled, writes), Err(ERROR_ACCESS_DENIED));
                assert_eq!(s, prior);
            }
            s.transaction(enabled, 9).unwrap();
            s.transaction(enabled, 1).unwrap();
            if enabled {
                assert_eq!(status(&s), Ok(State::On));
                assert_eq!(s.live, [Dword(1), Dword(0), Dword(0), Dword(0), Dword(0), HIDDEN, Sizer(hidden)]);
                assert_eq!(s.original.as_deref(), Some(original.as_slice()));
            }
        }
        assert_eq!(s.live, original);
        assert_eq!(status(&s), Ok(State::Off));
    }

    #[test]
    fn explorer_leaves_foreign_types_and_later_user_choices_alone() {
        assert_eq!(EXPLORER_PREFS[PANES].parse(REG_DWORD, &[0; 4]), Other);
        assert_eq!(EXPLORER_PREFS[SIZER].parse(REG_BINARY, &[0; 8]), Other);
        assert_eq!(EXPLORER_PREFS[0].parse(REG_BINARY, &[0; 4]), Other);
        let mut s = Sim { group: Group::NativeExplorer, ..Sim::new([Missing; 7]) };
        s.live[PANES] = Other;
        assert_eq!(s.transaction(true, 9), Err(ERROR_INVALID_DATA));
        assert!(s.original.is_none());
        s.live[PANES] = Missing;
        s.transaction(true, 9).unwrap();
        assert_eq!(s.live[SIZER], Missing);
        s.transaction(false, 9).unwrap();
        assert_eq!(s.live, [Missing; 7]);
        s.transaction(true, 9).unwrap();
        let details = Panes([1, 0, 0, 0, 2, 0, 0, 0]);
        s.live[PANES] = details;
        s.live[0] = Dword(4);
        s.live[1] = Other;
        assert_eq!(status(&s), Ok(State::Recovery));
        assert_eq!(s.transaction(true, 9), Err(ERROR_RETRY));
        s.transaction(false, 9).unwrap();
        assert_eq!(s.live, [Dword(4), Other, Missing, Missing, Missing, details, Missing]);
    }

    #[test]
    fn explorer_keeps_new_dimensions_and_restores_pane_visibility_as_a_pair() {
        let mut s = Sim { group: Group::NativeExplorer, ..Sim::new([Missing; 7]) };
        let mut bytes = [0; 16];
        bytes[4] = 1;
        s.live[SIZER] = Sizer(bytes);
        s.transaction(true, 9).unwrap();
        bytes[0] = 99;
        bytes[4] = 0;
        s.live[SIZER] = Sizer(bytes);
        assert_eq!(status(&s), Ok(State::On));
        s.transaction(false, 9).unwrap();
        bytes[4] = 1;
        assert_eq!(s.live[SIZER], Sizer(bytes));
        assert_eq!(s.live[PANES], Missing);
        s.transaction(true, 9).unwrap();
        s.live[SIZER] = Other;
        s.transaction(false, 9).unwrap();
        assert_eq!(s.live[PANES], HIDDEN);
        assert_eq!(s.live[SIZER], Other);
    }

    #[test]
    fn optional_start_uses_a_separate_user_record_and_preserves_existing_opt_outs() {
        assert!(!Group::NativeStart.machine());
        assert!(Group::Machine.machine());
        assert_eq!(Group::Machine.magic(), b"NBL1");
        assert_eq!(START_PREFS.map(|e| e.name), ["ShowRecentSection", "ShowRecentList", "Start_IrisRecommendations"]);
        let original = [Missing, Missing, Dword(0)];
        let mut start = Sim { group: Group::NativeStart, ..Sim::new(original) };
        let mut machine = Sim::new(original);
        machine.transaction(true, 5).unwrap();
        let enabled = machine.clone();
        assert_eq!(status(&start), Ok(State::Off));
        start.transaction(true, 4).unwrap();
        assert_eq!(start.live, [Dword(0); 3]);
        assert_eq!(status(&start), Ok(State::On));
        start.transaction(true, 1).unwrap();
        assert_eq!(start.original, Some(original.to_vec()));
        assert_eq!(machine, enabled);
        machine.transaction(false, 5).unwrap();
        start.live[1] = Dword(1);
        assert_eq!(status(&start), Ok(State::Recovery));
        assert_eq!(start.transaction(true, 5), Err(ERROR_RETRY));
        start.transaction(false, 4).unwrap();
        assert_eq!(start.live, [Missing, Dword(1), Dword(0)]);
        assert_eq!(status(&start), Ok(State::Off));
        assert_eq!(machine.live, original);
    }

    #[test]
    fn start_restore_retries_after_failure_and_never_undoes_external_edits() {
        let mut s = Sim { group: Group::NativeStart, ..Sim::new([Dword(1), Missing, Dword(1)]) };
        for enabled in [true, false] {
            let prior = s.clone();
            for writes in 0..5 {
                assert_eq!(s.transaction(enabled, writes), Err(ERROR_ACCESS_DENIED));
                assert_eq!(s, prior);
            }
            s.transaction(enabled, 5).unwrap();
        }
        assert_eq!(s.live, [Dword(1), Missing, Dword(1)]);
        s.transaction(true, 5).unwrap();
        s.live = vec![Other, Dword(2), Missing];
        s.transaction(false, 5).unwrap();
        assert_eq!(s.live, [Other, Dword(2), Missing]);
    }

    #[test]
    fn repeated_requests_preserve_the_first_snapshot() {
        for values in [[Missing; 3], [Dword(1), Dword(0), Dword(u32::MAX)], [Dword(1), Dword(1), Dword(0)]] {
            let mut store = Sim::new(values);
            assert_eq!(status(&store), Ok(State::Off));
            store.transaction(false, 1).unwrap();
            store.transaction(true, 5).unwrap();
            store.transaction(true, 1).unwrap();
            assert_eq!(status(&store), Ok(State::On));
            assert_eq!(store.original, Some(values.to_vec()));
            store.transaction(false, 5).unwrap();
            store.transaction(false, 1).unwrap();
            assert_eq!(store, Sim::new(values));
        }
    }

    #[test]
    fn external_edits_are_not_ours_to_undo() {
        for external in [Other, Missing, Dword(0)] {
            let mut store = Sim::new([Dword(9), Missing, Dword(1)]);
            store.transaction(true, 5).unwrap();
            store.live[0] = external;
            assert_eq!(status(&store), Ok(State::Recovery));
            assert_eq!(store.transaction(true, 5), Err(ERROR_RETRY));
            store.transaction(false, 5).unwrap();
            assert_eq!(store, Sim::new([external, Missing, Dword(1)]));
        }
        let mut store = Sim::new([Missing, Other, Dword(1)]);
        assert_eq!(store.transaction(true, 5), Err(ERROR_INVALID_DATA));
        assert_eq!(store.original, None);
    }

    #[test]
    fn interrupted_apply_and_restore_can_be_retried_at_every_write() {
        let mut store = Sim::new([Missing, Dword(0), Dword(1)]);
        let before = store.clone();
        for enabled in [true, false] {
            let prior = store.clone();
            for writes in 0..5 {
                assert_eq!(store.transaction(enabled, writes), Err(ERROR_ACCESS_DENIED));
                assert_eq!(store, prior);
            }
            store.transaction(enabled, 5).unwrap();
        }
        assert_eq!(store, before);
    }
}
