<p align="center"><img src="assets/logo.svg" alt="WinRust" width="120"></p>

<h1 align="center">WinRust Bar 1.0</h1>

<p align="center"><b>A lightweight, native Win32 taskbar replacement for Windows 10 &amp; 11, written in Rust.</b></p>

<p align="center"><b>English</b> · <a href="README.zh.md">简体中文</a></p>

<p align="center"><img src="docs/screenshots/taskbar.webp" alt="WinRust Taskbar" width="100%"></p>

## What's included

This repository builds a focused, ultra-lightweight taskbar suite consisting of 5 Rust crates (~7 MB native Win32 — zero Electron, zero .NET, zero WebView2):

- **`topbar`** (`plugins/topbar`): native Win32 taskbar replacement.
  - **Flexible placement**: bottom, top, left, or right screen edge; full-width bar or floating dock; smart auto-hide (hide only when overlapped by a window); per-monitor taskbars.
  - **4 core styles + 3-Mode AutoDark**: `Normal`, `Dock`, `Win11Light`, `Win11Dark` with `Fixed`, `FollowSystem` (echo-guarded), and `Schedule` (custom times or offline solar calculation), plus Day/Night pair selection.
  - **Built-in flyouts**: Start menu (pinned apps, groups, instant search, all apps, power menu with inline confirm), Quick Settings (Wi-Fi, Bluetooth, Volume & mixer, Brightness, Media SMTC, split 3-mode AutoDark tile), Calendar & Notifications with Do Not Disturb.
  - **Window management & tray**: DWM live window previews (with media/thumbbar controls), Jump Lists, OLE drag-and-drop onto taskbar buttons, per-monitor Alt+Tab switcher, dynamic 3-state system tray routing (`Bar` / `Overflow` / `Hidden`), Win+X menu.
  - **Built-in system monitor widgets**: lightweight CPU, RAM, GPU, and Network readouts directly on the bar.
  - **WinRust Studio**: 9-tab (3-group) visual settings workbench built on `winrust-ui` with collapsible Live Preview (4-edge aware), inline sub-tabs & 2-column compact switch tiles, Workspace Presets, `.wrprofile` snapshots & `WINRUST-PROFILE-1` share codes, undo stack (`Ctrl+Z`), standalone System Tray & Keyboard Shortcut pages (with live conflict Replace/Swap), Pomodoro/To-Do/Lunar integration, and plain-language crash recovery status.
- **`winrust-ui`** (`crates/winrust-ui`): shared native Direct2D/DirectWrite design system with 3-tier WCAG AA/AAA tokens, layout primitives, analytic springs, focus tree, reusable widgets, and headless DIB/PNG/contrast audit helpers.
- **`reshell`** (`ReShell`): minimal crash-recovery watchdog exposing the `Local\winrust-reshell-heartbeat` mutex that keeps `topbar` alive and restores the stock Windows taskbar if needed.
- **`winrust-common`** (`common`): shared Win32 helpers, i18n (15 languages), styles, 3-mode `autodark`, `.wrprofile` snapshots & tray rules (`profile`), `ipc`, shortcuts, audio, Bluetooth, and DirectWrite text rendering.
- **`plugin-launcher`** (`src`): single-file offline Installer & 15-Min Sandbox Trial Hub (GUI built on `winrust-ui` + CLI) embedding `topbar.exe` and `reshell.exe`, with a collapsible System Touch Audit.

## Styles

| Normal | Dock | Win11 Light | Win11 Dark |
|---|---|---|---|
| ![Normal](docs/screenshots/styles/normal.webp) | ![Dock](docs/screenshots/styles/dock.webp) | ![Win11 Light](docs/screenshots/styles/win11-light.webp) | ![Win11 Dark](docs/screenshots/styles/win11-dark.webp) |

## Build from source

Requires Rust 1.95+ (edition 2024) on Windows x64/ARM64.

```powershell
# Build topbar.exe + reshell.exe into payload\ and embed them into target\release\plugin-launcher.exe
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1

# Run clippy (-D warnings) and all unit/integration tests
powershell -ExecutionPolicy Bypass -File scripts\check.ps1

# Verify ADR-0002 deep-module thresholds (800 soft warn / 1200 hard limit) and crate layering
python -X utf8 scripts/check-adr-lines.py
```

## Try / Install / Uninstall

Run `target\release\plugin-launcher.exe` (requires Administrator privileges):

```powershell
# 15-minute zero-registry sandbox trial (leaves registry, Program Files, and Task Scheduler untouched)
plugin-launcher try
plugin-launcher try 20
plugin-launcher try --resume
plugin-launcher try --stop

# Permanent install, preview, and uninstall
plugin-launcher install topbar --yes
plugin-launcher update topbar
plugin-launcher install topbar --dry-run --json
plugin-launcher uninstall topbar
plugin-launcher recover
```

When a trial expires, Setup keeps its profile. Use `try --resume` to open Studio with the same settings for another 15 minutes. An active trial keeps its original deadline. After an interrupted save, `try --stop` retains the profile. Review the saved settings and confirm them in Setup before installing, or explicitly discard the trial.

If Setup reports an interruption, sign in as the same desktop user and choose recovery in Setup or run `plugin-launcher recover`. Recovery rolls back an unverified replacement, finishes cleanup after verification, or completes an interrupted uninstall. It never repeats optional settings deletion. Leave the temporary `WinRust-topbar.staging` directory, `WinRust-*.previous` backups and `WinRust-topbar` records (`.preparing`, `.recovery`, `.committed`) in Program Files until recovery finishes.

> [!WARNING]
> `topbar` hides the native Windows taskbar while running. Stopping the sandbox trial or uninstalling restores the stock Windows taskbar automatically.

## Studio settings and trials

- Built-in workspace presets preserve privacy mode, tray rules, custom colors and shortcuts. A full profile import can replace these preferences. During a Studio session, Ctrl+Z restores up to 12 successful configuration edits.
- The clock follows Windows by default. Toggling seconds changes only Topbar. Studio reads legacy Block F1 and drag preview registry values until you save a local override.
- Trial settings, tasks and focus counts use a separate profile. Windows taskbar pins are read-only during trials. Pins with no shortcut file may be absent. After sleep, overdue tasks keep their original reminder time and the focus timer accounts for elapsed time.

## Topbar permissions

Topbar starts with standard user privileges by default, including after upgrading from a version that always requested administrator privileges. Setup still needs administrator approval.

If clicks on an elevated app's tray icon do not work, open **WinRust Studio → System & Safety → Safety & Reset → Run as administrator**. Windows may ask for approval. The setting applies at the next sign-in and persists across updates. Leave it off for better compatibility with screen capture and drag-and-drop from standard apps.

This switch requires the installed Topbar logon task. It is unavailable during trials or when only the Run registry entry is in use. Profiles and factory resets leave this setting unchanged.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
