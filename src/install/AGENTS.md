# src/install

What `NativeBar` (+ `NativeBarHost`) changes in Windows and how that is undone. Used by both the GUI and CLI.
**Changing this code changes real systems**: read `docs/agents/gotchas.md` first and do not run `install`, `uninstall`, `update` or
`rollback` unless a person asked. To see what installing touches: `scripts\install-touches.ps1 bar` or
`NativeBar-Admin install nativebar --dry-run --json`.

| File | What |
|---|---|
| `mod.rs` | helpers (`out`, `run`, `soft`, `log`), embedded payload unpacking (`with_payload`), `install_plugin`, `uninstall_plugin`, `rollback` |
| `bar.rs` | installs and uninstalls `NativeBar.exe` and `NativeBarHost.exe` (logon tasks, running process cleanup, restoring stock taskbar) |
| `session.rs` | finds the active desktop user's SID and registers per-user scheduled tasks when UAC was answered by another administrator |
| `sid.rs` | pure SID parsing and interactive session selection (test target) |
| `shell.rs` | safe PowerShell invocation helper (test target) |
| `owned.rs` | safe install-directory cleanup leaving unrelated files untouched (test target) |
| `operation.rs` | shared operation guard, intent and preconditions before the restore point |
| `put.rs`, `put/journal.rs` | two-file replacement and durable record (test target) |
| `bar/recovery.rs` | restore managed startup policy and settings or finish interrupted removal |
| `sweep.rs` | after uninstall: cleans leftover traces while preserving user settings unless requested (test target) |
| `winreg.rs` | native Win32 registry helpers |

## Rules

- `put::install_pair` rolls back failed replacements on fresh installs and updates, keeping previous binaries until startup is verified. Never invoke uninstall to undo a failed install.
- Non-fatal problems go to `soft(what, result)`: they become a warning count and a line in `install.log`.
- The installer is elevated. Anything a user could write (temp folders, user-owned files) must not decide what runs as SYSTEM:
  the payload is unpacked under Program Files.
- Pure logic that can be tested goes in its own file with a `[[test]]` entry in the root `Cargo.toml` (only `std` and `t!`/`tf!` inside).
