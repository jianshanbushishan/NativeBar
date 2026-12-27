# src/install

What `topbar` (+ `reshell`) changes in Windows and how that is undone. Used by both the GUI and CLI.
**Changing this code changes real systems**: read `docs/agents/gotchas.md` first and do not run `install`, `uninstall`, `update` or
`rollback` unless a person asked. To see what installing touches: `scripts\install-touches.ps1 topbar` or
`plugin-launcher install topbar --dry-run --json`.

| File | What |
|---|---|
| `mod.rs` | helpers (`out`, `run`, `soft`, `log`), embedded payload unpacking (`with_payload`), `install_plugin`, `uninstall_plugin`, `rollback` |
| `topbar.rs` | installs and uninstalls `topbar.exe` and `reshell.exe` (logon tasks, running process cleanup, restoring stock taskbar) |
| `session.rs` | finds the active desktop user's SID and registers per-user scheduled tasks when UAC was answered by another administrator |
| `sid.rs` | pure SID parsing and interactive session selection (test target) |
| `shell.rs` | safe PowerShell invocation helper (test target) |
| `owned.rs` | safe install-directory cleanup leaving unrelated files untouched (test target) |
| `put.rs` | copies an unpacked exe into place (test target) |
| `sweep.rs` | after uninstall: cleans leftover traces while preserving user settings unless requested (test target) |
| `winreg.rs` | native Win32 registry helpers |

## Rules

- An install that fails on a first install is rolled back by `install_plugin`; on an update it must leave the working copy alone.
- Non-fatal problems go to `soft(what, result)`: they become a warning count and a line in `install.log`.
- The installer is elevated. Anything a user could write (temp folders, user-owned files) must not decide what runs as SYSTEM:
  the payload is unpacked under Program Files.
- Pure logic that can be tested goes in its own file with a `[[test]]` entry in the root `Cargo.toml` (only `std` and `t!`/`tf!` inside).
