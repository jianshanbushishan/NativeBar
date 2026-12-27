# Build and test

## The check that decides if a change is good

```powershell
powershell -ExecutionPolicy Bypass -File scripts\check.ps1            # clippy (warnings are errors) + tests, whole workspace
powershell -ExecutionPolicy Bypass -File scripts\check.ps1 -p topbar  # one workspace package
python -X utf8 scripts/check-adr-lines.py                             # ADR-0001 300-line ceiling
```

If `payload\` is missing `topbar.exe` or `reshell.exe`, `check.ps1` builds the plugins first because the installer embeds them via `build.rs`.

## Build

| Goal | Command |
|---|---|
| Everything (plugins, then `payload\`, then the installer) | `powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1` |
| Only the plugins (`topbar.exe`, `reshell.exe`) | `powershell -ExecutionPolicy Bypass -File scripts\build-plugins.ps1` |
| Only the installer (needs a filled `payload\`) | `cargo build --release -p plugin-launcher` |

Every workspace exe lands in `target\release`. Close a running `plugin-launcher.exe` before rebuilding. The embedded exe list is `payload.txt`.

## Tests

- `cargo test --locked --workspace` runs all unit and integration tests across `common`, `ReShell`, `plugins/topbar`, and `plugin-launcher`.
- Plain `cargo test` at the root runs only the installer's extra `[[test]]` targets (see `docs/agents/gotchas.md`).
- Put logic that needs no Windows call in small pure modules with tests (examples: `plugins/topbar/src/pinmatch.rs`, `fit.rs`).
- Tests expect Russian texts: use `lang!()` / `en!()`.

## Update an installed plugin (needs a person)

```powershell
powershell -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 topbar
```

It rebuilds the plugins, refreshes `payload\`, and runs `plugin-launcher update topbar` through `explorer.exe`. A UAC window opens:
the person presses Yes. Do not bypass UAC or change its settings. Afterwards:

1. Read the end of `%ProgramData%\plugin-launcher\install.log` (UTF-8). Success is `topbar: updated`; warnings follow `|`; failure is `ERROR`.
2. Check the processes run (`Get-Process topbar,reshell`).
3. If there is no `updated` or there is an error, show the text to the person. Do not delete files or repair the registry yourself.

`update` is only for an already installed plugin. `install`, `uninstall`, and `rollback` only on a direct user request.
