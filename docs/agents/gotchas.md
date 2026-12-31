# Gotchas

Things that are not obvious from the code and that cost time or damage a system when missed.

## HKCU inside a packaged (MSIX) app

If your shell runs inside a packaged app, everything it starts, even through UAC, writes HKCU
into a private copy of the registry that the real session never sees. HKLM is real.

- Start the installer (`install`, `update`) through `explorer.exe` (a shortcut, or `explorer.exe <bat>`). `scripts\update-plugin.ps1` does that itself.
- `reg query HKCU\...` from such a shell shows the copy, not the truth. To read the real value, run a `.bat` through `explorer.exe`.
- Both per-user installers refuse elevation and prefer SID-scoped interactive logon tasks with HKCU Run as a fallback. The legacy machine installer runs elevated and may run as another administrator. `src/install/session.rs` finds the real user and writes
  their HKCU through `i18n::reg::user_args`.

## Programs that run elevated

`NativeBar` defaults to a limited interactive logon task. Only the machine installation supports opting in to elevation through Studio.
Only a marked highest-level task for the same user and installed binary carries that choice across updates.
An elevated task runs without a UAC prompt at logon, using the user's environment and files:

- `main` starts with `launch::trust_env()`: a user's own `SystemRoot`, `ProgramFiles` or `COR_PROFILER` would otherwise choose
  what runs as administrator. PowerShell for our own work gets `PSModulePath` = `launch::system_modules()`.
- A DLL that may be missing is loaded with `LOAD_LIBRARY_SEARCH_SYSTEM32`: a bare name is looked for in the user's `PATH` too.
- The installer writes, renames and deletes in the user's profile only inside `launch::as_user`: a junction there
  can lead to a system folder.

## The installer cannot run its own tests

`NativeBar-Admin.exe` has `test = false`: its manifest demands admin, so a test exe could not start from a normal shell. Testable
installer logic lives in modules registered as extra `[[test]]` targets in the root `Cargo.toml` (`selection.rs`, `task.rs`,
`install/put.rs`, `install/owned.rs`, `install/shell.rs`, `install/sid.rs`, `install/sweep.rs`, `update/swap.rs`, `cli/list.rs`,
`cli/preview.rs`, `ui/layout.rs`). Such a file may use only `std` and the `t!`/`tf!` macros. Put new pure logic there, not in a file that pulls in the whole `crate::*`.

## Replacing running exes

A running exe cannot be overwritten but can be renamed. Update code renames the old one to `<name>.exe.old`, copies the new one
and sweeps leftovers on the next run. Do not "fix" this with delete-and-copy.

## Starting programs after FreeConsole

A console exe started with a console of its own that calls `FreeConsole()` keeps the closed
console handles as its std handles. `Command` hands them to every child, and each start fails with "The handle is invalid"
(os error 6). Clear them once (`detach_console` in `apps/host/src/main.rs`), or give each `Command` null stdio.

## Never run what hides the taskbar

`NativeBar` hides the stock Windows taskbar. Never launch `NativeBar` directly to "try a change" unless explicitly asked by the user.

## Formatting

Code is hand-formatted and `rustfmt.toml` disables `cargo fmt`. Do not reformat files: match the neighbouring lines. Lints that the
code base accepts are listed in `[workspace.lints.clippy]` in the root `Cargo.toml`.

## Texts and tests

Unit tests expect Russian texts. In code that has tests write `lang!()` / `en!()` instead of `lang()`. New user-visible strings go
through `t!`/`tf!` with translations. Without a language arm, the English text is shown.
