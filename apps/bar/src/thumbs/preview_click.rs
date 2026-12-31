//! A button released over the previews: a media or thumbnail button, close, or bring forward.

use super::*;
use super::preview_state::{PV, PV_AWAY, PV_HOLD, PreviewHold};
use super::preview_wnd::layout_cards;
use super::thumbbar;

pub(super) unsafe fn release(hwnd: HWND, msg: u32, x: i32, y: i32) {
    if msg == WM_LBUTTONUP && PV_HOLD.get() == PreviewHold::WaitingRelease {
        // a header click released over a card (e.g. top bar or multi-row grid) must not pick or close that window
        PV_HOLD.set(PreviewHold::Hover);
        PV_AWAY.set(0);
        SetTimer(hwnd, 1, 150, None);
        return;
    }
    let Some((k, w, r, media)) = PV.with_borrow(|p| card_at(&p.rects, x, y).map(|k| (k, p.wins[k], p.rects[k], p.media.get(k).copied().unwrap_or(false)))) else { return };
    if msg == WM_LBUTTONUP && media {
        let tb = PV.with_borrow(|p| p.tb.get(k).cloned().unwrap_or_default());
        if tb.is_empty() {
            if let Some(j) = media_hit(&r, x, y) {
                crate::quick::media(j);
                InvalidateRect(hwnd, null(), 0);
                return;
            }
        } else if let Some(j) = tb_hit(&r, tb.len(), x, y) {
            let btn = &tb[j as usize];
            if !btn.interactive() {
                return;
            }
            thumbbar::click(w, btn.id);
            if btn.dismiss_on_click() {
                hide_preview();
            } else {
                InvalidateRect(hwnd, null(), 0);
            }
            return;
        }
    }
    let c = close_rect(&r);
    let is_close = msg == WM_MBUTTONUP || (x >= c.left && x < c.right && y >= c.top && y < c.bottom);
    if is_close {
        close_window(w);
        let (mut rest, anchor) = PV.with_borrow(|p| (p.wins.clone(), p.cx));
        if rest.is_empty() {
            return;
        }
        if k < rest.len() && rest[k] == w {
            rest.remove(k);
        } else {
            rest.retain(|&win| win != w);
        }
        if rest.is_empty() {
            hide_preview();
        } else {
            layout_cards(hwnd, rest, anchor);
        }
    } else {
        hide_preview();
        bring(w);
    }
}
