#![allow(unsafe_op_in_unsafe_fn)]

use super::*;

pub(super) fn lerp_rect(a: RECT, b: RECT, t: f32) -> RECT {
    let lerp = |u: i32, v: i32| u + ((v - u) as f32 * t).round() as i32;
    RECT { left: lerp(a.left, b.left), top: lerp(a.top, b.top), right: lerp(a.right, b.right), bottom: lerp(a.bottom, b.bottom) }
}

pub(super) fn tile_inset(rc: RECT) -> RECT {
    RECT { left: rc.left + sc(4), top: rc.top + sc(3), right: rc.right - sc(4), bottom: rc.bottom - sc(3) }
}

pub(super) fn accent_argb(alpha: u32) -> u32 {
    let ac = pal().accent;
    let rgb = (ac & 255) << 16 | (ac & 0xFF00) | (ac >> 16 & 255);
    (alpha << 24) | rgb
}

pub(super) unsafe fn draw_stack_on_outline(dc: HDC, target_rc: RECT) {
    fill_outline_alpha(dc, inset(target_rc, sc(4)), accent_argb(0x26), accent_argb(0xCC), sc(2).max(1) as f32, sc(8));
}

/// Draws a centered, up-to-2-line wrapped label inside a Pinned/All-grid tile with ellipsis trimming.
pub(super) unsafe fn draw_tile_label(dc: HDC, label: &str, rc: RECT) {
    winrust_common::dwrite::draw_text(dc, label, rc, pal().text, DT_CENTER | DT_TOP | DT_WORDBREAK | DT_END_ELLIPSIS | DT_NOPREFIX);
}

pub(super) unsafe fn draw_pin_tile(dc: HDC, rc: RECT, item: &crate::start_pins::StartItem, apps: &[AppEntry], _card: u32, f_small: HFONT, f_txt: HFONT, px: i32) {
    match item {
        crate::start_pins::StartItem::App(path) => {
            let wpath = wide(path);
            let held = cached_icon(&wpath, px);
            let ic = held.handle();
            let icon_top = rc.top + sc(10);
            if !ic.is_null() {
                DrawIconEx(dc, (rc.left + rc.right - px) / 2, icon_top, ic, px, px, 0, null_mut(), DI_NORMAL);
            }
            SelectObject(dc, f_small);
            draw_tile_label(dc, &app_name_for_path(apps, path), RECT { left: rc.left + sc(4), top: icon_top + px + sc(4), right: rc.right - sc(4), bottom: rc.bottom - sc(4) });
            SelectObject(dc, f_txt);
        }
        crate::start_pins::StartItem::Group { name, apps: members } => {
            let gt = glass_tokens();
            let box_sz = (px + sc(8)).clamp(sc(38), sc(46));
            let bx = (rc.left + rc.right - box_sz) / 2;
            let by = rc.top + sc(6);
            let box_rc = RECT { left: bx, top: by, right: bx + box_sz, bottom: by + box_sz };
            // Clean frosted mini-tile with crisp hairline border (zero heavy drop smudge underneath!)
            draw_bordered_pill(dc, box_rc, gt.pill_bg, gt.card_border, sc(20));
            let pad = sc(4);
            let gap = sc(2).max(1);
            let mini = bento_folder_mini_px(px);
            for (m, mpath) in members.iter().take(4).enumerate() {
                let wpath = wide(mpath);
                let held = cached_icon(&wpath, mini);
                let ic = held.handle();
                if !ic.is_null() {
                    let (mc, mr) = ((m % 2) as i32, (m / 2) as i32);
                    let mx = box_rc.left + pad + mc * (mini + gap);
                    let my = box_rc.top + pad + mr * (mini + gap);
                    DrawIconEx(dc, mx, my, ic, mini, mini, 0, null_mut(), DI_NORMAL);
                }
            }
            SelectObject(dc, f_small);
            draw_tile_label(dc, name, RECT { left: rc.left + sc(4), top: box_rc.bottom + sc(3), right: rc.right - sc(4), bottom: rc.bottom - sc(4) });
            SelectObject(dc, f_txt);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn draw_drag_ghost(dc: HDC, d: PinDrag, pin_items: &[crate::start_pins::StartItem], apps: &[AppEntry], _card: u32, f_small: HFONT, f_txt: HFONT, px: i32) {
    let dragged_item = match d.src {
        PinDragSrc::Top(idx) => pin_items.get(idx).cloned(),
        PinDragSrc::Member { group, member } => pin_items.get(group).and_then(|it| match it {
            crate::start_pins::StartItem::Group { apps, .. } => apps.get(member).map(|p| crate::start_pins::StartItem::App(p.clone())),
            _ => None,
        }),
    };
    let Some(item) = dragged_item else { return };
    // Read live cursor position at paint time so the held icon tracks the pointer without queue lag.
    let mut cur = POINT { x: d.cur.0, y: d.cur.1 };
    if GetCursorPos(&mut cur) == 0 || ScreenToClient(FH.get(), &mut cur) == 0 {
        cur = POINT { x: d.cur.0, y: d.cur.1 };
    }
    let gt = glass_tokens();
    let (gw, gh) = (sc(86), sc(PIN_H));
    let ghost = RECT { left: cur.x - gw / 2, top: cur.y - gh / 2, right: cur.x + gw / 2, bottom: cur.y + gh / 2 };
    winrust_common::dwrite::flush_text_frame();
    draw_soft_shadow(dc, ghost, sc(22), gt.dark, true);
    draw_bordered_pill(dc, ghost, mix(gt.card_bg, gt.accent, 0.14), gt.pill_accent_border, sc(22));
    draw_pin_tile(dc, ghost, &item, apps, gt.card_bg, f_small, f_txt, px);
}
