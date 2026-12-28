mod hub;
mod lang;
mod layout;
mod state;
mod wnd;

use crate::*;
pub(crate) use hub::*;
pub(crate) use lang::*;
pub(crate) use state::*;
pub(crate) use wnd::run_hub_window;

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
