//! A card keeps its initial icon alive through cache eviction. The service
//! supplies the shared crisp image as soon as it arrives.
use super::*;

pub(super) struct CardIcon {
    pub(super) win: HWND,
    pub(super) fallback: icon_service::Icon,
}

thread_local! {
    pub(super) static CARD_ICONS: RefCell<HashMap<usize, Vec<CardIcon>>> = RefCell::new(HashMap::new());
}

pub(super) fn load_card_icon(w: HWND) -> CardIcon {
    CardIcon { win: w, fallback: icon_service::window(w, sc(48)) }
}

pub(super) fn card_icon(host: HWND, k: usize) -> Option<icon_service::Icon> {
    CARD_ICONS.with_borrow(|all| all.get(&(host as usize)).and_then(|icons| icons.get(k)).map(resolve_icon))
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

/// DWM may draw a live or retained frame over a card. A successful registration alone does not mean a frame exists.
unsafe fn register_card(host: HWND, w: HWND, r: &RECT) -> Option<Thumbnail> {
    let mut affinity = WDA_NONE;
    if GetWindowDisplayAffinity(w, &mut affinity) != 0 && affinity != WDA_NONE { return None; }
    let mut id = 0isize;
    if DwmRegisterThumbnail(host, w, &mut id) != 0 { return None; }
    let mut src = SIZE { cx: 0, cy: 0 };
    let destination = (DwmQueryThumbnailSourceSize(id, &mut src) >= 0).then(|| fit_thumbnail(preview_area_with(r, false), src)).flatten();
    let Some(destination) = destination else {
        DwmUnregisterThumbnail(id);
        return None;
    };
    let p = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: destination,
        rcSource: zeroed(),
        opacity: 255,
        fVisible: 1,
        fSourceClientAreaOnly: 0,
    };
    if DwmUpdateThumbnailProperties(id, &p) < 0 {
        DwmUnregisterThumbnail(id);
        return None;
    }
    Some(Thumbnail { id, destination })
}

pub(crate) unsafe fn next_card(host: HWND, w: HWND, r: &RECT, current: impl Fn() -> bool) -> Option<Option<Thumbnail>> {
    if !current() { return None; }
    let icon = load_card_icon(w);
    CARD_ICONS.with_borrow_mut(|all| all.entry(host as usize).or_default().push(icon));
    Some(register_card(host, w, r))
}

pub(crate) unsafe fn unregister(host: HWND, ids: &mut Vec<Option<Thumbnail>>) {
    CARD_ICONS.with_borrow_mut(|all| all.remove(&(host as usize)));
    ids.drain(..).flatten().for_each(|thumb| {
        DwmUnregisterThumbnail(thumb.id);
    });
}

