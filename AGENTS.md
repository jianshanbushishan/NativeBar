# WinRust: notes for coding agents

`plugin-launcher.exe` installs and removes `topbar` (a lightweight native Win32 taskbar replacement for Windows 10/11) together with `reshell` (its crash-recovery watchdog). User docs: `README.md`, `README.zh.md`.

## Read first, by task

Nested `AGENTS.md` files are loaded by most tools when you work in that folder; if yours does not, open the file yourself.

| If you work on | Read |
|---|---|
| anything that touches the registry, services, files outside the repo, or UAC | `docs/agents/gotchas.md` |
| how the parts fit (installer, payload, journal, updates) | `docs/agents/architecture.md` |
| build, tests, updating an installed plugin | `docs/agents/build-and-test.md` |
| `src/install/` | `src/install/AGENTS.md` |
| adding or changing keyboard shortcuts | `docs/agents/shortcuts.md` |
| `common/` (texts, style, registry, audio, dwrite) | `common/AGENTS.md` |
| `plugins/topbar` | `plugins/topbar/AGENTS.md` |

## Check every change

```powershell
powershell -ExecutionPolicy Bypass -File scripts\check.ps1            # clippy (warnings are errors) + tests, whole workspace
powershell -ExecutionPolicy Bypass -File scripts\check.ps1 -p topbar  # one workspace package
```

- Do **not** run `cargo fmt` expecting anything: the code is hand-formatted and `rustfmt.toml` disables it. Match the lines around yours.
- `cargo test` alone tests only the installer's test targets. Use `--workspace`, or `check.ps1`.
- `python -X utf8 scripts/check-adr-lines.py` (CI) enforces the ADR-0001 300-line ceiling.
- The installer has `test = false` (its manifest demands admin). A testable installer module gets its own `[[test]]` in `Cargo.toml`.
- In unit tests texts are always Russian: use `lang!()` / `en!()` there, not `lang()`.

## Never without a person asking

These change the live system: `plugin-launcher install | uninstall | update | rollback`, `scripts\update-plugin.ps1`, starting `topbar`
(hides the taskbar). Do not bypass UAC.

To see what installing a plugin touches, read the source: `scripts\install-touches.ps1 topbar`, or `plugin-launcher install topbar --dry-run --json`
for the component list. Before changing system state in `src/install/`, save the old value so that uninstall restores it.

If your shell runs inside a packaged (MSIX) app, its HKCU writes and reads go to a private copy of the registry, not the real one:
start the installer through `explorer.exe` (details in `docs/agents/gotchas.md`).

## Map

| Path | What |
|---|---|
| `src/main.rs` | the `PLUGINS` table and shared state |
| `src/install/` | what `topbar` changes and how it is undone (`topbar.rs`, `session.rs`, `sweep.rs`, `owned.rs`, `put.rs`, `winreg.rs`) |
| `src/cli.rs`, `src/ui/`, `src/update/` | command line, window (`ui/desk.rs` draws the preview desktop, `ui/layout.rs` places components), exe swap helper |
| `common/` | `winrust-common`: `t!`/`tf!` translations, 4 styles (`Normal`, `Dock`, `Win11Light`, `Win11Dark`), registry, processes, audio, DirectWrite, shortcuts |
| `plugins/topbar/` | the taskbar replacement (`topbar.exe`) |
| `ReShell/` | minimal taskbar crash-recovery watchdog (`reshell.exe`) |
| `docs/agents/` | architecture, gotchas, build and test notes for agents |
| `scripts/` | build, check, update and icon scripts |
| `payload.txt` | the only list of embedded exes (`topbar.exe`, `reshell.exe`) |

Single Cargo workspace (`target\`): root `plugin-launcher` plus `common`, `ReShell`, and `plugins/topbar`.

Full build: `scripts\build-all.ps1`.

## Code shape

- Follow `docs/adr/0001-module-size-and-structure.md` (ADR-0001): keep Rust source files at or below 300 lines (excluding `#[cfg(test)]` and `common/src/tables.rs`), and group multi-file features into submodules rather than flat files in `src/`.
- A large program is `main.rs` (types, shared state, entry point) plus modules by feature (using `use super::*;` or `use crate::*;` in nested submodules).
  Put a new function in the module of its feature, not in `main.rs`. State used by one module lives in that module.
- A long `match` arm of a window procedure or painter becomes its own function.
- Keep logic that needs no Windows call in small pure modules with tests (see `plugins/topbar/src/pinmatch.rs`, `fit.rs`).
- User-visible texts go through `t!` / `tf!` (see `common/AGENTS.md`).
- Configurable shortcuts go through `common::shortcuts` (see `docs/agents/shortcuts.md`), not hardcoded VK checks.
- Keep `README.md` and `README.zh.md` in sync.
- Rust 1.95 or later (edition 2024): the locked dependencies need it (`sysinfo`).
