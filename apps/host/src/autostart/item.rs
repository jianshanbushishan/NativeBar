//! Reduce a Run value or startup shortcut to a direct local executable.
//! Never invoke a shell verb, resolve an advertised installer link, or fall
//! back to an elevation prompt if CreateProcess rejects the application.
use std::{
    io, os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf}, process::{Command, Stdio}, ptr::null_mut,
};
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ},
        UI::Shell::{
            IShellLinkDataList, IShellLinkW, ShellLink, SLDF_HAS_DARWINID, SLDF_RUNAS_USER, SLGP_RAWPATH,
        },
    },
};
use windows_sys::Win32::{
    Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, GetDriveTypeW},
    System::{Environment::ExpandEnvironmentStringsW, Threading::CREATE_NO_WINDOW},
};
use super::wide;

fn volume(path: &Path) -> Option<&str> {
    let s = path.to_str()?;
    let root = s.get(..3)?;
    if !root.as_bytes()[0].is_ascii_alphabetic() || !root.ends_with(r":\")
        || s[3..].contains([':', '"', '%', '\0', '\n', '\r']) { return None; }
    Some(root)
}

fn local(path: &Path) -> bool {
    const DRIVE_FIXED: u32 = 3;
    volume(path).is_some_and(|root| unsafe { GetDriveTypeW(wide(root).as_ptr()) == DRIVE_FIXED })
}

pub(super) fn fixed(path: &Path) -> Option<PathBuf> {
    if !local(path) { return None; }
    let resolved = path.canonicalize().ok()?;
    let path = resolved.to_str()?;
    let plain = PathBuf::from(path.strip_prefix(r"\\?\").unwrap_or(path));
    local(&plain).then_some(plain)
}

fn expand(line: &str) -> Option<String> {
    if line.contains('\0') { return None; }
    if !line.contains('%') { return Some(line.to_owned()); }
    let mut buffer = vec![0; 32_768];
    let len = unsafe { ExpandEnvironmentStringsW(wide(line).as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) };
    if len == 0 || len as usize > buffer.len() { return None; }
    String::from_utf16(&buffer[..len as usize - 1]).ok()
}

fn executable(path: &Path) -> bool {
    let Some(stem) = path.file_stem().and_then(|n| n.to_str()) else { return false };
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) { return false; }
    let name = stem.to_ascii_lowercase();
    // Only ordinary application launches. Skip NativeBar itself, script and
    // shell hosts, and known installer/repair entry points.
    !matches!(name.as_str(), "nativebar" | "nativebarhost" | "nativebar-admin" | "explorer" |
        "cmd" | "powershell" | "powershell_ise" | "pwsh" | "wscript" | "cscript" | "mshta" |
        "msiexec" | "rundll32" | "regsvr32" | "reg" | "runas" | "schtasks" | "wsl" |
        "bash" | "sh" | "python" | "pythonw" | "py" | "node" | "conhost" | "wt" |
        "install" | "installutil" | "msiexec32" | "regedit" | "msbuild")
        && !name.starts_with("nativebar") && !name.starts_with("unins")
        && !["setup", "installer", "repair"].into_iter().any(|s| name.contains(s))
}

fn app_arguments(args: &str) -> bool {
    if args.contains(['\0', '\r', '\n']) { return false; }
    args.split_ascii_whitespace().all(|word| {
        let word = word.trim_matches('"').to_ascii_lowercase();
        let flag = word.trim_start_matches(['-', '/']).split(['=', ':']).next().unwrap_or("");
        !matches!(flag, "install" | "uninstall" | "repair" | "reinstall" | "setup" | "runas" | "elevate")
            && ![".bat", ".cmd", ".vbs", ".ps1", ".msi", ".hta", ".wsf", ".js", ".jse", ".vbe"]
                .into_iter().any(|suffix| word.ends_with(suffix))
    })
}

#[derive(Debug)]
pub(super) struct Item {
    exe: PathBuf,
    args: String,
    cwd: PathBuf,
}

impl Item {
    fn new(exe: &str, args: &str, working_dir: &str) -> Option<Self> {
        let exe = PathBuf::from(exe.replace('/', r"\"));
        volume(&exe)?;
        if !executable(&exe) || !app_arguments(args) { return None; }
        let cwd = if working_dir.is_empty() { exe.parent()?.to_owned() } else {
            let dir = PathBuf::from(working_dir.replace('/', r"\"));
            volume(&dir)?;
            dir
        };
        Some(Self { exe, args: args.trim().to_owned(), cwd })
    }

    pub(super) fn command(line: &str, expandable: bool) -> Option<Self> {
        if line.contains(['\0', '\r', '\n']) { return None; }
        let expanded;
        let line = if expandable {
            expanded = expand(line)?;
            expanded.trim()
        } else { line.trim() };
        let (exe, args) = if let Some(rest) = line.strip_prefix('"') {
            rest.split_once('"')?
        } else {
            // Never probe progressively shorter path prefixes. Pass the full
            // application path to CreateProcess even for an unquoted Run value.
            let end = line.as_bytes().windows(4).enumerate().find_map(|(i, part)| {
                (part.eq_ignore_ascii_case(b".exe") &&
                    line.as_bytes().get(i + 4).is_none_or(u8::is_ascii_whitespace)).then_some(i + 4)
            })?;
            line.split_at(end)
        };
        if !args.is_empty() && !args.starts_with([' ', '\t']) { return None; }
        Self::new(exe, args, "")
    }

    pub(super) fn startup_file(path: PathBuf) -> Option<Self> {
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.file_attributes() &
            (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_REPARSE_POINT) != 0 { return None; }
        let name = path.to_str()?;
        if path.extension()?.eq_ignore_ascii_case("exe") { return Self::new(name, "", ""); }
        if !path.extension()?.eq_ignore_ascii_case("lnk") { return None; }
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            link.cast::<IPersistFile>().ok()?.Load(PCWSTR(wide(name).as_ptr()), STGM_READ).ok()?;
            let flags = link.cast::<IShellLinkDataList>().ok()?.GetFlags().ok()?;
            if !ordinary_link(flags) { return None; }
            let mut buf = vec![0u16; 32_768];
            link.GetPath(&mut buf, null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
            let exe = expand(&text(&buf)?)?;
            buf[0] = 0;
            link.GetArguments(&mut buf).ok()?;
            let args = text(&buf)?;
            buf[0] = 0;
            link.GetWorkingDirectory(&mut buf).ok()?;
            let cwd = expand(&text(&buf)?)?;
            Self::new(&exe, &args, &cwd)
        }
    }

    pub(super) fn identity(&self) -> (String, String) {
        (self.exe.to_string_lossy().to_lowercase(), self.args.clone())
    }

    // Check the final path as well. A directory junction or an 8.3 alias
    // should neither redirect to a network target nor cause a second launch.
    pub(super) fn checked(mut self) -> Option<Self> {
        let target = fixed(&self.exe)?;
        let meta = self.exe.symlink_metadata().ok()?;
        if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { return None; }
        self.exe = target;
        self.cwd = fixed(&self.cwd)?;
        (executable(&self.exe) && self.cwd.is_dir()).then_some(self)
    }

    pub(super) fn spawn(&self) -> io::Result<()> {
        let mut command = Command::new(&self.exe);
        if !self.args.is_empty() { command.raw_arg(&self.args); }
        command.current_dir(&self.cwd).creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop)
    }
}

fn ordinary_link(flags: u32) -> bool {
    flags & (SLDF_RUNAS_USER.0 | SLDF_HAS_DARWINID.0) as u32 == 0
}

fn text(buffer: &[u16]) -> Option<String> {
    let end = buffer.iter().position(|&n| n == 0)?;
    if end + 1 == buffer.len() { return None; } // ambiguous truncation
    String::from_utf16(&buffer[..end]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_command_across_run_and_shortcuts_preserves_argument_quoting() {
        let quoted = Item::command(r#" "C:\Program Files\播放器\Play.exe"   --open "a b" "#, false).unwrap();
        let bare = Item::command(r#"c:\program files\播放器\play.EXE --open "a b""#, false).unwrap();
        let link = Item::new(r"C:\Program Files\播放器\play.exe", r#"--open "a b""#, r"C:\Users\A").unwrap();
        assert_eq!(quoted.identity(), bare.identity());
        assert_eq!(quoted.identity(), link.identity());
        assert_eq!(quoted.args, r#"--open "a b""#);
        assert_eq!(link.cwd, Path::new(r"C:\Users\A"));
        assert_ne!(quoted.identity(), Item::new(r"C:\Program Files\播放器\Play.exe", "--tray", "").unwrap().identity());
    }

    #[test]
    fn never_replay_nativebar_shell_hosts_or_repairs() {
        for cmd in [
            r"C:\apps\NativeBar-Setup.exe", r"C:\apps\NativeBar.EXE", r"C:\apps\NativeBarHost.exe --shell",
            r"C:\apps\NativeBar-Admin.exe install", r"C:\apps\Setup64.exe", r"C:\apps\Repair.exe", r"C:\apps\install.exe",
            r"C:\Windows\explorer.exe", r"C:\apps\cmd.exe /c start", r"C:\apps\POWERSHELL.exe -File X",
            r"C:\apps\msiexec.exe /i foo", r"C:\apps\Data.exe --repair", r"C:\apps\Foo.exe /INSTALL",
            r"C:\apps\Foo.exe test.bat", r"C:\apps\Bar.exe /runas", r"C:\apps\foo.ps1",
            r#"C:\apps\foo.cmd C:\second.exe"#, r"\\server\share\foo.exe", r"..\foo.exe",
            r"app.exe", r#" "C:\app.exe"--x"#, r#""C:\app.exe"#, "C:\\foo.exe\0 --tail",
        ] { assert!(Item::command(cmd, false).is_none(), "{cmd}"); }
        assert!(ordinary_link(1));
        assert!(!ordinary_link(SLDF_RUNAS_USER.0 as u32));
        assert!(!ordinary_link(SLDF_HAS_DARWINID.0 as u32));
    }
}
