<p align="center"><img src="assets/logo.svg" alt="WinRust" width="120"></p>

<h1 align="center">WinRust Taskbar</h1>

<p align="center"><b>A lightweight, native Win32 taskbar replacement for Windows 10 &amp; 11, written in Rust.</b></p>

<p align="center"><b>English</b> · <a href="README.zh.md">简体中文</a></p>

<p align="center"><img src="docs/screenshots/taskbar.webp" alt="WinRust Taskbar" width="100%"></p>

## What's included

This repository builds a focused, ultra-lightweight taskbar package consisting of 4 Rust crates:

- **`topbar`** (`plugins/topbar`): native Win32 taskbar replacement — zero Electron, zero .NET, zero WebView2.
  - **Flexible placement**: bottom, top, left, or right screen edge; full-width bar or floating dock; smart auto-hide (hide only when overlapped by a window); per-monitor taskbars.
  - **4 core styles**: `Normal`, `Dock`, `Win11Light`, `Win11Dark` (follows system light/dark or user choice).
  - **Built-in flyouts**: Start menu (pinned apps, groups, instant search, all apps, power menu), Quick Settings (Wi-Fi, Bluetooth, Volume & mixer, Brightness, Media SMTC), Calendar & Notifications with Do Not Disturb.
  - **Window management & tray**: DWM live window previews (with media/thumbbar controls), Jump Lists, OLE drag-and-drop onto taskbar buttons, per-monitor Alt+Tab switcher, system tray + overflow, Win+X menu.
  - **Built-in system monitor widgets**: lightweight CPU, RAM, GPU, and Network readouts directly on the bar.
  - **Built-in Bar Settings**: right-click the bar → *Bar settings* to configure layout, icons, widgets, behavior, and menus without external tools.
- **`reshell`** (`ReShell`): minimal crash-recovery watchdog that keeps `topbar` alive and restores the stock Windows taskbar if needed.
- **`winrust-common`** (`common`): shared Win32 helpers, i18n, styles, shortcuts, audio, Bluetooth, and DirectWrite text rendering.
- **`plugin-launcher`** (`src`): single-file offline installer/uninstaller (GUI + CLI) embedding `topbar.exe` and `reshell.exe`.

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

# Verify ADR-0001 300-line module limit
python -X utf8 scripts/check-adr-lines.py
```

## Install / Uninstall

Run `target\release\plugin-launcher.exe` (requires Administrator privileges):

```powershell
plugin-launcher install topbar
plugin-launcher uninstall topbar
plugin-launcher install topbar --dry-run --json
```

> [!WARNING]
> `topbar` hides the native Windows taskbar while running. Uninstalling restores the stock Windows taskbar automatically.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
