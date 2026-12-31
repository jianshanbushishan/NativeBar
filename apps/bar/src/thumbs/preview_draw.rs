//! Hover preview DWM thumbnail management and card painting.

use super::*;
use super::icons::{CardIcon, Thumbnail, fit_thumbnail, load_card_icon, resolve_icon};
use super::preview_state::PvState;

pub(super) unsafe fn release_pv(state: &mut PvState) {
    state.icons.clear();
    state.thumbs.clear();
}

impl Drop for Thumbnail {
    fn drop(&mut self) { unsafe { DwmUnregisterThumbnail(self.id); } }
}

unsafe fn preview_allowed(w: HWND) -> bool {
    let mut affinity = WDA_NONE;
    GetWindowDisplayAffinity(w, &mut affinity) == 0 || affinity == WDA_NONE
}

impl Thumbnail {
    pub(crate) unsafe fn fits(&self, w: HWND, area: RECT) -> bool {
        let mut src = SIZE::default();
        let r = self.destination;
        preview_allowed(w) && DwmQueryThumbnailSourceSize(self.id, &mut src) >= 0
            && fit_thumbnail(area, src).is_some_and(|d|
                (d.left, d.top, d.right, d.bottom) == (r.left, r.top, r.right, r.bottom))
    }
}

pub(crate) unsafe fn register_one_thumb(host: HWND, w: HWND, area: RECT) -> Option<Thumbnail> {
    if !preview_allowed(w) { return None; }
    let mut id = 0isize;
    if DwmRegisterThumbnail(host, w, &mut id) != 0 {
        return None;
    }
    let mut src = SIZE { cx: 0, cy: 0 };
    let destination = (DwmQueryThumbnailSourceSize(id, &mut src) >= 0).then(|| fit_thumbnail(area, src)).flatten();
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
        None
    } else {
        Some(Thumbnail { id, destination })
    }
}

pub(super) unsafe fn register_pv_cards(host: HWND, wins: &[HWND], rects: &[RECT], media: &[bool]) -> (Vec<Option<Thumbnail>>, Vec<CardIcon>) {
    let mut thumbs = Vec::with_capacity(wins.len());
    let mut icons = Vec::with_capacity(wins.len());
    for (k, (&w, r)) in wins.iter().zip(rects).enumerate() {
        icons.push(load_card_icon(w));
        thumbs.push(register_one_thumb(host, w, preview_area_with(r, media.get(k).copied().unwrap_or(false))));
    }
    (thumbs, icons)
}

/// Draws a disabled thumbnail-toolbar icon dimmed onto `dc` by blending it over a copy of `dc`'s pixels.
pub(super) unsafe fn draw_dimmed_icon(dc: HDC, x: i32, y: i32, icon: HICON, size: i32) {
    if icon.is_null() || size <= 0 {
        return;
    }
    let tmp = CreateCompatibleDC(dc);
    if tmp.is_null() {
        DrawIconEx(dc, x, y, icon, size, size, 0, null_mut(), DI_NORMAL);
        return;
    }
    let bmp = CreateCompatibleBitmap(dc, size, size);
    if !bmp.is_null() {
        let old = SelectObject(tmp, bmp);
        BitBlt(tmp, 0, 0, size, size, dc, x, y, SRCCOPY);
        DrawIconEx(tmp, 0, 0, icon, size, size, 0, null_mut(), DI_NORMAL);
        let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 100, AlphaFormat: 0 };
        AlphaBlend(dc, x, y, size, size, tmp, 0, 0, size, size, blend);
        SelectObject(tmp, old);
        DeleteObject(bmp);
    }
    DeleteDC(tmp);
}

pub(super) unsafe fn paint_pv(host: HWND, p: &PvState) {
    let mut ps: PAINTSTRUCT = zeroed();
    let dc = BeginPaint(host, &mut ps);
    let mut r: RECT = zeroed();
    GetClientRect(host, &mut r);
    paint_pv_region(host, dc, r, ps.rcPaint, p, |_, c| close_hot(host, c));
    EndPaint(host, &ps);
}

pub(super) unsafe fn paint_pv_region(host: HWND, dc: HDC, r: RECT, rc_paint: RECT, p: &PvState, is_close_hot: impl Fn(usize, &RECT) -> bool) {
    let Some(frame) = preview_material::Frame::new(host, dc, r, rc_paint) else {
        return;
    };
    let mem = frame.dc();
    let paint = frame.paint();
    let pad = card_paint_pad();
    fill(mem, r, pal().line, sc(18));
    let inner = RECT { left: 1, top: 1, right: r.right - 1, bottom: r.bottom - 1 };
    fill(mem, inner, pal().bg, sc(18));
    let f = CreateFontW(-sc(12), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(ui_face()).as_ptr());
    let of = SelectObject(mem, f);
    SetBkMode(mem, TRANSPARENT as i32);
    for (k, (&w, c)) in p.wins.iter().zip(&p.rects).enumerate() {
        if !rects_intersect(inflate_rect(*c, pad), paint) {
            continue;
        }
        let on = p.sel == Some(k);
        let inner = RECT { left: c.left + sc(2), top: c.top + sc(2), right: c.right - sc(2), bottom: c.bottom - sc(2) };
        if on {
            fill(mem, *c, pal().accent, sc(12));
        }
        fill(mem, inner, if on { pal().active } else { pal().hover }, sc(10));
        let t = sc(TITLE);
        let x = close_rect(c);
        let held = p.icons.get(k).map(resolve_icon).unwrap_or_default();
        let ic = held.handle();
        DrawIconEx(mem, c.left + sc(8), c.top + (t - sc(16)) / 2, ic, sc(16), sc(16), 0, null_mut(), DI_NORMAL);
        text_clipped(mem, &win_title(w), RECT { left: c.left + sc(30), top: c.top, right: x.left - sc(4), bottom: c.top + t }, paint, pal().text, 0);
        if on {
            let hot = is_close_hot(k, c);
            if hot {
                fill(mem, x, 0x001C_2BC4, sc(4));
            }
            close_glyph(mem, x, paint, if hot { 0x00FF_FFFF } else { pal().text });
        }
        let a = p.thumbs.get(k).and_then(Option::as_ref).map_or_else(|| preview_area_with(c, p.media.get(k).copied().unwrap_or(false)), |thumb| thumb.destination);
        let s = sc(48).min(a.right - a.left).min(a.bottom - a.top);
        if s > 0 {
            DrawIconEx(mem, (a.left + a.right - s) / 2, (a.top + a.bottom - s) / 2, ic, s, s, 0, null_mut(), DI_NORMAL);
        }
        if p.media.get(k).copied().unwrap_or(false) {
            let sep_y = c.bottom - sc(MEDIA_H);
            fill(mem, RECT { left: c.left + sc(8), top: sep_y, right: c.right - sc(8), bottom: sep_y + 1 }, pal().line, 0);
            let tb = p.tb.get(k).map_or(&[][..], Vec::as_slice);
            if tb.is_empty() {
                let playing = crate::quick::MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
                let fg = CreateFontW(-sc(13), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide(nativebar_common::style::icon_face()).as_ptr());
                SelectObject(mem, fg);
                for (j, br) in media_rects(c).into_iter().enumerate() {
                    let hot_btn = p.media_hot == Some((k, j as u8));
                    let bg = if hot_btn && j == 1 {
                        Some(pal().accent)
                    } else if hot_btn {
                        Some(mix(pal().hover, pal().text, 0.14))
                    } else if j == 1 {
                        Some(mix(pal().hover, pal().text, 0.07))
                    } else {
                        None
                    };
                    if let Some(bg) = bg {
                        fill(mem, br, bg, sc(6));
                    }
                    let glyph = match j { 0 => "\u{E892}", 2 => "\u{E893}", _ if playing => "\u{E769}", _ => "\u{E768}" };
                    let ink = if hot_btn && j == 1 { on_accent() } else { pal().text };
                    text_clipped(mem, glyph, br, paint, ink, DT_CENTER);
                }
                SelectObject(mem, f);
                DeleteObject(fg);
            } else {
                // the app's own thumbnail-toolbar buttons (#1813): its icons, as on the Windows taskbar
                for (j, br) in tb_rects(c, tb.len()).into_iter().enumerate() {
                    if p.media_hot == Some((k, j as u8)) && tb[j].interactive() && !tb[j].no_background() {
                        fill(mem, br, mix(pal().hover, pal().text, 0.14), sc(6));
                    }
                    let ic = tb[j].icon.handle();
                    let s = sc(16);
                    let (ix, iy) = ((br.left + br.right - s) / 2, (br.top + br.bottom - s) / 2);
                    if !ic.is_null() {
                        if tb[j].enabled() {
                            DrawIconEx(mem, ix, iy, ic, s, s, 0, null_mut(), DI_NORMAL);
                        } else {
                            draw_dimmed_icon(mem, ix, iy, ic, s);
                        }
                    }
                }
            }
        }
    }
    SelectObject(mem, of);
    DeleteObject(f);
    frame.present(dc);
}
