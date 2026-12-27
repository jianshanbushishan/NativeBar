//! Where the footer, the popups and their buttons are.
use super::*;

pub(crate) const WIN_W: f32 = DESK_W;
pub(crate) const WIN_H: f32 = DESK_H + 70.0;
pub(crate) const PAD: f32 = 20.0;
pub(crate) const UP_T: f32 = DESK_H + 12.0;
pub(crate) const LINK_T: f32 = DESK_H + 36.0;
pub(crate) const LINK_H: f32 = 22.0;
pub(crate) const BTN_H: f32 = 38.0;
pub(crate) const BTN_Y: f32 = DESK_H + 16.0;
pub(crate) const BTN_W: f32 = 150.0;
pub(crate) const PRIMARY_W: f32 = 200.0;

pub(crate) fn primary_box() -> Box4 {
    [WIN_W - PAD - PRIMARY_W, BTN_Y, WIN_W - PAD, BTN_Y + BTN_H]
}

pub(crate) fn back_box() -> Box4 {
    let p = primary_box();
    [p[0] - 10.0 - BTN_W, p[1], p[0] - 10.0, p[3]]
}

pub(crate) fn lang_box() -> Box4 {
    let b = back_box();
    [b[0] - 10.0 - 134.0, BTN_Y + 4.0, b[0] - 10.0, BTN_Y + BTN_H - 4.0]
}

pub(crate) fn rollback_box() -> Box4 {
    [PAD, LINK_T, PAD + 180.0, LINK_T + LINK_H]
}

pub(crate) const LANG_ITEM_H: f32 = 26.0;
pub(crate) const LANG_LIST: &str = "WinRustLangList";

pub(crate) fn dialog_boxes(w: f32) -> (Box4, Box4, Box4) {
    let lines: usize = DIALOG.with_borrow(|d| d.as_ref().map_or(0, |d| d.text.lines().map(|l| l.chars().map(|c| if c >= '\u{2E80}' { 2 } else { 1 }).sum::<usize>().div_ceil(82).max(1)).sum()));
    panel_boxes(w, (lines as f32 * 17.5 + 150.0).clamp(240.0, WIN_H - 16.0))
}

pub(crate) fn panel_boxes(w: f32, dh: f32) -> (Box4, Box4, Box4) {
    let dw = 640.0;
    let (l, t) = ((w - dw) / 2.0, (WIN_H - dh) / 2.0);
    let (bt, r) = (t + dh - 20.0 - BTN_H, l + dw - 20.0);
    ([l, t, l + dw, t + dh], [r - BTN_W - 8.0 - BTN_W, bt, r - BTN_W - 8.0, bt + BTN_H], [r - BTN_W, bt, r, bt + BTN_H])
}
