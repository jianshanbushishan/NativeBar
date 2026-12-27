# topbar

Lightweight native Win32 taskbar replacement for Windows 10/11. `main.rs` declares modules, Win+X tables, and `main`, while `bar_state.rs`, `layout_state.rs`, `bar_proc.rs`, `bar_timer.rs`, `bar_input.rs`, `bar_click.rs`, `bar_wheel.rs`, and `startup.rs` hold the bar's core state, dispatch, and startup loop; `fly/` implements the Start, Quick Settings (Wi-Fi/Bluetooth/Volume/Brightness/Media), and Calendar+Notifications flyouts.

Do not start the bar to try a change unless asked: it hides the Windows taskbar. Test with `scripts\check.ps1 -p topbar`.

## Core Feature Modules under `src/`

| Module | What |
|---|---|
| `activate/`, `apps/`, `buttons/`, `pins/`, `pinmatch.rs`, `grouping.rs`, `alt_order.rs` | window enumeration, grouping, pinned apps, icon loading, button layout/order, activation, and drag-reordering |
| `appmenu/`, `barmenu.rs`, `jump/` | right-click button menus, customizable bar right-click menu, Jump Lists, moving windows across monitors |
| `drop_target/`, `dropopen.rs` | OLE drag-and-drop onto taskbar buttons and pinning dropped files/shortcuts |
| `fly/` | native Win32 flyouts: Start menu (pins, groups, search, all apps, power), Quick Settings (Wi-Fi, Bluetooth, Volume, Brightness, Media), Calendar & Notifications |
| `fullscreen/`, `edge.rs`, `anim.rs`, `dim/`, `placement/`, `workarea.rs`, `geometry.rs`, `fit.rs` | 4-edge docking, floating dock, smart auto-hide, fullscreen detection, idle dimming, DPI scaling, work area reservation |
| `paint/`, `surface.rs`, `preview_material.rs`, `icon_contrast.rs`, `system_theme.rs`, `progress.rs`, `attention.rs` | bar painting (4 styles: Normal, Dock, Win11Light, Win11Dark), progress bars, attention flash, icon contrast |
| `popups/`, `popups.rs`, `notif.rs`, `quiet.rs`, `lowbat.rs` | hover tooltips, tray overflow popup, volume/brightness/desktop OSD, notifications, Do not disturb, low-battery notice |
| `quick/`, `status/`, `clock.rs`, `lang/`, `power/`, `slider.rs`, `link.rs` | Quick Settings backends (audio, Wi-Fi, Bluetooth, media SMTC), status icons, clock, keyboard layout, power menu |
| `run/` | low-level keyboard hook for Win-key Start, Win+X, Win+1..9, Alt+Tab, Win+D, and virtual desktop shortcuts |
| `second/`, `barmon.rs`, `taskbar.rs` | per-monitor taskbars, stock taskbar hiding/restoring, monitor configuration |
| `settings/`, `options/`, `options.rs` | built-in Bar Settings window and settings persistence |
| `snap/` | basic window snap helpers used by window actions |
| `switcher.rs`, `switcher_hover.rs`, `thumbs/` | per-monitor Alt+Tab switcher and hover window previews with DWM thumbnails & media/thumbbar strips |
| `tray/`, `tray_icon.rs` | system tray hosting and overflow handling |
| `widgets/`, `widgets.rs`, `wmi.rs` | built-in CPU, RAM, GPU, and Network monitor widgets |
| `shared.rs` | shared helpers including bounded thread spawning (`spawn` / `spawn_one`) and clipboard helpers |
