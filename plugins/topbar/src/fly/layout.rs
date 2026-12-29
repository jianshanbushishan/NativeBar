//! topbar flyouts: panel geometry and hit-test rectangle layout.

use super::*;

pub(super) fn rects(k: Kind) -> Vec<(RECT, Act)> {
    let (w, h) = size(k);
    match k {
        Kind::Quick => {
            // 3-column grid of supported tiles; Wi-Fi, Bluetooth and the hotspot have a round "more" button in the corner (found first: act_at searches backwards)
            let mut v = vec![];
            for i in visible_tiles() {
                if let Some(rc) = tile_rect(i) {
                    v.push((rc, Act::Tile(i)));
                }
                v.extend(more_rect(i));
            }
            let mc = media_card(w);
            for j in 0..3u8 {
                let x = mc.right - sc(16 + 40 * (3 - j as i32));
                let inset = sc(10);
                v.push((RECT { left: x, top: mc.top + inset, right: x + sc(36), bottom: mc.bottom - inset }, Act::Media(j)));
            }
            let mut y = sl_top();
            if BRIGHT.get() >= 0 {
                v.push((quick_slider_rect(w, y, Act::BrightSlide), Act::BrightSlide));
                y += 44;
            }
            v.push((r(24, y, 60, y + 40), Act::Mute));
            v.push((quick_slider_rect(w, y, Act::VolSlide), Act::VolSlide));
            v.push((r(w - 60, y, w - 24, y + 40), Act::Mixer));
            v.push((r(24, y + 44, w - 24, y + 44 + OUTPUT_H), Act::Outputs));
            v.push((r(w - 54, h - 50, w - 14, h - 10), Act::Settings("ms-settings:")));
            v
        }
        Kind::Volume => draw::volume_rects(w, h),
        Kind::Cal => cal_rects(w),
        Kind::Wifi => {
            // the password box covers the list: no row under it takes a click
            let rows = if PASS.with_borrow(|p| p.is_some()) { Vec::new() } else { wifi_rows().0 };
            let mut v: Vec<_> = rows.iter().enumerate().map(|(i, &(t, b))| (r(12, t, w - 12, b), Act::Net(i))).collect();
            NETS.with_borrow(|n| {
                for (i, &(t, _)) in rows.iter().enumerate().filter(|(i, _)| n[*i].connected) {
                    v.push((r(w - 12 - 108, t + 14, w - 24, t + 46), Act::NetOff(i)));
                }
            });
            v.push((r(w - 58, 18, w - 16, 42), Act::WifiSwitch));
            if wifi_on() {
                v.push((r(w - 96, 14, w - 64, 46), Act::WifiScan));
            }
            v.push((r(12, h - 44, w - 84, h - 8), Act::Settings("ms-settings:network-wifi")));
            v.push((r(w - 80, h - 44, w - 12, h - 8), Act::Settings("ms-settings:network-vpn"))); // #340
            v.extend(ctx_rects()); // last: on top of the rows
            v
        }
        Kind::Bt => {
            let rows = bt_rows().0;
            let mut v = Vec::with_capacity(rows.len() + 4);
            BT_DEVS.with_borrow(|devs| {
                for (i, &(t, b)) in rows.iter().enumerate() {
                    v.push((r(12, t, w - 12, b), Act::BtDev(i)));
                    if devs.get(i).is_some_and(|d| d.connected) {
                        v.push((r(w - 12 - 108, t + 14, w - 24, b - 14), Act::BtOff(i)));
                    }
                }
            });
            v.push((r(w - 58, 18, w - 16, 42), Act::BtSwitch));
            if BT_ON.get() == Some(true) {
                v.push((r(w - 96, 14, w - 64, 46), Act::BtScan));
            }
            v.push((r(12, h - 44, w - 12, h - 8), Act::Settings("ms-settings:bluetooth")));
            v
        }
        Kind::Menu => {
            let rows = menu_rows().0;
            let mut v = Vec::with_capacity(rows.len() + 1);
            if MHEAD.with_borrow(|h| h.is_some()) && MHEAD_ACT.with_borrow(|a| a.is_some()) {
                v.push((menu_head_rect(w), Act::MenuHead));
            }
            // a section caption has no rect: it cannot be clicked or lit
            MITEMS.with_borrow(|m| v.extend(rows.iter().enumerate().filter(|(i, _)| !m.get(*i).is_some_and(|it| it.head)).map(|(i, &(t, b))| (r(6, t, w - 6, b), Act::Menu(i as u8)))));
            // after the rows: the × wins over the row it sits on
            MITEMS.with_borrow(|m| {
                let closable = rows.iter().enumerate().filter(|(i, _)| m.get(*i).is_some_and(|it| it.close));
                v.extend(closable.map(|(i, &(t, b))| (close_box(w, t, b), Act::MenuClose(i as u8))));
            });
            v
        }
        Kind::Start => start_hits(w, h).as_ref().clone(),
    }
}

pub(super) fn build_start_hits(layout: &StartLayout, w: i32, h: i32) -> Vec<(RECT, Act)> {
    let mut v = start_content_rects(layout, w);
    if !start_letters_active() {
        for (i, item) in layout.rail.iter().enumerate() {
            let rc = layout.rail_rect(item);
            if let Some(rc) = clip_to_vp(rc) { v.push((rc, Act::StartLetter(i))); }
        }
    }
    v.extend(start_bar::strip(w, layout.content_h).map(|rc| (rc, Act::StartScroll))); // over the rows, under an open card or menu
    v.extend(power_rects(w, h));
    if show_start_search() { v.push((r(w - 58, 24, w - 26, 52), Act::Keyboard)); } // inside the search field, at its right end
    if QUERY.with_borrow(|q| q.is_empty()) {
        if let Some((og, _, members)) = open_group_snapshot() {
            let vis_rows = group_visible_rows(h, members.len());
            let card = group_card_rect(w, h, members.len());
            v.push((r(0, 0, w, h), Act::PinGroupBackdrop));
            v.push((card, Act::PinGroupCard));
            v.push((group_title_rect(card), Act::PinGroupTitle));
            for j in 0..members.len() {
                if let Some(mrc) = group_member_rect(card, j, og.scroll_row, vis_rows) {
                    v.push((mrc, Act::PinGroupMember(j)));
                }
            }
        }
    }
    v
}

/// Slider row hit-test rect in `Kind::Quick` for `a` at logical row top `y`.
pub(super) fn quick_slider_rect(w: i32, y: i32, a: Act) -> RECT {
    if a == Act::BrightSlide { r(64, y, w - 24, y + 40) }
    else { r(64, y, w - 64, y + 40) }
}

/// Active thumb-center travel span shared by slider drawing and pointer hit mapping.
pub(super) fn slider_span(rc: RECT) -> crate::slider::Span {
    crate::slider::Span::track(rc.left, rc.right, sc(10), sc(10 + SL_PCT_W))
}

pub(super) fn act_at(k: Kind, x: i32, y: i32) -> Option<(RECT, Act)> {
    if k == Kind::Cal { return calendar_hit(x, y); }
    if k == Kind::Start {
        let (w, h) = size(k);
        return start_hits(w, h).iter().rev().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).copied();
    }
    rects(k).into_iter().rev().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
}
