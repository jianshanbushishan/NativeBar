# WinRust: Instructions for Coding Agents

**WinRust Bar 1.0** (`plugin-launcher` v0.11.2, Rust 1.95+, edition 2024, Windows x64/ARM64 MSVC `+crt-static`) is a lightweight, native Win32 taskbar replacement suite (~7 MB resident — zero Electron, zero .NET, zero WebView2). User docs live in `README.md` and `README.zh.md`.

## Read First, by Task

Nested `AGENTS.md` files are scoped to their directories; open them directly if your harness does not auto-load them.

| If you work on | Read |
|---|---|
| Module sizing, 5-crate layering, or `crates/winrust-ui/` | `docs/adr/0002-deep-modules-and-ui-architecture.md` |
| Registry, services, scheduled tasks, UAC, MSIX, or elevated code | `docs/agents/gotchas.md` |
| Installer, transactional updates, recovery, or sandbox trial (`src/install/`) | `src/install/AGENTS.md` |
| Shared domain layer (`common/`: i18n, styles, `autodark`, `profile`, `ipc`, `dwrite`, `shortcuts`) | `common/AGENTS.md` |
| Taskbar runtime, flyouts, or WinRust Studio (`plugins/topbar/`) | `plugins/topbar/AGENTS.md` |
| Configurable keyboard shortcuts | `docs/agents/shortcuts.md` |
| Global atom exhaustion & tray shared-transfer release | `docs/topbar-atom-reserve.md` |
| Architecture / build / UI redesign & M1–M6 review context | `docs/agents/architecture.md`, `docs/agents/build-and-test.md`, `docs/design/` |

> **Source of truth note:** `Cargo.toml`, `docs/adr/0002-deep-modules-and-ui-architecture.md`, and `scripts/check-adr-lines.py` supersede older references in `docs/agents/*` or nested `AGENTS.md` (such as ADR-0001's 300-line cap, 4-crate counts, removed `widgets/`/`switcher`/`barmenu`/`dim` modules, or pre-trim multi-plugin names).

## Build, Check, and Test

Run these before finishing any code change (matches `.github/workflows/build.yml`):

```powershell
# 1. ADR-0002 deep-module thresholds (800 soft warn / 1,200 hard limit) & crate layering
python -X utf8 scripts/check-adr-lines.py

# 2. Clippy (-D warnings) + isolated tests across all 5 workspace crates
powershell -ExecutionPolicy Bypass -File scripts\check.ps1

# Single-package fast check (winrust-common | winrust-ui | topbar | reshell | plugin-launcher)
powershell -ExecutionPolicy Bypass -File scripts\check.ps1 -p topbar

# Full release build: builds topbar.exe + reshell.exe into payload\, then target\release\plugin-launcher.exe
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
```

Key build/test rules:
- **Do not run `cargo fmt`**: the repo is hand-formatted (`rustfmt.toml` sets `disable_all_formatting = true`). Match the style of neighbouring lines. Accepted clippy allows live in root `Cargo.toml` under `[workspace.lints.clippy]`.
- **Prefer `scripts\check.ps1` over raw `cargo test`**:
  - Root `plugin-launcher` has `test = false` on its binary (its manifest demands admin), so plain `cargo test` only runs root `[[test]]` targets.
  - `check.ps1` runs `--locked --workspace`, builds `payload\` first if empty (required by `build.rs`), and redirects `APPDATA`/`LOCALAPPDATA` to a fresh scratch directory under `target\` so tests never touch live user preferences.
- **Packaging constraints**: close any running `plugin-launcher.exe` before rebuilding, and unset `CARGO_TARGET_DIR`, `CARGO_BUILD_TARGET_DIR`, and `CARGO_BUILD_TARGET` (`scripts\build-plugins.ps1` rejects redirected target paths).
- **Opt-in local probes** (run only when working on memory, residency, or tray atoms):
  - Heap profiling: `cargo test -p topbar --features dhat bench_background -- --ignored --nocapture`
  - Resident footprint: `cargo test --release -p topbar bench_resident -- --ignored --nocapture --test-threads=1`
  - Tray shared-transfer atom release: `cargo test --locked -p topbar --bin topbar tray::delivery::tests -- --include-ignored`
  - Microbenchmarks / soak scripts: `scripts/bench-icons.py`, `scripts/soak-*.py`.

## Never Without Explicit User Request (Host Safety)

- **Do not modify the live Windows session**: never run `plugin-launcher install | uninstall | update | rollback | recover | try`, `scripts\update-plugin.ps1`, or launch `topbar.exe` directly (`topbar` hides the stock Windows taskbar). Never bypass UAC.
- **Read-only inspection of system touches**: use `scripts\install-touches.ps1 topbar` or `plugin-launcher install topbar --dry-run --json`.
- **MSIX / packaged-shell caveat**: inside a packaged shell, HKCU reads/writes hit a virtualized private hive. Real installs/updates must launch via `explorer.exe` (`scripts\update-plugin.ps1 topbar` launches a `.lnk` via `explorer.exe` and waits for `WINRUST_UPDATE_RESULT` in `%ProgramData%\plugin-launcher\install.log`).
- **System-state reversibility**: before changing any Windows registry key, task, or file in `src/install/`, record its prior state so uninstall/recovery restores it cleanly. `src/install/put.rs` (`install_pair` + durable journal) rolls back failed replacements — never call uninstall to undo a failed install.
- **Elevated process hardening**:
  - Call `winrust_common::launch::trust_env()` at startup and pass `launch::system_modules()` for `PSModulePath` when invoking PowerShell.
  - Load optional system DLLs with `LOAD_LIBRARY_SEARCH_SYSTEM32`. `plugins/topbar/build.rs` `/DELAYLOAD`s `wlanapi.dll`, `d2d1`, `dwrite`, `setupapi`, `comdlg32`, `iphlpapi`, `version`, `bluetoothapis`, and `dxva2`; check `winrust_common::wlan_api()` before any `Wlan*` call.
  - Perform user-profile file writes/renames/deletes inside `launch::as_user` to prevent junction attacks; unpack installer payloads only under admin-protected Program Files.
- **Replacing running binaries**: rename the live exe to `<name>.exe.old`, copy the new binary in, and sweep `.old` leftovers on the next run (`src/update/swap.rs`). Do not replace this with delete-and-copy.
- **Detaching consoles**: console binaries calling `FreeConsole()` must clear std handles (`detach_console` in `ReShell/src/main.rs`) or pass null stdio to child `Command`s to prevent `os error 6`.

## Workspace Map (5 Crates)

Single Cargo workspace (`target\release` holds every built exe); `payload.txt` is the single source of truth for binaries embedded into `plugin-launcher.exe` (`topbar.exe`, `reshell.exe`).

| Path | Crate | Responsibility |
|---|---|---|
| `src/` | `plugin-launcher` | Offline Installer & 15-min zero-registry Sandbox Trial Hub (`src/ui/` on `winrust-ui`), CLI (`src/cli.rs`: `list`, `try`, `recover`, `install`, `update`, `uninstall`, `rollback`), transactional install/recovery (`src/install/`), trial orchestration (`src/trial.rs`, `src/trial_live.rs`), exe swap (`src/update/`). |
| `common/` | `winrust-common` | Zero-HWND shared library: 15-language `t!`/`tf!` i18n, 4 core styles + 12 color presets (`style/presets.rs`), 3-mode `autodark`, `WRP2` `.wrprofile` snapshots & 3-state tray rules (`profile/`), cross-process `ipc`, `shortcuts/`, `reg`, `proc`, `launch/`, `task/`, `audio`, `radios`, `apps`, `bt/`, `dwrite/`. |
| `crates/winrust-ui/` | `winrust-ui` | Shared native software-Direct2D (`ID2D1DCRenderTarget`) + DirectWrite design system: 3-tier WCAG AA/AAA `Tokens`, pure geometry layout (`layout.rs`), analytic `SpringBank` (`motion.rs`), keyboard/a11y `FocusTree` (`focus.rs`), widgets (`widgets.rs`, `studio_widgets.rs`, `compact.rs`), and headless DIB/PNG/contrast/overlap `audit_scene` (`headless.rs`). |
| `plugins/topbar/` | `topbar` | Native Win32 taskbar replacement: 4-edge docking, floating dock, smart auto-hide, per-monitor bars (`second/`), 2-column Bento Start menu (`fly/start_bento.rs`, Weather, Poetry, Pomodoro, To-Do, Now Playing, Scratchpad), Quick Settings, Calendar & Notifications (Lunar + countdowns), compact 6-tab WinRust Studio (`settings/`), DWM previews (`thumbs/`), async `icon_service`, unified `bar_timer/scheduler`, low-level keyboard hook (`run/`), and dynamic 3-state tray (`tray/`). |
| `ReShell/` | `reshell` | Minimal crash-recovery watchdog holding `Local\reshell-hotkeys` and `Local\winrust-reshell-heartbeat` mutexes; restarts `topbar` on crash and restores the stock Windows taskbar when needed. |
| `scripts/` | — | Build (`build-all.ps1`, `build-plugins.ps1`), CI verification (`check.ps1`, `check-adr-lines.py`), live update (`update-plugin.ps1`), touch audit (`install-touches.ps1`), icon generation, and local bench/soak scripts. |

## Architecture and Performance Invariants

- **ADR-0002 deep modules**: design around cohesive domain modules (**200–650 lines** target, **800** soft warn, **1,200** hard limit excluding inline `#[cfg(test)]` blocks). Never mechanically chop a state machine into shallow files just to shrink line count; encapsulate mutable UI state in structs instead of introducing cross-module `thread_local!` globals.
- **Strict crate layering**:
  - `common/` must stay zero-HWND and **never** depend on `winrust_ui`.
  - `crates/winrust-ui/` must stay app-agnostic and **never** shell out to `notepad.exe` or external editors.
- **Headless UI verification**: every `winrust-ui` view (WinRust Studio and Installer Hub) must be verifiable headlessly in `cargo test` via `winrust_ui::headless::audit_scene` (non-empty DIB, WCAG contrast, minimum hit target sizes, non-overlapping focus tree) without touching the live desktop.
- **Zero-idle-cost & ~7 MB residency**:
  - Animations (`SpringBank`) must stop frame timers immediately upon convergence (`0` idle CPU/timer wakeups). Periodic bar work goes through `plugins/topbar/src/bar_timer/scheduler.rs`; post-burst heap trimming goes through `plugins/topbar/src/residency.rs` (never inside `WM_PAINT` or while flyouts/Studio are open).
  - Never block the UI thread on Shell, COM, icon extraction, network, or Task Scheduler I/O: icons flow asynchronously through `plugins/topbar/src/icon_service.rs` (owned `HICON` handles across thread boundaries, no Shell/COM calls under queue locks).
  - WinRust Studio samples state into `StudioViewModel` (`plugins/topbar/src/settings/view.rs`) on open and change events — `WM_PAINT` must never rescan the filesystem, enumerate monitors, or query Task Scheduler. Preserve `CLASS = "WinRustBarSettings"` so fullscreen detection never misclassifies Studio.
  - Low-level keyboard hook (`plugins/topbar/src/run/`) must **never** touch the filesystem — read only `shortcuts::cached()` / `shortcuts::cached_table()`.
- **Default least privilege**: `topbar` runs with standard user privileges by default; elevation is opt-in via Studio's installed logon task toggle and must not be altered by profile imports or factory resets.

## Coding Conventions and Hygiene

- **Pure testable modules**: extract Windows-free logic into pure functions/modules with unit tests (e.g., `plugins/topbar/src/pinmatch.rs`, `fit.rs`, `workarea.rs`, `bar_timer/scheduler.rs`). For `plugin-launcher`, register testable pure/headless modules as standalone `[[test]]` entries in root `Cargo.toml` (see existing 12 targets including `trial-sandbox` and `installer-hub-ui`).
- **Module placement**: put new feature code in its feature module rather than growing `main.rs`; keep module-private state inside that module and split long `WndProc`/paint `match` arms into dedicated helpers.
- **Translations (`t!` / `tf!`) and test locale**:
  - All user-visible strings must go through `t!` / `tf!` (15 languages; omitted arms fall back to English) or static lookup tables in `common/src/tables.rs`.
  - Under `cfg!(test)`, `lang!()` and `en!()` force `Lang::Ru` so unit tests stay deterministic in Russian. Always use `lang!()` / `en!()` (not `lang()`) in code exercised by tests.
- **CLI arguments**: read process arguments via `winrust_common::launch::args()` instead of `std::env::args()` (which panics on unpaired UTF-16 surrogates).
- **Configurable shortcuts**: register new user-configurable actions in `common/src/shortcuts/` (`catalog.rs` / `store.rs`, persisted in `%APPDATA%\WinRust\shortcuts.txt` or sandbox user dir) instead of hardcoding VK checks; Studio's Shortcuts tab renders them automatically.
- **Docs & VCS hygiene**:
  - Keep `README.md` and `README.zh.md` in sync whenever user-visible features or workflows change.
  - **No AI attribution**: `.claude/settings.json` clears commit/PR attribution — never add AI author/co-author trailers or "Generated with ..." lines to commits or PR descriptions (CI checks reject them).
  - Never commit build outputs (`target/`, `payload/*.exe`).
