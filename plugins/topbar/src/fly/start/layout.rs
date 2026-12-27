//! Start menu geometry and scroll math.

use super::*;
use super::catalog::group_of;

pub(in crate::fly) fn list_y() -> i32 { start_top() }

pub(super) fn search_visible(hide_empty: bool, empty: bool, composing: bool) -> bool {
    !hide_empty || !empty || composing
}

pub(in crate::fly) fn show_start_search() -> bool {
    search_visible(opt(Opt::NoStartSearch) != 0, QUERY.with_borrow(|s| s.is_empty()), ime::composing())
}

pub(in crate::fly) fn start_top() -> i32 { if show_start_search() { 66 } else { 14 } }

/// Start's width in logical px.
pub(in crate::fly) fn start_w() -> i32 { 560 }
/// One row of the list.
#[cfg(test)]
pub(super) fn row_h() -> i32 { 40 }
/// Start's height below its app list.
pub(in crate::fly) fn foot() -> i32 { START_FOOT }

/// Where the recent apps are in Start's list: `n` rows from row `at` on, the first `new` of them newly installed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::fly) struct Seg {
    pub(in crate::fly) at: usize,
    pub(in crate::fly) n: usize,
    pub(in crate::fly) new: usize,
}

pub(in crate::fly) fn start_h() -> i32 {
    let px = match BAR_ROOM.get() { 0 => unsafe { pop_room() }, other => other }; // next to the bar of another monitor: its room
    let room = (px as f32 / SCALE.get()) as i32;
    room.min(640).max(list_y() + 40 * 3 + START_FOOT)
}

/// Whether `app` is listed under the expanded Start folder `open`.
pub(in crate::fly) fn is_open_folder_child(app: &AppEntry, open: &str) -> bool {
    !app.is_group && !open.is_empty() && group_of(&app.path_str) == Some(open)
}

#[cfg(test)]
pub(in crate::fly) fn rows_in(h: i32, top: i32) -> usize {
    ((h - top - foot()) / row_h()).clamp(0, ROWS as i32) as usize
}

// Search results include folders and documents. The last four bytes may start inside a UTF-8 character.
pub(in crate::fly) fn has_exe_suffix(path: &str) -> bool {
    path.as_bytes().last_chunk::<4>().is_some_and(|tail| tail.eq_ignore_ascii_case(b".exe"))
}
