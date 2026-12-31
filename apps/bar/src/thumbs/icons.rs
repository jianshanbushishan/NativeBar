//! A card keeps its initial icon alive through cache eviction. The service
//! supplies the shared crisp image as soon as it arrives.
use super::*;

pub(super) struct CardIcon {
    pub(super) win: HWND,
    pub(super) fallback: icon_service::Icon,
}

pub(super) fn load_card_icon(w: HWND) -> CardIcon {
    CardIcon { win: w, fallback: icon_service::window(w, sc(48)) }
}

pub(super) fn resolve_icon(c: &CardIcon) -> icon_service::Icon {
    icon_service::window(c.win, sc(48)).or(&c.fallback)
}

pub(crate) struct Thumbnail {
    pub(super) id: isize,
    pub(super) destination: RECT,
}

pub(super) fn fit_thumbnail(area: RECT, src: SIZE) -> Option<RECT> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 || src.cx <= 0 || src.cy <= 0 { return None; }
    let k = (w as f32 / src.cx as f32).min(h as f32 / src.cy as f32).min(1.0);
    let (dw, dh) = (((src.cx as f32 * k) as i32).max(1), ((src.cy as f32 * k) as i32).max(1));
    let (x, y) = (area.left + (w - dw) / 2, area.top + (h - dh) / 2);
    Some(RECT { left: x, top: y, right: x + dw, bottom: y + dh })
}
