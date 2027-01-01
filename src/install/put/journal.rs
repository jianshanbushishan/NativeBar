//! A write-ahead record under protected Program Files. The name is the commit
//! point. Recovery before commit rolls back. After commit it only prunes backups.
use super::*;
use std::{io::{self, Read, Write}, os::windows::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}, io::{AsRawHandle, FromRawHandle}}};
use windows_sys::Win32::{
    Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree},
    Security::{Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1}, SECURITY_ATTRIBUTES},
    Storage::FileSystem::*,
};
use nativebar_common::install::{PENDING, DONE, Operation};

const MAX: usize = 17 * 1024 * 1024;
const MAGIC: &[u8; 4] = b"NBJ1";
pub(super) const NAMES: [&str; 2] = ["NativeBar.exe", "NativeBarHost.exe"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Identity([u64; 3]);

impl Identity {
    pub(super) fn file_index(self) -> u64 { self.0[0] }
}

/// File ID survives renames. Never mistake an unrelated replacement for our backup.
pub(super) fn identity(path: &Path) -> Result<Option<Identity>, String> {
    fn read(path: &Path) -> io::Result<Identity> {
        let file = fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
        let m = file.metadata()?;
        if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 { return Err(io::Error::last_os_error()); }
        let index = (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64;
        Ok(Identity([index, m.last_write_time(), m.len()]))
    }
    match read(path) {
        Ok(id) => Ok(Some(id)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub(crate) type Pair = [Option<Identity>; 2];
pub(crate) fn snapshot(dir: &Path) -> Result<Pair, String> {
    Ok([identity(&dir.join(NAMES[0]))?, identity(&dir.join(NAMES[1]))?])
}

pub(crate) struct Journal {
    pub(crate) intent: Intent,
    pub(crate) original: Pair,
    pub(crate) payload: Pair,
    pub(crate) desktop: Vec<u8>,
    pub(crate) committed: bool,
}

fn private_file(path: &Path) -> io::Result<fs::File> {
    // The before-image can include personal preferences. Protect it on creation,
    // before the first byte is written. Owner rights allow unelevated fixture tests.
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let mut descriptor = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            windows_sys::w!("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;OW)"),
            SDDL_REVISION_1, &mut descriptor, std::ptr::null_mut(),
        ) == 0 { return Err(io::Error::last_os_error()); }
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor, bInheritHandle: 0 };
        let handle = CreateFileW(path.as_ptr(), GENERIC_WRITE, 0, &sa, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut());
        let err = io::Error::last_os_error();
        LocalFree(descriptor);
        if handle == INVALID_HANDLE_VALUE { return Err(err); }
        Ok(fs::File::from_raw_handle(handle))
    }
}

fn invalid() -> String {
    nativebar_common::t!("Invalid recovery record", "恢复记录无效").into()
}

impl Journal {
    fn encode(&self) -> Result<Vec<u8>, String> {
        if self.desktop.len() > MAX - 128 { return Err(invalid()); }
        let mut out = MAGIC.to_vec();
        out.push(match self.intent {
            Intent::Install => 1, Intent::Promote => 2, Intent::Update => 3, Intent::Remove => 4,
        });
        for id in self.original.into_iter().chain(self.payload) {
            out.push(id.is_some() as u8);
            if let Some(Identity(values)) = id {
                for n in values { out.extend(n.to_le_bytes()); }
            }
        }
        out.extend(&self.desktop);
        out.extend(nativebar_common::install::sha256_hex(&out).as_bytes());
        Ok(out)
    }

    fn decode(bytes: &[u8], committed: bool) -> Result<Self, String> {
        let (record, digest) = bytes.split_at_checked(bytes.len().checked_sub(64).ok_or_else(invalid)?).ok_or_else(invalid)?;
        if nativebar_common::install::sha256_hex(record).as_bytes() != digest { return Err(invalid()); }
        let mut data = record.strip_prefix(MAGIC).ok_or_else(invalid)?;
        let intent = match data.split_off_first() {
            Some(1) => Intent::Install,
            Some(2) => Intent::Promote,
            Some(3) => Intent::Update,
            Some(4) => Intent::Remove,
            _ => return Err(invalid()),
        };
        let mut ids = [None; 4];
        for slot in &mut ids {
            match data.split_off_first() {
                Some(0) => (),
                Some(1) => {
                    let mut values = [0; 3];
                    for n in &mut values {
                        let mut word = [0; 8];
                        data.read_exact(&mut word).map_err(|_| invalid())?;
                        *n = u64::from_le_bytes(word);
                    }
                    *slot = Some(Identity(values));
                }
                _ => return Err(invalid()),
            }
        }
        if ids[2].is_some() != ids[3].is_some() || (committed && ids[2].is_none()) { return Err(invalid()); }
        let original = [ids[0], ids[1]];
        if (intent == Intent::Remove) != ids[2].is_none() || !intent.accepts_pair(original) { return Err(invalid()); }
        Ok(Self { intent, original, payload: [ids[2], ids[3]], desktop: data.to_vec(), committed })
    }

    pub(crate) fn discard_unpublished(root: &Path) -> Result<(), String> {
        let temp = root.join(Operation::PREPARING);
        if identity(&temp)?.is_some() { fs::remove_file(&temp).map_err(|e| e.to_string())?; }
        Ok(())
    }

    pub(crate) fn publish(&self, root: &Path) -> Result<(), String> {
        if Self::load(root)?.is_some() { return Err(invalid()); }
        let data = self.encode()?;
        let temp = root.join(Operation::PREPARING);
        Self::discard_unpublished(root)?;
        let mut f = private_file(&temp).map_err(|e| format!("{}: {e}", temp.display()))?;
        f.write_all(&data).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
        drop(f);
        fs::rename(temp, root.join(PENDING)).map_err(|e| e.to_string())
    }

    pub(crate) fn load(root: &Path) -> Result<Option<Self>, String> {
        let pending = identity(&root.join(PENDING))?.is_some();
        let committed = identity(&root.join(DONE))?.is_some();
        if pending && committed { return Err(invalid()); }
        if !pending && !committed { return Ok(None); }
        let path = root.join(if committed { DONE } else { PENDING });
        let f = fs::File::open(path).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        f.take((MAX + 1) as u64).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() > MAX { return Err(invalid()); }
        Self::decode(&bytes, committed).map(Some)
    }

    pub(super) fn commit(&mut self, root: &Path) -> Result<(), String> {
        fs::rename(root.join(PENDING), root.join(DONE)).map_err(|e| e.to_string())?;
        self.committed = true;
        Ok(())
    }

    pub(crate) fn clear(&self, root: &Path) -> Result<(), String> {
        fs::remove_file(root.join(if self.committed { DONE } else { PENDING })).map_err(|e| e.to_string())
    }
}
