//! One bounded, read-only snapshot for Studio. The shell supervisor owns the
//! pagefile-backed mapping until handoff. No report files, registry history or
//! resident worker. Nothing read from this channel is used to start programs.
use crate::Lang;
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{copy_nonoverlapping, null},
    sync::{Once, atomic::{AtomicU32, Ordering}},
};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, INVALID_HANDLE_VALUE},
    System::Memory::*,
};

const NAME: *const u16 = windows_sys::w!("Local\\NativeBar.Shell.Startup.v1");
const ROWS: usize = 64;
const NAME_BYTES: usize = 96;
const CAPACITY: usize = 8192;
const HEADER: usize = size_of::<AtomicU32>();
const _: () = assert!(HEADER + 5 + ROWS * (NAME_BYTES + 3) <= CAPACITY);

// Keep wire values, their validation and translated labels in the same table.
macro_rules! field {
    ($name:ident { $($variant:ident => ($en:literal, $zh:literal)),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u8)]
        pub enum $name { $($variant),+ }

        impl $name {
            fn decode(byte: u8) -> Option<Self> {
                [$(Self::$variant),+].get(byte as usize).copied()
            }

            pub fn label(self, lang: Lang) -> &'static str {
                match self { $(Self::$variant => crate::t!(@lang lang, $en, $zh)),+ }
            }
        }
    };
}

field!(State {
    Running => ("Checking startup apps", "正在处理登录自启"),
    Complete => ("Startup check complete", "已完成自启检查"),
    Shift => ("Skipped while Shift was held", "按住 Shift，已跳过"),
    SafeMode => ("Skipped in Safe Mode", "安全模式，已跳过"),
    Policy => ("Skipped due to policy or unreadable policy", "策略限制或无法读取策略，已跳过"),
    Stopped => ("Shell changed or stopped", "Shell 已切换或停止"),
    Unavailable => ("Startup check unavailable", "无法检查登录自启"),
});

field!(Source {
    MachineRun => ("Machine Run", "计算机 Run"),
    MachineRun32 => ("Machine Run (32-bit)", "计算机 Run（32 位）"),
    UserRun => ("User Run", "用户 Run"),
    CommonFolder => ("Common Startup", "公共启动文件夹"),
    UserFolder => ("User Startup", "个人启动文件夹"),
});

field!(Outcome {
    Started => ("Launch requested", "已请求启动"),
    Failed => ("Launch failed", "启动失败"),
    Duplicate => ("Duplicate", "重复项"),
    Disabled => ("Disabled", "已禁用"),
    Unsupported => ("Unsupported item", "不支持的启动项"),
    Unavailable => ("Could not verify", "无法验证"),
    Policy => ("Policy restriction or read error", "策略限制或读取失败"),
    AlreadyProcessed => ("Already processed", "本次登录已处理"),
    Stopped => ("Shell changed or stopped", "Shell 已切换或停止"),
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub source: Source,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub state: State,
    pub entries: Vec<Entry>,
    pub omitted: u32,
}

// Only a Run value *name* or a startup file's leaf name is passed in.
// Suppress names resembling paths or command lines. Never use Run value data,
// a resolved executable path, link arguments or formatted system errors.
fn display_name(name: &str) -> &str {
    let name = name.trim();
    if name.is_empty() || name.contains(['\\', '/', '"', ':', '=', '%']) || name.contains(" -")
        || name.chars().any(|c| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return "—";
    }
    name[..name.floor_char_boundary(NAME_BYTES)].trim_end()
}

impl Report {
    pub fn new(state: State) -> Self {
        Self { state, entries: Vec::new(), omitted: 0 }
    }

    pub fn record(&mut self, source: Source, name: &str, outcome: Outcome) {
        if self.entries.len() >= ROWS {
            self.omitted = self.omitted.saturating_add(1);
        } else {
            self.entries.push(Entry { name: display_name(name).into(), source, outcome });
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(5 + self.entries.len().min(ROWS) * (3 + NAME_BYTES));
        bytes.push(self.state as u8);
        bytes.extend(self.omitted.to_le_bytes());
        for row in self.entries.iter().take(ROWS) {
            let name = display_name(&row.name);
            bytes.extend([row.source as u8, row.outcome as u8, name.len() as u8]);
            bytes.extend(name.as_bytes());
        }
        bytes
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let mut report = Self::new(State::decode(*bytes.first()?)?);
        report.omitted = u32::from_le_bytes(bytes.get(1..5)?.try_into().ok()?);
        let mut rest = &bytes[5..];
        while !rest.is_empty() {
            let (&[source, outcome, len], tail) = rest.split_first_chunk::<3>()?;
            if report.entries.len() >= ROWS || len as usize > NAME_BYTES { return None; }
            let (name, next) = tail.split_at_checked(len as usize)?;
            report.record(Source::decode(source)?, std::str::from_utf8(name).ok()?, Outcome::decode(outcome)?);
            rest = next;
        }
        Some(report)
    }
}

struct View(MEMORY_MAPPED_VIEW_ADDRESS);

impl View {
    fn map(handle: &OwnedHandle, access: FILE_MAP) -> Option<Self> {
        let view = unsafe { MapViewOfFile(handle.as_raw_handle(), access, 0, 0, CAPACITY) };
        if view.Value.is_null() { None } else { Some(Self(view)) }
    }

    fn length(&self) -> &AtomicU32 {
        // The page-aligned mapping starts with a zero-filled publication word.
        unsafe { &*self.0.Value.cast() }
    }

    fn data(&self) -> *mut u8 {
        unsafe { self.0.Value.cast::<u8>().add(HEADER) }
    }
}

impl Drop for View {
    fn drop(&mut self) { unsafe { UnmapViewOfFile(self.0); } }
}

/// Held by the supervisor. A report failure never changes logon decisions.
pub struct Publisher {
    handle: OwnedHandle,
    once: Once,
}

impl Publisher {
    pub fn create() -> Option<Self> {
        if !crate::launch::standard_user() || !crate::shell_mode::active() { return None; }
        Self::open(NAME)
    }

    fn open(name: *const u16) -> Option<Self> {
        let raw = unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, null(), PAGE_READWRITE, 0, CAPACITY as u32, name) };
        if raw.is_null() { return None; }
        let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        if exists { return None; }
        Some(Self { handle, once: Once::new() })
    }

    pub fn publish(&self, report: &Report) {
        self.once.call_once(|| {
            let Some(view) = View::map(&self.handle, FILE_MAP_WRITE) else { return };
            let bytes = report.encode();
            // Zero length means Running. A single release publishes the
            // immutable bytes after the worker has finished all source scans.
            unsafe { copy_nonoverlapping(bytes.as_ptr(), view.data(), bytes.len()); }
            view.length().store(bytes.len() as u32, Ordering::Release);
        });
    }
}

/// Snapshot on Studio open or refresh. None also covers supervisor reattachment,
/// which must never repeat the original logon pass to recreate its history.
pub fn read() -> Option<Report> {
    if !crate::launch::standard_user() || !crate::shell_mode::active() { return None; }
    snapshot(NAME)
}

/// Hold the existing read-only report across a supervisor replacement.
/// The new Host must not replay startup to recreate this mapping.
pub fn retain_for_update() -> Option<OwnedHandle> {
    if !crate::launch::standard_user() || !crate::shell_mode::active() { return None; }
    let raw = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, NAME) };
    (!raw.is_null()).then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn snapshot(name: *const u16) -> Option<Report> {
    let raw = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name) };
    if raw.is_null() { return None; }
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    let view = View::map(&handle, FILE_MAP_READ)?;
    let len = view.length().load(Ordering::Acquire) as usize;
    if len == 0 { return Some(Report::new(State::Running)); }
    if len > CAPACITY - HEADER { return None; }
    let mut bytes = vec![0; len];
    unsafe { copy_nonoverlapping(view.data(), bytes.as_mut_ptr(), len); }
    Report::decode(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_is_one_shot_and_disappears_with_its_owner() {
        let key: Vec<_> = format!("Local\\NativeBar.Test.Report.{}\0", std::process::id()).encode_utf16().collect();
        let publisher = Publisher::open(key.as_ptr()).unwrap();
        assert_eq!(snapshot(key.as_ptr()), Some(Report::new(State::Running)));
        assert!(Publisher::open(key.as_ptr()).is_none());
        let complete = Report::new(State::Shift);
        publisher.publish(&complete);
        publisher.publish(&Report::new(State::Complete));
        assert_eq!(snapshot(key.as_ptr()), Some(complete));
        drop(publisher);
        assert!(snapshot(key.as_ptr()).is_none());
    }

    #[test]
    fn bounded_report_roundtrips_unicode_without_private_paths_or_arguments() {
        let mut report = Report::new(State::Complete);
        for name in [r"C:\Private\player.exe", "player --secret", "secret=123", "bad\nsecret"] {
            report.record(Source::UserRun, name, Outcome::Unsupported);
        }
        for _ in 0..ROWS {
            report.record(Source::CommonFolder, &format!("A{}", "音乐".repeat(40)), Outcome::Started);
        }
        assert_eq!(report.entries.len(), ROWS);
        assert_eq!(report.omitted, 4);
        let bytes = report.encode();
        assert!(bytes.len() <= CAPACITY - HEADER);
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("secret") && !text.contains("Private"));
        assert!(text.contains("音乐"));
        assert_eq!(Report::decode(&bytes), Some(report));
    }

    #[test]
    fn reject_bad_tags_incomplete_rows_and_invalid_utf8() {
        for bad in [&[255, 0, 0, 0, 0][..], &[1, 0, 0, 0, 0, 255, 0, 0], &[1, 0, 0, 0, 0, 0, 255, 0],
                    &[1, 0, 0, 0, 0, 0], &[1, 0, 0, 0, 0, 0, 0, 1], &[1, 0, 0, 0, 0, 0, 0, 1, 255]] {
            assert!(Report::decode(bad).is_none());
        }
    }
}
