# NativeBar: Instructions for Coding Agents

**NativeBar 1.0** (`NativeBar-Admin` v0.11.2, Rust 1.95+, edition 2024, Windows x64/ARM64 MSVC `+crt-static`) is a lightweight, native Win32 taskbar replacement suite (~7 MB resident — zero Electron, zero .NET, zero WebView2). User docs live in `README.md` and `README.zh.md`.

## Read First, by Task

Nested `AGENTS.md` files are scoped to their directories; open them directly if your harness does not auto-load them.

| If you work on | Read |
|---|---|
| Module sizing, 5-crate layering, or `crates/nativebar-ui/` | `docs/adr/0002-deep-modules-and-ui-architecture.md` |
| Registry, services, scheduled tasks, UAC, MSIX, or elevated code | `docs/agents/gotchas.md` |
| Installer, transactional updates, recovery, or sandbox trial (`src/install/`) | `src/install/AGENTS.md` |
| Shared domain layer (`common/`: i18n, styles, `autodark`, `profile`, `ipc`, `dwrite`, `shortcuts`) | `common/AGENTS.md` |
| Taskbar runtime, flyouts, or NativeBar Studio (`apps/bar/`) | `apps/bar/AGENTS.md` |
| Configurable keyboard shortcuts | `docs/agents/shortcuts.md` |
| Global atom exhaustion & tray shared-transfer release | `docs/nativebar-atom-reserve.md` |
| Architecture / build / UI redesign & M1–M6 review context | `docs/agents/architecture.md`, `docs/agents/build-and-test.md`, `docs/design/` |

> **Source of truth note:** `Cargo.toml`, `docs/adr/0002-deep-modules-and-ui-architecture.md`, and `scripts/check-adr-lines.py` supersede older references in `docs/agents/*` or nested `AGENTS.md` (such as ADR-0001's 300-line cap, 4-crate counts, removed `widgets/`/`switcher`/`barmenu`/`dim` modules, or pre-trim multi-plugin names).

## Build, Check, and Test

Run these before finishing any code change (matches `.github/workflows/build.yml`):

```powershell
# 1. ADR-0002 deep-module thresholds (800 soft warn / 1,200 hard limit) & crate layering
python -X utf8 scripts/check-adr-lines.py

# 2. Clippy (-D warnings) + isolated tests across all 5 workspace crates
powershell -ExecutionPolicy Bypass -File scripts\check.ps1

# Single-package fast check (nativebar-common | nativebar-ui | nativebar | nativebar-host | nativebar-setup)
powershell -ExecutionPolicy Bypass -File scripts\check.ps1 -p nativebar

# Full release build: builds NativeBar.exe + NativeBarHost.exe into payload\, then target\release\NativeBar-Admin.exe
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
```

Key build/test rules:
- **Do not run `cargo fmt`**: the repo is hand-formatted (`rustfmt.toml` sets `disable_all_formatting = true`). Match the style of neighbouring lines. Accepted clippy allows live in root `Cargo.toml` under `[workspace.lints.clippy]`.
- **Prefer `scripts\check.ps1` over raw `cargo test`**:
  - Root `NativeBar-Admin` has `test = false` on its binary (its manifest demands admin), so plain `cargo test` only runs root `[[test]]` targets.
  - `check.ps1` runs `--locked --workspace`, builds `payload\` first if empty (required by `build.rs`), and redirects `APPDATA`/`LOCALAPPDATA` to a fresh scratch directory under `target\` so tests never touch live user preferences.
- **Packaging constraints**: close any running `NativeBar-Admin.exe` before rebuilding, and unset `CARGO_TARGET_DIR`, `CARGO_BUILD_TARGET_DIR`, and `CARGO_BUILD_TARGET` (`scripts\build-plugins.ps1` rejects redirected target paths).
- **Opt-in local probes** (run only when working on memory, residency, or tray atoms):
  - Heap profiling: `cargo test -p nativebar --features dhat bench_background -- --ignored --nocapture`
  - Resident footprint: `cargo test --release -p nativebar bench_resident -- --ignored --nocapture --test-threads=1`
  - Tray shared-transfer atom release: `cargo test --locked -p nativebar --bin NativeBar tray::delivery::tests -- --include-ignored`
  - Microbenchmarks / soak scripts: `scripts/bench-icons.py`, `scripts/soak-*.py`.

## Never Without Explicit User Request (Host Safety)

- **Do not modify the live Windows session**: never run `NativeBar-Admin install | uninstall | update | rollback | recover | try`, `scripts\update-plugin.ps1`, or launch `NativeBar.exe` directly (`NativeBar` hides the stock Windows taskbar). Never bypass UAC.
- **Read-only inspection of system touches**: use `scripts\install-touches.ps1 bar` or `NativeBar-Admin install nativebar --dry-run --json`.
- **MSIX / packaged-shell caveat**: inside a packaged shell, HKCU reads/writes hit a virtualized private hive. Real installs/updates must launch via `explorer.exe` (`scripts\update-plugin.ps1 nativebar` launches a `.lnk` via `explorer.exe` and waits for `NATIVEBAR_UPDATE_RESULT` in `%ProgramData%\NativeBar-Admin\install.log`).
- **System-state reversibility**: before changing any Windows registry key, task, or file in `src/install/`, record its prior state so uninstall/recovery restores it cleanly. `src/install/put.rs` (`install_pair` + durable journal) rolls back failed replacements — never call uninstall to undo a failed install.
- **Elevated process hardening**:
  - Call `nativebar_common::launch::trust_env()` at startup and pass `launch::system_modules()` for `PSModulePath` when invoking PowerShell.
  - Load optional system DLLs with `LOAD_LIBRARY_SEARCH_SYSTEM32`. `apps/bar/build.rs` `/DELAYLOAD`s `wlanapi.dll`, `d2d1`, `dwrite`, `setupapi`, `comdlg32`, `iphlpapi`, `version`, `bluetoothapis`, and `dxva2`; check `nativebar_common::wlan_api()` before any `Wlan*` call.
  - Perform user-profile file writes/renames/deletes inside `launch::as_user` to prevent junction attacks; unpack installer payloads only under admin-protected Program Files.
- **Replacing running binaries**: rename the live exe to `<name>.exe.old`, copy the new binary in, and sweep `.old` leftovers on the next run (`src/update/swap.rs`). Do not replace this with delete-and-copy.
- **Detaching consoles**: console binaries calling `FreeConsole()` must clear std handles (`detach_console` in `apps/host/src/main.rs`) or pass null stdio to child `Command`s to prevent `os error 6`.

## Workspace Map (5 Crates)

Single Cargo workspace (`target\release` holds every built exe); `payload.txt` is the single source of truth for binaries embedded into `NativeBar-Admin.exe` (`NativeBar.exe`, `NativeBarHost.exe`).

| Path | Crate | Responsibility |
|---|---|---|
| `src/` | `NativeBar-Admin` | Offline Installer & 15-min zero-registry Sandbox Trial Hub (`src/ui/` on `nativebar-ui`), CLI (`src/cli.rs`: `list`, `try`, `recover`, `install`, `update`, `uninstall`, `rollback`), transactional install/recovery (`src/install/`), trial orchestration (`src/trial.rs`, `src/trial_live.rs`), exe swap (`src/update/`). |
| `common/` | `nativebar-common` | Zero-HWND shared library: bilingual English/Simplified Chinese `t!`/`tf!` i18n, 4 core styles + 12 color presets (`style/presets.rs`), 3-mode `autodark`, `NBP2` `.nbprofile` snapshots & 3-state tray rules (`profile/`), cross-process `ipc`, `shortcuts/`, `reg`, `proc`, `launch/`, `task/`, `audio`, `radios`, `apps`, `bt/`, `dwrite/`. |
| `crates/nativebar-ui/` | `nativebar-ui` | Shared native software-Direct2D (`ID2D1DCRenderTarget`) + DirectWrite design system: 3-tier WCAG AA/AAA `Tokens`, pure geometry layout (`layout.rs`), analytic `SpringBank` (`motion.rs`), keyboard/a11y `FocusTree` (`focus.rs`), widgets (`widgets.rs`, `studio_widgets.rs`, `compact.rs`), and headless DIB/PNG/contrast/overlap `audit_scene` (`headless.rs`). |
| `apps/bar/` | `NativeBar` | Native Win32 taskbar replacement: 4-edge docking, floating dock, smart auto-hide, per-monitor bars (`second/`), 2-column Bento Start menu (`fly/start_bento.rs`, Weather, Poetry, Pomodoro, To-Do, Now Playing, Scratchpad), Quick Settings, Calendar & Notifications (Lunar + countdowns), compact 6-tab NativeBar Studio (`settings/`), DWM previews (`thumbs/`), async `icon_service`, unified `bar_timer/scheduler`, low-level keyboard hook (`run/`), and dynamic 3-state tray (`tray/`). |
| `apps/host/` | `NativeBarHost` | Minimal crash-recovery watchdog holding `Local\NativeBar-host` and `Local\NativeBar-host-heartbeat` mutexes; restarts `NativeBar` on crash and restores the stock Windows taskbar when needed. |
| `scripts/` | — | Build (`build-all.ps1`, `build-plugins.ps1`), CI verification (`check.ps1`, `check-adr-lines.py`), live update (`update-plugin.ps1`), touch audit (`install-touches.ps1`), icon generation, and local bench/soak scripts. |

## Architecture and Performance Invariants

- **ADR-0002 deep modules**: design around cohesive domain modules (**200–650 lines** target, **800** soft warn, **1,200** hard limit excluding inline `#[cfg(test)]` blocks). Never mechanically chop a state machine into shallow files just to shrink line count; encapsulate mutable UI state in structs instead of introducing cross-module `thread_local!` globals.
- **Strict crate layering**:
  - `common/` must stay zero-HWND and **never** depend on `nativebar_ui`.
  - `crates/nativebar-ui/` must stay app-agnostic and **never** shell out to `notepad.exe` or external editors.
- **Headless UI verification**: every `nativebar-ui` view (NativeBar Studio and Installer Hub) must be verifiable headlessly in `cargo test` via `nativebar_ui::headless::audit_scene` (non-empty DIB, WCAG contrast, minimum hit target sizes, non-overlapping focus tree) without touching the live desktop.
- **Zero-idle-cost & ~7 MB residency**:
  - Animations (`SpringBank`) must stop frame timers immediately upon convergence (`0` idle CPU/timer wakeups). Periodic bar work goes through `apps/bar/src/bar_timer/scheduler.rs`; post-burst heap trimming goes through `apps/bar/src/residency.rs` (never inside `WM_PAINT` or while flyouts/Studio are open).
  - Never block the UI thread on Shell, COM, icon extraction, network, or Task Scheduler I/O: icons flow asynchronously through `apps/bar/src/icon_service.rs` (owned `HICON` handles across thread boundaries, no Shell/COM calls under queue locks).
  - NativeBar Studio samples state into `StudioViewModel` (`apps/bar/src/settings/view.rs`) on open and change events — `WM_PAINT` must never rescan the filesystem, enumerate monitors, or query Task Scheduler. Preserve `CLASS = "NativeBarStudio"` so fullscreen detection never misclassifies Studio.
  - Low-level keyboard hook (`apps/bar/src/run/`) must **never** touch the filesystem — read only `shortcuts::cached()` / `shortcuts::cached_table()`.
- **Default least privilege**: `NativeBar` runs with standard user privileges by default; elevation is opt-in via Studio's installed logon task toggle and must not be altered by profile imports or factory resets.

## Coding Conventions and Hygiene

- **Pure testable modules**: extract Windows-free logic into pure functions/modules with unit tests (e.g., `apps/bar/src/pinmatch.rs`, `fit.rs`, `workarea.rs`, `bar_timer/scheduler.rs`). For `NativeBar-Admin`, register testable pure/headless modules as standalone `[[test]]` entries in root `Cargo.toml` (see existing 12 targets including `trial-sandbox` and `installer-hub-ui`).
- **Module placement**: put new feature code in its feature module rather than growing `main.rs`; keep module-private state inside that module and split long `WndProc`/paint `match` arms into dedicated helpers.
- **Translations (`t!` / `tf!`) and test locale**:
  - All user-visible strings must go through `t!` / `tf!` (English and Simplified Chinese).
  - Under `cfg!(test)`, `lang!()` and `en!()` default to `Lang::En` (unless overridden via `with_language`) so unit tests stay deterministic in English. Always use `lang!()` / `en!()` (not `lang()`) in code exercised by tests.
- **CLI arguments**: read process arguments via `nativebar_common::launch::args()` instead of `std::env::args()` (which panics on unpaired UTF-16 surrogates).
- **Configurable shortcuts**: register new user-configurable actions in `common/src/shortcuts/` (`catalog.rs` / `store.rs`, persisted in `%APPDATA%\NativeBar\shortcuts.txt` or sandbox user dir) instead of hardcoding VK checks; Studio's Shortcuts tab renders them automatically.
- **Docs & VCS hygiene**:
  - Keep `README.md` and `README.zh.md` in sync whenever user-visible features or workflows change.
  - **No AI attribution**: `.claude/settings.json` clears commit/PR attribution — never add AI author/co-author trailers or "Generated with ..." lines to commits or PR descriptions (CI checks reject them).
  - Never commit build outputs (`target/`, `payload/*.exe`).
