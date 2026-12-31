# common (`nativebar-common`)

Code shared by `NativeBar`, `apps/host`, and `NativeBar-Admin`. Look here before writing a helper. Test with `scripts\check.ps1 -p nativebar-common`.

Use it with `#[macro_use] extern crate nativebar_common;` at the crate root.

## Texts

- `t!(ru, en, ja: .., pt: .., zh: .., ..)` is a text in the current language; `tf!` is `format!` with the same arms (checked at compile time).
  A language without its arm shows English.
- Languages: English (`en`) and Simplified Chinese (`zh`). The list is `Lang` in `src/i18n.rs` (re-exported from `src/lib.rs`); the choice is in `%ProgramData%\NativeBar\lang.txt`.
- `lang!()` and `en!()` default to English under `cfg!(test)` (unless scoped with `with_language`), so unit tests stay deterministic in English. Use them, not `lang()`, in code that has tests.
- Use `t!("english", "简体中文")` and `tf!("english {}", "简体中文 {}", args...)` for all user-visible strings.

## Modules

| Path under `src/` | What |
|---|---|
| `lib.rs`, `i18n.rs` | crate root, i18n macros, `Lang` / `lang.txt` switching, `utf8_console` |
| `style/` | 4 core UI styles (`Normal`, `Dock`, `Win11Light`, `Win11Dark`) + 12 color presets, cache, palette, bar look, backdrop, corners, fonts, menus, Windows-looks colours |
| `profile/`, `autodark.rs`, `ipc.rs`, `task/` | `NBP2` `.nbprofile` snapshots, bar options, 3-state tray rules, 3-mode AutoDark, cross-process IPC & sandbox lease, logon task helpers |
| `shortcuts/` | centralized keyboard shortcut registry (`%APPDATA%\NativeBar\shortcuts.txt`), `get`/`cached`/`reload`, conflict checks (`mod.rs`, `catalog.rs`, `store.rs`) |
| `install/` | NativeBar install exe path helpers (`mod.rs`) |
| `reg.rs`, `proc.rs`, `policy.rs` | registry helpers, process helpers, policy checks |
| `apps/` | AppsFolder lookup, AUMID & Store app activation (`mod.rs`, `shell.rs`, feature `apps`) |
| `power.rs`, `power_mode.rs` | power actions and Windows power mode (efficiency / balanced / performance) |
| `launch/`, `settings/`, `desktop.rs`, `fg.rs`, `place.rs` | shell helpers (`launch::trust_env`, `launch::as_user`, `launch::args`), system settings openers, virtual desktop helpers, foreground & placement helpers |
| `startmenu.rs` | per-user Start menu preferences |
| `dpi.rs` | `per_monitor_aware_v2()`: per-monitor DPI awareness V2 with `SetProcessDPIAware` fallback |
| `window_list.rs` | pure rules for which windows appear on the bar |
| `msg.rs`, `frames.rs`, `motion.rs` | safe `GetMessageW` loop (`msg::next`), frame-paced timer (`frames::next`), animation preferences |
| `quiet.rs`, `crash.rs`, `icons.rs`, `touch.rs`, `usage.rs`, `utf16.rs` | Do not disturb switch, crash logging (`log_panics`), dark/light window icon resources, touch helpers, usage counters, UTF-16 helpers |
| `brightness.rs`, `hdr.rs`, `radios.rs`, `audio.rs`, `bt/` | panel brightness, HDR toggle, radio state (feature `radios`), Core Audio (feature `audio`), Bluetooth audio helpers |
| `dwrite/` | shared DirectWrite + Direct2D text rendering and measurement onto GDI DCs (feature `dwrite`), with GDI fallback |

## Rules

- Keep modules free of window and program state: they are used by several exes.
- Logic with no Windows call stays pure and gets a test in the same file.
- A program reads its arguments with `launch::args()`: `std::env::args()` panics on a file name with half a surrogate pair.
- A new public module is added to `src/lib.rs`; a Cargo feature is used only when a dependency is heavy (`audio`, `dwrite`, `apps`, `radios`).
