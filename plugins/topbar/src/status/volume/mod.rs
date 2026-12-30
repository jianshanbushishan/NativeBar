//! UI previews and coalesced requests. All Core Audio access belongs to the watcher.
use super::*;
use std::sync::{Mutex, MutexGuard, mpsc::{SyncSender, TrySendError}};
use windows::core::GUID;

mod state;
mod watch;

use state::VolumeSync;
use watch::spawn_watcher;
pub(crate) use watch::volume_push_ready;

/// Unique Core Audio event context GUID for volume/mute writes made by topbar itself so `OnNotify` does not echo
/// our own UI actions back as external changes while dragging the slider or scrolling the bar.
const TOPBAR_EVENT_CTX: GUID = GUID::from_u128(0x6b94_d5f2_4e1a_4c8b_9a31_7d0e_3f8c_2837);

static HUB: Mutex<VolumeSync> = Mutex::new(VolumeSync::new());

fn hub() -> MutexGuard<'static, VolumeSync> {
    HUB.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn post_volume_read() {
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() {
        unsafe { PostMessageW(bar, VOLUME_READ, 0, 0) };
    }
}

/// Wakeups carry no state. A full one-slot channel already guarantees another
/// worker pass and that pass claims the most recent pending request.
pub(crate) fn poll_volume() {
    thread_local!(static ASK: RefCell<Option<SyncSender<()>>> = const { RefCell::new(None) });
    ASK.with_borrow_mut(|ask| {
        if let Some(tx) = ask && !matches!(tx.try_send(()), Err(TrySendError::Disconnected(_))) { return; }
        *ask = spawn_watcher(VOL.get(), OUTPUT_NAME.with_borrow(Clone::clone));
    });
}

pub(crate) fn read_volume() { poll_volume(); }

pub(crate) fn begin_volume_drag() {
    hub().begin_drag();
    read_volume();
}

pub(crate) fn end_volume_drag() {
    hub().end_drag();
    read_volume();
}

/// Applies a pending volume/output-device update from the Core Audio watcher.
/// Returns `true` if `VOL` or `OUTPUT_NAME` actually changed.
fn take_volume() -> bool {
    let current_vol = VOL.get();
    let snap = OUTPUT_NAME.with_borrow(|name| {
        let mut sync = hub();
        let turn = sync.turn();
        sync.take(turn, current_vol, name)
    });
    let Some(snap) = snap else {
        return false;
    };
    VOL.set(snap.vol);
    OUTPUT_NAME.set(snap.name);
    true
}

/// Handles `VOLUME_READ` on the bar's UI thread: updates bar icon, open Volume/Quick Settings slider, visible OSD,
/// and Dynamic Island immediately.
pub(crate) unsafe fn handle_volume_read(hwnd: HWND) {
    if !take_volume() {
        return;
    }
    repaint_if_changed(hwnd, false);
    if matches!(fly::open_kind(), Some(fly::Kind::Quick)) {
        fly::invalidate();
    }
    if popups::tip_is_osd() {
        popups::repaint_tip();
    }
}

fn preview(vol: (i32, bool), set_level: bool) {
    if hub().request(vol, set_level) { VOL.set(vol); }
    poll_volume();
}

pub(crate) fn set_volume(v: i32) {
    let v = v.clamp(0, 100);
    preview((v, v == 0), true);
}

pub(crate) fn add_volume(delta: i32) {
    let current = VOL.get().0;
    if current < 0 { read_volume(); return; }
    set_volume(current.saturating_add(delta));
}

pub(crate) fn toggle_mute() {
    let (level, mute) = VOL.get();
    preview((level, !mute), false);
}
