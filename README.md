<p align="center"><img src="assets/logo.svg" alt="NativeBar" width="120"></p>

<h1 align="center">NativeBar 1.0</h1>

<p align="center"><b>A lightweight, native Win32 taskbar replacement for Windows 10 &amp; 11, written in Rust.</b></p>

<p align="center"><b>English</b> · <a href="README.zh.md">简体中文</a></p>

<p align="center"><img src="docs/screenshots/taskbar.webp" alt="NativeBar Taskbar" width="100%"></p>

## What's included

This repository builds a focused, ultra-lightweight taskbar suite consisting of 5 Rust crates (~7 MB native Win32 — zero Electron, zero .NET, zero WebView2):

- **`NativeBar`** (`apps/bar`): native Win32 taskbar replacement.
  - **Flexible placement**: bottom, top, left, or right screen edge; full-width bar or floating dock; smart auto-hide (hide only when overlapped by a window); per-monitor taskbars.
  - **4 core styles, 12 color themes & 3-Mode AutoDark**: `Normal`, `Dock`, `Win11Light`, `Win11Dark` plus 12 curated color themes, with `Fixed`, `FollowSystem` (echo-guarded), and `Schedule` (custom times or offline sunrise/sunset based on your selected city), plus independent translucency sliders for the Taskbar, Start Menu, and Calendar & Notifications.
  - **Built-in flyouts & taskbar tools**: Start menu (pinned apps, groups, Bento info cards — Weather, Poetry, Pomodoro, To-Do, Now Playing — instant search, all apps, power menu), resident taskbar **Sticky Notes** (on the left by default, configurable in Studio, `Win+Alt+N` global hotkey, 12 theme-matched colors, floating desktop sticky notes with drag/resize/fold/always-on-top, mouse selection/caret, rich-text formatting & live Markdown, automatic migration from legacy `nativebar-note.txt`), taskbar **Pomodoro countdown pill** (vector tomato icon + live `MM:SS`, click to start/pause, toggleable in Studio), Quick Settings (Wi-Fi, Bluetooth, Volume & mixer, Brightness, Media SMTC, split 3-mode AutoDark tile), Calendar & Notifications with Lunar calendar & Do Not Disturb.
  - **Taskbar context menus**. Right-click an app icon or an empty area of the taskbar. Hovering or using the arrow keys highlights the entire row in the taskbar’s accent color. Hovering over a window’s × inverts the button colors while keeping the row highlighted. The highlight and check marks follow the taskbar theme even when the menu has its own light or dark background, adjusting for contrast as needed.
  - **Notification previews**. When a long shared opening would make messages from the same app look identical, the calendar shortens it with an ellipsis so you can see where the messages differ. Each notification stays separate.
  - **Mainland China holidays**. In Simplified Chinese, the calendar marks days off with a light red background and 休, and make-up workdays with a gray 班. Select a date for details. NativeBar includes the 2024–2027 schedules, checks [official notices](https://www.gov.cn/zhengce/zuixin/) daily and keeps verified schedules offline. [Updates and caching](docs/calendar-days.md)
  - **Using Start**. In the power row and the Win+X menu, **Sign out** follows **Lock** and asks for confirmation. Type an app name or choose All apps. Use ↑/↓ to select, Enter to open and Esc to go back. Start uses registered app IDs for packaged apps it recognizes, so pins keep working across updates. These pins omit “Open file location”. Pinned apps and groups automatically adjust faint monochrome icons for light and dark backgrounds. Color logos keep their original colors. On short screens, scroll the cards with the wheel or Page Up / Page Down. Weather shows observation times for the selected city and displays cached data for up to 24 hours.
  - **Weather and air quality**. NativeBar sends the selected city's coordinates to [Open-Meteo](https://open-meteo.com/en/docs). If the forecast fails, it requests a three-hour forecast from [wttr.in](https://github.com/chubin/wttr.in). No API key is needed.
  - **Mainland China AQI**. NativeBar queries [China National Environmental Monitoring Centre (CNEMC)](https://www.cnemc.cn/sssj/) by city and shows the nearest valid station within 25 km of the selected coordinates. The station name and its Beijing-time observation hour appear separately from the weather timestamp. This reading can differ from the city average. If no station report under two hours old is available, `CN AQI ≈` estimates the [HJ 633–2026](https://www.mee.gov.cn/ywgz/fgbz/bz/bzwb/jcffbz/202602/t20260225_1144441.shtml) index from adjacent hourly [CAMS model values via Open-Meteo](https://open-meteo.com/en/docs/air-quality-api). Other locations show US AQI. A dash means no air data is available.
  - **Poetry** picks a random entry from the offline collection each time you open Start, skipping the last poem shown. Use the refresh button to see another poem while the menu is open.
  - **Sticky Notes** support click-to-caret, drag/double-click/triple-click selection, Shift/Ctrl navigation, selection-aware `Ctrl+C`/`Ctrl+X`/`Ctrl+V`, an in-window right-click context menu, per-note text undo/redo (`Ctrl+Z`/`Ctrl+Y`), minimalist inline formatting (`B`/`I`/`U`/`S`/Highlight + floating selection bar, `Tx` clear and `MD` cheatsheet), and live Markdown rendering (`# ` heading, `[] ` / `[x] ` interactive checkboxes, `- ` bullet, `1. ` numbered, `> ` quote, and `` `code` ``). Notes save about 250 ms after you stop typing. If loading or saving fails, click the message above the notes list to retry. Edits, pastes and checklist conversions leave the original text intact if the title would exceed 80 characters or the body would exceed 4,000 characters, including Markdown markers. When space runs short, the taskbar temporarily hides Pomodoro first, then Notes. Your preferences stay unchanged and `Win+Alt+N` still opens Notes.
  - **Export notes**. In the notes list, click **Export** next to Search and choose a folder. Each note becomes a separate UTF-8 Markdown file (`.md`), including notes hidden by search or color filters. Filenames use the title or, for untitled notes, the note ID. If a name is taken, NativeBar adds a number and keeps the existing file.
  - **Notes opacity**. In Studio → Appearance → Translucency, adjust **Notes Panel** and **Desktop Notes** separately. Both range from 55% to 100% opacity and default to 100%. The desktop slider applies to all floating notes. The quick presets leave both values unchanged. Windows High Contrast keeps both surfaces opaque.
  - **Saving and updating**. Studio combines edits made during a save. If a save fails, retry or discard the draft. Setup waits for pending writes. After a timeout, check Studio and your note before retrying the update. Use the installer home screen to resume a paused installation.
  - **Window management & tray**: DWM live window previews (with media/thumbbar controls), Jump Lists, OLE drag-and-drop onto taskbar buttons, dynamic 3-state system tray routing (`Bar` / `Overflow` / `Hidden`), Win+X menu.
  - **NativeBar Studio**: compact 6-tab visual settings window built on `nativebar-ui` (Appearance & Glass, Layout, Start & Clock, System Tray, Shortcuts, System) with progressive disclosure drawers, unified Location setting (shared by AutoDark Sunrise/Sunset and Start Menu Weather), undo stack (`Ctrl+Z`), inline shortcut recorder with conflict Replace/Swap, Chinese & English language switcher, and plain-language crash recovery status.
- **`nativebar-ui`** (`crates/nativebar-ui`): shared native Direct2D/DirectWrite design system with 3-tier WCAG AA/AAA tokens, layout primitives, analytic springs, focus tree, reusable widgets, and headless DIB/PNG/contrast audit helpers.
- **`NativeBarHost`** (`apps/host`): minimal crash-recovery watchdog exposing the `Local\NativeBar-host-heartbeat` mutex that keeps `NativeBar` alive and restores the stock Windows taskbar if needed.
- **`nativebar-common`** (`common`): shared Win32 helpers, i18n (English & Simplified Chinese), styles, 3-mode `autodark`, `.nbprofile` snapshots & tray rules (`profile`), `ipc`, shortcuts, audio, Bluetooth, and DirectWrite text rendering.
- **`NativeBar-Admin`** (`src`): single-file offline Installer & 15-Min Sandbox Trial Hub (GUI built on `nativebar-ui` + CLI) embedding `NativeBar.exe` and `NativeBarHost.exe`, with a collapsible System Touch Audit.

## Styles

| Normal | Dock | Win11 Light | Win11 Dark |
|---|---|---|---|
| ![Normal](docs/screenshots/styles/normal.webp) | ![Dock](docs/screenshots/styles/dock.webp) | ![Win11 Light](docs/screenshots/styles/win11-light.webp) | ![Win11 Dark](docs/screenshots/styles/win11-dark.webp) |

## Build from source

Requires Rust 1.95+ (edition 2024) on Windows x64/ARM64.

```powershell
# Build both self-contained installers in target\release with NativeBar.exe and NativeBarHost.exe embedded
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1

# Run clippy (-D warnings) and all unit/integration tests
powershell -ExecutionPolicy Bypass -File scripts\check.ps1

# Verify ADR-0002 deep-module thresholds (800 soft warn / 1200 hard limit) and crate layering
python -X utf8 scripts/check-adr-lines.py
```

## Try / Install / Uninstall

### Current user (recommended)

Double-click **`NativeBar-Setup.exe`** in File Explorer. This standalone offline installer runs without administrator rights. Before installation, choose a 15-minute sandbox trial or install directly. The trial restores the Windows taskbar on expiry. Choose **Keep Settings & Install** to carry trial changes over.

Run the same EXE again to update, repair, pause, resume or uninstall. It recognizes existing ZIP installations under `%LOCALAPPDATA%\Programs\NativeBar`. If one of `NativeBar.exe` and `NativeBarHost.exe` is missing, choose **Hot-Update Now** to restore the pair and keep your settings. Uninstall keeps settings and notes. If interrupted, reopen the EXE under the same account and choose recovery. Build output is `target\release\NativeBar-Setup.exe`.

**Sign-in startup** Both installers schedule `NativeBar.<SID>` and `NativeBarHost.<SID>` for the current user with standard privileges and no trigger delay. Updating or repairing an older installation removes its Run entries only after both tasks pass verification. If registration fails, Setup cleans up partial tasks and uses `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` for both programs. Manually disabled tasks stay disabled. Setup stops if it cannot verify existing tasks. The bar still waits for Explorer to be ready before appearing.

### Optional ZIP and scripts

Extract `NativeBar-user.zip` and run `Install.cmd` to install or update. Use `Preview.cmd` to check the destination and machine installation conflicts. `Uninstall.cmd` removes the user copy and keeps preferences. From source, run `scripts\package-user.ps1` to build the ZIP, or use the following commands to preview, install or update, and uninstall respectively.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 nativebar -DryRun
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 nativebar
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\update-plugin.ps1 nativebar -Uninstall
```

The script uses the same directory and sign-in method as the EXE. It requests no administrator privileges. An existing machine installation or conflicting logon tasks block the operation. To migrate, remove the old copy once with its original setup and keep preferences. This may require administrator approval. After an interrupted update, keep the directory and backups and rerun the script for recovery.

### Legacy machine setup and trial

`target\release\NativeBar-Admin.exe` still requires administrator privileges and installs to Program Files.

```powershell
# 15-minute zero-registry sandbox trial (leaves registry, Program Files, and Task Scheduler untouched)
NativeBar-Admin try
NativeBar-Admin try 20
NativeBar-Admin try --resume
NativeBar-Admin try --stop

# Permanent install, preview, and uninstall
NativeBar-Admin install nativebar --yes
NativeBar-Admin update nativebar
NativeBar-Admin install nativebar --dry-run --json
NativeBar-Admin uninstall nativebar
NativeBar-Admin recover
```

When a trial expires, Setup keeps its profile. Use `try --resume` to open Studio with the same settings for another 15 minutes. An active trial keeps its original deadline. After an interrupted save, `try --stop` retains the profile. Review the saved settings and confirm them in Setup before installing, or explicitly discard the trial.

If Setup reports an interruption, sign in as the same desktop user and choose recovery in Setup or run `NativeBar-Admin recover`. Recovery rolls back an unverified replacement, finishes cleanup after verification, or completes an interrupted uninstall. It never repeats optional settings deletion. Leave the temporary `NativeBar.staging` directory, `NativeBar*.previous` backups and `NativeBar` records (`.preparing`, `.recovery`, `.committed`) in Program Files until recovery finishes.

> [!WARNING]
> `NativeBar` hides the native Windows taskbar while running. Stopping the sandbox trial or uninstalling restores the stock Windows taskbar automatically.

## Studio settings and trials

- During a Studio session, `Ctrl+Z` restores up to 12 successful configuration edits.
- The clock follows Windows by default. Toggling seconds changes only NativeBar.
- Trial settings, tasks and focus counts use a separate profile. Windows taskbar pins are read-only during trials. Pins with no shortcut file may be absent. After sleep, overdue tasks keep their original reminder time and the focus timer accounts for elapsed time.

### Windows modes

Open **NativeBar Studio → System → Windows modes**. Lite mode and Standalone Shell are off by default. You can enable and restore them independently. The result appears at the bottom of Studio for three seconds. After a successful change, sign out and back in. Trials and previews cannot change them. Profiles, factory reset and Ctrl+Z leave them alone.

**Lite mode** requires administrator approval and affects all users. For a per-user installation, approve UAC with the installing account. It disables the [Windows Search interface](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-search#disablesearch), [File Explorer window preloading](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-fileexplorer#disablefileexplorerprelaunch) and [Widgets](https://learn.microsoft.com/en-us/windows/client-management/mdm/policy-csp-newsandinterests#allownewsandinterests). Policy support varies by build. Search requires Windows 11 22H2 or later and preloading requires 24H2 build 26100.8099 or later. NativeBar leaves WebView2 and input services installed and does not force system processes to exit. Some processes may still run.

Both Enable and Restore request elevation. Windows decides whether to show a UAC prompt. If Windows blocks elevation (5), ask your administrator to check the elevation policy. **Read access restricted** means your account can read the backup but cannot verify all policies. **Restore** remains available.

The first change commits all three policies together with their previous values in `HKLM\SOFTWARE\NativeBar\LiteMode`. **Restore** on the Lite mode row reinstates those values, including absence, while preserving subsequent external changes. Restore before uninstalling.

**Native Start menu** is an optional Windows 11 setting, off by default. With Lite mode on, select **Enable** on that row without an additional UAC prompt. It hides the [Recommended or Recent section](https://www.elevenforum.com/t/add-or-remove-recommended-section-on-start-menu-in-windows-11.21508/), [recently added apps](https://www.elevenforum.com/t/add-or-remove-recently-added-apps-on-start-menu-in-windows-11.1157/) and [personalized tips](https://winhancesoftware.org/docs/features/customizations/start-menu/) for your account where supported by the Windows build and Start layout. NativeBar Start and recent file preferences for File Explorer and Jump Lists stay unchanged. This does not prevent `StartMenuExperienceHost.exe` from preloading or guarantee memory savings.

**Native File Explorer** is another optional Windows 11 setting, off by default. With Lite mode on, select **Enable** on that row. No additional UAC prompt is required. File Explorer opens to [This PC](https://support.microsoft.com/en-us/windows/experience/fileexplorer/file-explorer-in-windows) and hides recent files, frequent folders and [cloud content and recommendations](https://support.microsoft.com/en-us/windows/experience/storage-filemanagement/find-your-files-and-apps-in-windows) on Home. It also closes the [Preview](https://www.elevenforum.com/t/show-or-hide-preview-pane-in-file-explorer-in-windows-11.1776/) and [Details](https://www.elevenforum.com/t/show-or-hide-details-pane-in-file-explorer-in-windows-11.1774/) panes. Thumbnails, file history and the current shell stay intact. NativeBar does not restart Explorer or periodically trim memory. Memory savings depend on your Windows build and usage and are not guaranteed.

Both options apply only to your account. Their separate backups are `NativeStart` and `NativeExplorer` under `HKCU\Software\NativeBar\LiteMode`. Restoring machine-wide Lite settings leaves these options in place. Select **Restore** on each active row before uninstalling. NativeBar reinstates previous values, including absence, and preserves subsequent external edits. If you switched panes later, your current pane selection takes precedence.

**Suppress Windows Start and Search** appears below the two Lite mode preferences. Select **Enable** while using Explorer or Standalone Shell. Both modes share one switch. It defaults to off, requires administrator approval and affects all users. Enabling or restoring Lite mode leaves this switch unchanged. Select **Restore** on this row before uninstalling.

This experiment is available on Windows 11 systems with `ShellAppRuntime.exe`. It uses the undocumented `SuppressStartMenu` setting to discourage the runtime from launching Windows Start and Search the next time it starts. Results vary by Windows build. Explorer can still launch both processes, and NativeBar does not terminate them.

**Standalone Shell (experimental)** requires a standard-user installation. Try a separate test account first. Choose **Enable…** on that row and confirm to set `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon\Shell` for the current user. At the next sign-in apps/host starts and supervises the bar and desktop. NativeBar respects existing custom shells and shell policies. Opening folders can still start Explorer. Full Explorer shell extensions are unavailable.

**Shell recovery** appears below Windows modes in Studio → System. Check the current session, next sign-in, protection status and file manager, or copy the rescue command. Choose **Try at next sign-in only…** and confirm for one session. At the next sign-in the Host restores the previous login setting before starting the desktop and bar. Choose **Restore** above to cancel. During a standalone session the footer switches only the current session to Explorer. **Restore** changes the next sign-in.

Restart the bar or desktop separately with confirmation. Restarting the bar clears temporary window groups and tray balloon history but keeps workspace settings and app rules. The desktop waits for file operations to finish before exiting. If protection is paused and both windows are running, choose **Enable protection** to reconnect. Neither reconnecting nor restarting runs startup apps again.

**Wallpaper and Windows Settings**. The standalone desktop loads the current Windows wallpaper in the background. If you see only a solid color after sign-in, press F5 or right-click the desktop and choose **Refresh** to reload it. All displays share one picture, which can also span them. Solid color and High Contrast use the system background color.

Standalone Shell leaves `ShellAppRuntime.exe` off at sign-in. When you open Windows Settings or a recognized packaged app through NativeBar, Host tries to start the runtime without elevation. Opening Arke or a regular desktop program does not request it. Launches from other apps may bypass NativeBar. Host releases only the runtime it started after about five minutes without a new request or a detected packaged app window. Minimized windows count as open.

If **Display settings** or **Personalize** fails to launch or takes longer than four seconds to respond, NativeBar shows one warning. You can still open files. If Settings stays closed, choose **Explorer this session** in the Studio footer, confirm and try again.

**Desktop controls**. Drag icons to grid positions across displays, leaving gaps if desired. Positions survive a temporary monitor disconnect. Right-click the background and choose **View** for auto arrangement, three sizes, This PC, Recycle Bin and Personal folder. Ctrl+wheel resizes icons. Double-click the background to hide or show them. Turning off auto arrangement restores the manual layout. Up to 4,096 positions are saved.

Select multiple items with a rectangle, Ctrl, Shift or Ctrl+A. Use Ctrl+C/X/V to copy, cut and paste, F2 to rename and Ctrl+Shift+N to create a folder. Right-click to create a text file or open a terminal in a folder. New items and pastes go to your personal Desktop. Delete asks for confirmation to recycle. Shift+Delete is unavailable. External file drops copy to your Desktop or the ordinary folder under the pointer. Internal drags only rearrange icons. **Open file location** targets the file or shortcut itself, including items on the public Desktop.

**Startup apps**. Once the desktop and bar are ready, apps/host processes user and machine `Run` entries and both Startup folders without elevation. It supports ordinary `.exe` files on local fixed drives and `.lnk` files pointing directly to them. It checks disabled entries and policies, deduplicates by executable path and arguments, and skips `RunOnce`, common script hosts, installers and elevation shortcuts. Safe Mode or holding Shift during sign-in skips this pass. Windows manages scheduled tasks separately, outside this deduplication.

**Startup diagnostics**. In Shell recovery, choose **Refresh status** and **View startup details** for each source, launch request, failure or skip reason. A launch request confirms only that Windows accepted it. The current supervisor keeps up to 64 entries in memory, without command lines or target paths.

**Shell file manager**. Auto prefers Arke. You can also choose Arke, the system default or a custom local .exe. Choose Default, This PC, Desktop or Downloads for Win+E and optionally open new Arke windows every time. The desktop’s This PC icon always opens This PC. Custom apps receive ordinary folder paths. Windows handles virtual folders for these apps. Arke can select the file in its folder. If launching or selecting fails, NativeBar falls back to the system default, which may leave the item unselected. These preferences apply only in Standalone Shell and leave Windows file associations unchanged.

**Window snapping**. Win+Left/Right tiles the active window on either side. Win+Up maximizes it. Win+Down restores a maximized or tiled window, or minimizes a normal window. Win+Shift+Left/Right moves it between monitors. Win+M minimizes eligible windows in this workspace. Win+Home minimizes other windows. Press it again with the same foreground window to restore that group. Customize or disable these shortcuts in Studio.

Press Win+Z for equal halves, 70/30, 30/70, thirds, a large left pane with two stacked panes, or quarters. Click a zone or press 1–6 for a layout, arrows for a zone, Enter to apply and Esc to cancel. Drag a resizable window to the sides, top or corners for a preview and release to apply. Drag snapping pauses while an Explorer taskbar is present. Apps can enforce their own size constraints.

**Task View and workspaces**. Press Win+Tab, swipe up or click Task View for previews across monitors in this workspace. Titles remain selectable when live previews are unavailable. Navigate with arrows or Tab, press Enter to activate a window, scroll or use Page Up/Down for more windows and press Esc to exit. Drag a card to a workspace or **New** to move it. Right-click or press Shift+F10 to move a window, show it on all workspaces, assign the app or remove its rule.

Select a tab to switch workspaces. Choose **Workspace…** to rename (F2), change color, reorder or close the active workspace. The Task View button shows the current number. Right-click it for quick actions or scroll over it to switch. Win+Ctrl+D creates a workspace, Win+Ctrl+Left/Right switches, Win+Ctrl+1/2/3 jumps directly and Win+Ctrl+F4 closes the workspace, merging its windows and rules into a neighbor.

Standalone Shell supports up to nine workspaces by minimizing and restoring windows, independently of Windows virtual desktops. Activating a window parked elsewhere follows it to its workspace. Background restores may join the current workspace. Switching prefers the last focused window and leaves windows you minimized alone. After a crash, some windows may remain minimized.

Workspace names, colors, order and up to 128 app rules are stored in `%LOCALAPPDATA%\NativeBar\workspaces.json`. Rules match newly identified windows by full executable path. They never start apps or group unrelated apps by a shared host. Manual moves, all-workspace visibility and focus history last for the current bar session.

**System shortcuts**. Win+S or Win+Q opens app search. Win+A opens Quick Settings, Win+N notifications, Win+P projection, Win+I Settings, Win+Pause system information and Win+U accessibility display settings. Win+1 through Win+9 and Win+0 activate the first ten taskbar buttons. Workspace and panel shortcuts can be changed in Studio.

Win+N also keeps the last 32 classic tray balloons received by the current bar. Identical messages from the same source are deduplicated for six seconds. You can review them in quiet mode. Start menu power prompts default to Cancel. Use Tab or the left and right arrows to choose, then Enter or Space to confirm.

**Failure handling**. apps/host checks the bar and desktop every 15 seconds after startup. If either window stops responding, it checks again every 3 seconds and starts recovery after five consecutive misses for the same window. It tries to restore Explorer for the next sign-in and waits for the bar to save changes. It keeps the NativeBar desktop until Explorer’s desktop and visible taskbars respond. If the bar fails to close, apps/host asks before forcing it to exit, which can lose unsaved notes. Choosing **No** opens Task Manager and waits for the bar to exit. If Explorer does not take over after two attempts, choose **Retry** or **Cancel** to open Task Manager.

**Hot updates in Standalone Shell**. Run the new `NativeBar-Setup.exe` as the current user and choose **Hot-Update Now** or **Hot-Update / Repair**. No sign-out or shell change is needed when the installed Host supervises both windows and supports separate restarts. Setup refreshes the bar and then the desktop. Each may disappear briefly. The new Host checks both windows before taking over from the old Host. Setup confirms that the same windows are responsive under the new supervisor before committing. Windows Settings may briefly lose its runtime during the switch. Your sign-in choice and startup entries stay unchanged.

If Setup cannot confirm a restart, finish pending saves and desktop file operations before retrying. After a rollback, a window already refreshed may still be running the new version. Check protection in Studio's shell recovery center and retry the hot update. Reopen Setup for recovery if interrupted.

**Recovery**. Choose **Restore** on the Standalone Shell row and sign out and back in before pausing, removing, updating via ZIP scripts or repairing a missing executable. Use this route for older Hosts without restart support too. If startup times out or a child crashes, apps/host tries to revert the change and launch Explorer. If Studio is inaccessible, press Ctrl+Shift+Esc, choose **Run new task**, run `"%LOCALAPPDATA%\Programs\NativeBar\NativeBarHost.exe" --restore-shell` without elevation and sign out and back in. Run `explorer.exe` separately for temporary desktop access. Keep the installation directory intact.

## NativeBar permissions

NativeBar starts with standard user privileges by default, including after upgrading from a version that always requested administrator privileges. Machine installation, Lite mode policy changes and changes to **Suppress Windows Start and Search** require administrator approval.

If clicks on an elevated app's tray icon do not work, open **NativeBar Studio → System → Advanced & Reset → Run as administrator**. Windows may ask for approval. The setting applies at the next sign-in and persists across updates. Leave it off for better compatibility with screen capture and drag-and-drop from standard apps.

This switch requires the machine installation's NativeBar logon task. Per-user installations and sandbox trials always run with standard privileges. Profiles and factory resets leave this setting unchanged.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE).
