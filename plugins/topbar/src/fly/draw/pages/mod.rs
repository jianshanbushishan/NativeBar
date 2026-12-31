//! topbar flyouts: what each kind of flyout draws
//! (one submodule per flyout page; shares the parent's items through `super::*`).

use super::*;

mod bt;
mod cal;
mod menu;
mod notes;
mod quick;
mod start;
mod start_bento_widgets;
pub(super) mod start_weather;
mod start_group;
mod start_popovers;
mod start_tiles;
mod wifi;

pub(in crate::fly::draw) use bt::paint_bt;
pub(in crate::fly::draw) use cal::paint_cal;
pub(in crate::fly::draw) use menu::paint_menu;
pub(in crate::fly::draw) use notes::paint_notes;
pub(in crate::fly::draw) use quick::paint_quick;
pub(in crate::fly::draw) use start::paint_start;
pub(in crate::fly::draw) use start_group::paint_open_group;
pub(in crate::fly::draw) use wifi::paint_wifi;
