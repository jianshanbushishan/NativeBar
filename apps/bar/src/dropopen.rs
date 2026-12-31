//! What dropping files on an app's taskbar button does: the app opens them, like on Windows' own taskbar. Kept apart from
//! the Win32 code so it also compiles and tests on the host (`rustc --test plugins/topbar/src/dropopen.rs`).

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Start the program with the files as its arguments (an app that is already running takes them over itself).
    Open,
    /// The file manager's button: dropped folders open in a window of it, files have nothing to do there.
    Folders,
    /// A button whose app cannot be started from a path (Store app, frame host, unknown): the drop does nothing.
    Nothing,
}

/// A pinned Arke remains a file manager even when the shell sends Win+E
/// elsewhere. A custom manager is identified by its full resolved path.
pub(crate) fn manager(exe: &str, standalone: bool, selected: bool) -> bool {
    standalone && (selected || exe.rsplit(['\\', '/']).next().is_some_and(|s| s.eq_ignore_ascii_case("arke.exe")))
}

/// `exe` is the button's program (a pin's target or the exe of its window, "" when unknown).
pub(crate) fn plan(exe: &str, file_manager: bool) -> Plan {
    let exe = exe.trim().to_lowercase();
    let name = exe.rsplit(['\\', '/']).next().unwrap_or("");
    if file_manager || name == "rust-explorer.exe" || name == "explorer.exe" {
        return Plan::Folders;
    }
    // a Store app's exe lives in the protected package folder and starts by its app id, not by a path; the frame host stands
    // for every UWP window
    if !name.ends_with(".exe") || name == "applicationframehost.exe" || exe.contains(r"\windowsapps\") {
        return Plan::Nothing;
    }
    Plan::Open
}

/// Whether a drop point lies inside a client area of `w` x `h` real pixels. The shell's own answer (`DragQueryPoint`) is wrong
/// for a per-monitor window on a scaled monitor, so the bar checks the point against the client size it really has.
pub(crate) fn inside(w: i32, h: i32, x: i32, y: i32) -> bool {
    (0..w).contains(&x) && (0..h).contains(&y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_on_a_scaled_bar_is_inside_by_its_real_size() {
        // the second bar at 175 %: 1080 x 84 real pixels, an app button at x = 830
        assert!(inside(1080, 84, 830, 42));
        assert!(inside(1080, 84, 0, 0));
        assert!(inside(1080, 84, 1079, 83));
    }

    #[test]
    fn a_drop_off_the_bar_is_outside() {
        assert!(!inside(1080, 84, 1080, 42));
        assert!(!inside(1080, 84, 830, 84));
        assert!(!inside(1080, 84, -1, 10));
        assert!(!inside(1080, 84, 10, -1));
        assert!(!inside(0, 0, 0, 0));
    }

    #[test]
    fn an_ordinary_program_opens_what_is_dropped_on_it() {
        assert_eq!(plan(r"c:\program files\microsoft vs code\code.exe", false), Plan::Open);
        assert_eq!(plan(r"c:\windows\system32\notepad.exe", false), Plan::Open);
    }

    #[test]
    fn the_file_manager_only_takes_folders() {
        assert_eq!(plan(r"c:\program files\rust-explorer\rust-explorer.exe", false), Plan::Folders);
        assert_eq!(plan(r"c:\windows\explorer.exe", false), Plan::Folders);
        assert_eq!(plan("", true), Plan::Folders);
        let arke = r"C:\Arke\ARKE.EXE";
        assert_eq!(plan(arke, manager(arke, false, false)), Plan::Open);
        assert_eq!(plan(arke, manager(arke, true, false)), Plan::Folders);
        assert_eq!(plan("files.exe", manager("files.exe", true, true)), Plan::Folders);
        assert_eq!(plan("files.exe", manager("files.exe", false, true)), Plan::Open);
        assert!(!manager("notarke.exe", true, false));
    }

    #[test]
    fn apps_without_a_startable_path_do_nothing() {
        assert_eq!(plan("", false), Plan::Nothing);
        assert_eq!(plan(r"c:\windows\system32\applicationframehost.exe", false), Plan::Nothing);
        assert_eq!(plan(r"c:\program files\windowsapps\microsoft.windowsnotepad_11\notepad.exe", false), Plan::Nothing);
        assert_eq!(plan(r"c:\users\me\shortcut.lnk", false), Plan::Nothing);
    }
}
