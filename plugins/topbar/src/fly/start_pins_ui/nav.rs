//! Start menu keyboard navigation and app/pin activation.

use super::*;
use super::all_list::{NavDir, nav_items, next_start_sel, scroll_target_for_sel};
use super::grouped::grid_neighbor;
use super::layout::{pin_tile_rect, start_vp_h, visible_pin_count};
use super::rename::cancel_group_rename;

/// Starting entry for an arrow press. With nothing chosen yet, Down/Right selects the first item and Up/Left the last.
/// SEL=0 is only a default-Enter slot, not a prior selection: treating it as one made the first Down jump to item 2.
pub(super) fn navigation_origin(chosen: bool, selected: usize, total: usize, wp: usize) -> usize {
    if chosen {
        selected.min(total - 1)
    } else if matches!(wp as u16, VK_DOWN | VK_RIGHT) {
        0
    } else {
        total - 1
    }
}

pub(in crate::fly) fn move_start_sel(w: i32, wp: usize) -> bool {
    let dir = match wp as u16 {
        VK_UP => NavDir::Up,
        VK_DOWN => NavDir::Down,
        VK_LEFT => NavDir::Left,
        VK_RIGHT => NavDir::Right,
        _ => return false,
    };
    let layout = start_layout(w);
    let items = nav_items(&layout.nodes, layout.pin_count);
    let total = items.len();
    if total == 0 { return false; }
    let was_chosen = CHOSEN.get();
    let cur = navigation_origin(was_chosen, SEL.get(), total, wp);
    let Some(next) = next_start_sel(
        &items, cur, dir, layout.pin_count, layout.recent_count, layout.horizontal_recent, layout.all_cols,
    ) else { return false; };
    let next = if was_chosen { next } else { cur };
    let next = if was_chosen && layout.all_grid && layout.grouped_grid && cur >= layout.pin_count + layout.recent_count {
        grid_neighbor(&layout, cur, wp).unwrap_or(next)
    } else { next };
    SEL.set(next);
    CHOSEN.set(true);
    let next_sy = scroll_target_for_sel(&layout.nodes, layout.pin_count, next, SCROLL_Y.get(), start_vp_h(), layout.content_h);
    SCROLL_Y.set(next_sy);
    true
}
pub(in crate::fly) unsafe fn activate_start_sel(w: i32) -> bool {
    let query_empty = QUERY.with_borrow(|q| q.is_empty());
    let pin_count = visible_pin_count(query_empty);
    let sel = SEL.get();
    if sel < pin_count {
        activate_pin_item(w, sel)
    } else {
        launch(sel - pin_count)
    }
}

pub(in crate::fly) unsafe fn launch_path(path: &str) {
    let store_name = lock_apps().iter().find(|a| a.path_str.eq_ignore_ascii_case(path) && a.is_store).map(|a| a.name.clone());
    if let Some(name) = store_name {
        bump_name(&name);
    }
    launch_from_start(&wide(path));
}

pub(super) unsafe fn activate_pin_item(w: i32, idx: usize) -> bool {
    let item = lock_pins().items.get(idx).cloned();
    match item {
        Some(crate::start_pins::StartItem::App(path)) => {
            launch_path(&path);
            true
        }
        Some(crate::start_pins::StartItem::Group { .. }) => {
            let from = pin_tile_rect(w, idx).unwrap_or_else(|| r(w / 2 - 44, list_y(), w / 2 + 44, list_y() + PIN_H));
            open_pin_group_at(idx, from);
            false
        }
        None => false,
    }
}

/// Opens the Pinned Group card for pin `idx`, growing from `from` (the clicked tile or row). Shared by every style
/// that can open a group card, including Win7, where the card grows out of the group's left-column row.
pub(in crate::fly) unsafe fn open_pin_group_at(idx: usize, from: RECT) {
    close_start_letters();
    OPEN_PIN_GROUP.set(Some(OpenPinGroup { idx, from, t0: std::time::Instant::now(), scroll_row: 0, sel: 0 }));
    reset_start_wheel();
    cancel_group_rename(FH.get());
}
