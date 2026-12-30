//! Start is an icon-service client, including in standalone preview.
use super::*;

const START_PREFETCH: usize = 48;

pub(super) fn cached_icon(path: &[u16], px: i32) -> icon_service::Icon {
    icon_service::start_icon(path, APPS_GEN.load(Acquire), px, true)
}

pub(super) fn prefetch_missing(path: &[u16], px: i32) {
    icon_service::start_icon(path, APPS_GEN.load(Acquire), px, false);
}

/// Pinned items may be absent from the catalog. Prioritize visible top-level pins and 2x2 folder
/// preview mini-icons at the exact physical pixel sizes `paint_pins_section` will draw.
pub(super) fn enqueue_missing_icons() {
    let pin_px = bento_pin_icon_px(crate::start_prefs::current().rows());
    let mini_px = bento_folder_mini_px(pin_px);
    let group_px = start_icon_sizes().pin;
    let items = lock_pins().items.clone();
    let mut budget = START_PREFETCH;
    for item in &items {
        if budget == 0 { break; }
        match item {
            crate::start_pins::StartItem::App(path) => {
                prefetch_missing(&wide(path), pin_px);
                budget -= 1;
            }
            crate::start_pins::StartItem::Group { apps, .. } => {
                for mpath in apps.iter().take(4) {
                    if budget == 0 { break; }
                    prefetch_missing(&wide(mpath), mini_px);
                    budget -= 1;
                }
            }
        }
    }
    // Warm full-size icons for folder members with remaining budget so opening a folder is instant.
    for item in &items {
        if budget == 0 { break; }
        if let crate::start_pins::StartItem::Group { apps, .. } = item {
            for mpath in apps {
                if budget == 0 { break; }
                prefetch_missing(&wide(mpath), group_px);
                budget -= 1;
            }
        }
    }
}

pub(super) fn close_start_icons() { icon_service::close_start(); }

pub(super) fn drain_ready_icons() -> bool { icon_service::drain_start(APPS_GEN.load(Acquire)) }
