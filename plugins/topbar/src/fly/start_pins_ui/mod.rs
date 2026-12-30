//! topbar flyouts: Start pinned-page layout, drag-and-drop sorting, open Pinned Group overlay, and inline rename.
//! (split out of fly.rs and start.rs to keep module boundaries clean).

use super::*;

pub(super) const PIN_H: i32 = 86;
pub(super) const GROUP_COLS: usize = 4;
pub(super) const GROUP_CARD_W: i32 = 400;
pub(super) const GROUP_TITLE_H: i32 = 48;
pub(super) const GROUP_ANIM_MS: f32 = 140.0;
pub(super) const TILE_GLIDE_MS: f32 = 220.0;
pub(super) const CARET_TIMER_ID: usize = 9;
const START_PIN_ICON_PX: i32 = 32;

/// Physical icon sizes for Start menu pin tiles at a given DPI scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::fly) struct StartIconSizes {
    pub(in crate::fly) pin: i32,
}

pub(in crate::fly) fn start_icon_sizes_at(scale: f32) -> StartIconSizes {
    StartIconSizes { pin: ((START_PIN_ICON_PX as f32 * scale).round() as i32).max(1) }
}

pub(in crate::fly) fn start_icon_sizes() -> StartIconSizes {
    start_icon_sizes_at(display_scale())
}

/// Physical pin icon size for the Bento Pinned Apps grid given `pin_rows` and DPI `scale`.
pub(in crate::fly) fn bento_pin_icon_px_at(pin_rows: usize, scale: f32) -> i32 {
    let icons = start_icon_sizes_at(scale);
    let cap = match pin_rows {
        1 | 2 => 34,
        3 => 28,
        _ => 24,
    };
    icons.pin.min(((cap as f32 * scale) as i32).max(1))
}

pub(in crate::fly) fn bento_pin_icon_px(pin_rows: usize) -> i32 {
    bento_pin_icon_px_at(pin_rows, display_scale())
}

/// Physical 2x2 mini-icon size inside a Bento Pinned Folder tile for a given `pin_px` and DPI `scale`.
pub(in crate::fly) fn bento_folder_mini_px_at(pin_px: i32, scale: f32) -> i32 {
    let s = |v: i32| ((v as f32 * scale) as i32).max(1);
    let box_sz = (pin_px + s(8)).clamp(s(38), s(46));
    let pad = s(4);
    let gap = s(2).max(1);
    ((box_sz - pad * 2 - gap) / 2).max(s(10))
}

pub(in crate::fly) fn bento_folder_mini_px(pin_px: i32) -> i32 {
    bento_folder_mini_px_at(pin_px, display_scale())
}

#[derive(Clone, Copy)]
pub(super) struct OpenPinGroup {
    pub(super) idx: usize,
    pub(super) from: RECT,
    pub(super) t0: std::time::Instant,
    pub(super) scroll_row: usize,
    pub(super) sel: usize,
    pub(super) kbd_sel: bool,
}

#[derive(Clone)]
pub(super) struct GroupRename {
    pub(super) buf: String,
    pub(super) cursor: usize,
    pub(super) anchor: usize,
    pub(super) dragging: bool,
}

impl GroupRename {
    pub(super) fn sel_range(&self) -> (usize, usize) {
        let len = self.buf.chars().count();
        let (a, c) = (self.anchor.min(len), self.cursor.min(len));
        (a.min(c), a.max(c))
    }

    pub(super) fn has_sel(&self) -> bool {
        let (lo, hi) = self.sel_range();
        lo < hi
    }

    pub(super) fn delete_sel(&mut self) -> bool {
        let (lo, hi) = self.sel_range();
        if lo >= hi {
            return false;
        }
        let (lb, hb) = (char_byte_idx(&self.buf, lo), char_byte_idx(&self.buf, hi));
        self.buf.drain(lb..hb);
        self.cursor = lo;
        self.anchor = lo;
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum PinDragSrc {
    Top(usize),
    Member { group: usize, member: usize },
}

#[derive(Clone, Copy)]
pub(super) struct PinDrag {
    pub(super) src: PinDragSrc,
    pub(super) down: (i32, i32),
    pub(super) cur: (i32, i32),
    pub(super) active: bool,
    pub(super) dirty: bool,
}

thread_local! {
    pub(super) static OPEN_PIN_GROUP: Cell<Option<OpenPinGroup>> = const { Cell::new(None) };
    pub(super) static GROUP_RENAME: RefCell<Option<GroupRename>> = const { RefCell::new(None) };
    pub(super) static PIN_DRAG: Cell<Option<PinDrag>> = const { Cell::new(None) };
    pub(super) static TILE_GLIDE: RefCell<HashMap<String, (f32, f32, std::time::Instant)>> = RefCell::new(HashMap::new());
    pub(super) static CARET_ON: Cell<bool> = const { Cell::new(true) };
}

pub(super) fn lock_pins() -> std::sync::MutexGuard<'static, crate::start_pins::PinLayout> {
    PIN_LAYOUT.lock().unwrap_or_else(|e| e.into_inner())
}

/// Pin fixtures, wheel tests and real panel tests all touch the same process-wide layout.
/// Keep the lease through teardown and restore the snapshot even on assertion failure.
#[cfg(test)]
pub(super) fn pin_test_guard() -> impl Drop {
    static LOCK: Mutex<()> = Mutex::new(());
    struct Fixture {
        _lease: std::sync::MutexGuard<'static, ()>,
        saved: crate::start_pins::PinLayout,
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let mut pins = lock_pins();
            *pins = std::mem::take(&mut self.saved);
            start::reset_pin_fixture();
            PINNED_GEN.set(PINNED_GEN.get().wrapping_add(1));
        }
    }
    let lease = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    start::reset_pin_fixture();
    Fixture { _lease: lease, saved: lock_pins().clone() }
}

pub(super) struct CatalogGuard(std::sync::MutexGuard<'static, std::sync::Arc<Vec<AppEntry>>>);

impl std::ops::Deref for CatalogGuard {
    type Target = Vec<AppEntry>;
    fn deref(&self) -> &Self::Target { &self.0 }
}

#[cfg(test)]
impl std::ops::DerefMut for CatalogGuard {
    fn deref_mut(&mut self) -> &mut Self::Target { std::sync::Arc::make_mut(&mut self.0) }
}

pub(super) fn lock_apps() -> CatalogGuard {
    CatalogGuard(APPS.lock().unwrap_or_else(|e| e.into_inner()))
}

pub(in crate::fly) fn apps_arc() -> std::sync::Arc<Vec<AppEntry>> {
    std::sync::Arc::clone(&lock_apps().0)
}

pub(super) fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

pub(super) fn default_group_name() -> &'static str {
    t!(
        "Новая группа",
        "New group", ar: "مجموعة جديدة",
        ja: "新しいグループ",
        pt: "Novo grupo",
        zh: "新建分组",
        cs: "Nová skupina",
        es: "Nuevo grupo",
        de: "Neue Gruppe",
        fr: "Nouveau groupe",
        tr: "Yeni grup",
        tw: "新群組",
        ko: "새 그룹", uk: "Нова група", pl: "Nowa grupa"
    )
}

mod drag;
mod drag_drop;
mod group;
mod names;
mod rename;

pub(in crate::fly) use names::{app_name_for_path, warm_pin_names};
pub(in crate::fly) use group::{activate_pin_item, activate_pin_group_sel, char_byte_idx, close_pin_group, end_group_rename_drag, group_card_rect, group_member_rect, group_title_rect, group_visible_rows, launch_path, move_pin_group_sel, open_group_snapshot, open_group_snapshot_for_h, scroll_pin_group};
pub(in crate::fly) use rename::{commit_group_rename, handle_group_rename_char, handle_group_rename_key, handle_group_rename_move, start_group_rename};
pub(in crate::fly) use drag::{cancel_pin_drag, clear_tile_glide, drag_crossed, group_member_glide_key, live_pin_drag, pin_drop_preview, pin_item_glide_key, sync_start_after_pin_change, tile_glide_offset};
pub(in crate::fly) use drag_drop::finish_pin_drag;
