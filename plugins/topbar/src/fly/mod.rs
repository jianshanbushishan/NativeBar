// Own flyouts instead of the stock Windows ones: Start (search + all apps + power), Wi-Fi, volume, battery
// (+ brightness), calendar. One popup window; what it shows depends on `Kind`.
mod appicons;
mod app_search;
mod start;
mod start_pins_ui;
mod radio;
mod bt;
mod cal_keys;
mod cal_wheel;
mod calendar;
mod cal_clock;
mod cal_cd_input;
mod cal_todo_input;
mod tiles;
pub(crate) mod menus; // the bar's right-click menu; its labels are shown in the settings' Bar menu page too
mod admin;
mod uninstall;
pub(super) use admin::Launcher;
pub(crate) use admin::diff_user_label;
mod draw;
mod hover;
mod reads;
mod actions;
mod actions_panel;
mod layout;
mod menu_keys;
mod notes_panel;
mod open; mod own_click;
mod panel;
mod panel_keys;
mod pos;
mod start_bento;
mod start_popovers;
mod state;
mod sync;
mod wheel;
mod wnd;
mod wnd_key;
mod wnd_mouse;
#[cfg(test)]
mod tests;
use actions::*;
use actions_panel::launch_from_start;
use hover::*;
use layout::*;
use open::*;
pub(crate) use open::preview_start_settings;
use panel::*;
use pos::*;
use pos::ORDER; // ours, not the bar's of the same name
use state::*;
use sync::*;
use wheel::*;
use wnd::{proc, unfocused_unwatch, unfocused_watch};
pub(crate) use wnd::on_external_foreground;
pub use panel::{close, close_now, init, preview_start, toggle, toggle_click};
pub(crate) fn request_new_note() { notes_panel::request_open_new(); }
pub(crate) use panel::{refresh_open_opacity, sweep_ghost};
pub(crate) use pos::{move_menu, move_to_bar};
pub use state::{MItem, sleep_now};
pub(crate) use state::active_hwnd;
pub(crate) use sync::{brightness_changed, bt_changed, radios_changed, wifi_changed};
use reads::ReadSlot;
use appicons::*;
pub(crate) use start::*;
use radio::*;
use bt::*;
use start_pins_ui::*;
use calendar::*;
use cal_clock::*;
use tiles::*;
pub(crate) use menus::*;
use draw::paint; // ours, not the bar's of the same name
use super::*;
use std::collections::{HashMap, HashSet};
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering::{Acquire, Relaxed, Release}},
};
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Quick,
    Wifi,
    Bt,
    Cal,
    Start,
    Notes,
    Menu, // right-click menu of the bar
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    VolSlide,
    Outputs,
    Mixer, // the button after the volume slider: Windows' volume mixer, one slider per app
    BrightSlide,
    Mute,
    WifiSwitch,
    WifiScan, // look for networks again
    Tile(u8),
    WifiMore,
    NightMenu, // the night light tile's arrow: a menu of the filter's strengths
    AutoDarkSettings, // the AutoDark tile's arrow: opens WinRust Studio at the AutoDark card
    BtMore,
    BtSwitch,
    BtScan,
    BtDev(usize),
    BtOff(usize),
    Net(usize),
    NetOff(usize), // Disconnect of network i
    Ctx(u8), // an item of the Wi-Fi panel's right-click menu
    Settings(&'static str),
    Menu(u8),
    MenuClose(u8), // the × of a closable menu row
    MenuHead, // the menu's header when the caller gave it an action (#713)
    CalPrev,
    CalNext,
    CalToday,
    CalDay(i32), // a day counted from the shown month's 1st, the grey days around it too
    Note(u32), // dismiss this notification
    NoteOpen(u32), // read it in full (#339)
    NoteClear,
    NoteCollapse,
    NoteDnd,
    TodoScope,
    TodoAddToggle,
    TodoInput,
    TodoDraftRem,
    TodoAdd,
    TodoRow(u64),
    TodoToggle(u64),
    TodoRemind(u64),
    TodoLinkPomo(u64),
    PomoUnlink(u64),
    TodoDelete(u64),
    RemBackdrop,
    RemPopover,
    RemDatePreset(u8),
    RemDateStep(i16),
    RemTimeQuick(u8),
    RemHourStep(i8),
    RemMinStep(i8),
    RemHourBox,
    RemMinBox,
    RemCancel,
    RemClear,
    RemApply,
    PomoToggle,
    PomoReset,
    PomoMode(u8),
    CdToggleAdd,
    CdPickSelected,
    CdTargetJump,
    CdInput,
    CdAdd,
    CdDelete(u64),
    CdJump(i32, i32, i32),
    StartAll,
    StartPinPage(i8), // -1 prev, +1 next
    StartPinDot(usize),
    StartWeatherCity,
    StartCityBackdrop,
    StartCityPopover,
    StartCityInput,
    StartCitySearch,
    StartCityPick(usize),
    StartPoemNext,
    StartPoemCopy,
    StartPoemNote,
    NotesNew,
    NotesRetry,
    NotesSearchToggle,
    NotesSearchInput,
    NotesFilterAll,
    NotesFilterColor(u8),
    NotesOpen(u64),
    NotesPin(u64),
    NotesCopy(u64),
    NotesDelete(u64),
    NotesUndo,
    NotesToggleAllDesktop,
    NotesBack,
    NotesTitleInput,
    NotesBodyInput,
    NotesUndoText,
    NotesRedoText,
    NotesFormat(u8),
    NotesClearFormat,
    NotesMdHintToggle,
    NotesSetColor(u8),
    StartThemeToggle, // opens/closes the 12-theme swatch popover in Start footer
    StartThemePick(usize),
    StartThemeBackdrop,
    StartThemePopover, // absorbs clicks inside the 12-theme popover without dismissing
    StartLightDark,
    StartOpenSettings,
    StartPinGroupClose,
    PinItem(usize), // top-level Pinned Start App or Pinned Group index
    PinGroupBackdrop, // dimmed area behind an open Pinned Group card
    PinGroupCard, // empty area inside an open Pinned Group card
    PinGroupTitle, // editable group title inside an open Pinned Group card
    PinGroupMember(usize), // member tile inside an open Pinned Group card
    Power(u8),  // 0 lock, 1 sleep, 2 restart, 3 shut down, 4 hibernate
    PowerGo(u8), // the question that follows a power button: yes
    PowerNo,     // ...and no
    Media(u8),  // quick settings' player: 0 previous, 1 play / pause, 2 next
}
struct Net {
    ssid: String, // the label shown: unique per SSID, see ssid_label
    raw: Vec<u8>, // the SSID bytes themselves: identity, and what a new profile's SSID block needs
    q: i32,
    secure: bool,
    profile: Option<String>,
    connected: bool,
    auth: i32,
    g: windows_sys::core::GUID, // the adapter that sees it
    adapter: String, // connected and several adapters: the name of the one in use (#1572)
    ways: Vec<Way>, // the adapters that see it and are not connected to it
    conn: Option<Conn>,
}
/// The adapter to disconnect for the Disconnect action on network `i`: only that network's adapter,
/// never every Wi-Fi adapter (a second adapter may carry another connection, #1335).
fn disconnect_target(nets: &[Net], i: usize) -> Option<windows_sys::core::GUID> {
    nets.get(i).map(|n| n.g)
}
struct Conn {
    ssid: String,
    raw: Vec<u8>,
    auth: i32,
    q: i32,
    rx: u32, // Mbps
    tx: u32,
    phy: &'static str,
}
pub static PREVIEW: AtomicBool = AtomicBool::new(false); // `--preview`: stays open without focus
const READS_READY: u32 = WM_APP + 1;
const WIFI_CHANGED: u32 = WM_APP + 2;
const BRIGHTNESS_CHANGED: u32 = WM_APP + 3;
const RADIOS_CHANGED: u32 = WM_APP + 4;
const BT_CHANGED: u32 = WM_APP + 5;
static BT_NOTE: Mutex<Option<String>> = Mutex::new(None);
static READ_TARGET: AtomicIsize = AtomicIsize::new(0);
const ICON_TIMER: usize = 7; // icons that finished loading are shown together, not with a repaint each
const RECLAIM_TIMER: usize = 8; // reclaims focus from stock Start when it briefly steals activation
const WM_APP_APPS: u32 = WM_APP + 21;
const GRID_H: i32 = 82;

const EN_CHARS: [char; 33] = [
    'q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p', '[', ']', 'a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l', ';', '\'', 'z', 'x', 'c', 'v', 'b', 'n', 'm', ',', '.', '`',
];
const RU_CHARS: [char; 33] = [
    'й', 'ц', 'у', 'к', 'е', 'н', 'г', 'ш', 'щ', 'з', 'х', 'ъ', 'ф', 'ы', 'в', 'а', 'п', 'р', 'о', 'л', 'д', 'ж', 'э', 'я', 'ч', 'с', 'м', 'и', 'т', 'ь', 'б', 'ю', 'ё',
];

/// The same keys typed in the other layout: "сркщьу" -> "chrome", "ntktuhfv" -> "телеграм".
fn flip_layout(q: &str) -> String {
    q.chars()
        .map(|c| EN_CHARS.iter().position(|&x| x == c).map(|i| RU_CHARS[i]).or_else(|| RU_CHARS.iter().position(|&x| x == c).map(|i| EN_CHARS[i])).unwrap_or(c))
        .collect()
}

// ---------- apps pinned to the Start panel (empty at first; added from right-click menus) ----------

static PIN_LAYOUT: Mutex<crate::start_pins::PinLayout> = Mutex::new(crate::start_pins::PinLayout { items: Vec::new() });

fn wstr(w: &[u16]) -> String {
    String::from_utf16_lossy(&w[..w.iter().position(|&c| c == 0).unwrap_or(w.len())])
}

pub fn is_open(k: Kind) -> bool {
    FLY.get() == Some(k)
}

/// Keep an existing search query and never interrupt an active editor or confirmation.
pub(crate) unsafe fn search_apps() {
    if !is_open(Kind::Start) { toggle(Kind::Start); }
    if is_open(Kind::Start) && app_search::available() && !app_search::showing() {
        app_search::open_search();
        invalidate();
    }
}

/// The panel or menu that is open.
pub(crate) fn open_kind() -> Option<Kind> {
    FLY.get()
}

pub fn has_text_input() -> bool {
    (FLY.get() == Some(Kind::Start) && (app_search::showing() || cal_todo_input::focused() || start_popovers::city_focused() || GROUP_RENAME.with_borrow(|r| r.is_some())))
        || (FLY.get() == Some(Kind::Notes) && notes_panel::has_text_input())
        || (FLY.get() == Some(Kind::Cal) && cal_cd_input::focused())
        || (FLY.get() == Some(Kind::Wifi) && PASS.with_borrow(|pass| pass.is_some()))
}

pub(crate) unsafe fn notes_changed() {
    if is_open(Kind::Notes) {
        invalidate();
    }
}

pub fn any_open() -> bool { FLY.get().is_some() }

/// A flyout is open on the monitor `m`: it keeps the bar there, and only that one.
pub(crate) unsafe fn open_on(m: windows_sys::Win32::Graphics::Gdi::HMONITOR) -> bool {
    current_hwnd().is_some_and(|h| MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) == m)
}

pub(crate) fn current_hwnd() -> Option<HWND> { let h = FH.get(); (!h.is_null() && FLY.get().is_some()).then_some(h) }

pub(crate) fn start_hwnd() -> HWND { START_HW.load(Acquire) as HWND }

pub(super) unsafe fn invalidate() {
    let h = FH.get();
    if !h.is_null() { InvalidateRect(h, null(), 0); }
}

fn start_language_changed() -> bool {
    thread_local! { static LAST_LANG: Cell<Option<winrust_common::Lang>> = const { Cell::new(None) }; }
    let language = lang!();
    LAST_LANG.with(|slot| slot.replace(Some(language)).is_some_and(|old| old != language))
}

/// Direct edits and missed broadcasts share the bar's existing tick.
pub(crate) unsafe fn poll_start_preferences() {
    crate::start_prefs::poll_disk();
    if start_language_changed() {
        clear_tile_glide();
        OVER.set(None);
        if is_open(Kind::Start) {
            resize_state_panel(FH.get(), Kind::Start);
            invalidate();
        }
    }
}

/// The worker published a new snapshot. Update any open Start panel in place.
pub(super) unsafe fn start_preferences_changed() {
    start_bento::invalidate_cache();
    if is_open(Kind::Start) {
        if crate::start_prefs::current().show_weather { crate::weather::trigger_refresh_if_stale(); }
        if crate::start_prefs::current().show_media { crate::quick::refresh_media(); }
        clear_tile_glide();
        OVER.set(None);
        resize_state_panel(FH.get(), Kind::Start);
        invalidate();
    }
}

/// Short status line shown at the bottom of the open panel (Start: "Added to Start: ...").
pub fn note(s: &str) {
    NOTE.set(s.to_string());
}

/// Shared by the projection tile and Win+P.
pub(super) unsafe fn project() {
    AllowSetForegroundWindow(u32::MAX); close_now();
    let _ = std::process::Command::new(winrust_common::launch::system_program("DisplaySwitch.exe")).spawn();
}
