//! Unit tests for thumbs layout, hold hysteresis, media matching, and partial card repaints.

use super::*;
use super::icons::fit_thumbnail;
use super::preview_draw::paint_pv_region;
use super::preview_state::{HoldInput, HoldStep, PreviewHold, PvState, layout_pv_rects, narrow_by_title, step_hold};

#[test]
fn media_matching_only_reads_the_window_app_id_when_needed() {
    use super::preview_state::matches_media_window;
    assert!(matches_media_window("Player", r"C:\Apps\player.exe", || panic!("unexpected property read")));
    assert!(matches_media_window("Package!Player", "ApplicationFrameHost.exe", || "package!player".into()));
    assert!(!matches_media_window("Package!Player", "ApplicationFrameHost.exe", || "package!other".into()));
}

#[test]
fn native_frame_is_centered_and_can_hide_the_icon_underneath() {
    let area = RECT { left: 10, top: 28, right: 210, bottom: 128 };
    let skinny = fit_thumbnail(area, SIZE { cx: 30, cy: 300 }).unwrap();
    assert_eq!((skinny.left, skinny.top, skinny.right, skinny.bottom), (105, 28, 115, 128));
    assert!(fit_thumbnail(area, SIZE { cx: 0, cy: 0 }).is_none());
    let small = fit_thumbnail(area, SIZE { cx: 20, cy: 20 }).unwrap();
    assert_eq!((small.left, small.top, small.right, small.bottom), (100, 68, 120, 88));
}

#[test]
fn grid_balances_rows_and_centers_the_last_one() {
    // 5 cards of 100 in 350 px: at most 3 fit per row -> 2 rows of 3 + 2, the 2 centered under the 3
    let (r, tw, th) = grid(5, 350, 1000, 100, 50, 10);
    assert_eq!((tw, th), (320, 110));
    assert_eq!(r[0].left, 0);
    assert_eq!(r[3].left, 55);
    assert_eq!(r[4].top, 60);
}

#[test]
fn grid_shrinks_cards_when_they_do_not_fit() {
    let (r, _, th) = grid(40, 500, 200, 100, 50, 10);
    assert_eq!(r.len(), 40);
    assert!(th <= 200, "{th}");
    assert!(r[0].right < 100);
}

#[test]
fn media_strip_sits_below_preview_area_without_overlap() {
    use super::{CARD_H, CARD_W, MEDIA_H, media_hit, media_rects, preview_area_with};
    let card = RECT { left: 10, top: 10, right: 10 + CARD_W, bottom: 10 + CARD_H + MEDIA_H };
    let pv = preview_area_with(&card, true);
    let btns = media_rects(&card);
    assert!(btns[0].right <= btns[1].left && btns[1].right <= btns[2].left);
    for (i, b) in btns.iter().enumerate() {
        assert!(b.top >= pv.bottom, "button {i} overlaps preview area");
        assert!(b.bottom <= card.bottom && b.left >= card.left && b.right <= card.right);
        assert_eq!(media_hit(&card, (b.left + b.right) / 2, (b.top + b.bottom) / 2), Some(i as u8));
    }
    assert_eq!(media_hit(&card, card.left + 2, card.top + 2), None);
}

#[test]
fn grid_of_nothing_is_empty() {
    assert_eq!(grid(0, 100, 100, 10, 10, 1).0.len(), 0);
}

#[test]
fn pinned_preview_waits_for_release_then_dismisses_cleanly() {
    let idle = HoldInput { inside: false, on_btn: false, down: false, esc: false, fly_open: false, fg: 42 };
    // while the opening click is still held, wait without hiding even outside the popup
    assert_eq!(step_hold(PreviewHold::WaitingRelease, 0, 100, HoldInput { down: true, ..idle }), HoldStep::Keep(PreviewHold::WaitingRelease, 0));
    // released inside hands straight off to normal hover; released outside pins with the current foreground window
    assert_eq!(step_hold(PreviewHold::WaitingRelease, 0, 120, HoldInput { inside: true, ..idle }), HoldStep::Keep(PreviewHold::Hover, 0));
    assert_eq!(step_hold(PreviewHold::WaitingRelease, 0, 120, idle), HoldStep::Keep(PreviewHold::Pinned(42), 0));
    // pinned stays visible well past the 300 ms hover grace period until the pointer enters or the user dismisses it
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_000, idle), HoldStep::Keep(PreviewHold::Pinned(42), 0));
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { down: true, ..idle }), HoldStep::Hide);
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { fg: 99, ..idle }), HoldStep::Hide);
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { esc: true, ..idle }), HoldStep::Hide);
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { fly_open: true, ..idle }), HoldStep::Hide);
    // clicking or hovering inside (or back on the bar button) switches to hover instead of hiding
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { inside: true, down: true, ..idle }), HoldStep::Keep(PreviewHold::Hover, 0));
    assert_eq!(step_hold(PreviewHold::Pinned(42), 0, 5_100, HoldInput { on_btn: true, ..idle }), HoldStep::Keep(PreviewHold::Hover, 0));
    // once in hover mode, the 300 ms grace period hides it after leaving, and any open flyout hides it at once
    assert_eq!(step_hold(PreviewHold::Hover, 0, 5_200, idle), HoldStep::Keep(PreviewHold::Hover, 5_200));
    assert_eq!(step_hold(PreviewHold::Hover, 5_200, 5_500, idle), HoldStep::Keep(PreviewHold::Hover, 5_200));
    assert_eq!(step_hold(PreviewHold::Hover, 5_200, 5_501, idle), HoldStep::Hide);
    assert_eq!(step_hold(PreviewHold::Hover, 0, 5_200, HoldInput { inside: true, fly_open: true, ..idle }), HoldStep::Hide);
}

#[test]
fn layout_pv_rects_pads_cards_evenly() {
    let (rects, tw, th) = layout_pv_rects(2, 1000, 600, 220, 160, 10, 10);
    assert_eq!(rects.len(), 2);
    assert_eq!(tw, 470); // 10 + 220 + 10 + 220 + 10
    assert_eq!(th, 180); // 10 + 160 + 10
    assert_eq!(rects[0].left, 10);
    assert_eq!(rects[1].left, 240);
}

#[test]
fn dwm_allows_two_thumbnails_for_same_host_and_source() {
    unsafe {
        use super::*;
        let hi = GetModuleHandleW(null());
        let host = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP, -28000, -26000, 240, 160, null_mut(), null_mut(), hi, null());
        let src = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), wide("ThumbSrc").as_ptr(), WS_POPUP | WS_VISIBLE, -27000, -26000, 200, 120, null_mut(), null_mut(), hi, null());
        assert!(!host.is_null() && !src.is_null());
        let mut id1 = 0isize;
        let mut id2 = 0isize;
        let hr1 = DwmRegisterThumbnail(host, src, &mut id1);
        let hr2 = DwmRegisterThumbnail(host, src, &mut id2);
        if hr1 == 0 { DwmUnregisterThumbnail(id1); }
        if hr2 == 0 { DwmUnregisterThumbnail(id2); }
        DestroyWindow(src);
        DestroyWindow(host);
        assert_eq!(hr1, 0, "first DwmRegisterThumbnail failed: {hr1:#x}");
        assert_eq!(hr2, 0, "second DwmRegisterThumbnail for same pair failed: {hr2:#x}");
        assert_ne!(id1, id2);
    }
}

#[test]
fn the_track_title_picks_the_window_it_plays_in() {
    use narrow_by_title;
    let matched = [true, true];
    let titles = vec!["Neon River - YouTube — Chrome".to_string(), "Downloads — Chrome".to_string()];
    assert_eq!(narrow_by_title(&matched, &titles, "Neon River"), vec![true, false]);
    // no window carries the track (the player names it differently): the whole app keeps the transport
    assert_eq!(narrow_by_title(&matched, &titles, "Some other song"), matched.to_vec());
    let both = vec!["Neon River".to_string(), "Neon River (live)".to_string()];
    assert_eq!(narrow_by_title(&matched, &both, "Neon River"), matched.to_vec());
    // one window of the app is never narrowed: the session already belongs to that app alone
    assert_eq!(narrow_by_title(&[true], &["Downloads — Chrome".to_string()], "Neon River"), vec![true]);
    assert_eq!(narrow_by_title(&[false, false], &titles, "Neon River"), vec![false, false]);
}

#[test]
fn partial_card_repaint_is_pixel_identical_to_full_repaint() {
    unsafe {
        let mut gtok = 0usize;
        let mut gin: GdiplusStartupInput = zeroed();
        gin.GdiplusVersion = 1;
        GdiplusStartup(&mut gtok, &gin, null_mut());
        SCALE.set(1.0);
        let hi = GetModuleHandleW(null());
        let titles = ["Alpha — Editor", "Beta — Browser", "Gamma — Terminal", "Delta — Music"];
        let wins: Vec<HWND> = titles.iter().map(|title| {
            CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), wide(title).as_ptr(), WS_POPUP, -28000, -26000, 120, 80, null_mut(), null_mut(), hi, null())
        }).collect();
        assert!(wins.iter().all(|w| !w.is_null()));
        let pad = sc(GAP) + sc(4);
        let (rects, w, h) = layout_pv_rects(wins.len(), 600, 400, 180, 110, sc(GAP), pad);
        let bounds = RECT { left: 0, top: 0, right: w, bottom: h };
        let make_dib = || -> (HDC, HBITMAP, HGDIOBJ, *mut u8) {
            let screen = GetDC(null_mut());
            let mut bits = null_mut();
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let bmp = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(null_mut(), screen);
            assert!(!bmp.is_null() && !dc.is_null());
            let old = SelectObject(dc, bmp);
            (dc, bmp, old, bits.cast())
        };
        let free_dib = |(dc, bmp, old, _): (HDC, HBITMAP, HGDIOBJ, *mut u8)| {
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
        };
        let len = (w * h * 4) as usize;
        let card_pad = card_paint_pad();
        let host = CreateWindowExW(WS_EX_NOACTIVATE, wide("STATIC").as_ptr(), null(), WS_POPUP, -28000, -26000, w, h, null_mut(), null_mut(), hi, null());
        assert!(!host.is_null());
        let full = make_dib();
        let partial = make_dib();
        let mut state = PvState { wins: wins.clone(), rects: rects.clone(), sel: Some(0), ..PvState::default() };

        // Exercise the real cached per-host Frame path across full + incremental partial paints.
        paint_pv_region(host, partial.0, bounds, bounds, &state, |k, _| k == 0);
        // Step 1: move hover from card 0 -> card 1, leave close box on card 0.
        state.sel = Some(1);
        let d1 = dirty_cards_rect(&rects, &[Some(0), Some(1)], card_pad, bounds).unwrap();
        paint_pv_region(host, partial.0, bounds, d1, &state, |_, _| false);
        // Step 2: change selection from card 1 -> card 2 and hover close box on card 2.
        state.sel = Some(2);
        let d2 = dirty_cards_rect(&rects, &[Some(1), Some(2)], card_pad, bounds).unwrap();
        paint_pv_region(host, partial.0, bounds, d2, &state, |k, _| k == 2);
        // Step 3: arbitrary mid-card clip cutting across card 3 and card 1 should not shift pixels.
        let mid = RECT { left: rects[1].left + 20, top: rects[1].top + 10, right: rects[3].left + 90, bottom: rects[3].bottom - 15 };
        paint_pv_region(host, partial.0, bounds, mid, &state, |k, _| k == 2);
        preview_material::release(host);
        DestroyWindow(host);

        // Reference: single full repaint directly in the final state (sel=2, close-hot=2).
        paint_pv_region(null_mut(), full.0, bounds, bounds, &state, |k, _| k == 2);

        GdiFlush();
        let a = std::slice::from_raw_parts(full.3, len);
        let b = std::slice::from_raw_parts(partial.3, len);
        let first_diff = a.chunks_exact(4).zip(b.chunks_exact(4)).position(|(pa, pb)| pa != pb);
        free_dib(full);
        free_dib(partial);
        assert!(
            first_diff.is_none(),
            "pixel mismatch at pixel {:?}",
            first_diff.map(|i| (i % w as usize, i / w as usize))
        );

        for wnd in wins { DestroyWindow(wnd); }
    }
}
