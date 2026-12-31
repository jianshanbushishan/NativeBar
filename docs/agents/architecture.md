# Architecture

NativeBar is an offline installer (`NativeBar-Admin.exe`, shipped as `NativeBar.exe`) bundling a lightweight native Win32 taskbar (`NativeBar.exe`) and its crash-recovery watchdog (`NativeBarHost.exe`).

## Workspace layout (4 crates)

| Crate | Path | Role |
|---|---|---|
| `NativeBar-Admin` | `src/` | Offline installer/uninstaller GUI (`src/ui/`) and CLI (`src/cli.rs`), `PLUGINS` table (`src/main.rs`), install/uninstall logic (`src/install/`), exe swap helper (`src/update/`). Needs admin. |
| `nativebar-common` | `common/` | Shared translations (`t!`/`tf!`), 4 core styles (`Normal`, `Dock`, `Win11Light`, `Win11Dark`), registry, processes, shortcuts, audio, Bluetooth, DirectWrite. |
| `NativeBar` | `apps/bar/` | Lightweight Win32 taskbar replacement (4 edges, floating dock, smart auto-hide, multi-monitor bars, Start menu, Quick Settings, Calendar/Notifications, Tray, Previews, Jump Lists, built-in CPU/RAM/GPU/Net widgets, built-in Bar Settings). |
| `NativeBarHost` | `apps/host/` | Minimal crash-recovery watchdog that restarts `NativeBar.exe` if it exits unexpectedly and restores the Windows taskbar if needed. |

## How the pieces connect

1. `payload.txt` lists the embedded exes (`NativeBar.exe`, `NativeBarHost.exe`). `scripts\build-plugins.ps1` copies release binaries into `payload\`, and `build.rs` embeds them into `NativeBar-Admin.exe`.
2. `install_plugin` (`src/install/mod.rs`) unpacks the payload into an admin-only temporary folder under Program Files, runs `src/install/bar.rs`, and removes the temporary folder. Only a cargo `target\release` build reads `payload\` from the repository (two levels up).
3. Settings and language/style preferences are stored under `%ProgramData%\NativeBar` and `%APPDATA%\NativeBar`. Language and style changes are broadcast via a registered window message so running processes repaint live.
4. Replacing a running exe renames the live binary to `<name>.exe.old`, copies the new binary into place, and sweeps `.old` files on the next run (`src/update/swap.rs`).

## Where to start for common tasks

- Change what install/uninstall touches in Windows: `src/install/bar.rs`.
- Change taskbar behavior, flyouts, widgets, or Bar Settings: `apps/bar/src/`.
- Add user-visible text: `t!`/`tf!` (see `common/AGENTS.md`).
- Add a configurable shortcut: `docs/agents/shortcuts.md`.
- Module size and layout rules: `docs/adr/0001-module-size-and-structure.md`.
