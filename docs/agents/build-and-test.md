# Build and test

## The check that decides if a change is good

```powershell
powershell -ExecutionPolicy Bypass -File scripts\check.ps1            # clippy (warnings are errors) + tests, whole workspace
powershell -ExecutionPolicy Bypass -File scripts\check.ps1 -p nativebar  # one workspace package
python -X utf8 scripts/check-adr-lines.py                             # ADR-0001 300-line ceiling
```

If `payload\` is missing `NativeBar.exe` or `NativeBarHost.exe`, `check.ps1` builds the plugins first because the installer embeds them via `build.rs`.

## Build

| Goal | Command |
|---|---|
| Everything (plugins, then `payload\`, then the installer) | `powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1` |
| Only the plugins (`NativeBar.exe`, `NativeBarHost.exe`) | `powershell -ExecutionPolicy Bypass -File scripts\build-plugins.ps1` |
| Only the installer (needs a filled `payload\`) | `cargo build --release -p NativeBar-Admin` |

Every workspace exe lands in `target\release`. Close a running `NativeBar-Admin.exe` before rebuilding. The embedded exe list is `payload.txt`.

## Tests

- `cargo test --locked --workspace` runs all unit and integration tests across `common`, `apps/host`, `apps/bar`, and `NativeBar-Admin`.
- Plain `cargo test` at the root runs only the installer's extra `[[test]]` targets (see `docs/agents/gotchas.md`).
- Put logic that needs no Windows call in small pure modules with tests (examples: `apps/bar/src/pinmatch.rs`, `fit.rs`).
- Tests expect Russian texts: use `lang!()` / `en!()`.

## Current-user installation and updates

Only deploy on explicit request. Preview with the first command, then use the second to install or update. The last command removes the user installation and keeps settings.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 nativebar -DryRun
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 nativebar
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 nativebar -Uninstall
```

The script builds only the plugins. Explorer starts a normal PowerShell worker using the desktop HKCU. Check `target\user-install-<id>.json` for the selected sign-in method and the two processes in `%LOCALAPPDATA%\Programs\NativeBar`. Both installers prefer standard-user tasks `NativeBar.<SID>` and `NativeBarHost.<SID>` with no logon delay. If registration fails they use HKCU Run for both programs. A machine install or conflicting tasks block deployment. Never remove them automatically. Machine maintenance with the legacy launcher still requires approval.

`scripts\test-user-install.ps1` tests file swaps and recovery with simulated startup entries and processes. `scripts\package-user.ps1` builds `target\NativeBar-user.zip` without deploying.

## Measuring a running Windows bar

Use `python scripts/measure-idle.py target/idle.csv --seconds 600 --every 5` with a fresh log path.
The probe attaches to the current bar, verifies its process and UI thread at each sample, and stops if they change.
It never starts the bar, sends it a message or trims its working set. To compare builds, use the same screen
geometry, configuration and panel workload. Keep the desktop stationary and check `input_idle_ms` and `panel`.
Report the first minute separately because tray registration retries are concentrated there.

Private resident bytes count working-set pages with the shared bit clear. The total working set includes shareable
pages and private commit includes non-resident memory. Compute system-wide CPU percentage as the difference in
`cpu_ms` divided by elapsed seconds, 10 and the logical processor count. Report cycle deltas alongside CPU time
for workloads near the resolution of Windows process accounting.
