//! Start is an icon-service client, including in standalone preview.
use super::*;

const START_PREFETCH: usize = 48;

pub(super) fn cached_icon(path: &[u16], px: i32) -> icon_service::Icon {
    icon_service::start_icon(path, APPS_GEN.load(Acquire), px, true)
}

pub(super) fn prefetch_missing(path: &[u16], px: i32) {
    icon_service::start_icon(path, APPS_GEN.load(Acquire), px, false);
}

/// Pinned items may be absent from the catalog. Prioritize them on open.
pub(super) fn enqueue_missing_icons() {
    if opt(Opt::NoStartPins) != 0 { return; }
    let px = start_icon_sizes().pin;
    for path in lock_pins().all_paths().into_iter().take(START_PREFETCH) {
        prefetch_missing(&wide(path), px);
    }
}

pub(super) fn close_start_icons() { icon_service::close_start(); }

pub(super) fn drain_ready_icons() -> bool { icon_service::drain_start(APPS_GEN.load(Acquire)) }
