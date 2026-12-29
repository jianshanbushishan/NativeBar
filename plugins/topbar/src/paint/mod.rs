//! topbar: drawing the bar.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

mod bar;
pub(crate) mod apps_damage;
mod frosted;
mod icons;
mod logo;
pub(crate) mod pills;
mod scope;
mod side_clock;
mod side_clock_rot;
mod strip;
mod surface;
mod vertical;
#[cfg(test)]
mod paint_tests;

thread_local! {
    // the running-app mark's own colour per app, by exe path (lower case): "path\tRRGGBB" lines
    pub(super) static MARK_COLORS: RefCell<Option<HashMap<String, u32>>> = const { RefCell::new(None) };
    pub(super) static BG: Cell<(HDC, HBITMAP, u64)> = const { Cell::new((null_mut(), null_mut(), 0)) }; // cached background layer and its key
    static FRAME: Cell<surface::FrameBuf> = const { Cell::new(surface::FrameBuf::EMPTY) }; // reusable offscreen back buffer
}

pub(crate) use apps_damage::{invalidate_animation, invalidate_apps};
pub(crate) use bar::paint;
pub(crate) use icons::{
    CHARGING, SAVER, app_mark, app_pill, battery_color, battery_level, battery_moves, bolt, fill, mark_colors, set_mark_color,
    task_icon, text, tray_attention,
};
pub(crate) use logo::{ResolvedStartLogo, navigation_px, resolve_start_logo, start_logo};
pub(crate) use side_clock::{NARROW_PAD_X, paint_vert_clock, side_clock_rect, vert_clock_h};
pub(crate) use strip::{draw_widgets, invalidate_widgets, invalidate_tray_frame, remember_tray, reset_tray, repaint_tray};
pub(crate) use surface::{
    FrameBuf, back_buffer, bar_alpha, bar_btn_inset, bar_btn_rad,
    bar_compact_icon, bar_fonts, bar_label_pad, bar_mark_gap, frame_buffer, key_of, layer, present, take_background,
};
#[cfg(test)]
pub(crate) use icons::parse_mark_colors;
#[cfg(test)]
pub(crate) use surface::{background, bar_fonts_key, composite_pixel};
