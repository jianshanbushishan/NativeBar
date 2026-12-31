//! Tool and action catalog, default bindings, table parsing/formatting, and conflict checks.
use super::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut, sc};
use crate::t;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    NativeBar,
}

pub(crate) fn program_file(rel: &str) -> PathBuf {
    PathBuf::from(crate::launch::program_files_dir()).join(rel)
}

pub(crate) fn pf(rel: &str) -> bool {
    program_file(rel).is_file()
}

fn user_bin(exe: &str) -> bool {
    std::env::var_os("LOCALAPPDATA").is_some_and(|p| PathBuf::from(p).join(r"Programs\NativeBar").join(exe).is_file())
}

impl Tool {
    fn is_installed(self) -> bool {
        match self {
            Tool::NativeBar => pf(r"NativeBar\NativeBar.exe") || user_bin("NativeBar.exe") || !crate::proc::pids("NativeBar.exe").is_empty(),
        }
    }
}

macro_rules! actions {
    ($( $v:ident, $id:literal, $tool:ident, $global:literal, ($m:expr, $k:expr), ($en:literal, $zh:literal); )*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(usize)]
        pub enum Action { $($v),* }
        pub const ALL: [Action; [$(Action::$v),*].len()] = [$(Action::$v),*];
        impl Action {
            pub fn id(self) -> &'static str { match self { $(Action::$v => $id),* } }
            pub fn tool(self) -> Tool { match self { $(Action::$v => Tool::$tool),* } }
            /// A system-wide hotkey (else it works in the program's window only).
            pub fn global(self) -> bool { match self { $(Action::$v => $global),* } }
            pub fn default(self) -> Shortcut { match self { $(Action::$v => sc($m, $k)),* } }
            pub fn label(self) -> &'static str { match self { $(Action::$v => t!($en, $zh)),* } }
        }
    };
}

use {MOD_ALT as A, MOD_CONTROL as C, MOD_SHIFT as S, MOD_WIN as W};

actions! {
    BarRun, "nativebar.run", NativeBar, true, (W, 0x52), ("Open Run", "打开运行框");
    ShellOpenFiles, "shell.open_files", NativeBar, true, (W, 0x45), ("Open the file manager", "打开文件管理器");
    ShellShowDesktop, "shell.show_desktop", NativeBar, true, (W, 0x44), ("Show the desktop", "显示桌面");
    ShellOpenSettings, "shell.open_settings", NativeBar, true, (W, 0x49), ("Open settings", "打开设置");
    ShellOpenTerminal, "shell.open_terminal", NativeBar, true, (W, 0x54), ("Open terminal", "打开终端");
    BarPowerMenu, "nativebar.power_menu", NativeBar, true, (W, 0x58), ("Power-user menu", "高级用户菜单");
    BarToggle, "nativebar.toggle", NativeBar, true, (0, 0), ("Show or hide the taskbar", "显示或隐藏任务栏");
    BarHdr, "nativebar.hdr", NativeBar, true, (W | A, 0x42), ("Turn HDR on or off", "打开或关闭 HDR");
    BarNotes, "nativebar.notes", NativeBar, true, (W | A, 0x4E), ("Taskbar Sticky Notes", "任务栏便笺");
    Desktop1, "shell.desktop_1", NativeBar, true, (W | C, 0x31), ("Switch to desktop 1", "切换到桌面 1");
    Desktop2, "shell.desktop_2", NativeBar, true, (W | C, 0x32), ("Switch to desktop 2", "切换到桌面 2");
    Desktop3, "shell.desktop_3", NativeBar, true, (W | C, 0x33), ("Switch to desktop 3", "切换到桌面 3");
    DesktopPrev, "shell.desktop_prev", NativeBar, true, (W, 0xC0), ("Previous desktop", "上一个桌面");
    DesktopNew, "shell.desktop_new", NativeBar, true, (W | C, 0x44), ("New desktop", "新建桌面");
    DesktopClose, "shell.desktop_close", NativeBar, true, (W | C, 0x73), ("Close current desktop", "关闭当前桌面");
    DesktopLeft, "shell.desktop_left", NativeBar, true, (W | C, 0x25), ("Switch to desktop on the left", "切换到左侧桌面");
    DesktopRight, "shell.desktop_right", NativeBar, true, (W | C, 0x27), ("Switch to desktop on the right", "切换到右侧桌面");
    ShellSearch, "shell.search", NativeBar, true, (W, 0x53), ("Search apps in Start", "在开始菜单搜索应用");
    ShellAbout, "shell.about", NativeBar, true, (W, 0x13), ("About this PC", "系统信息");
    ShellAccessibility, "shell.accessibility", NativeBar, true, (W, 0x55), ("Accessibility display settings", "辅助功能显示设置");
    ShellQuick, "shell.quick", NativeBar, true, (W, 0x41), ("Quick settings", "快捷设置");
    ShellNotifications, "shell.notifications", NativeBar, true, (W, 0x4E), ("Calendar and notifications", "日历和通知");
    ShellProject, "shell.project", NativeBar, true, (W, 0x50), ("Projection mode", "投影模式");
    ShellSnapLeft, "shell.snap_left", NativeBar, true, (W, 0x25), ("Snap window to the left", "窗口贴靠左半屏");
    ShellSnapRight, "shell.snap_right", NativeBar, true, (W, 0x27), ("Snap window to the right", "窗口贴靠右半屏");
    ShellMaximize, "shell.maximize", NativeBar, true, (W, 0x26), ("Maximize window", "最大化窗口");
    ShellRestore, "shell.restore", NativeBar, true, (W, 0x28), ("Restore or minimize window", "还原或最小化窗口");
    ShellMonitorLeft, "shell.monitor_left", NativeBar, true, (W | S, 0x25), ("Move to previous display", "移至上一显示器");
    ShellMonitorRight, "shell.monitor_right", NativeBar, true, (W | S, 0x27), ("Move to next display", "移至下一显示器");
    ShellMinimizeAll, "shell.minimize_all", NativeBar, true, (W, 0x4D), ("Minimize all windows", "最小化所有窗口");
    ShellMinimizeOthers, "shell.minimize_others", NativeBar, true, (W, 0x24), ("Minimize or restore other windows", "最小化或还原其他窗口");
    ShellLayouts, "shell.layouts", NativeBar, true, (W, 0x5A), ("Choose a snap layout", "选择贴靠布局");
}

pub type Table = [Shortcut; ALL.len()];

pub fn defaults() -> Table {
    ALL.map(Action::default)
}

/// The defaults with the lines of `text` laid over them. Junk lines and impossible combinations are skipped.
pub fn parse_table(text: &str) -> Table {
    let mut t = defaults();
    for l in text.lines() {
        let l = l.trim().trim_start_matches('\u{FEFF}');
        if l.starts_with('#') {
            continue;
        }
        let Some((id, v)) = l.split_once('=') else { continue };
        if let Some(a) = ALL.into_iter().find(|a| a.id() == id.trim()) {
            if let Some(s) = Shortcut::parse(v, a.global()) {
                t[a as usize] = s;
            }
        }
    }
    t
}

/// Only what differs from the defaults.
pub fn format_table(t: &Table) -> String {
    ALL.into_iter().filter(|a| t[*a as usize] != a.default()).map(|a| format!("{} = {}\n", a.id(), t[a as usize].format())).collect()
}

/// The shortcut that `sc` for `act` would collide with: another one on the same key that can fire at the same time.
pub fn conflict_for(act: Action, s: Shortcut, t: &Table, only_installed: bool) -> Option<Action> {
    if s.is_none() {
        return None;
    }
    ALL.into_iter().find(|&o| o != act && t[o as usize] == s && (act.global() || o.global() || act.tool() == o.tool()) && (!only_installed || o.tool().is_installed()))
}
